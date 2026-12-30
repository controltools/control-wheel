//! Sürükle bırak ve pano.

use crate::launch::wide;
use crate::ui::{APP_DRAG, APP_DROP};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use windows::core::{implement, w, Ref, Result, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

thread_local! {
    static DROPPED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// Kendi raftan sürüklediğimiz dosya adaya geri bırakılırsa sayılmaz.
    static OURS: Cell<bool> = const { Cell::new(false) };
}

/// Son bırakılan dosyalar.
pub fn taken() -> Vec<String> {
    DROPPED.take()
}

#[implement(IDropTarget)]
struct Target {
    hwnd: isize,
    files: AtomicBool,
}

fn files_format() -> FORMATETC {
    FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}

impl Target {
    fn tell(&self, msg: u32, w: usize) {
        unsafe {
            let _ = PostMessageW(Some(HWND(self.hwnd as _)), msg, WPARAM(w), LPARAM(0));
        }
    }

    /// Dosyanın kendisine dokunulmaz, yalnızca yeri rafa yazılır.
    unsafe fn effect(&self, out: *mut DROPEFFECT) {
        let allowed = *out;
        *out = if !self.files.load(Relaxed) {
            DROPEFFECT_NONE
        } else if allowed.0 & DROPEFFECT_COPY.0 != 0 {
            DROPEFFECT_COPY
        } else {
            allowed & DROPEFFECT_LINK
        };
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            let ok = !OURS.get() && data.as_ref().is_some_and(|d| d.QueryGetData(&files_format()).is_ok());
            self.files.store(ok, Relaxed);
            if ok {
                self.tell(APP_DRAG, 1);
            }
            self.effect(effect);
        }
        Ok(())
    }

    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        unsafe { self.effect(effect) };
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        self.tell(APP_DRAG, 0);
        Ok(())
    }

    fn Drop(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            self.effect(effect);
            if self.files.load(Relaxed) {
                if let Some(mut m) = data.as_ref().and_then(|d| d.GetData(&files_format()).ok()) {
                    DROPPED.set(names(HDROP(m.u.hGlobal.0)));
                    ReleaseStgMedium(&mut m);
                }
            }
        }
        self.tell(APP_DROP, 0);
        Ok(())
    }
}

unsafe fn names(h: HDROP) -> Vec<String> {
    let n = DragQueryFileW(h, u32::MAX, None);
    (0..n)
        .map(|i| {
            let mut b = vec![0u16; DragQueryFileW(h, i, None) as usize + 1];
            let len = DragQueryFileW(h, i, Some(&mut b)) as usize;
            String::from_utf16_lossy(&b[..len])
        })
        .collect()
}

pub unsafe fn register(hwnd: HWND) {
    if OleInitialize(None).is_ok() {
        let t: IDropTarget = Target { hwnd: hwnd.0 as isize, files: AtomicBool::new(false) }.into();
        let _ = RegisterDragDrop(hwnd, &t);
    }
}

pub unsafe fn unregister(hwnd: HWND) {
    let _ = RevokeDragDrop(hwnd);
}

/// Dosyaları raftan dışarı sürükler, bırakılana kadar dönmez. Gezgin taşımayı kendi yapınca da
/// "hiçbir şey olmadı" sonucu verdiği için sonuç bildirilmez; çağıran dosya duruyor mu diye bakar.
pub fn drag_out(hwnd: HWND, files: &[String], moves: bool) {
    unsafe {
        let mut ids: Vec<*const ITEMIDLIST> = Vec::new();
        for f in files {
            let mut id = std::ptr::null_mut();
            if SHParseDisplayName(PCWSTR(wide(f).as_ptr()), None, &mut id, 0, None).is_ok() {
                ids.push(id);
            }
        }
        if !ids.is_empty() {
            // Gezgin, SHCreateDataObject ile kurulan nesneyi kabul etmiyor; kabuğunki kabul ediliyor.
            let data = SHCreateShellItemArrayFromIDLists(&ids).and_then(|a| a.BindToHandler::<_, IDataObject>(None, &BHID_DataObject));
            if let Ok(data) = data {
                OURS.set(true);
                let allow = if moves { DROPEFFECT_MOVE } else { DROPEFFECT_COPY | DROPEFFECT_LINK };
                let _ = SHDoDragDrop(Some(hwnd), &data, None, allow);
                OURS.set(false);
            }
        }
        ids.iter().for_each(|i| CoTaskMemFree(Some(*i as *const _)));
    }
}

// ---- pano ----

/// Kopyalanan en uzun yazı; daha uzunu geçmişe alınmaz.
const LONGEST: usize = 64 << 10;

/// Bizim geri koyduğumuz resmi tanıtan pano biçimi.
pub const OWN_MARK: PCWSTR = w!("ControlWheel.Kendi");

