//! Ana sayfa, müzik, yapay zekâ ve dosya rafı.

use crate::helper::{self, clock_ms, ART_PX, ICON_PX};
use crate::lang::dec;
use crate::launch::wide;
use crate::lyrics::{Asked, State};
use crate::pen::*;
use crate::store::{fold, City};
use crate::time;
use crate::ui::{deliver, Live, Ui, BODY_H, BODY_W};
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

pub const COLS: usize = 7;
/// Ada içindeki iş parçacığından gelen sürücü listesi.
const DRIVES: usize = 100;
const MAX_SHELF: usize = 60;

pub struct Weather {
    temp: String,
    feels: String,
    code: i32,
    day: bool,
    /// Kod, en yüksek, en düşük.
    days: Vec<(i32, String, String)>,
    at: Instant,
}

pub struct Media {
    title: String,
    artist: String,
    pub playing: bool,
    /// Çalarken şarkının başladığı an, dururken konum (ms).
    mark: i64,
    end: i64,
    seek: bool,
    /// Aynı anda kaç program çalıyor ve gösterilen kaçıncısı.
    count: usize,
    which: usize,
}

impl Media {
    fn pos(&self) -> i64 {
        let p = if self.playing { clock_ms() - self.mark } else { self.mark };
        if self.end > 0 { p.clamp(0, self.end) } else { p.max(0) }
    }
}

#[derive(Default)]
pub struct Data {
    pub clock: String,
    pub beat: u32,
    pub timer: Option<Instant>,
    /// Yazılmakta olan şehir adı.
    pub edit: Option<String>,
    weather: Option<Weather>,
    weather_note: String,
    drives: Vec<(String, u64, u64)>,
    pub media: Option<Media>,
    media_known: bool,
    art: Vec<u8>,
    seeking: Option<f32>,
    /// Sözlerin ait olduğu "başlık\tsanatçı".
    lyrics_for: Asked,
    lyrics_state: State,
    pub lyrics: Vec<(i64, String)>,
    pub volume: Option<(f32, bool)>,
    pub bright: Option<f32>,
    pub radio: Option<(i32, i32)>,
    sent: Option<Instant>,
    /// Dosya yoluna göre simgeler; istenip gelmeyen boş durur.
    icons: HashMap<String, Vec<u8>>,
    /// Yere göre küçük resimler: en, boy, resim. İstenip gelmeyenin eni sıfırdır.
    thumbs: HashMap<String, (usize, usize, Vec<u8>)>,
    /// Dosya yoluna göre program adları.
    pub titles: HashMap<String, String>,
}

impl Data {
    /// Kalan süre: "4:59" ya da "1:04:59".
    pub fn timer_left(&self) -> Option<String> {
        let s = self.timer?.saturating_duration_since(Instant::now()).as_millis().div_ceil(1000);
        Some(if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) })
    }

    pub fn release(&mut self) {
        self.drives = Vec::new();
        self.media = None;
        self.media_known = false;
        self.art = Vec::new();
        self.lyrics = Vec::new();
        self.lyrics_for.clear();
        self.lyrics_state = State::Waiting;
        self.volume = None;
        self.bright = None;
        self.radio = None;
        self.seeking = None;
        self.icons = HashMap::new();
        self.titles = HashMap::new();
        self.thumbs = HashMap::new();
    }
}

const TIMERS: [(u64, &str); 4] = [(5, "5"), (15, "15"), (25, "25"), (60, "60")];

/// Ad, adres, simge rengi ve harfi.
const AI: [(&str, &str, (u8, u8, u8), &str); 14] = [
    ("ChatGPT", "https://chatgpt.com", (16, 163, 127), "G"),
    ("Claude", "https://claude.ai", (217, 119, 87), "C"),
    ("Gemini", "https://gemini.google.com", (66, 133, 244), "G"),
    ("Perplexity", "https://www.perplexity.ai", (32, 128, 141), "P"),
    ("Copilot", "https://copilot.microsoft.com", (120, 86, 214), "C"),
    ("Grok", "https://grok.com", (72, 72, 78), "G"),
    ("DeepSeek", "https://chat.deepseek.com", (77, 107, 254), "D"),
    ("Meta AI", "https://www.meta.ai", (0, 100, 224), "M"),
    ("Mistral", "https://chat.mistral.ai", (250, 82, 15), "M"),
    ("Qwen", "https://chat.qwen.ai", (97, 92, 237), "Q"),
    ("Kimi", "https://www.kimi.com", (40, 44, 60), "K"),
    ("NotebookLM", "https://notebooklm.google.com", (52, 120, 90), "N"),
    ("Poe", "https://poe.com", (124, 58, 237), "P"),
    ("HuggingFace", "https://huggingface.co/chat", (240, 170, 20), "H"),
];

/// `short`: sekmeler kalabalıkken yer kalsın diye "30 Ara Çar".
pub fn date_text(short: bool) -> String {
    let n = time::today();
    let (_, m, d) = time::civil(n);
    let (month, day) = (time::month_word(m), time::weekday(n));
    if short {
        return time::date_words(d, &month.chars().take(3).collect::<String>(), time::short_word(day));
    }
    time::date_words(d, month, time::day_word(day))
}

fn size_text(b: u64) -> String {
    let gb = b as f64 / (1u64 << 30) as f64;
    if gb >= 1000.0 {
        dec(format!("{:.1} TB", gb / 1024.0))
    } else {
        format!("{gb:.0} GB")
    }
}

