//! Telefonla dosya alışverişi: rafın yanındaki "Telefon" görünümü. Dosyaları `share.rs` taşır.

use crate::helper::Helper;
use crate::pages::file_name;
use crate::pen::*;
use crate::qr::Qr;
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
                self.phone.error = "Bağlantı açılamadı".into();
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

    /// Sunucudan gelen haber.
    pub fn phone_came(&mut self, text: &str) {
        let v: Vec<&str> = text.split('\t').collect();
        let f = &mut self.phone;
        match v[..] {
            ["adres", url] => {
                f.url = url.into();
                f.code = if self.open { Qr::new(url) } else { None };
            }
            ["bagli"] => f.seen = true,
            ["durum", t, pct] => (f.text, f.pct) = (t.into(), pct.parse().ok().map(|p: f32| p / 100.0)),
            ["gitti", name] => (f.text, f.pct) = (format!("Telefona gitti: {name}"), None),
            ["yarim", name] => (f.text, f.pct) = (format!("Yarıda kaldı: {name}"), None),
            ["geldi", path] => {
                (f.text, f.pct) = (format!("Geldi: {}", file_name(path)), None);
                self.file_news(path, "Telefondan geldi · tutup sürükle");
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
            let why = if f.error.is_empty() { "Bağlantı kapalı" } else { &f.error };
            p.center(why, BODY_W / 2.0, 122.0, 14.0, true, INK, 1.0, 500.0);
            p.chip("Yeniden aç", BODY_W / 2.0 - 52.0, 142.0, 104.0, 28.0, Act::PhoneShow, false);
            return;
        }
        match &f.code {
            Some(q) => draw_code(p, q, side / 2.0, top + side / 2.0, side),
            None => {
                p.rect(0.0, top, side, side, 10.0, WHITE, 0.08);
                p.center("Hazırlanıyor…", side / 2.0, top + side / 2.0, 12.5, false, MUTE, 1.0, side);
            }
        }
        let (x, w) = (side + 10.0, BODY_W - side - 10.0);
        p.card(x, top, w, side, None);
        let (tx, tw) = (x + 18.0, w - 36.0);
        p.glyph('\u{E8EA}', x + 27.0, top + 23.0, 16.0, if f.seen { accent() } else { MUTE }, 1.0);
        p.bold(if f.seen { "Telefon bağlandı" } else { "Kodu telefonunun kamerasıyla okut" }, x + 46.0, top + 22.5, 14.0, INK, tw - 90.0);
        p.chip("Kapat", BODY_W - 74.0, top + 10.0, 62.0, 26.0, Act::PhoneOff, false);
        let send = match f.count {
            (0, 0) => "Telefona göndermek için dosyayı adaya sürükle".to_string(),
            (0, _) => "Klasör gönderilemez, içindeki dosyaları adaya sürükle".into(),
            (1, 0) => "Raftaki dosya telefonda görünüyor".into(),
            (n, 0) => format!("Raftaki {n} dosya telefonda görünüyor"),
            (n, _) => format!("Raftaki {n} dosya telefonda görünüyor, klasörler gitmez"),
        };
        p.text(&send, tx, top + 52.0, 12.5, INK, tw);
        p.text("Telefondan gelenler İndirilenler klasörüne kaydedilir", tx, top + 72.0, 12.5, INK, tw);
        if !f.text.is_empty() {
            p.bold(&f.text, tx, top + 102.0, 12.5, accent(), tw);
            if let Some(v) = f.pct {
                p.rect(tx, top + 114.0, tw, 5.0, 2.5, WHITE, 0.16);
                p.rect(tx, top + 114.0, (tw * v).max(5.0), 5.0, 2.5, accent(), 1.0);
            }
        }
        let stuck = !f.seen && f.since.is_some_and(|t| t.elapsed() > Duration::from_secs(25));
        if stuck {
            p.text("Telefon açamıyorsa güvenlik duvarı engelliyor olabilir", tx, top + 124.0, 11.5, ORANGE, tw - 96.0);
            p.chip("İzin ver", BODY_W - 92.0, top + 111.0, 80.0, 26.0, Act::PhoneWall, false);
        }
        p.text("Telefon aynı ağda olmalı", tx, top + side - 17.0, 11.5, MUTE, 150.0);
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
            Act::PhoneWall => {
                let live = Live { glyph: '\u{E83D}', text: "Güvenlik duvarı".into(), note: "Açılıyor".into(), ..Default::default() };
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

#[cfg(feature = "dev")]
impl Phone {
    pub fn state(&self) -> String {
        format!("telefon {} {} bagli {} yazi {:?} hata {:?}", self.on(), self.url, self.seen, self.text, self.error)
    }
}
