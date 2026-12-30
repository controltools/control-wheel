//! `--scan`: kısa ömürlü yardımcı süreç. Başlat menüsündeki programları ve simgelerini
//! dosyaya yazıp kapanır; böylece ağır kabuk kütüphaneleri sürekli açık kalan sürece hiç girmez.

use crate::store::{fold, App, Index};
use std::collections::HashMap;
use std::ffi::c_void;
use windows::core::{Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_MORE_DATA, SIZE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::EnhancedStorage::PKEY_Link_TargetParsingPath;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Shell::*;

unsafe fn take(p: windows::core::Result<PWSTR>) -> String {
    match p {
        Ok(p) if !p.is_null() => {
            let s = String::from_utf16_lossy(p.as_wide());
            CoTaskMemFree(Some(p.0 as *const c_void));
            s
        }
        _ => String::new(),
    }
}

/// Kaldırma aracı, yardım dosyası, web bağlantısı gibi şeritte işe yaramayan kayıtlar.
fn junk(name: &str, id: &str, target: &str) -> bool {
    let n = fold(name);
    let id = id.to_lowercase();
    let t = target.to_lowercase();
    if id.starts_with("http://") || id.starts_with("https://") {
        return true;
    }
    let dead = [".txt", ".html", ".htm", ".chm", ".pdf", ".url", ".rtf", ".md"];
    if dead.iter().any(|e| id.ends_with(e) || t.ends_with(e)) {
        return true;
    }
    n.starts_with("uninstall")
        || n.ends_with(" uninstall")
        || n.ends_with(" kaldir")
        || n.starts_with("kaldir ")
        || n.ends_with("module docs (64-bit)")
        || t.ends_with("\\uninst.exe")
        || t.contains("\\unins0")
}

pub fn run() -> windows::core::Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
        let icon_px = (GetDpiForSystem() as usize * 80 / 96).clamp(80, 192);
        let usage = usage();

        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let list: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        let mut found: Vec<(App, IShellItem)> = Vec::new();
        loop {
            let mut one = [None];
            let mut got = 0;
            if list.Next(&mut one, Some(&mut got)).is_err() || got == 0 {
                break;
            }
            let Some(item) = one[0].take() else { break };
            let name = take(item.GetDisplayName(SIGDN_NORMALDISPLAY));
            let id = take(item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING));
            let target = item
                .cast::<IShellItem2>()
                .map(|i| take(i.GetString(&PKEY_Link_TargetParsingPath)))
                .unwrap_or_default();
            if name.is_empty() || id.is_empty() || junk(&name, &id, &target) {
                continue;
            }
            let mut score = usage.get(&id.to_lowercase()).copied().unwrap_or(0);
            if target.to_lowercase().ends_with("\\steam.exe") {
                // Steam'in penceresi, kısayolundan farklı bir kimlikle sayılır.
                score += usage.get("valve.steam.client").copied().unwrap_or(0);
            }
            found.push((App { key: fold(&name), name, id, target, score }, item));
        }
        found.sort_by(|a, b| a.0.key.cmp(&b.0.key));

        let mut apps = Vec::with_capacity(found.len());
        let mut icons = Vec::with_capacity(found.len());
        for (app, item) in found {
            icons.push(icon(&item, icon_px).unwrap_or_else(|| vec![0; icon_px * icon_px * 4]));
            apps.push(app);
        }
        Index::save(&apps, icon_px, &icons).map_err(|_| windows::core::Error::from_thread())
    }
}

/// Simgeyi `px` x `px`, ön çarpılmış BGRA olarak döndürür.
pub unsafe fn icon(item: &IShellItem, px: usize) -> Option<Vec<u8>> {
    let f: IShellItemImageFactory = item.cast().ok()?;
    let size = SIZE { cx: px as i32, cy: px as i32 };
    let bmp = f.GetImage(size, SIIGBF_ICONONLY).or_else(|_| f.GetImage(size, SIIGBF_RESIZETOFIT)).ok()?;
    let mut info = BITMAPINFO::default();
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: px as i32,
        biHeight: -(px as i32),
        biPlanes: 1,
        biBitCount: 32,
        ..Default::default()
    };
    let mut buf = vec![0u8; px * px * 4];
    let dc = CreateCompatibleDC(None);
    let rows = GetDIBits(dc, bmp, 0, px as u32, Some(buf.as_mut_ptr() as *mut c_void), &mut info, DIB_RGB_COLORS);
    let _ = DeleteDC(dc);
    let _ = DeleteObject(bmp.into());
    if rows == 0 {
        return None;
    }
    if buf.chunks_exact(4).all(|p| p[3] == 0) {
        buf.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    }
    Some(buf)
}

/// Windows'un kendi sayaçlarından her program için bir sıklık puanı çıkarır: görev çubuğundan
/// geçiş sayısı ve (Windows'ta açıksa) çalıştırma sayısı. Veri yalnızca bu bilgisayarda okunur,
/// hiçbir yere gönderilmez.
unsafe fn usage() -> HashMap<String, u32> {
    const BASE: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\";
    let mut out: HashMap<String, u32> = HashMap::new();
    let mut add = |id: String, n: u32| {
        let e = out.entry(id.to_lowercase()).or_default();
        *e = e.saturating_add(n);
    };
    values(&format!("{BASE}FeatureUsage\\AppSwitched"), |name, data| {
        if data.len() == 4 {
            add(name, u32::from_le_bytes(data.try_into().unwrap()));
        }
    });
    values(&format!("{BASE}UserAssist\\{{CEBFF5CD-ACE2-4F4F-9178-9926F41749EA}}\\Count"), |name, data| {
        if data.len() < 68 {
            return;
        }
        let runs = u32::from_le_bytes(data[4..8].try_into().unwrap());
        let plain = name
            .chars()
            .map(|c| match c {
                'a'..='z' => ((c as u8 - b'a' + 13) % 26 + b'a') as char,
                'A'..='Z' => ((c as u8 - b'A' + 13) % 26 + b'A') as char,
                _ => c,
            })
            .collect();
        add(plain, runs.saturating_mul(3));
    });
    out
}

unsafe fn values(path: &str, mut f: impl FnMut(String, &[u8])) {
    let w: Vec<u16> = path.encode_utf16().chain([0]).collect();
    let mut key = HKEY::default();
    if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(w.as_ptr()), None, KEY_READ, &mut key).is_err() {
        return;
    }
    let mut i = 0;
    loop {
        let mut name = [0u16; 1024];
        let mut nlen = name.len() as u32;
        let mut data = [0u8; 256];
        let mut dlen = data.len() as u32;
        let r = RegEnumValueW(
            key,
            i,
            Some(PWSTR(name.as_mut_ptr())),
            &mut nlen,
            None,
            None,
            Some(data.as_mut_ptr()),
            Some(&mut dlen),
        );
        i += 1;
        if r == ERROR_MORE_DATA {
            continue;
        }
        if r.is_err() {
            break;
        }
        f(String::from_utf16_lossy(&name[..nlen as usize]), &data[..dlen as usize]);
    }
    let _ = RegCloseKey(key);
}
