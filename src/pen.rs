//! Sayfaları çizen kalem: %100 ölçekteki ölçülerle çalışır, tıklanabilir yerleri de kaydeder.

use crate::draw::{text, widths, Canvas, Face, Rgb, Text};
use crate::edit::Edit;
use crate::options::Opt;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

pub const INK: Rgb = (244, 244, 247);
pub const MUTE: Rgb = (160, 160, 170);
pub const WHITE: Rgb = (255, 255, 255);
/// Vurgu rengi ayarlardan değişir.
static ACCENT: AtomicU32 = AtomicU32::new(0x4C_C8FF);

pub fn accent() -> Rgb {
    let c = ACCENT.load(Relaxed);
    ((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

pub fn set_accent(c: Rgb) {
    ACCENT.store((c.0 as u32) << 16 | (c.1 as u32) << 8 | c.2 as u32, Relaxed);
}

pub const ORANGE: Rgb = (255, 159, 10);
pub const RED: Rgb = (255, 92, 88);
pub const GREEN: Rgb = (52, 211, 90);
pub const BLACK: Rgb = (0, 0, 0);

/// Uyarıdaki düğmenin işi.
#[derive(Clone, PartialEq, Debug)]
pub enum Later {
    Timer,
    /// Anımsatıcının başlığı.
    Remind(String),
    /// Kapatmaktan vazgeç.
    Off,
    /// Ekran kaydını bitir.
    Film,
    /// Yeni sürümü kur.
    Update,
    /// Toplantının adresini aç.
    Join(String),
    /// Telefondan gelen bağlantıyı aç.
    Open(String),
}

impl Later {
    /// Düğmenin yazısı.
    pub fn name(&self) -> &'static str {
        match self {
            Later::Timer | Later::Remind(_) => t!("5 dk ertele", "Snooze 5 min"),
            Later::Off => t!("Vazgeç", "Cancel"),
            Later::Film => t!("Bitir", "Finish"),
            Later::Update => t!("Güncelle", "Update"),
            Later::Join(_) => t!("Katıl", "Join"),
            Later::Open(_) => t!("Aç", "Open"),
        }
    }
}

/// Fareyle yapılabilecek işler.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Tab(usize),
    City,
    Drive(usize),
    Timer(usize),
    TimerStop,
    Toggle,
    Next,
    Prev,
    Seek,
    Volume,
    Mute,
    Bright,
    Lyrics,
    Field,
    Clear,
    Tile(usize),
    Ai(usize),
    Shelf(usize),
    ShelfDrop(usize),
    ShelfAll,
    ShelfClear,
    ShelfCopy,
    ShelfMove,
    Clip(usize),
    ClipPin(usize),
    ClipDrop(usize),
    ClipClear,
    Quick(usize),
    Mixer,
    MixBack,
    Output(usize),
    AppMute(usize),
    AppVol(usize),
    Gear,
    /// Sayfanın yazı kutusu.
    Line,
    Day(i64),
    Month(i32),
    RemindDrop(usize),
    /// Takvimdeki çevrimiçi toplantıya katıl.
    Join(usize),
    CalLink,
    /// Ana sayfadaki sıradaki iş.
    Upcoming,
    Note,
    Todo(usize),
    TodoDrop(usize),
    DoneShow,
    DoneClear,
    Sort(usize),
    Row(usize),
    End(usize),
    UsageDay(i64),
    UsageWeek,
    UsageClear,
    UsageOn,
    Toast(usize),
    ToastClear,
    ToastCenter,
    Convert(usize),
    ConvertStop,
    ConvertClear,
    ConvertShow,
    /// Raftaki dosyaları dönüştürmeye alır.
    ConvertShelf,
    Shot(usize),
    ShotNew,
    ShotFolder,
    WallSection(usize),
    Wall(usize),
    WallUndo,
    WallDaily,
    OptBack,
    OptSection(usize),
    Opt(Opt),
    Color(usize),
    TabShow(usize),
    Rescan,
    Unhide,
    Update,
    Quit,
    /// Aynı anda çalan başka bir program.
    Session(usize),
    /// Kapalı adadaki bildirimin düğmesi ve varsa solundaki ikincisi.
    Later,
    Other,
    /// Kapalı adada görünen dosya.
    Got,
    Fresh(usize),
    FreshShow(bool),
    FreshFolder,
    OffMode(bool),
    Off(usize),
    OffMore,
    OffStop,
    PickText,
    PickColor,
    Film,
    /// Kayda bilgisayarın sesi ya da mikrofon girsin mi?
    FilmSound,
    FilmMic,
    NetTest,
    /// Oyun modunda kısılacak program ve kısılma düzeyi.
    Quiet(usize),
    QuietTo(u32),
    PhoneShow,
    PhoneOff,
    PhoneWall,
    /// Panodaki yazıyı telefona gönder.
    PhoneText,
    /// Claude'un izin isteğine yanıt.
    ClaudeYes,
    ClaudeNo,
    ClaudeSkip,
    /// Ayarlarda sıradaki kısayol, ekran ve dil.
    Hotkey,
    Screen,
    Lang,
    CountAdd,
    CountNext,
    CountDrop,
}

#[derive(Clone, Copy)]
pub struct Hot {
    pub rect: [f32; 4],
    pub act: Act,
}

pub type Words = Vec<(String, u32, Text)>;

pub struct Pen<'a> {
    pub c: Canvas<'a>,
    pub k: f32,
    pub ox: f32,
    pub oy: f32,
    pub words: &'a mut Words,
    pub hot: &'a mut Vec<Hot>,
    pub heat: &'a [(Act, f32)],
}

