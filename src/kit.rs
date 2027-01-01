//! Araçlar sayfası: kapatma zamanlayıcısı, ekrandan yazı ve renk alma, internet testi, ekran kaydı, telefona link.
//!
//! Zamanlayıcı dışındakiler yalnızca basınca çalışır. Zamanlayıcı da beklerken tek bir Windows zamanlayıcısıdır.

use crate::dnd::{clipboard_text, write_clipboard};
use crate::helper::ring_aside;
use crate::lang::{pick, Two};
use crate::pen::*;
use crate::qr::Qr;
use crate::time::{clock, now};
use crate::ui::{Live, Ui, BODY_H, T_OFF};
use std::time::{Duration, Instant};

#[derive(Default)]
enum Net {
    #[default]
    Idle,
    Busy,
    /// Ortalama ve en uzun gecikme, yüzde kayıp, modemin gecikmesi. Yanıt yoksa -1.
    Done(i32, i32, i32, i32),
}

#[derive(Default)]
pub struct Kit {
    /// Kapanma anı; ikinci değer uyutulacaksa `true`.
    off: Option<(Instant, bool)>,
    sleep: bool,
    /// Son dakika uyarısı gösteriliyor; tam ekranda bile ada görünür.
    pub warned: bool,
    link: String,
    code: Option<Qr>,
    net: Net,
}

impl Kit {
    pub fn release(&mut self) {
        self.link = String::new();
        self.code = None;
        self.net = Net::Idle;
    }

    #[cfg(feature = "dev")]
    pub fn state(&self) -> String {
        let net = match self.net {
            Net::Idle => "bos".into(),
            Net::Busy => "olculuyor".into(),
            Net::Done(a, b, c, d) => format!("{a} ms, en cok {b}, kayip %{c}, modem {d}"),
        };
        format!("kapanma {} uyari {} link {} kod {} net {net}", if self.off.is_some() { self.left() } else { "yok".into() }, self.warned, self.link, self.code.as_ref().map_or(0, |c| c.size))
    }

    pub fn waiting(&self) -> bool {
        self.off.is_some()
    }

    /// Kapanmaya kalan: "0:42" ya da "1:04:59".
    pub fn left(&self) -> String {
        let s = self.off.map_or(0, |o| o.0.saturating_duration_since(Instant::now()).as_millis().div_ceil(1000));
        if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
    }
}

pub const OFFS: [(u64, Two); 6] =
    [(15, ("15 dk", "15 min")), (30, ("30 dk", "30 min")), (45, ("45 dk", "45 min")), (60, ("1 sa", "1 h")), (90, ("1,5 sa", "1.5 h")), (120, ("2 sa", "2 h"))];

/// Bir dakikanın saniyesi. Denemede kısaltılabilir.
fn minute() -> u64 {
    if cfg!(feature = "dev") && std::env::var_os("KISA").is_some() { 1 } else { 60 }
}

fn warning() -> Duration {
    Duration::from_secs(if minute() == 1 { 8 } else { 60 })
}

/// Yazının tamamı bir web adresiyse o adres.
pub fn link_of(s: &str) -> Option<String> {
    let s = s.trim();
    let low = s.get(..8).unwrap_or(s).to_ascii_lowercase();
    if s.len() < 5 || s.contains(char::is_whitespace) || !s.contains('.') && !low.starts_with("http") {
        return None;
    }
    if low.starts_with("http://") || low.starts_with("https://") {
        Some(s.into())
    } else {
        low.starts_with("www.").then(|| format!("https://{s}"))
    }
}

/// `--guc`: bilgisayarı kapatır ya da uyutur. Kaydedilmemiş işi olan program varsa Windows sorar, zorlanmaz.
pub fn power(what: &str) {
    if cfg!(feature = "dev") {
        let _ = std::fs::write(crate::store::data_dir().join("guc.txt"), what);
        return;
    }
    if what == "uyut" {
        unsafe {
            windows::Win32::System::Power::SetSuspendState(0, 0, 0);
        }
    } else {
        let dir = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
        let _ = std::process::Command::new(dir + "\\System32\\shutdown.exe").args(["/s", "/hybrid", "/t", "0"]).spawn();
    }
}

