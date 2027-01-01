//! Telefonla dosya ve yazı alışverişi: rafın yanındaki "Telefon" görünümü. İkisini de `share.rs` taşır.

use crate::dnd;
use crate::helper::Helper;
use crate::json;
use crate::kit::link_of;
use crate::pages::file_name;
use crate::pen::*;
use crate::qr::Qr;
use crate::say::clean;
use crate::share::TEXT_MAX;
use crate::ui::{Live, Page, Ui, BODY_H, BODY_W};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Phone {
    /// Raf yerine telefon görünümü açık.
    pub show: bool,
    link: Option<Helper>,
    url: String,
    code: Option<Qr>,
    /// Raftaki dosyalar ve gönderilemeyen klasörler.
    count: (usize, usize),
    /// Telefon sayfayı açtı.
    seen: bool,
    since: Option<Instant>,
    /// Süren ya da son biten iş ve yüzdesi.
    text: String,
    pct: Option<f32>,
    error: String,
}

impl Phone {
    pub fn on(&self) -> bool {
        self.link.is_some()
    }

    /// Ada kapanınca bağlantı sürer, yalnızca çizime ait olan atılır.
    pub fn release(&mut self) {
        self.code = None;
        if !self.on() {
            *self = Phone::default();
        }
    }
}

/// Telefondan gelen yazının kapalı adadaki hali.
fn wrote_live(text: &str) -> Live {
    let link = link_of(text);
    let title = if link.is_some() { t!("Telefondan bağlantı", "Link from phone") } else { t!("Telefondan yazı", "Text from phone") };
    let live = Live { glyph: '\u{E8EA}', text: title.into(), sub: clean(text, 120), ..Default::default() };
    match link {
        Some(l) => Live { later: Some(Later::Open(l)), ..live },
        None => Live { note: t!("Panoda", "Copied").into(), ..live },
    }
}

/// QR kodu verilen kareye çizer. Kareler tam piksele oturur, yoksa bulanıklaşıp okunmaz.
pub fn draw_code(p: &mut Pen, q: &Qr, mid: f32, cy: f32, side: f32) {
    let n = q.size as f32;
    let cell = (side * p.k / (n + 5.0)).floor().max(1.0) / p.k;
    let half = (n * cell * p.k / 2.0).round();
    let (left, top) = (((p.ox + mid * p.k).round() - half - p.ox) / p.k, ((p.oy + cy * p.k).round() - half - p.oy) / p.k);
    p.rect(mid - side / 2.0, cy - side / 2.0, side, side, 10.0, WHITE, 1.0);
    for y in 0..q.size {
        let mut at = 0;
        while at < q.size {
            let run = (at..q.size).take_while(|i| q.dark(*i, y)).count();
            if run > 0 {
                p.rect(left + at as f32 * cell, top + y as f32 * cell, run as f32 * cell, cell, 0.0, BLACK, 1.0);
            }
            at += run + 1;
        }
    }
}

impl Ui {
    pub fn enter_phone(&mut self) {
        let f = &mut self.phone;
        f.show = true;
        if f.link.is_none() {
            *f = Phone { show: true, since: Some(Instant::now()), ..Default::default() };
            self.phone.link = Helper::phone(self.hwnd);
            if self.phone.link.is_none() {
                self.phone.error = t!("Bağlantı açılamadı", "Could not open the connection").into();
            }
        }
        if self.phone.code.is_none() {
            self.phone.code = Qr::new(&self.phone.url);
        }
        self.phone_files();
    }

    pub fn phone_off(&mut self) {
        self.phone = Phone::default();
        self.wake();
    }

    /// Raf değişince telefondaki liste de değişir.
    pub fn phone_files(&mut self) {
        let files = self.set.shelf.iter().filter(|f| std::path::Path::new(f).is_file()).count();
        self.phone.count = (files, self.set.shelf.len() - files);
        let line = format!("liste {}", self.set.shelf.join("\t"));
        if self.phone.link.as_mut().is_some_and(|l| !l.ask(&line)) {
            self.phone.link = None;
        }
    }

    /// Telefonda yazılan yazı panoya konur; bağlantıysa açma düğmesi de çıkar.
    fn phone_wrote(&mut self, text: &str) {
        if !dnd::write_clipboard(self.hwnd, text) {
            (self.phone.text, self.phone.pct) = (t!("Yazı panoya konamadı", "The text could not be copied").into(), None);
            return;
        }
        (self.phone.text, self.phone.pct) = (t!("Yazı geldi, panoda", "Text received, it is on the clipboard").into(), None);
        self.show_or_wait(wrote_live(text), 8000);
    }

