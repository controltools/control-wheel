//! Ekran kaydının adadaki yüzü: başlatma, süre ve bitirme. Kaydı `film.rs` ayrı süreçte yapar.

use crate::helper::Helper;
use crate::pages::file_name;
use crate::pen::*;
use crate::ui::{Live, Page, Tap, Ui};
use std::time::Instant;
use windows::core::w;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
use windows::Win32::UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE};

#[derive(Default)]
pub struct Rec {
    link: Option<Helper>,
    since: Option<Instant>,
}

impl Rec {
    pub fn on(&self) -> bool {
        self.link.is_some()
    }

    /// Geçen süre: "0:42" ya da "1:04:59".
    pub fn time(&self) -> String {
        let s = self.since.map_or(0, |t| t.elapsed().as_secs());
        if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
    }
}

/// Pencereyi kayıttan gizleyebilen ilk Windows. Öncekiler gizlemek yerine siyah kutu gösterir.
fn can_hide() -> bool {
    let (mut b, mut n) = ([0u16; 16], 32u32);
    unsafe {
        let key = w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
        RegGetValueW(HKEY_LOCAL_MACHINE, key, w!("CurrentBuildNumber"), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as *mut _), Some(&mut n)).is_ok()
            && String::from_utf16_lossy(&b).trim_end_matches('\0').parse::<u32>().is_ok_and(|v| v >= 19_041)
    }
}

impl Ui {
    /// Alan seçildi: "x\ty\tgenişlik\tyükseklik".
    pub fn rec_start(&mut self, area: &str) {
        let v: Vec<&str> = area.split('\t').collect();
        let [x, y, w, h] = v[..] else { return };
        if self.rec.on() {
            return;
        }
        let what = [(self.set.rec_sound, "ses"), (self.set.rec_mic, "mikrofon")].iter().filter(|s| s.0).map(|s| s.1).collect::<Vec<_>>().join(",");
        if can_hide() {
            unsafe {
                let _ = SetWindowDisplayAffinity(self.hwnd, WDA_EXCLUDEFROMCAPTURE);
            }
        }
        self.rec = Rec { link: Helper::film(self.hwnd, [x, y, w, h], &what), since: None };
        if !self.rec.on() {
            self.rec_over();
        }
    }

    /// Kaydı bitirir; video tamamlanınca `rec_came` haber alır.
    pub fn rec_stop(&mut self) {
        if let Some(l) = self.rec.link.take() {
            drop(l);
            self.show_live(Live { glyph: '\u{E714}', text: t!("Video hazırlanıyor", "Preparing the video").into(), ..Default::default() }, 15_000);
        }
        self.rec_over();
    }

    /// Bilgisayar kapanırken videonun tamamlanması kısaca beklenir.
    pub fn rec_finish(&mut self) {
        if let Some(l) = self.rec.link.take() {
            l.finish(4000);
        }
    }

    fn rec_over(&mut self) {
        self.rec = Rec::default();
        unsafe {
            let _ = SetWindowDisplayAffinity(self.hwnd, WDA_NONE);
        }
        self.wake();
        self.beat();
    }

    /// Süreyi ve bitirme düğmesini gösterir.
    pub fn rec_show(&mut self, ms: u32) {
        let live = Live { glyph: '\u{E7C8}', tint: Some(RED), text: t!("Kaydediliyor", "Recording").into(), later: Some(Later::Film), tap: Tap::Go(Page::Home), ..Default::default() };
        self.show_live(live, ms);
        self.beat();
    }

    pub fn rec_came(&mut self, text: &str) {
        let (kind, val) = text.split_once('\t').unwrap_or((text, ""));
        match kind {
            "basladi" => {
                self.rec.since = Some(Instant::now());
                self.rec_show(2500);
            }
            "bitti" | "doldu" => {
                self.rec_over();
                let sub = if kind == "doldu" { t!("Disk dolduğu için kayıt durdu", "Stopped because the disk is full") } else { t!("Kaydedildi · tıkla izle ya da tutup sürükle", "Saved · click to watch or drag it") };
                self.show_live(Live { glyph: '\u{E714}', text: file_name(val).into(), sub: sub.into(), tap: Tap::Play(val.into()), ..Default::default() }, 8000);
            }
            "hata" => {
                self.rec_over();
                self.show_live(Live { glyph: '\u{E7BA}', tint: Some(ORANGE), text: val.into(), ..Default::default() }, 5000);
            }
            _ => {}
        }
    }

    #[cfg(feature = "dev")]
    pub fn sample_rec(&mut self, on: bool) {
        // Görüntü için gerçek kayıt gerekmez; hemen kapanan bir süreç yeter.
        self.rec = if on { Rec { link: Helper::dummy(), since: Instant::now().checked_sub(std::time::Duration::from_secs(83)) } } else { Rec::default() };
    }
}

#[cfg(feature = "dev")]
impl Rec {
    pub fn state(&self) -> String {
        format!("kayit {} {}", self.on(), self.time())
    }
}