fn quality(ms: i32, lost: i32) -> &'static str {
    match (ms, lost) {
        (_, 10..) => t!("bağlantı kopuyor", "connection drops"),
        (..30, _) => t!("çok iyi", "excellent"),
        (..60, _) => t!("iyi", "good"),
        (..120, _) => t!("orta", "fair"),
        _ => t!("yavaş", "slow"),
    }
}

impl Ui {
    pub fn enter_kit(&mut self) {
        self.kit.net = Net::Idle;
        self.find_link();
    }

    /// Panodaki adres; pano başka bir şeyse geçmişteki en yeni adres.
    pub fn find_link(&mut self) {
        let link = clipboard_text(self.hwnd).as_deref().and_then(link_of).or_else(|| self.clips.last_link()).unwrap_or_default();
        self.set_link(link);
    }

    fn set_link(&mut self, link: String) {
        if link != self.kit.link {
            self.kit.code = Qr::new(&link);
            self.kit.link = link;
        }
    }

    // ---- kapatma zamanlayıcısı ----

    fn set_off(&mut self, minutes: u64) {
        self.kit.off = Some((Instant::now() + Duration::from_secs(minutes * minute()), self.kit.sleep));
        self.kit.warned = false;
        self.check_off();
        self.wake();
    }

    pub fn cancel_off(&mut self) {
        self.kit.off = None;
        self.timer(T_OFF, 0);
        self.end_warning();
        self.wake();
    }

    fn end_warning(&mut self) {
        if std::mem::take(&mut self.kit.warned) {
            self.drop_warning();
            // Uyarı tam ekranın üstünde çıktıysa ada yeniden gizlenir.
            self.front_changed();
        }
    }