    /// Panodaki yazıyı telefondaki sayfaya yollar.
    fn phone_text(&mut self) {
        let text = dnd::clipboard_text(self.hwnd).unwrap_or_default();
        let text = text.trim();
        let said = if text.is_empty() {
            t!("Panoda yazı yok", "There is no text on the clipboard")
        } else if text.len() > TEXT_MAX {
            t!("Panodaki yazı çok uzun", "The text on the clipboard is too long")
        } else if self.phone.link.as_mut().is_some_and(|l| l.ask(&format!("yazi {}", json::quote(text)))) {
            t!("Yazı telefonda görünüyor", "The text is on your phone")
        } else {
            self.phone.link = None;
            return;
        };
        (self.phone.text, self.phone.pct) = (said.into(), None);
    }

    /// Sunucudan gelen haber.
    pub fn phone_came(&mut self, text: &str) {
        // Yazının içinde sekme olabilir.
        if let Some(t) = text.strip_prefix("yazi\t") {
            return self.phone_wrote(t);
        }
        let v: Vec<&str> = text.split('\t').collect();
        let f = &mut self.phone;
        match v[..] {
            ["adres", url] => {
                f.url = url.into();
                f.code = if self.open { Qr::new(url) } else { None };
            }
            ["bagli"] => f.seen = true,
            ["durum", t, pct] => (f.text, f.pct) = (t.into(), pct.parse().ok().map(|p: f32| p / 100.0)),
            ["gitti", name] => (f.text, f.pct) = (tf!("Telefona gitti: {name}", "Sent to phone: {name}"), None),
            ["yarim", name] => (f.text, f.pct) = (tf!("Yarıda kaldı: {name}", "Interrupted: {name}"), None),
            ["geldi", path] => {
                (f.text, f.pct) = (tf!("Geldi: {}", "Received: {}", file_name(path)), None);
                self.file_news(path, t!("Telefondan geldi · tutup sürükle", "From your phone · drag it anywhere"));
            }
            ["hata", why] => {
                self.phone = Phone { show: f.show, error: why.into(), ..Default::default() };
            }
            ["bitti"] => self.phone_off(),
            _ => {}
        }
    }

    pub fn draw_phone(&mut self, p: &mut Pen) {
        let (f, top, side) = (&self.phone, 36.0, BODY_H - 36.0);
        if !f.on() {
            p.rect(0.0, top, BODY_W, side, 18.0, WHITE, 0.05);
            p.glyph('\u{E8EA}', BODY_W / 2.0, 86.0, 30.0, MUTE, 0.8);
            let why = if f.error.is_empty() { t!("Bağlantı kapalı", "The connection is closed") } else { &f.error };
            p.center(why, BODY_W / 2.0, 122.0, 14.0, true, INK, 1.0, 500.0);
            p.chip(t!("Yeniden aç", "Open again"), BODY_W / 2.0 - 52.0, 142.0, 104.0, 28.0, Act::PhoneShow, false);
            return;
        }
        match &f.code {
            Some(q) => draw_code(p, q, side / 2.0, top + side / 2.0, side),
            None => {
                p.rect(0.0, top, side, side, 10.0, WHITE, 0.08);
                p.center(t!("Hazırlanıyor…", "Preparing…"), side / 2.0, top + side / 2.0, 12.5, false, MUTE, 1.0, side);
            }
        }
        let (x, w) = (side + 10.0, BODY_W - side - 10.0);
        p.card(x, top, w, side, None);
        let (tx, tw) = (x + 18.0, w - 36.0);
        p.glyph('\u{E8EA}', x + 27.0, top + 23.0, 16.0, if f.seen { accent() } else { MUTE }, 1.0);
        p.bold(if f.seen { t!("Telefon bağlandı", "Phone connected") } else { t!("Kodu telefonunun kamerasıyla okut", "Scan the code with your phone camera") }, x + 46.0, top + 22.5, 14.0, INK, tw - if f.seen { 270.0 } else { 90.0 });
        p.chip(t!("Kapat", "Close"), BODY_W - 74.0, top + 10.0, 62.0, 26.0, Act::PhoneOff, false);
        let send = match f.count {
            (0, 0) => t!("Telefona göndermek için dosyayı adaya sürükle", "Drag a file onto the island to send it").to_string(),
            (0, _) => t!("Klasör gönderilemez, içindeki dosyaları adaya sürükle", "Folders cannot be sent, drag the files inside").into(),
            (1, 0) => t!("Raftaki dosya telefonda görünüyor", "The file on the shelf is on your phone").into(),
            (n, 0) => tf!("Raftaki {n} dosya telefonda görünüyor", "{n} files on the shelf are on your phone"),
            (n, _) => tf!("Raftaki {n} dosya telefonda görünüyor, klasörler gitmez", "{n} files are on your phone, folders are not sent"),
        };
        p.text(&send, tx, top + 52.0, 12.5, INK, tw);
        p.text(t!("Telefondan gelenler İndirilenler klasörüne kaydedilir", "Files from your phone are saved to Downloads"), tx, top + 72.0, 12.5, INK, tw);
        if !f.text.is_empty() {
            p.bold(&f.text, tx, top + 102.0, 12.5, accent(), tw);
            if let Some(v) = f.pct {
                p.rect(tx, top + 114.0, tw, 5.0, 2.5, WHITE, 0.16);
                p.rect(tx, top + 114.0, (tw * v).max(5.0), 5.0, 2.5, accent(), 1.0);
            }
        }
        let stuck = !f.seen && f.since.is_some_and(|t| t.elapsed() > Duration::from_secs(25));
        if stuck {
            p.text(t!("Telefon açamıyorsa güvenlik duvarı engelliyor olabilir", "If it does not open, the firewall may block it"), tx, top + 124.0, 11.5, ORANGE, tw - 96.0);
            p.chip(t!("İzin ver", "Allow"), BODY_W - 92.0, top + 111.0, 80.0, 26.0, Act::PhoneWall, false);
        }
        if f.seen {
            p.chip(t!("Panodaki yazıyı gönder", "Send clipboard text"), BODY_W - 246.0, top + 10.0, 166.0, 26.0, Act::PhoneText, false);
        }
        p.text(t!("Telefon aynı ağda olmalı", "Use the same network"), tx, top + side - 17.0, 11.5, MUTE, 150.0);
        p.right(f.url.trim_start_matches("http://"), BODY_W - 18.0, top + side - 17.0, 11.5, MUTE, tw - 150.0);
    }