fn time_text(ms: i64) -> String {
    let s = ms / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// "5 dk", "3 sa", "2 gün".
pub fn ago(secs: i64) -> String {
    match secs / 60 {
        ..=0 => t!("şimdi", "now").into(),
        m @ 1..=59 => tf!("{m} dk", "{m} min"),
        m @ 60..=1439 => tf!("{} sa", "{} h", m / 60),
        m => tf!("{} gün", "{} d", m / 1440),
    }
}

pub fn file_name(p: &str) -> &str {
    p.trim_end_matches('\\').rsplit('\\').next().unwrap_or(p)
}

/// Sabit disklerin ve belleğin boş ve toplam alanı. Uyuyan disk beklettiği için ayrı iş parçacığında okunur.
fn read_drives(hwnd: isize) {
    let _ = std::thread::Builder::new().stack_size(64 << 10).spawn(move || unsafe {
        let mask = GetLogicalDrives();
        let mut out = String::new();
        for i in 0..26u8 {
            let root = format!("{}:\\", (b'A' + i) as char);
            let w = wide(&root);
            if mask >> i & 1 == 0 || GetDriveTypeW(PCWSTR(w.as_ptr())) != 3 {
                continue;
            }
            let (mut free, mut total) = (0, 0);
            if GetDiskFreeSpaceExW(PCWSTR(w.as_ptr()), Some(&mut free), Some(&mut total), None).is_ok() && total > 0 {
                out += &format!("{root}\t{free}\t{total}\n");
            }
        }
        let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if GlobalMemoryStatusEx(&mut m).is_ok() {
            out += &format!("Bellek\t{}\t{}\n", m.ullAvailPhys, m.ullTotalPhys);
        }
        deliver(hwnd, DRIVES, out.into_bytes());
    });
}

impl Ui {
    // ---- gelen veriler ----

    pub fn receive(&mut self, kind: usize, raw: Vec<u8>) {
        if self.news(kind, &raw) {
            return;
        }
        match kind {
            // Dönüştürme ve günlük duvar kağıdı ada kapalıyken de sürer.
            helper::CLIPPED => return self.clip_saved(&String::from_utf8_lossy(&raw)),
            helper::SNIP => return self.snipped(&String::from_utf8_lossy(&raw)),
            helper::RECORD => return self.rec_came(&String::from_utf8_lossy(&raw)),
            helper::PHONE => return self.phone_came(&String::from_utf8_lossy(&raw)),
            helper::UPDATE => return self.update_came(&String::from_utf8_lossy(&raw)),
            helper::GOT => return self.got_file(&String::from_utf8_lossy(&raw)),
            helper::SAY => return self.say_came(&String::from_utf8_lossy(&raw)),
            helper::CLAUDE => return self.claude_came(&String::from_utf8_lossy(&raw)),
            helper::MISSED => return self.play_done(String::from_utf8_lossy(&raw).parse().unwrap_or(0)),
            helper::ICON if !self.open => return self.live_icon(&raw),
            helper::CONVERT => return self.converted(&String::from_utf8_lossy(&raw)),
            helper::WALLSET if raw == b"gun" => return self.wall_daily_done(),
            _ => {}
        }
        // Ada bu arada kapandıysa yalnızca kalıcı olan hava durumu işlenir.
        if !self.open && !matches!(kind, helper::WEATHER | helper::EVENTS) {
            return;
        }
        let d = &mut self.data;
        match kind {
            helper::ART => {
                d.art = if raw.len() == ART_PX * ART_PX * 4 { raw } else { Vec::new() };
                return;
            }
            helper::ICON => {
                if let Some(z) = raw.iter().position(|b| *b == 0) {
                    d.icons.insert(String::from_utf8_lossy(&raw[..z]).into(), raw[z + 1..].to_vec());
                }
                return;
            }
            helper::THUMB => {
                if let Some(z) = raw.iter().position(|b| *b == 0) {
                    let (id, rest) = (String::from_utf8_lossy(&raw[..z]).into_owned(), &raw[z + 1..]);
                    if rest.len() > 4 {
                        let (w, h) = (u16::from_le_bytes([rest[0], rest[1]]) as usize, u16::from_le_bytes([rest[2], rest[3]]) as usize);
                        if rest.len() == 4 + w * h * 4 {
                            d.thumbs.insert(id, (w, h, rest[4..].to_vec()));
                        }
                    }
                }
                return;
            }
            helper::FOUND => return self.files_found(&String::from_utf8_lossy(&raw)),
            helper::SWITCH => return self.switches_came(&String::from_utf8_lossy(&raw)),
            helper::MIX => return self.mix_came(&String::from_utf8_lossy(&raw)),
            helper::FRESH => return self.fresh_came(&String::from_utf8_lossy(&raw)),
            helper::NET => return self.net_came(&String::from_utf8_lossy(&raw)),
            helper::SHOTS => return self.shots_came(&String::from_utf8_lossy(&raw)),
            helper::WALLS => return self.walls_came(&String::from_utf8_lossy(&raw)),
            helper::WALLSET => return self.wall_set(&String::from_utf8_lossy(&raw)),
            helper::TOASTS => return self.toasts_came(&String::from_utf8_lossy(&raw)),
            helper::TASKS => return self.tasks_came(&String::from_utf8_lossy(&raw)),
            helper::EVENTS => return self.events_came(&String::from_utf8_lossy(&raw)),
            _ => {}
        }
        let text = String::from_utf8_lossy(&raw).into_owned();
        let v: Vec<&str> = text.split('\t').collect();
        match kind {
            DRIVES => {
                d.drives = text
                    .lines()
                    .filter_map(|l| {
                        let v: Vec<&str> = l.split('\t').collect();
                        Some((v.first()?.to_string(), v.get(1)?.parse().ok()?, v.get(2)?.parse().ok()?))
                    })
                    .collect();
            }
            helper::VOLUME => d.volume = v.first().and_then(|l| l.parse().ok()).map(|l| (l, v.get(1) == Some(&"1"))),
            helper::BRIGHT => d.bright = text.parse().ok(),
            helper::TITLE => {
                if let Some((path, title)) = text.split_once('\t') {
                    d.titles.insert(path.into(), title.into());
                }
            }
            helper::RADIO => d.radio = v[0].parse().ok().zip(v.get(1).and_then(|b| b.parse().ok())),
            helper::MEDIA => {
                d.media_known = true;
                d.media = match v[..] {
                    [title, artist, on, mark, end, seek, count, which] => Some(Media {
                        title: title.into(),
                        artist: artist.into(),
                        playing: on == "1",
                        mark: mark.parse().unwrap_or(0),
                        end: end.parse().unwrap_or(0),
                        seek: seek == "1",
                        count: count.parse().unwrap_or(1),
                        which: which.parse().unwrap_or(0),
                    }),
                    _ => None,
                };
                self.want_lyrics();
            }
            helper::LYRICS => {
                if let Some((state, lines)) = d.lyrics_for.answer(&text) {
                    // Süre değişince yeniden sorulan sözlere ulaşılamadıysa eldekiler kalır.
                    if state != State::Failed || d.lyrics.is_empty() {
                        (d.lyrics_state, d.lyrics) = (state, lines);
                    }
                }
            }
            helper::WEATHER => {
                if v[0] == "hata" || v.len() < 7 {
                    d.weather_note = v.get(1).unwrap_or(&t!("Hava durumu alınamadı", "Could not get the weather")).to_string();
                    return;
                }
                d.weather_note.clear();
                d.weather = Some(Weather {
                    temp: v[3].into(),
                    feels: v[4].into(),
                    code: v[5].parse().unwrap_or(-1),
                    day: v[6] == "1",
                    days: v[7..].chunks_exact(3).map(|c| (c[0].parse().unwrap_or(-1), c[1].into(), c[2].into())).collect(),
                    at: Instant::now(),
                });
                let city = City { name: v[0].into(), lat: v[1].into(), lon: v[2].into() };
                if self.set.city.as_ref() != Some(&city) {
                    self.set.city = Some(city);
                    self.save_settings();
                }
            }
            _ => {}
        }
    }

    // ---- ana sayfa ----

    pub fn enter_home(&mut self) {
        read_drives(self.hwnd.0 as isize);
        self.enter_count();
        let old = self.data.weather.as_ref().is_none_or(|w| w.at.elapsed() > Duration::from_secs(1800));
        if let (true, Some(c)) = (old, self.set.city.clone()) {
            self.ask(&format!("hava {}\t{}\t{}", c.name, c.lat, c.lon));
        }
    }

    pub fn city_entered(&mut self) {
        let name = self.data.edit.take().unwrap_or_default().trim().to_string();
        if !name.is_empty() {
            self.data.weather = None;
            self.data.weather_note = t!("Aranıyor…", "Searching…").into();
            self.ask(&format!("sehir {name}"));
        }
    }

    pub fn draw_home(&mut self, p: &mut Pen) {
        // Hava durumu
        let w = 250.0;
        p.card(0.0, 0.0, w, BODY_H, None);
        let city = self.set.city.as_ref().map(|c| c.name.as_str());
        if let Some(e) = &self.data.edit {
            p.rect(12.0, 10.0, w - 24.0, 28.0, 14.0, WHITE, 0.1);
            let tw = if e.is_empty() { p.text(t!("Şehrini yaz", "Type your city"), 26.0, 23.5, 13.0, MUTE, 180.0) } else { p.text(e, 26.0, 23.5, 13.0, INK, 180.0) };
            let x = if e.is_empty() { 24.5 } else { 26.0 + tw };
            p.line(x, 17.0, x, 31.0, 1.3, INK, 0.85);
            p.hot(12.0, 10.0, w - 24.0, 28.0, Act::City);
            p.text(t!("Enter ile kaydet", "Enter saves it"), 26.0, 52.0, 11.5, MUTE, 180.0);
        } else if let Some(c) = city {
            let tw = p.bold(c, 16.0, 22.0, 13.5, INK, 170.0);
            p.glyph('\u{E70F}', 16.0 + tw + 13.0, 22.5, 11.0, MUTE, 0.45 + 0.55 * p.heat(Act::City));
            p.hot(8.0, 6.0, tw + 40.0, 32.0, Act::City);
        }
        match &self.data.weather {
            Some(k) if self.data.edit.is_none() => {
                p.text(&format!("{}°", k.temp), 15.0, 62.0, 38.0, INK, 110.0);
                p.sky(k.code, k.day, 198.0, 56.0, 74.0);
                p.text(sky_name(k.code), 16.0, 96.0, 12.5, INK, 150.0);
                p.text(&tf!("Hissedilen {}°", "Feels like {}°", k.feels), 16.0, 114.0, 12.0, MUTE, 150.0);
                let today = time::weekday(time::today());
                for (i, (code, hi, lo)) in k.days.iter().enumerate().skip(1).take(3) {
                    let cx = 45.0 + (i - 1) as f32 * 80.0;
                    p.center(time::short_word((today + i) % 7), cx, 141.0, 11.5, false, MUTE, 1.0, 60.0);
                    p.sky(*code, true, cx, 162.0, 26.0);
                    p.center(&format!("{hi}° / {lo}°"), cx, 187.0, 11.5, false, INK, 1.0, 74.0);
                }
            }
            None if self.data.edit.is_none() => {
                if city.is_none() && self.data.weather_note.is_empty() {
                    p.sky(2, true, w / 2.0, 72.0, 70.0);
                    p.center(t!("Hava durumu için", "For the weather"), w / 2.0, 122.0, 12.5, false, MUTE, 1.0, 200.0);
                    p.chip(t!("Şehrini seç", "Choose city"), w / 2.0 - 52.0, 140.0, 104.0, 28.0, Act::City, false);
                } else {
                    let s = if self.data.weather_note.is_empty() { t!("Hava durumu alınıyor…", "Getting the weather…") } else { &self.data.weather_note };
                    p.center(s, w / 2.0, 100.0, 12.5, false, MUTE, 1.0, 210.0);
                    if city.is_none() {
                        p.chip(t!("Yeniden yaz", "Type again"), w / 2.0 - 52.0, 122.0, 104.0, 28.0, Act::City, false);
                    }
                }
            }
            _ => {}
        }

        // Diskler ve bellek
        let x = 262.0;
        p.card(x, 0.0, 214.0, BODY_H, None);
        p.bold(t!("Bilgisayar", "Computer"), x + 16.0, 22.0, 13.5, INK, 150.0);
        for (i, (root, free, total)) in self.data.drives.iter().take(3).enumerate() {
            let y = 42.0 + i as f32 * 52.0;
            let disk = root.contains(':');
            let heat = p.heat(Act::Drive(i));
            if heat > 0.0 {
                p.rect(x + 7.0, y, 200.0, 48.0, 10.0, WHITE, 0.08 * heat);
            }
            let name = if disk { format!("Disk {}", &root[..1]) } else { root.clone() };
            p.text(&name, x + 16.0, y + 16.0, 12.5, INK, 80.0);
            p.right(&tf!("{} boş", "{} free", size_text(*free)), x + 198.0, y + 16.0, 12.0, MUTE, 120.0);
            let used = 1.0 - *free as f32 / *total as f32;
            p.rect(x + 16.0, y + 32.0, 182.0, 5.0, 2.5, WHITE, 0.16);
            p.rect(x + 16.0, y + 32.0, (182.0 * used).max(5.0), 5.0, 2.5, if used > 0.92 { ORANGE } else { accent() }, 1.0);
            if disk {
                p.hot(x + 7.0, y, 200.0, 48.0, Act::Drive(i));
            }
        }

        // Yer kalıyorsa sıradaki iş.
        let now = time::now();
        if let (true, Some((at, title))) = (self.data.drives.len() < 3, self.agenda.upcoming(now)) {
            let heat = p.heat(Act::Upcoming);
            if heat > 0.0 {
                p.rect(x + 7.0, 146.0, 200.0, 48.0, 10.0, WHITE, 0.08 * heat);
            }
            p.text(&format!("{} {}", time::day_name(at.div_euclid(time::DAY), time::today()), time::clock(at)), x + 16.0, 160.0, 11.5, MUTE, 180.0);
            p.text(title, x + 16.0, 179.0, 12.5, INK, 182.0);
            p.hot(x + 7.0, 146.0, 200.0, 48.0, Act::Upcoming);
        }

        // Zamanlayıcı ve gün sayacı
        let (x, w, h) = (488.0, 164.0, 108.0);
        p.card(x, 0.0, w, h, None);
        p.center(t!("Zamanlayıcı", "Timer"), x + w / 2.0, 17.0, 13.0, true, INK, 1.0, 150.0);
        if let Some(left) = self.data.timer_left() {
            p.center(&left, x + w / 2.0, 48.0, 28.0, false, ORANGE, 1.0, 150.0);
            p.chip(t!("Durdur", "Stop"), x + 32.0, 73.0, w - 64.0, 27.0, Act::TimerStop, false);
        } else {
            for (i, (_, n)) in TIMERS.iter().enumerate() {
                let (bx, by) = (x + 14.0 + (i % 2) as f32 * 71.0, 32.0 + (i / 2) as f32 * 36.0);
                p.chip(&tf!("{n} dk", "{n} min"), bx, by, 65.0, 31.0, Act::Timer(i), false);
            }
        }
        self.draw_count(p, x, h + 8.0, w, BODY_H - h - 8.0);
    }

    // ---- müzik ----

    pub fn set_lyrics(&mut self, on: bool) {
        self.set.lyrics = on;
        self.data.lyrics.clear();
        self.data.lyrics_for.clear();
        if on {
            self.want_lyrics();
        }
    }

    /// Sözler yalnızca kullanıcı açtıysa, şarkı ya da süresi değişince istenir.
    fn want_lyrics(&mut self) {
        let Some(m) = &self.data.media else { return };
        if !self.set.lyrics {
            return;
        }
        let song = format!("{}\t{}", m.title, m.artist);
        let fresh = self.data.lyrics_for.is_new(&song);
        let Some(ask) = self.data.lyrics_for.next(&song, m.end) else { return };
        if fresh || self.data.lyrics.is_empty() {
            self.data.lyrics.clear();
            self.data.lyrics_state = State::Waiting;
        }
        self.ask(&format!("soz {ask}"));
    }

    pub fn draw_music(&mut self, p: &mut Pen) {
        let Some(m) = &self.data.media else {
            p.glyph('\u{EC4F}', BODY_W / 2.0, 78.0, 34.0, MUTE, 0.6);
            let s = if self.data.media_known { t!("Şu an çalan bir şey yok", "Nothing is playing") } else { t!("Müzik aranıyor…", "Looking for music…") };
            p.center(s, BODY_W / 2.0, 122.0, 14.0, false, MUTE, 1.0, 400.0);
            return;
        };
        let size = 124.0;
        if self.data.art.is_empty() {
            p.rect(0.0, 4.0, size, size, 18.0, WHITE, 0.1);
            p.glyph('\u{EC4F}', size / 2.0, 4.0 + size / 2.0, 38.0, MUTE, 1.0);
        } else {
            p.image(&self.data.art, ART_PX, 0.0, 4.0, size, 1.0, 18.0);
        }
        let x = size + 20.0;
        p.bold(&m.title, x, 20.0, 17.0, INK, 300.0);
        p.text(&m.artist, x, 43.0, 13.0, MUTE, 300.0);
        if m.count > 1 {
            for i in 0..m.count.min(8) {
                let (cx, heat) = (x + 4.0 + i as f32 * 16.0, p.heat(Act::Session(i)));
                let r = 3.5 + heat;
                p.rect(cx - r, 62.0 - r, 2.0 * r, 2.0 * r, r, if i == m.which { accent() } else { WHITE }, if i == m.which { 1.0 } else { 0.3 + 0.3 * heat });
                p.hot(cx - 8.0, 53.0, 16.0, 18.0, Act::Session(i));
            }
        }

        for (act, g, cx, s) in [
            (Act::Prev, '\u{F8AC}', 492.0, 17.0),
            (Act::Toggle, if m.playing { '\u{F8AE}' } else { '\u{F5B0}' }, 548.0, 24.0),
            (Act::Next, '\u{F8AD}', 604.0, 17.0),
        ] {
            let h = p.heat(act);
            if h > 0.0 {
                p.rect(cx - 22.0, 8.0, 44.0, 44.0, 22.0, WHITE, 0.13 * h);
            }
            p.glyph(g, cx, 30.0, s, INK, 1.0);
            p.hot(cx - 26.0, 4.0, 52.0, 52.0, act);
        }

        let pos = m.pos();
        if m.end > 0 {
            let frac = self.data.seeking.unwrap_or(pos as f32 / m.end as f32);
            if m.seek {
                p.slider(x, 80.0, BODY_W - x, frac, Act::Seek);
            } else {
                p.rect(x, 77.5, BODY_W - x, 5.0, 2.5, WHITE, 0.2);
                p.rect(x, 77.5, (BODY_W - x) * frac.clamp(0.0, 1.0), 5.0, 2.5, accent(), 1.0);
            }
            let shown = self.data.seeking.map_or(pos, |f| (f * m.end as f32) as i64);
            p.text(&time_text(shown), x, 99.0, 11.5, MUTE, 80.0);
            p.right(&time_text(m.end), BODY_W, 99.0, 11.5, MUTE, 80.0);
        }
        if let Some((v, mute)) = self.data.volume {
            let g = if mute { '\u{E74F}' } else { '\u{E767}' };
            // Süre yazılarının arasında, çubuğun ortasında durur.
            let vx = (x + BODY_W) / 2.0 - 92.0;
            p.glyph(g, vx, 104.0, 14.0, INK, 0.7 + 0.3 * p.heat(Act::Mute));
            p.hot(vx - 14.0, 92.0, 28.0, 26.0, Act::Mute);
            p.slider(vx + 22.0, 104.0, 160.0, if mute { 0.0 } else { v / 100.0 }, Act::Volume);
        }

        // Sözler
        let mid = BODY_W / 2.0;
        if !self.set.lyrics {
            p.chip(t!("Şarkı sözlerini göster", "Show lyrics"), mid - 90.0, 158.0, 180.0, 30.0, Act::Lyrics, false);
        } else if self.data.lyrics_state == State::Waiting {
            p.center(t!("Sözler aranıyor…", "Looking for lyrics…"), mid, 172.0, 13.0, false, MUTE, 1.0, 400.0);
        } else if self.data.lyrics_state == State::Failed {
            p.center(t!("Söz sitesine ulaşılamadı", "Could not reach the lyrics site"), mid, 150.0, 13.0, false, MUTE, 1.0, 400.0);
            p.chip(t!("Yeniden dene", "Try again"), mid - 60.0, 168.0, 120.0, 28.0, Act::Lyrics, false);
        } else if self.data.lyrics.is_empty() {
            p.center(t!("Bu şarkının sözü bulunamadı", "No lyrics found for this song"), mid, 172.0, 13.0, false, MUTE, 1.0, 400.0);
        } else {
            let i = self.data.lyrics.partition_point(|l| l.0 <= pos + 150);
            let line = |i: usize| self.data.lyrics.get(i).map_or("", |l| if l.1.is_empty() { "♪" } else { &l.1 });
            p.center(if i == 0 { "♪" } else { line(i - 1) }, mid, 160.0, 17.0, true, INK, 1.0, BODY_W - 20.0);
            p.center(line(i), mid, 187.0, 13.0, false, MUTE, 1.0, BODY_W - 20.0);
            if self.data.lyrics_state == State::Near {
                p.center(t!("Başka bir kaydın sözleri, zamanı kayabilir", "Lyrics from another recording, timing may drift"), mid, 134.0, 11.0, false, MUTE, 0.8, 400.0);
            }
        }
    }

    // ---- yapay zekâ ----

    /// Aynı adla kurulu bir program varsa web sitesi yerine o kullanılır.
    fn installed(&self, name: &str) -> Option<usize> {
        let key = fold(name);
        self.index.apps.iter().position(|a| a.key == key)
    }

    pub fn draw_ai(&mut self, p: &mut Pen) {
        let (cw, ch) = (BODY_W / COLS as f32, BODY_H / 2.0);
        for (i, (name, _, color, letter)) in AI.iter().enumerate() {
            let (x, y) = ((i % COLS) as f32 * cw, (i / COLS) as f32 * ch);
            let on = p.heat(Act::Ai(i));
            p.rect(x + 3.0, y + 3.0, cw - 6.0, ch - 6.0, 14.0, WHITE, 0.06 + 0.11 * on);
            p.hot(x, y, cw, ch, Act::Ai(i));
            let (cx, cy, s) = (x + cw / 2.0, y + 40.0, 38.0 + 4.0 * on);
            let app = self.installed(name);
            if let Some(a) = app {
                self.load_icon(a);
            }
            match app.and_then(|a| self.icons.get(&a)) {
                Some(d) => p.image(d, self.index.icon_px, cx - s / 2.0, cy - s / 2.0, s, 1.0, 0.0),
                None => {
                    p.rect(cx - s / 2.0, cy - s / 2.0, s, s, s * 0.28, *color, 1.0);
                    p.center(letter, cx, cy - 0.5, 19.0, true, WHITE, 1.0, 40.0);
                }
            }
            p.center(name, cx, y + 79.0, 11.5, false, INK, 0.9, cw - 12.0);
        }
    }

    // ---- dosya rafı ----

    pub fn add_files(&mut self, files: Vec<String>) {
        for f in files {
            if !self.set.shelf.contains(&f) && self.set.shelf.len() < MAX_SHELF {
                self.set.shelf.push(f);
            }
        }
        self.save_settings();
        self.shelf_icons();
        self.phone_files();
    }

    pub fn shelf_icons(&mut self) {
        self.want_icons(self.set.shelf.clone());
    }

    /// Daha önce istenmemiş dosya simgelerini ister.
    pub fn want_icons(&mut self, files: Vec<String>) {
        for f in files {
            if !f.is_empty() && !self.data.icons.contains_key(&f) {
                self.ask(&format!("simge {f}"));
                self.data.icons.insert(f, Vec::new());
            }
        }
    }

    /// Daha önce istenmemiş küçük resimleri, sayfadaki ölçüsünün ekran pikseliyle ister.
    pub fn want_thumbs(&mut self, ids: Vec<String>, (w, h): (f32, f32)) {
        let px = |v: f32| (v * self.scale).round() as u32;
        let mut line = format!("kucuk {} {}", px(w), px(h));
        let mut any = false;
        for id in ids {
            if !id.is_empty() && !self.data.thumbs.contains_key(&id) {
                line = line + "\t" + &id;
                self.data.thumbs.insert(id, (0, 0, Vec::new()));
                any = true;
            }
        }
        if any {
            self.ask(&line);
        }
    }

    pub fn thumb(&self, p: &mut Pen, id: &str, x: f32, y: f32, (w, h): (f32, f32), r: f32) {
        match self.data.thumbs.get(id).filter(|t| t.0 > 0) {
            Some((n, m, px)) => p.picture(px, (*n, *m), x, y, w, h, r),
            None => {
                p.rect(x, y, w, h, r, WHITE, 0.09);
                p.glyph('\u{E8B9}', x + w / 2.0, y + h / 2.0, 18.0, MUTE, 0.6);
            }
        }
    }

    #[cfg(feature = "dev")]
    pub fn sample_thumb(&mut self, id: &str, (w, h): (f32, f32), tint: u8) {
        let (n, m) = (w as usize, h as usize);
        let px = (0..n * m).flat_map(|i| [(i / n) as u8 + 90, 60 + tint * 12, (i % n) as u8 / 2 + tint * 14, 255]).collect();
        self.data.thumbs.insert(id.into(), (n, m, px));
    }

    /// Dosyanın simgesi; henüz gelmediyse yerine sade bir işaret.
    pub fn file_icon(&self, p: &mut Pen, path: &str, x: f32, y: f32, size: f32) {
        match self.data.icons.get(path).filter(|d| !d.is_empty()) {
            Some(d) => p.image(d, ICON_PX, x, y, size, 1.0, 0.0),
            None => p.glyph('\u{E7C3}', x + size / 2.0, y + size / 2.0, size * 0.72, MUTE, 0.8),
        }
    }

    /// Sürüklenecek dosyalar; `i` eksi ise raftakilerin hepsi.
    pub fn shelf_pick(&self, i: isize) -> Vec<String> {
        match usize::try_from(i) {
            Ok(i) => self.set.shelf.get(i).cloned().into_iter().collect(),
            Err(_) => self.set.shelf.clone(),
        }
    }

    /// Taşınan dosya eski yerinde kalmadığı için raftan düşer; kopyalanan durur.
    pub fn shelf_dragged(&mut self, files: &[String]) {
        if self.set.shelf_moves {
            self.set.shelf.retain(|f| !files.contains(f) || Path::new(f).exists());
            self.save_settings();
            self.wake();
        }
    }

    pub fn draw_shelf(&mut self, p: &mut Pen) {
        let (n, fresh) = (self.set.shelf.len(), self.fresh.show);
        let phone = self.phone.show && !fresh;
        p.chip(&if n > 0 { tf!("Raf ({n})", "Shelf ({n})") } else { t!("Raf", "Shelf").into() }, 0.0, 1.0, 66.0, 26.0, Act::FreshShow(false), !fresh && !phone);
        p.chip(t!("Son inenler", "Downloads"), 70.0, 1.0, 88.0, 26.0, Act::FreshShow(true), fresh);
        p.chip(t!("Telefon", "Phone"), 162.0, 1.0, 68.0, 26.0, Act::PhoneShow, phone);
        if phone {
            return self.draw_phone(p);
        }
        if fresh {
            return self.draw_fresh(p);
        }
        if n == 0 {
            p.rect(0.0, 36.0, BODY_W, BODY_H - 36.0, 18.0, WHITE, 0.05);
            p.glyph('\u{E8B7}', BODY_W / 2.0, 92.0, 32.0, MUTE, 0.8);
            p.center(t!("Dosyaları buraya sürükle", "Drag files here"), BODY_W / 2.0, 132.0, 14.0, true, INK, 1.0, 400.0);
            p.center(t!("Başka klasöre geçince buradan sürükleyip bırakırsın", "Go to another folder, then drag them out from here"), BODY_W / 2.0, 153.0, 12.0, false, MUTE, 1.0, 400.0);
            return;
        }
        let m = self.set.shelf_moves;
        p.chip(t!("Kopyala", "Copy"), 258.0, 1.0, 68.0, 26.0, Act::ShelfCopy, !m);
        p.chip(t!("Taşı", "Move"), 330.0, 1.0, 50.0, 26.0, Act::ShelfMove, m);
        p.chip(t!("Dönüştür", "Convert"), 408.0, 1.0, 74.0, 26.0, Act::ConvertShelf, false);
        p.chip(t!("Hepsini sürükle", "Drag all"), 486.0, 1.0, 104.0, 26.0, Act::ShelfAll, false);
        p.chip(t!("Boşalt", "Empty"), 594.0, 1.0, 58.0, 26.0, Act::ShelfClear, false);
        let (cw, ch, top) = (BODY_W / COLS as f32, 84.0, 36.0);
        let old = p.clip(0.0, top, BODY_W, BODY_H - top);
        let first = self.scroll.floor().max(0.0) as usize * COLS;
        for i in first..(first + 3 * COLS).min(n) {
            let f = &self.set.shelf[i];
            let (x, y) = ((i % COLS) as f32 * cw, top + ((i / COLS) as f32 - self.scroll) * ch);
            let on = p.heat(Act::Shelf(i)).max(p.heat(Act::ShelfDrop(i)));
            p.rect(x + 3.0, y + 2.0, cw - 6.0, ch - 4.0, 13.0, WHITE, 0.06 + 0.11 * on);
            p.hot(x, y, cw, ch, Act::Shelf(i));
            let cx = x + cw / 2.0;
            match self.data.icons.get(f).filter(|d| !d.is_empty()) {
                Some(d) => p.image(d, ICON_PX, cx - 18.0, y + 13.0, 36.0, 1.0, 0.0),
                None => p.glyph('\u{E8A5}', cx, y + 31.0, 28.0, MUTE, 1.0),
            }
            p.center(file_name(f), cx, y + 66.0, 11.0, false, INK, 0.9, cw - 14.0);
            if on > 0.0 {
                p.rect(x + cw - 24.0, y + 5.0, 18.0, 18.0, 9.0, (70, 70, 76), on);
                p.glyph('\u{E711}', x + cw - 15.0, y + 14.0, 8.0, INK, on);
                p.hot(x + cw - 26.0, y + 3.0, 23.0, 23.0, Act::ShelfDrop(i));
            }
        }
        p.c.clip = old;
    }

    // ---- eylemler ----

    pub fn slider_moved(&mut self, act: Act, f: f32, done: bool) {
        // Sürüklerken saniyede en çok 25 komut gider, bırakınca son değer kesin yazılır.
        let due = done || self.data.sent.is_none_or(|t| t.elapsed() > Duration::from_millis(40));
        if due {
            self.data.sent = Some(Instant::now());
        }
        match act {
            Act::Volume => {
                let v = (f * 100.0).round();
                let was_mute = self.data.volume.is_some_and(|x| x.1);
                self.data.volume = Some((v, false));
                if was_mute {
                    self.ask("sessiz 0");
                }
                if due {
                    self.ask(&format!("ses {v}"));
                }
            }
            Act::Bright => {
                let v = (f * 100.0).round();
                self.data.bright = Some(v);
                if due {
                    self.ask(&format!("parlak {v}"));
                }
            }
            Act::AppVol(i) => self.app_volume(i, f, due),
            Act::Seek => {
                self.data.seeking = (!done).then_some(f);
                if done {
                    if let Some(m) = &mut self.data.media {
                        let pos = (f * m.end as f32) as i64;
                        m.mark = if m.playing { clock_ms() - pos } else { pos };
                        self.ask(&format!("sar {pos}"));
                    }
                }
            }
            _ => {}
        }
    }

    pub fn page_act(&mut self, a: Act) {
        let opening = |text: &str, glyph: char| Live { icon: None, glyph, text: text.into(), note: t!("Açılıyor", "Opening").into(), ..Default::default() };
        match a {
            Act::City => {
                if self.data.edit.is_none() {
                    self.data.edit = Some(String::new());
                }
                self.focus();
            }
            Act::Drive(i) => {
                if let Some(d) = self.data.drives.get(i).cloned() {
                    self.launch("git", &d.0, opening(&format!("Disk {}", &d.0[..1]), '\u{EDA2}'));
                }
            }
            Act::Timer(i) => self.start_timer(Some(Duration::from_secs(TIMERS[i].0 * 60))),
            Act::TimerStop => self.start_timer(None),
            Act::CountAdd | Act::CountNext | Act::CountDrop => self.count_act(a),
            Act::Toggle => {
                if let Some(m) = &mut self.data.media {
                    m.mark = clock_ms() - m.mark;
                    m.playing = !m.playing;
                }
                self.ask("oynat");
            }
            Act::Next => self.ask("sonraki"),
            Act::Prev => self.ask("onceki"),
            Act::Mute => {
                if let Some((v, m)) = self.data.volume {
                    self.data.volume = Some((v, !m));
                    self.ask(if m { "sessiz 0" } else { "sessiz 1" });
                }
            }
            Act::Lyrics => {
                self.set_lyrics(true);
                self.save_settings();
            }
            Act::Ai(i) => {
                let (name, url, ..) = AI[i];
                match self.installed(name) {
                    Some(app) => self.start_app(app, "ac"),
                    None => self.launch("git", url, opening(name, '\u{E99A}')),
                }
            }
            Act::Shelf(i) => {
                if let Some(f) = self.set.shelf.get(i).cloned() {
                    self.launch("git", &f, opening(file_name(&f), '\u{E8A5}'));
                }
            }
            Act::ShelfDrop(i) => {
                if i < self.set.shelf.len() {
                    self.set.shelf.remove(i);
                    self.save_settings();
                    self.phone_files();
                }
            }
            Act::ShelfClear => {
                self.set.shelf.clear();
                self.scroll_to = 0.0;
                self.save_settings();
                self.phone_files();
            }
            Act::ShelfCopy | Act::ShelfMove => {
                self.set.shelf_moves = a == Act::ShelfMove;
                self.save_settings();
            }
            Act::Day(_) | Act::Month(_) | Act::RemindDrop(_) | Act::Join(_) | Act::CalLink => self.calendar_act(a),
            Act::Toast(_) | Act::ToastClear | Act::ToastCenter => self.toasts_act(a),
            Act::Convert(_) | Act::ConvertStop | Act::ConvertClear | Act::ConvertShow | Act::ConvertShelf => self.tools_act(a),
            Act::Shot(_) | Act::ShotNew | Act::ShotFolder => self.tools_act(a),
            Act::PhoneShow | Act::PhoneOff | Act::PhoneWall | Act::PhoneText => self.phone_act(a),
            Act::ClaudeYes | Act::ClaudeNo | Act::ClaudeSkip => self.claude_act(a),
            Act::Fresh(_) | Act::FreshShow(_) | Act::FreshFolder => self.fresh_act(a),
            Act::OffMode(_) | Act::Off(_) | Act::OffMore | Act::OffStop | Act::PickText | Act::PickColor | Act::Film | Act::FilmSound | Act::FilmMic | Act::NetTest => self.kit_act(a),
            Act::WallSection(_) | Act::Wall(_) | Act::WallUndo | Act::WallDaily => self.walls_act(a),
            Act::Clip(_) | Act::ClipPin(_) | Act::ClipDrop(_) | Act::ClipClear => self.clips_act(a),
            Act::Quick(_) | Act::Mixer | Act::MixBack | Act::Output(_) | Act::AppMute(_) => self.panel_act(a),
            Act::Session(i) => self.ask(&format!("oturum {i}")),
            Act::OptBack | Act::OptSection(_) | Act::Opt(_) | Act::Color(_) | Act::TabShow(_) | Act::Quiet(_) | Act::QuietTo(_) | Act::Rescan | Act::Unhide | Act::Update | Act::Hotkey | Act::Screen | Act::Lang | Act::Quit => self.options_act(a),
            Act::Sort(_) | Act::Row(_) | Act::End(_) => self.tasks_act(a),
            Act::UsageDay(_) | Act::UsageWeek | Act::UsageClear | Act::UsageOn => self.usage_act(a),
            Act::Todo(_) | Act::TodoDrop(_) | Act::DoneShow | Act::DoneClear => self.notes_act(a),
            // Bunları ui.rs kendi görür. Joker kol yok: yeni düğme unutulursa derleyici söyler.
            Act::Tab(_) | Act::Seek | Act::Volume | Act::Bright | Act::Field | Act::Clear | Act::Tile(_) | Act::ShelfAll | Act::AppVol(_) | Act::Gear | Act::Line | Act::Upcoming | Act::Note | Act::Later | Act::Other | Act::Got => {}
        }
    }

    /// Geliştirme: sayfa görüntüleri için uydurma veri.
    #[cfg(feature = "dev")]
    pub fn lyrics_state(&self) -> String {
        format!("{:?} {} satir, kapali ada: {}", self.data.lyrics_state, self.data.lyrics.len(), self.playing.line.chars().count())
    }

    #[cfg(feature = "dev")]
    pub fn sample_lyrics(&mut self, near: bool) {
        self.data.lyrics_state = if near { State::Near } else { State::Failed };
        if !near {
            self.data.lyrics.clear();
        }
    }

    #[cfg(feature = "dev")]
    pub fn sample_data(&mut self) {
        self.set = crate::store::Settings::default();
        self.set.lyrics = true;
        self.set.city = Some(City { name: "Lizbon".into(), lat: "38.72".into(), lon: "-9.13".into() });
        self.set.shelf = ["Rapor.docx", "Tatil fotoğrafı.jpg", "Bütçe 2026.xlsx", "Sunum son hali.pptx"].map(|f| format!("C:\\Belgeler\\{f}")).to_vec();
        let g = 1u64 << 30;
        let art: Vec<u8> = (0..ART_PX * ART_PX).flat_map(|i| [200 - (i / ART_PX) as u8 / 2, 90, 60 + (i % ART_PX) as u8 / 2, 255]).collect();
        let day = |c, h: &str, l: &str| (c, h.to_string(), l.to_string());
        self.data.weather = Some(Weather {
            temp: "17".into(),
            feels: "16".into(),
            code: 2,
            day: true,
            days: vec![day(2, "17", "9"), day(61, "15", "10"), day(95, "13", "8"), day(0, "18", "9")],
            at: Instant::now(),
        });
        self.data.drives = vec![("C:\\".into(), 182 * g, 930 * g), ("D:\\".into(), 60 * g, 1862 * g), ("E:\\".into(), 1430 * g, 1862 * g)];
        self.data.media = Some(Media { title: "Tepelerde Akşam".into(), artist: "Örnek Sanatçı".into(), playing: true, mark: clock_ms() - 84_000, end: 252_000, seek: true, count: 3, which: 1 });
        self.data.media_known = true;
        self.data.art = art;
        self.data.lyrics_state = State::Exact;
        self.data.lyrics = vec![(80_000, "Işıklar yanıyor aşağıda".into()), (90_000, "Birer birer".into())];
        self.data.volume = Some((62.0, false));
        self.data.bright = Some(80.0);
        self.data.radio = Some((1, 0));
        self.sample_agenda();
        self.sample_notes();
        self.sample_tasks();
        self.sample_usage();
        self.sample_toasts();
        self.sample_tools();
        self.sample_walls();
        self.sample_clips();
        self.sample_panel();
    }
}