impl Pen<'_> {
    pub fn heat(&self, act: Act) -> f32 {
        self.heat.iter().find(|h| h.0 == act).map_or(0.0, |h| h.1)
    }

    /// Tıklanabilir alan; görünen bölgenin dışına taşan kısmı sayılmaz.
    pub fn hot(&mut self, x: f32, y: f32, w: f32, h: f32, act: Act) {
        let [l, t, r, b] = self.c.clip;
        let (x, y, k) = (self.ox + x * self.k, self.oy + y * self.k, self.k);
        let rect = [x.max(l), y.max(t), (x + w * k).min(r), (y + h * k).min(b)];
        if rect[0] < rect[2] && rect[1] < rect[3] {
            self.hot.push(Hot { rect, act });
        }
    }

    /// Çizimi verilen alanla sınırlar, öncekini döndürür.
    pub fn clip(&mut self, x: f32, y: f32, w: f32, h: f32) -> [f32; 4] {
        let old = self.c.clip;
        let (x, y, k) = (self.ox + x * self.k, self.oy + y * self.k, self.k);
        self.c.clip = [old[0].max(x), old[1].max(y), old[2].min(x + w * k), old[3].min(y + h * k)];
        old
    }

    #[allow(clippy::too_many_arguments)]
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgb, a: f32) {
        let k = self.k;
        self.c.rrect(self.ox + x * k, self.oy + y * k, w * k, h * k, r * k, c, a);
    }

    pub fn card(&mut self, x: f32, y: f32, w: f32, h: f32, act: Option<Act>) {
        let heat = act.map_or(0.0, |a| self.heat(a));
        self.rect(x, y, w, h, 14.0, WHITE, 0.075 + 0.075 * heat);
        if let Some(a) = act {
            self.hot(x, y, w, h, a);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn put(&mut self, s: &str, x: f32, cy: f32, size: f32, face: Face, c: Rgb, a: f32, max: f32, align: f32) -> f32 {
        if s.is_empty() || max <= 0.0 {
            return 0.0;
        }
        let style = (size * 10.0) as u32 * 4 + face as u32 + ((max as u32) << 12);
        let i = match self.words.iter().position(|w| w.1 == style && w.0 == s) {
            Some(i) => i,
            None => {
                self.words.push((s.into(), style, text(s, size * self.k, face, max * self.k)));
                self.words.len() - 1
            }
        };
        let t = &self.words[i].2;
        let (w, h) = (t.w as f32, t.h as f32);
        self.c.text(t, self.ox + x * self.k - w * align, self.oy + cy * self.k - h / 2.0, c, a);
        w / self.k
    }

    /// `x` sol kenar, `cy` dikey orta. Çizilen genişliği döndürür.
    pub fn text(&mut self, s: &str, x: f32, cy: f32, size: f32, c: Rgb, max: f32) -> f32 {
        self.put(s, x, cy, size, Face::Plain, c, 1.0, max, 0.0)
    }

    pub fn bold(&mut self, s: &str, x: f32, cy: f32, size: f32, c: Rgb, max: f32) -> f32 {
        self.put(s, x, cy, size, Face::Bold, c, 1.0, max, 0.0)
    }

    pub fn right(&mut self, s: &str, x: f32, cy: f32, size: f32, c: Rgb, max: f32) -> f32 {
        self.put(s, x, cy, size, Face::Plain, c, 1.0, max, 1.0)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn center(&mut self, s: &str, x: f32, cy: f32, size: f32, bold: bool, c: Rgb, a: f32, max: f32) -> f32 {
        self.put(s, x, cy, size, if bold { Face::Bold } else { Face::Plain }, c, a, max, 0.5)
    }

    pub fn glyph(&mut self, g: char, cx: f32, cy: f32, size: f32, c: Rgb, a: f32) {
        let mut b = [0; 4];
        self.put(g.encode_utf8(&mut b), cx, cy, size, Face::Icon, c, a, 200.0, 0.5);
    }

    /// Küçük yazılı düğme.
    #[allow(clippy::too_many_arguments)]
    pub fn chip(&mut self, s: &str, x: f32, y: f32, w: f32, h: f32, act: Act, on: bool) {
        let heat = self.heat(act);
        if on {
            self.rect(x, y, w, h, h / 2.0, accent(), 0.9 + 0.1 * heat);
        } else {
            self.rect(x, y, w, h, h / 2.0, WHITE, 0.09 + 0.1 * heat);
        }
        self.center(s, x + w / 2.0, y + h / 2.0 - 0.5, 12.0, on, if on { BLACK } else { INK }, 1.0, w - 12.0);
        self.hot(x, y, w, h, act);
    }

    /// Sürüklenebilir çubuk; tutma alanı çizgiden daha yüksektir.
    pub fn slider(&mut self, x: f32, cy: f32, w: f32, frac: f32, act: Act) {
        let (f, heat) = (frac.clamp(0.0, 1.0), self.heat(act));
        self.rect(x, cy - 2.5, w, 5.0, 2.5, WHITE, 0.2);
        self.rect(x, cy - 2.5, (w * f).max(5.0), 5.0, 2.5, accent(), 1.0);
        let r = 6.0 + heat;
        self.rect(x + w * f - r, cy - r, 2.0 * r, 2.0 * r, r, WHITE, 1.0);
        self.hot(x, cy - 12.0, w, 24.0, act);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn image(&mut self, d: &[u8], n: usize, x: f32, y: f32, size: f32, a: f32, r: f32) {
        let k = self.k;
        self.c.image(d, (n, n), self.ox + x * k, self.oy + y * k, size * k, size * k, a, r * k);
    }

    /// Kare olmayan resim; `n` kaynağın en ve boyu.
    #[allow(clippy::too_many_arguments)]
    pub fn picture(&mut self, d: &[u8], n: (usize, usize), x: f32, y: f32, w: f32, h: f32, r: f32) {
        let k = self.k;
        self.c.image(d, n, self.ox + x * k, self.oy + y * k, w * k, h * k, 1.0, r * k);
    }

    /// Yazının genişliği.
    pub fn width(&self, s: &str, size: f32) -> f32 {
        widths(s, size * self.k, Face::Plain).last().map_or(0.0, |w| w / self.k)
    }

    /// Tek satırlık yazı kutusu. Uzun yazı, imleç görünecek kadar kayar.
    #[allow(clippy::too_many_arguments)]
    pub fn field(&mut self, e: &Edit, hint: &str, x: f32, y: f32, w: f32, h: f32, act: Act, on: bool) {
        self.rect(x, y, w, h, h / 2.0, WHITE, 0.09 + 0.03 * self.heat(act) + 0.03 * on as u8 as f32);
        self.hot(x, y, w, h, act);
        let (cy, room) = (y + h / 2.0 - 0.5, w - 28.0);
        if e.text.is_empty() {
            self.text(hint, x + 14.0, cy, 13.0, MUTE, room);
        }
        let caret = if on || !e.text.is_empty() { self.width(&e.text[..e.at], 13.0) } else { 0.0 };
        let shift = (caret - room).max(0.0);
        let old = self.clip(x + 12.0, y, w - 24.0, h);
        if !e.text.is_empty() {
            if e.all {
                let tw = self.width(&e.text, 13.0);
                self.rect(x + 13.0 - shift, y + 6.0, tw + 2.0, h - 12.0, 3.0, accent(), 0.35);
            }
            self.text(&e.text, x + 14.0 - shift, cy, 13.0, INK, 4000.0);
        }
        if on {
            let cx = x + 14.0 - shift + caret;
            self.line(cx, y + h / 2.0 - 7.0, cx, y + h / 2.0 + 7.0, 1.3, INK, 0.85);
        }
        self.c.clip = old;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, t: f32, c: Rgb, a: f32) {
        let k = self.k;
        self.c.line(self.ox + x0 * k, self.oy + y0 * k, self.ox + x1 * k, self.oy + y1 * k, t * k, c, a);
    }

    fn dot(&mut self, cx: f32, cy: f32, r: f32, c: Rgb) {
        self.rect(cx - r, cy - r, 2.0 * r, 2.0 * r, r, c, 1.0);
    }

    /// Hava durumu simgesi; `s` kenar uzunluğu, `code` WMO hava kodu.
    pub fn sky(&mut self, code: i32, day: bool, cx: f32, cy: f32, s: f32) {
        const SUN: Rgb = (255, 204, 64);
        const RAIN: Rgb = (96, 178, 255);
        let cloud = !matches!(code, 0);
        let bright = code <= 2 || matches!(code, 80 | 81 | 85);
        if bright {
            let (x, y, r) = if cloud { (cx + s * 0.16, cy - s * 0.16, s * 0.2) } else { (cx, cy, s * 0.25) };
            if day {
                for i in 0..8 {
                    let (sin, cos) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                    self.line(x + cos * r * 1.4, y + sin * r * 1.4, x + cos * r * 1.75, y + sin * r * 1.75, s * 0.05, SUN, 1.0);
                }
                self.dot(x, y, r, SUN);
            } else {
                self.dot(x, y, r, (214, 220, 240));
            }
        }
        if !cloud {
            return;
        }
        let gray: Rgb = if bright { (236, 240, 248) } else { (196, 204, 218) };
        let y = cy + if code >= 51 { -s * 0.04 } else { s * 0.08 };
        self.dot(cx - s * 0.2, y + s * 0.06, s * 0.14, gray);
        self.dot(cx + s * 0.02, y - s * 0.04, s * 0.2, gray);
        self.dot(cx + s * 0.22, y + s * 0.06, s * 0.14, gray);
        self.rect(cx - s * 0.32, y + s * 0.02, s * 0.66, s * 0.18, s * 0.09, gray, 1.0);
        let low = y + s * 0.3;
        match code {
            45 | 48 => {
                for i in 0..2 {
                    let q = low + i as f32 * s * 0.11;
                    self.line(cx - s * 0.26, q, cx + s * 0.26, q, s * 0.05, gray, 0.6);
                }
            }
            51..=67 | 80..=82 => {
                for i in -1..=1 {
                    let q = cx + i as f32 * s * 0.18;
                    self.line(q + s * 0.03, low, q - s * 0.03, low + s * 0.14, s * 0.055, RAIN, 1.0);
                }
            }
            71..=77 | 85 | 86 => {
                for i in -1..=1 {
                    self.dot(cx + i as f32 * s * 0.18, low + if i == 0 { s * 0.12 } else { s * 0.03 }, s * 0.04, WHITE);
                }
            }
            95..=99 => {
                self.line(cx + s * 0.05, low - s * 0.04, cx - s * 0.05, low + s * 0.08, s * 0.06, SUN, 1.0);
                self.line(cx - s * 0.05, low + s * 0.08, cx + s * 0.06, low + s * 0.08, s * 0.06, SUN, 1.0);
                self.line(cx + s * 0.06, low + s * 0.08, cx - s * 0.04, low + s * 0.2, s * 0.06, SUN, 1.0);
            }
            _ => {}
        }
    }
}

pub fn sky_name(code: i32) -> &'static str {
    match code {
        0 => t!("Açık", "Clear"),
        1 => t!("Az bulutlu", "Mostly clear"),
        2 => t!("Parçalı bulutlu", "Partly cloudy"),
        3 => t!("Kapalı", "Overcast"),
        45 | 48 => t!("Sisli", "Foggy"),
        51..=57 => t!("Çiseliyor", "Drizzle"),
        61..=67 => t!("Yağmurlu", "Rain"),
        71..=77 => t!("Karlı", "Snow"),
        80..=82 => t!("Sağanak yağışlı", "Showers"),
        85 | 86 => t!("Kar sağanağı", "Snow showers"),
        95..=99 => t!("Fırtınalı", "Thunderstorm"),
        _ => "",
    }
}
