//! Adanın durduğu ekran: ana ekran, seçilen ekran ya da farenin olduğu ekran.

use crate::ui::Ui;
use windows::core::BOOL;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, MONITORINFOF_PRIMARY};

/// Farenin olduğu ekranı izleyen ayarın değeri. Boş değer ana ekrandır.
pub const MOUSE: &str = "fare";

/// Bağlı bir ekran.
#[derive(Clone, PartialEq, Debug)]
pub struct Screen {
    pub id: isize,
    /// `\\.\DISPLAY2` gibi.
    pub name: String,
    pub area: [i32; 4],
    pub main: bool,
}

/// Ayara uyan ekranın sırası. Seçilen ekran bağlı değilse ana ekran.
fn choose(all: &[Screen], want: &str, mouse: (i32, i32)) -> usize {
    let on = |s: &Screen| {
        let [l, t, r, b] = s.area;
        if want == MOUSE { (l..r).contains(&mouse.0) && (t..b).contains(&mouse.1) } else { !want.is_empty() && s.name == want }
    };
    all.iter().position(on).or_else(|| all.iter().position(|s| s.main)).unwrap_or(0)
}

/// Ayara basınca sıradaki değer: ana ekran, öteki ekranlar, farenin olduğu.
fn next(all: &[Screen], now: &str) -> String {
    let turn: Vec<&str> = [""].into_iter().chain(all.iter().filter(|s| !s.main).map(|s| s.name.as_str())).chain([MOUSE]).collect();
    turn.iter().position(|t| *t == now).and_then(|i| turn.get(i + 1)).unwrap_or(&"").to_string()
}

/// Bağlı ekranlar.
fn all() -> Vec<Screen> {
    unsafe extern "system" fn one(m: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
        let mut i = MONITORINFOEXW::default();
        i.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(m, &mut i.monitorInfo).as_bool() {
            let r = i.monitorInfo.rcMonitor;
            let n = i.szDevice.iter().position(|c| *c == 0).unwrap_or(0);
            (*(l.0 as *mut Vec<Screen>)).push(Screen {
                id: m.0 as isize,
                name: String::from_utf16_lossy(&i.szDevice[..n]),
                area: [r.left, r.top, r.right, r.bottom],
                main: i.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
            });
        }
        true.into()
    }
    let mut v: Vec<Screen> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(one), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

/// Ayara göre adanın durması gereken ekran; hiç ekran bulunamazsa `None`.
pub fn home(want: &str) -> Option<Screen> {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    let mut v = all();
    let i = choose(&v, want, (p.x, p.y));
    (i < v.len()).then(|| v.swap_remove(i))
}

impl Ui {
    pub fn screen_name(&self) -> String {
        match self.set.screen.as_str() {
            "" => t!("Ana ekran", "Main display").into(),
            MOUSE => t!("Farenin olduğu", "Where the mouse is").into(),
            s => {
                let n = s.trim_start_matches(|c: char| !c.is_ascii_digit());
                tf!("{n}. ekran", "Display {n}")
            }
        }
    }

    pub fn next_screen(&mut self) {
        self.set.screen = next(&all(), &self.set.screen);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adanin_ekrani_secilir() {
        let s = |id: isize, x: i32, main: bool| Screen { id, name: format!("\\\\.\\DISPLAY{id}"), area: [x, 0, x + 1920, 1080], main };
        let all = [s(1, -1920, false), s(2, 0, true), s(3, 1920, false)];
        assert_eq!(choose(&all, "", (-5, 5)), 1);
        assert_eq!(choose(&all, "\\\\.\\DISPLAY3", (-5, 5)), 2);
        assert_eq!(choose(&all, "\\\\.\\DISPLAY9", (-5, 5)), 1);
        assert_eq!((choose(&all, MOUSE, (-5, 5)), choose(&all, MOUSE, (1920, 0)), choose(&all, MOUSE, (0, 5000))), (0, 2, 1));

        let mut now = String::new();
        let mut turn = Vec::new();
        for _ in 0..4 {
            turn.push(now.clone());
            now = next(&all, &now);
        }
        assert_eq!(turn, ["", "\\\\.\\DISPLAY1", "\\\\.\\DISPLAY3", MOUSE]);
        assert_eq!(now, "");
        // Çıkarılmış ekran seçiliyken baştan başlanır.
        assert_eq!(next(&all, "\\\\.\\DISPLAY9"), "");
    }
}
