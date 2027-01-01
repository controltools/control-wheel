//! Dizüstü pili: fişe takılınca, çıkarılınca ve pil azalınca kapalı adada görünen haberler.
//!
//! Hiçbir şeyi yoklamaz, Windows haber verince bakar. Pili olmayan bilgisayarda hiçbir şey yapmaz.

use crate::pen::ORANGE;
use crate::ui::{Live, Ui};
use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::System::Power::*;
use windows::Win32::System::SystemServices::*;
use windows::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_WINDOW_HANDLE;

#[derive(Default)]
pub struct Battery {
    /// Son görülen durum: fişte mi?
    plugged: Option<bool>,
    /// Haberi verilmiş en düşük sınır.
    told: Option<u8>,
}

#[derive(PartialEq, Debug)]
enum News {
    Plugged,
    Unplugged,
    Low,
}

/// Bu yüzdelere inince bir kez haber verilir.
const LOW: [u8; 2] = [20, 10];

impl Battery {
    /// Yeni durumdan çıkan haber. İlk bakışta yalnızca pil azsa haber vardır.
    fn step(&mut self, plugged: bool, level: u8) -> Option<News> {
        let before = self.plugged.replace(plugged);
        if plugged {
            self.told = None;
            return (before == Some(false)).then_some(News::Plugged);
        }
        let mark = LOW.into_iter().filter(|l| level <= *l).min();
        if mark.is_some_and(|m| self.told.is_none_or(|t| m < t)) {
            self.told = mark;
            return Some(News::Low);
        }
        (before == Some(true)).then_some(News::Unplugged)
    }
}

/// Fiş ve yüzde değişince pencereye haber verilmesini ister.
pub unsafe fn listen(hwnd: HWND) {
    for what in [GUID_ACDC_POWER_SOURCE, GUID_BATTERY_PERCENTAGE_REMAINING] {
        let _ = RegisterPowerSettingNotification(HANDLE(hwnd.0), &what, DEVICE_NOTIFY_WINDOW_HANDLE);
    }
}

/// Doluluğa göre pil simgesi.
fn glyph(level: u8, plugged: bool) -> char {
    let n = level.min(100) as u32 / 10;
    let code = match (plugged, n) {
        (false, 10) => 0xE83F,
        (false, _) => 0xE850 + n,
        (true, 10) => 0xEA93,
        (true, 9) => 0xE83E,
        (true, _) => 0xE85A + n,
    };
    char::from_u32(code).unwrap_or(' ')
}

impl Ui {
    /// Windows'tan pil haberi geldi.
    pub fn battery_changed(&mut self) {
        let mut s = SYSTEM_POWER_STATUS::default();
        // 128: pil yok, 255: bilinmiyor.
        if unsafe { GetSystemPowerStatus(&mut s) }.is_err() || s.BatteryFlag & 128 != 0 || s.ACLineStatus > 1 {
            return;
        }
        let (plugged, level) = (s.ACLineStatus == 1, s.BatteryLifePercent);
        let Some(news) = self.battery.step(plugged, level) else { return };
        if !self.set.battery {
            return;
        }
        let note = if level > 100 { String::new() } else { crate::lang::pct(level) };
        let live = Live { glyph: glyph(level, plugged), note, ..Default::default() };
        match news {
            News::Plugged => self.brief(Live { text: t!("Fişe takıldı", "Plugged in").into(), ..live }, 3000),
            News::Unplugged => self.brief(Live { text: t!("Pille çalışıyor", "On battery").into(), ..live }, 3000),
            News::Low => self.alarm(Live { text: t!("Pil azaldı", "Battery is low").into(), tint: Some(ORANGE), alarm: true, ..live }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pil_haberleri_bir_kez_verilir() {
        let mut b = Battery::default();
        assert_eq!(b.step(true, 80), None);
        assert_eq!(b.step(true, 81), None);
        assert_eq!(b.step(false, 81), Some(News::Unplugged));
        assert_eq!(b.step(false, 21), None);
        assert_eq!(b.step(false, 20), Some(News::Low));
        assert_eq!(b.step(false, 15), None);
        assert_eq!(b.step(false, 10), Some(News::Low));
        assert_eq!(b.step(false, 9), None);
        assert_eq!(b.step(true, 9), Some(News::Plugged));
        // Az pille fişten çekilince azaldığı söylenir.
        assert_eq!(b.step(false, 12), Some(News::Low));
        assert_eq!(b.step(false, 9), Some(News::Low));
        assert_eq!(Battery::default().step(false, 8), Some(News::Low));
        // Yüzdesi bilinmeyen pil az sayılmaz.
        assert_eq!(Battery::default().step(false, 255), None);
    }
}