    pub fn phone_act(&mut self, a: Act) {
        match a {
            Act::PhoneShow => {
                self.fresh.show = false;
                self.enter_phone();
            }
            Act::PhoneOff => {
                self.phone_off();
                self.shelf_icons();
            }
            Act::PhoneText => self.phone_text(),
            Act::PhoneWall => {
                let live = Live { glyph: '\u{E83D}', text: t!("Güvenlik duvarı", "Firewall").into(), note: t!("Açılıyor", "Opening").into(), ..Default::default() };
                self.launch("git", "firewall.cpl", live);
            }
            _ => {}
        }
    }

    /// Telefon görünümü ekrandayken gecikme uyarısı kendiliğinden belirsin.
    pub fn phone_waits(&self) -> bool {
        self.open && self.page == Page::Shelf && self.phone.show && self.phone.on() && !self.phone.seen
    }

    #[cfg(feature = "dev")]
    pub fn sample_phone(&mut self, step: u32) {
        let url = "http://192.168.1.34:47800/k3fm7wq2xn8bz5hr9tcd".to_string();
        // Görüntü için gerçek bir süreç gerekmez; hemen kapanan bir yardımcı yeter.
        let link = if step < 2 { Helper::dummy() } else { None };
        self.phone = Phone { show: true, link, code: Qr::new(&url), url, count: (4, 0), seen: step == 1, since: Instant::now().checked_sub(Duration::from_secs(60)), ..Default::default() };
        if step == 1 {
            (self.phone.text, self.phone.pct) = ("Geliyor: Tatil videosu.mp4".into(), Some(0.42));
        }
        if step == 2 {
            self.phone.error = "Ağ bağlantısı yok".into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn telefondan_gelen_baglanti_acilabilir() {
        let l = wrote_live("https://ornek.com/a?b=1");
        assert_eq!(l.later, Some(Later::Open("https://ornek.com/a?b=1".into())));
        // Web adresi olmayan hiçbir şey açılmaz.
        for s in ["Süt al\nekmek al", "file:///C:/a.exe", "C:\\a.exe", "calculator:"] {
            assert_eq!(wrote_live(s).later, None);
        }
        assert_eq!(wrote_live("Süt al\nekmek al").sub, "Süt al ekmek al");
    }
}

#[cfg(feature = "dev")]
impl Phone {
    pub fn state(&self) -> String {
        format!("telefon {} {} bagli {} yazi {:?} hata {:?}", self.on(), self.url, self.seen, self.text, self.error)
    }
}