pub enum Copied {
    Text(String),
    Files(Vec<String>),
    /// Resim var; ayrı süreç kaydeder.
    Image,
    /// Boş, çok uzun ya da kaynağı gizli tutulmasını istemiş (parola yöneticileri gibi).
    Skip,
    /// Pano başka programın elinde; az sonra yeniden denenmeli.
    Busy,
}

/// Panodaki yazı (yapıştırmak için).
pub fn clipboard_text(hwnd: HWND) -> Option<String> {
    unsafe {
        OpenClipboard(Some(hwnd)).ok()?;
        let read = || -> Option<String> {
            let g = HGLOBAL(GetClipboardData(CF_UNICODETEXT.0 as u32).ok()?.0);
            let p = GlobalLock(g) as *const u16;
            if p.is_null() {
                return None;
            }
            let all = std::slice::from_raw_parts(p, (GlobalSize(g) / 2).min(1 << 20));
            let s = String::from_utf16_lossy(&all[..all.iter().position(|c| *c == 0).unwrap_or(all.len())]);
            let _ = GlobalUnlock(g);
            Some(s)
        };
        let s = read();
        let _ = CloseClipboard();
        s
    }
}

pub fn read_clipboard(hwnd: HWND) -> Copied {
    unsafe {
        let has = |f: u32| IsClipboardFormatAvailable(f).is_ok();
        let (text, files) = (has(CF_UNICODETEXT.0 as u32), has(CF_HDROP.0 as u32));
        if !text && !files && !has(CF_DIB.0 as u32) {
            return Copied::Skip;
        }
        let known = |name: PCWSTR| RegisterClipboardFormatW(name);
        for f in [w!("ExcludeClipboardContentFromMonitorProcessing"), w!("Clipboard Viewer Ignore"), OWN_MARK] {
            if IsClipboardFormatAvailable(known(f)).is_ok() {
                return Copied::Skip;
            }
        }
        if OpenClipboard(Some(hwnd)).is_err() {
            return Copied::Busy;
        }
        let read = || -> Option<Copied> {
            let allow = known(w!("CanIncludeInClipboardHistory"));
            if let Ok(h) = GetClipboardData(allow) {
                let g = HGLOBAL(h.0);
                let p = GlobalLock(g) as *const u32;
                let no = !p.is_null() && GlobalSize(g) >= 4 && *p == 0;
                let _ = GlobalUnlock(g);
                if no {
                    return None;
                }
            }
            if files {
                let f = names(HDROP(GetClipboardData(CF_HDROP.0 as u32).ok()?.0));
                return (!f.is_empty() && f.len() <= 500).then_some(Copied::Files(f));
            }
            if !text {
                return Some(Copied::Image);
            }
            let g = HGLOBAL(GetClipboardData(CF_UNICODETEXT.0 as u32).ok()?.0);
            let n = GlobalSize(g) / 2;
            if n > LONGEST {
                return None;
            }
            let p = GlobalLock(g) as *const u16;
            if p.is_null() {
                return None;
            }
            let all = std::slice::from_raw_parts(p, n);
            let s = String::from_utf16_lossy(&all[..all.iter().position(|c| *c == 0).unwrap_or(n)]);
            let _ = GlobalUnlock(g);
            (!s.trim().is_empty()).then_some(Copied::Text(s))
        };
        let r = read().unwrap_or(Copied::Skip);
        let _ = CloseClipboard();
        r
    }
}

pub fn write_clipboard(hwnd: HWND, s: &str) -> bool {
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let raw: Vec<u8> = wide(s).iter().flat_map(|c| c.to_le_bytes()).collect();
        let ok = give(CF_UNICODETEXT.0 as u32, &raw);
        let _ = CloseClipboard();
        ok
    }
}

/// Açık panoya veri koyar.
pub unsafe fn give(format: u32, data: &[u8]) -> bool {
    let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, data.len()) else { return false };
    let p = GlobalLock(g) as *mut u8;
    if p.is_null() {
        return false;
    }
    std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
    let _ = GlobalUnlock(g);
    SetClipboardData(format, Some(HANDLE(g.0))).is_ok()
}

/// Dosyaları, Gezgin'de kopyalanmış gibi panoya koyar.
pub fn write_files(hwnd: HWND, files: &[String]) -> bool {
    // DROPFILES: listenin başlangıcı, nokta, istemci alanı değil, geniş karakter.
    let mut raw: Vec<u8> = [20u32, 0, 0, 0, 1].iter().flat_map(|n| n.to_le_bytes()).collect();
    for f in files {
        raw.extend(wide(f).iter().flat_map(|c| c.to_le_bytes()));
    }
    raw.extend([0, 0]);
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let ok = give(CF_HDROP.0 as u32, &raw);
        let _ = CloseClipboard();
        ok
    }
}
