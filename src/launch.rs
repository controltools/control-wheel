//! `--launch`: kısa ömürlü yardımcı süreç. Programı açar ya da zaten açıksa öne getirir.

use crate::store::Index;
use std::os::windows::process::CommandExt;
use std::path::Path;
use windows::core::{BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Kipler: `ac` (açıksa öne getir), `yeni` (her zaman yeni aç), `yonetici`, `konum`.
pub fn run(mode: &str, id: &str) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let index = Index::load().unwrap_or_default();
        let target = index.find(id).map(|i| index.apps[i].target.clone()).unwrap_or_default();
        // Denemede gerçek program açılmasın, adı yazılsın.
        if cfg!(feature = "dev") && matches!(mode, "git" | "goster" | "konum") {
            return start(id, mode);
        }
        match mode {
            "konum" => {
                if Path::new(&target).exists() {
                    let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{target}\"")).spawn();
                }
            }
            // Dosyayı klasöründe seçili gösterir.
            "goster" => {
                let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{id}\"")).spawn();
            }
            "yonetici" => start(id, "runas"),
            "yeni" => start(id, "open"),
            // Toplu açma: çalışanlar olduğu gibi kalır, ötekiler bilgisayarı boğmadan sırayla açılır.
            "hepsi" => {
                for id in id.split('\t') {
                    let target = index.find(id).map(|i| index.apps[i].target.clone()).unwrap_or_default();
                    if running(id, &target).is_none() {
                        start(id, "open");
                        std::thread::sleep(std::time::Duration::from_millis(400));
                    }
                }
            }
            // Web adresi, Windows ayar sayfası ya da dosya yolu.
            "git" => {
                let file = wide(id);
                let mut info = SHELLEXECUTEINFOW {
                    cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
                    fMask: SEE_MASK_NOASYNC,
                    lpFile: PCWSTR(file.as_ptr()),
                    nShow: SW_SHOWNORMAL.0,
                    ..Default::default()
                };
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                let _ = ShellExecuteExW(&mut info);
            }
            _ => {
                if let Some(w) = running(id, &target) {
                    bring(w);
                } else {
                    start(id, "open");
                }
            }
        }
    }
}

unsafe fn start(id: &str, verb: &str) {
    #[cfg(feature = "dev")]
    {
        use std::io::Write;
        let f = crate::store::data_dir().join("acilan.txt");
        let _ = std::fs::OpenOptions::new().append(true).create(true).open(f).and_then(|mut f| writeln!(f, "{verb} {id}"));
    }
    if cfg!(feature = "dev") {
        return;
    }
    let _ = AllowSetForegroundWindow(ASFW_ANY);
    let verb_w = wide(verb);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC,
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    let file;
    let mut pidl = std::ptr::null_mut();
    if id.contains("://") {
        file = wide(id);
        info.lpFile = PCWSTR(file.as_ptr());
    } else {
        file = wide(&format!("shell:AppsFolder\\{id}"));
        if SHParseDisplayName(PCWSTR(file.as_ptr()), None, &mut pidl, 0, None).is_err() {
            return;
        }
        info.fMask |= SEE_MASK_INVOKEIDLIST;
        info.lpIDList = pidl as *mut _;
        if verb != "open" {
            info.lpVerb = PCWSTR(verb_w.as_ptr());
        }
    }
    let _ = ShellExecuteExW(&mut info);
    if !pidl.is_null() {
        CoTaskMemFree(Some(pidl as *const _));
    }
}

pub unsafe fn bring(w: HWND) {
    if IsIconic(w).as_bool() {
        let _ = ShowWindowAsync(w, SW_RESTORE);
    }
    unlock_foreground();
    let _ = SetForegroundWindow(w);
}

/// Boş bir fare girdisi göndermek, Windows'un "arka plandaki süreç öne geçemez" kilidini açar.
pub unsafe fn unlock_foreground() {
    let input = INPUT { r#type: INPUT_MOUSE, ..Default::default() };
    SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
}

struct Search<'a> {
    id: &'a str,
    target: String,
    by_id: Option<HWND>,
    by_path: Option<HWND>,
}

unsafe fn running(id: &str, target: &str) -> Option<HWND> {
    let mut s = Search { id, target: target.to_lowercase(), by_id: None, by_path: None };
    let _ = EnumWindows(Some(check), LPARAM(&mut s as *mut Search as isize));
    s.by_id.or(s.by_path)
}

unsafe extern "system" fn check(w: HWND, l: LPARAM) -> BOOL {
    let s = &mut *(l.0 as *mut Search);
    if !IsWindowVisible(w).as_bool() || GetWindowTextLengthW(w) == 0 {
        return true.into();
    }
    let ex = GetWindowLongPtrW(w, GWL_EXSTYLE) as u32;
    if ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 {
        return true.into();
    }
    let mut cloaked = 0u32;
    let _ = DwmGetWindowAttribute(w, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4);
    if cloaked != 0 {
        return true.into();
    }
    let mut class = [0u16; 64];
    let n = GetClassNameW(w, &mut class) as usize;
    let class = String::from_utf16_lossy(&class[..n]);
    if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") {
        return true.into();
    }
    let aumid = window_id(w);
    if !aumid.is_empty() && aumid.eq_ignore_ascii_case(s.id) {
        s.by_id = Some(w);
        return false.into();
    }
    // Aynı exe'yi kullanan web uygulamaları (Chrome/Brave kısayolları) ana programla karışmasın.
    if s.by_path.is_none() && !s.target.is_empty() && !aumid.contains("_crx_") && process_path(w).to_lowercase() == s.target {
        s.by_path = Some(w);
    }
    true.into()
}

unsafe fn window_id(w: HWND) -> String {
    let Ok(store) = SHGetPropertyStoreForWindow::<IPropertyStore>(w) else { return String::new() };
    match store.GetValue(&PKEY_AppUserModel_ID) {
        Ok(v) => v.to_string(),
        Err(_) => String::new(),
    }
}

pub unsafe fn process_path(w: HWND) -> String {
    let mut pid = 0;
    GetWindowThreadProcessId(w, Some(&mut pid));
    path_of(pid)
}

/// Öndeki pencere. Denemede yerine sahte oyun penceresi konabilir.
pub fn front() -> HWND {
    #[cfg(feature = "dev")]
    if std::env::var_os("DENEME_ONDE").is_some() {
        return unsafe { FindWindowW(windows::core::w!("DenemeOyun"), None) }.unwrap_or_default();
    }
    unsafe { GetForegroundWindow() }
}

/// Sürecin çalıştığı dosya; okunamazsa boş.
pub fn path_of(pid: u32) -> String {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n);
        let _ = CloseHandle(p);
        if ok.is_ok() {
            String::from_utf16_lossy(&buf[..n as usize])
        } else {
            String::new()
        }
    }
}