    pub fn check_off(&mut self) {
        let Some((at, sleep)) = self.kit.off else { return };
        let now = Instant::now();
        if now > at + Duration::from_secs(20) {
            // Süre bilgisayar uykudayken geçmiş; uyanır uyanmaz kapatılmaz.
            self.cancel_off();
            return;
        }
        let left = at.saturating_duration_since(now);
        if left.is_zero() {
            self.cancel_off();
            self.notes.save();
            self.save_usage();
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).args(["--guc", if sleep { "uyut" } else { "kapat" }]).spawn();
            }
            return;
        }
        if left > warning() {
            self.timer(T_OFF, (left - warning()).as_millis() as u32 + 30);
            return;
        }
        if !self.kit.warned {
            self.kit.warned = true;
            self.front_changed();
            self.show_warning();
        }
        self.timer(T_OFF, left.as_millis() as u32 + 30);
    }

    /// Son dakika uyarısı. Ses çalmaz; uyuyanı uyandırmasın.
    pub fn show_warning(&mut self) {
        let sleep = self.kit.off.is_some_and(|o| o.1);
        let text = if sleep { t!("Bilgisayar uyuyacak", "The computer will sleep") } else { t!("Bilgisayar kapanacak", "The computer will shut down") };
        self.interrupt(Live { glyph: '\u{E7E8}', text: text.into(), alarm: true, later: Some(Later::Off), ..Default::default() }, 70_000);
    }

    /// Uyarıdaki düğme: ertele ya da vazgeç.
    pub fn postpone(&mut self, what: Later) {
        let done = match what {
            Later::Timer => {
                self.start_timer(Some(Duration::from_secs(5 * minute())));
                None
            }
            Later::Remind(title) => {
                self.agenda.again(&title, now(), 5 * minute() as i64);
                self.check_due();
                Some(Live { glyph: '\u{EA8F}', text: title, note: t!("5 dk sonra", "In 5 min").into(), ..Default::default() })
            }
            Later::Film => {
                self.rec_stop();
                return;
            }
            Later::Update => return self.update_now(),
            Later::Join(link) => return self.join(&link),
            Later::Open(link) => {
                let live = Live { glyph: '\u{E71B}', text: t!("Bağlantı", "Link").into(), note: t!("Açılıyor", "Opening").into(), ..Default::default() };
                return self.launch("git", &link, live);
            }
            Later::Off => {
                self.cancel_off();
                Some(Live { glyph: '\u{E7E8}', text: t!("Vazgeçildi", "Cancelled").into(), note: t!("Açık kalacak", "Staying on").into(), ..Default::default() })
            }
        };
        match done {
            Some(l) => self.show_live(l, 1800),
            None => self.next_waiting(),
        }
    }

    pub fn ring(&mut self) {
        self.hush();
        self.bell = ring_aside();
    }

    /// Uyarıya bakılınca ses de susar.
    pub fn hush(&mut self) {
        if let Some(mut b) = self.bell.take() {
            let _ = b.kill();
        }
    }

    // ---- ekrandan alınanlar ----

    pub fn snipped(&mut self, text: &str) {
        let (kind, val) = text.split_once('\t').unwrap_or((text, ""));
        let glyph = '\u{E8D2}';
        if kind == "kayit" {
            return self.rec_start(val);
        }
        let live = match kind {
            "renk" if write_clipboard(self.hwnd, val) => {
                let n = u32::from_str_radix(val.trim_start_matches('#'), 16).unwrap_or(0) | 0xFF00_0000;
                Live { icon: Some(n.to_le_bytes().repeat(16)), round: true, text: val.into(), note: t!("Kopyalandı", "Copied").into(), ..Default::default() }
            }
            "yazi" if val.trim().is_empty() => Live { glyph, text: t!("Yazı bulunamadı", "No text found").into(), ..Default::default() },
            "yazi" if write_clipboard(self.hwnd, val) => {
                let sub = val.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect();
                Live { glyph, text: t!("Yazı kopyalandı", "Text copied").into(), sub, ..Default::default() }
            }
            "yok" => Live { glyph, text: t!("Yazı tanıma bu Windows'ta yüklü değil", "Text recognition is not installed on this Windows").into(), ..Default::default() },
            _ => Live { glyph, text: t!("Kopyalanamadı", "Could not copy").into(), ..Default::default() },
        };
        self.show_live(live, 3000);
    }

    pub fn net_came(&mut self, text: &str) {
        let v: Vec<i32> = text.split('\t').filter_map(|n| n.parse().ok()).collect();
        if let [ms, worst, lost, modem] = v[..] {
            self.kit.net = Net::Done(ms, worst, lost, modem);
        }
    }

    // ---- çizim ----

    pub fn draw_kit(&mut self, p: &mut Pen) {
        self.draw_off(p);
        let (x, w, h) = (212.0, 232.0, 45.0);
        let net = match self.kit.net {
            Net::Idle => (t!("İnternet testi", "Internet test").to_string(), t!("Gecikmeyi ölçer, basınca çalışır", "Measures the delay, press to run").to_string(), INK),
            Net::Busy => (t!("Ölçülüyor…", "Measuring…").into(), t!("Birkaç saniye sürer", "Takes a few seconds").into(), INK),
            Net::Done(..0, _, _, modem) => (t!("İnternet yok", "No internet").into(), if modem >= 0 { t!("Modem yanıt veriyor, sorun dışarıda", "The modem answers, the problem is outside") } else { t!("Modem de yanıt vermiyor", "The modem does not answer either") }.into(), ORANGE),
            Net::Done(ms, worst, lost, modem) => {
                let m = if modem > 0 { format!("Modem {modem}, ") } else if modem == 0 { "Modem <1, ".into() } else { String::new() };
                let l = if lost > 0 { tf!("kayıp %{lost}", "{lost}% lost") } else { t!("kayıp yok", "none lost").into() };
                (format!("{ms} ms · {}", quality(ms, lost)), tf!("{m}en çok {worst} ms, {l}", "{m}worst {worst} ms, {l}"), if ms >= 120 || lost >= 10 { ORANGE } else { INK })
            }
        };
        let rows = [
            (Act::PickText, '\u{E8D2}', t!("Ekrandan yazı al", "Text from screen").to_string(), t!("Alanı seç, içindeki yazı kopyalansın", "Select an area to copy the text in it").to_string(), INK),
            (Act::PickColor, '\u{EF3C}', t!("Renk seç", "Pick a colour").into(), t!("Bir noktaya tıkla, kodu kopyalansın", "Click a point to copy its code").into(), INK),
            (Act::NetTest, '\u{E774}', net.0, net.1, net.2),
        ];
        for (i, (act, g, name, note, c)) in rows.iter().enumerate() {
            let y = i as f32 * (h + 8.0);
            p.card(x, y, w, h, Some(*act));
            p.glyph(*g, x + 24.0, y + h / 2.0, 17.0, accent(), 1.0);
            p.bold(name, x + 46.0, y + 14.5, 13.0, *c, w - 56.0);
            p.text(note, x + 46.0, y + 31.0, 11.0, MUTE, w - 54.0);
        }
        // Ekran kaydı; sağındaki iki düğme sesi ve mikrofonu seçer.
        let (y, on) = (3.0 * (h + 8.0), self.rec.on());
        p.card(x, y, w, h, Some(Act::Film));
        p.glyph(if on { '\u{E71A}' } else { '\u{E714}' }, x + 24.0, y + h / 2.0, 17.0, if on { RED } else { accent() }, 1.0);
        p.bold(if on { t!("Kaydı bitir", "Stop recording") } else { t!("Ekran kaydı", "Screen recording") }, x + 46.0, y + 14.5, 13.0, INK, 110.0);
        p.text(&if on { self.rec.time() } else { t!("Alan ya da tüm ekran", "An area or full screen").into() }, x + 46.0, y + 31.0, 11.0, MUTE, 112.0);
        if !on {
            for (i, (act, g, on)) in [(Act::FilmSound, '\u{E767}', self.set.rec_sound), (Act::FilmMic, '\u{E720}', self.set.rec_mic)].into_iter().enumerate() {
                let (cx, cy) = (x + w - 62.0 + i as f32 * 33.0, y + 7.5);
                let glyph = if on { g } else if act == Act::FilmMic { '\u{F781}' } else { '\u{E74F}' };
                p.rect(cx, cy, 30.0, 30.0, 10.0, if on { accent() } else { WHITE }, if on { 0.28 } else { 0.08 } + 0.1 * p.heat(act));
                p.glyph(glyph, cx + 15.0, cy + 15.0, 13.0, if on { INK } else { MUTE }, 1.0);
                p.hot(cx, cy, 30.0, 30.0, act);
            }
        }
        self.draw_link(p);
    }

    fn draw_off(&self, p: &mut Pen) {
        let w = 200.0;
        p.card(0.0, 0.0, w, BODY_H, None);
        if let Some((at, sleep)) = self.kit.off {
            let left = at.saturating_duration_since(Instant::now()).as_secs() as i64;
            p.center(if sleep { t!("Uykuya geçecek", "Going to sleep") } else { t!("Kapanacak", "Shutting down") }, w / 2.0, 24.0, 13.5, true, INK, 1.0, 180.0);
            p.center(&self.kit.left(), w / 2.0, 76.0, 32.0, false, ORANGE, 1.0, 180.0);
            p.center(&tf!("Saat {}", "At {}", clock(now() + left)), w / 2.0, 108.0, 12.0, false, MUTE, 1.0, 180.0);
            p.chip(t!("15 dk ekle", "Add 15 min"), 14.0, 132.0, w - 28.0, 28.0, Act::OffMore, false);
            p.chip(t!("Vazgeç", "Cancel"), 14.0, 166.0, w - 28.0, 28.0, Act::OffStop, true);
            return;
        }
        p.bold(t!("Bilgisayarı", "Computer"), 16.0, 21.0, 13.5, INK, 150.0);
        let s = self.kit.sleep;
        p.chip(t!("Kapat", "Shut down"), 14.0, 38.0, 83.0, 26.0, Act::OffMode(false), !s);
        p.chip(t!("Uyut", "Sleep"), 103.0, 38.0, 83.0, 26.0, Act::OffMode(true), s);
        for (i, (_, n)) in OFFS.iter().enumerate() {
            let (x, y) = (14.0 + (i % 3) as f32 * 59.0, 74.0 + (i / 3) as f32 * 50.0);
            p.rect(x, y, 54.0, 44.0, 12.0, WHITE, 0.09 + 0.1 * p.heat(Act::Off(i)));
            p.center(pick(*n), x + 27.0, y + 21.5, 12.5, true, INK, 1.0, 52.0);
            p.hot(x, y, 54.0, 44.0, Act::Off(i));
        }
        p.center(t!("Son dakikada haber verir", "Warns in the last minute"), w / 2.0, 186.0, 11.0, false, MUTE, 1.0, 180.0);
    }

    fn draw_link(&self, p: &mut Pen) {
        let (x, w) = (456.0, 196.0);
        p.card(x, 0.0, w, BODY_H, None);
        let mid = x + w / 2.0;
        let Some(q) = self.kit.code.as_ref().filter(|_| !self.kit.link.is_empty()) else {
            p.glyph('\u{ED14}', mid, 66.0, 34.0, MUTE, 0.8);
            p.center(t!("Telefona link", "Link to phone"), mid, 108.0, 13.5, true, INK, 1.0, w - 20.0);
            let long = !self.kit.link.is_empty();
            p.center(if long { t!("Bu link çok uzun", "This link is too long") } else { t!("Bir link kopyala, burada", "Copy a link and it turns") }, mid, 129.0, 11.5, false, MUTE, 1.0, w - 16.0);
            p.center(if long { t!("QR koda sığmıyor", "It does not fit in a QR code") } else { t!("telefonla okutulan koda döner", "into a code your phone can scan") }, mid, 145.0, 11.5, false, MUTE, 1.0, w - 16.0);
            return;
        };
        crate::phone::draw_code(p, q, mid, 92.0, 166.0);
        let name = self.kit.link.split_once("://").map_or(self.kit.link.as_str(), |l| l.1).trim_start_matches("www.");
        p.center(name, mid, 189.0, 11.0, false, MUTE, 1.0, w - 24.0);
    }

    pub fn kit_act(&mut self, a: Act) {
        match a {
            Act::OffMode(s) => self.kit.sleep = s,
            Act::Off(i) => self.set_off(OFFS[i].0),
            Act::OffMore => {
                if let Some((at, sleep)) = self.kit.off {
                    self.kit.off = Some((at + Duration::from_secs(15 * minute()), sleep));
                    self.end_warning();
                    self.check_off();
                }
            }
            Act::OffStop => self.cancel_off(),
            Act::PickText => self.pick("yazi"),
            Act::PickColor => self.pick("renk"),
            Act::Film if self.rec.on() => self.rec_stop(),
            Act::Film => self.pick("kayit"),
            Act::FilmSound | Act::FilmMic => {
                let s = &mut self.set;
                let on = if a == Act::FilmSound { &mut s.rec_sound } else { &mut s.rec_mic };
                *on = !*on;
                self.save_settings();
            }
            Act::NetTest if !matches!(self.kit.net, Net::Busy) => {
                self.kit.net = Net::Busy;
                self.ask("ping");
            }
            _ => {}
        }
    }

    #[cfg(feature = "dev")]
    pub fn sample_kit(&mut self, step: u32) {
        self.set_link(if step == 2 { String::new() } else { "https://www.youtube.com/watch?v=iat4ZpxlQGc&list=PLornek1234567890".into() });
        self.kit.off = (step == 1).then(|| (Instant::now() + Duration::from_secs(2530), false));
        self.kit.net = if step == 1 { Net::Done(12, 18, 0, 1) } else { Net::Idle };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_taninir() {
        assert_eq!(link_of(" https://a.co/x?y=1 \r\n").as_deref(), Some("https://a.co/x?y=1"));
        assert_eq!(link_of("www.ornek.com").as_deref(), Some("https://www.ornek.com"));
        assert_eq!(link_of("HTTP://A.CO").as_deref(), Some("HTTP://A.CO"));
        for s in ["", "merhaba", "https://a.co ve başka yazı", "rapor.docx", "çğüşöıçğ"] {
            assert_eq!(link_of(s), None, "{s}");
        }
    }
}
