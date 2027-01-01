//! Caps Lock'a basıldığını nöbetçiye bildirir.
//!
//! Klavye yoklanmaz; Windows tuş haberini verince uyanılır. Caps Lock dışındaki tuşlara bakılmadan
//! geçilir, hiçbiri saklanmaz.

use crate::watch::Sig;
use std::sync::mpsc::Sender;
use windows::core::w;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CAPITAL};
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Bırakılınca bakılır; basıldığı anda ışık henüz değişmemiş olabilir.
fn released(k: &RAWKEYBOARD) -> bool {
    k.VKey == VK_CAPITAL.0 && k.Flags as u32 & RI_KEY_BREAK != 0
}

pub fn listen(tx: Sender<Sig>) {
    unsafe {
        let Ok(hwnd) = CreateWindowExW(Default::default(), w!("STATIC"), None, Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None) else { return };
        let keyboard = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 6, dwFlags: RIDEV_INPUTSINK, hwndTarget: hwnd };
        if RegisterRawInputDevices(&[keyboard], std::mem::size_of::<RAWINPUTDEVICE>() as u32).is_err() {
            return;
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            if m.message == WM_INPUT {
                let mut raw = RAWINPUT::default();
                let mut n = std::mem::size_of::<RAWINPUT>() as u32;
                let got = GetRawInputData(HRAWINPUT(m.lParam.0 as _), RID_INPUT, Some(&mut raw as *mut _ as *mut _), &mut n, std::mem::size_of::<RAWINPUTHEADER>() as u32);
                if got != u32::MAX && raw.header.dwType == RIM_TYPEKEYBOARD.0 && released(&raw.data.keyboard) && tx.send(Sig::Caps(GetKeyState(VK_CAPITAL.0 as i32) & 1 != 0)).is_err() {
                    return;
                }
            }
            DispatchMessageW(&m);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yalnizca_caps_lock_haber_olur() {
        let key = |vkey: u16, flags: u16| released(&RAWKEYBOARD { VKey: vkey, Flags: flags, ..Default::default() });
        assert!(key(0x14, 1) && key(0x14, 3));
        assert!(!key(0x14, 0) && !key(0x41, 1) && !key(0x10, 1));
    }
}
