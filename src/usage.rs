//! Ekran süresi: hangi program ne kadar önde kaldı.
//!
//! Pencere değiştikçe ve dakikada bir (saat zaten yenilenirken) toplanır; hiçbir şeyi yoklamaz.
//! Kayıt yalnızca bu bilgisayarda, `ekran-suresi.txt` dosyasında durur.

use crate::launch::path_of;
use crate::pen::*;
use crate::store::{data_dir, replace};
use crate::time::*;
use crate::ui::{Ui, BODY_H, BODY_W};
use std::fs;
use windows::core::BOOL;
use windows::Win32::Foundation::*;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::WindowsProgramming::QueryUnbiasedInterruptTime;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct Spent {
    day: i64,
    secs: u32,
    path: String,
}

#[derive(Default)]
pub struct Usage {
    list: Vec<Spent>,
    /// Şu an önde olan program.
    now: Option<String>,
    /// Son toplama anı (uyku sayılmaz, saniye).
    mark: u64,
    /// Kaydedilmemiş saniye.
    fresh: u32,
    /// Seçili gün; `None` ise son yedi gün.
    pub day: Option<i64>,
    /// "Kaydı sil"e bir kez basıldı.
    sure: bool,
}

const KEEP: i64 = 31;
/// Bu kadar saniye fareye ve klavyeye dokunulmazsa sayılmaz.
const IDLE: u32 = 300;
pub const USAGE_ROWS: f32 = 5.0;

fn path() -> std::path::PathBuf {
    data_dir().join("ekran-suresi.txt")
}

pub fn awake() -> u64 {
    let mut t = 0;
    unsafe {
        let _ = QueryUnbiasedInterruptTime(&mut t);
    }
    t / 10_000_000
}

fn idle() -> u32 {
    let mut i = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe {
        let _ = GetLastInputInfo(&mut i);
        GetTickCount().wrapping_sub(i.dwTime) / 1000
    }
}

pub fn file_of(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}

/// Mağaza uygulamalarının penceresi başka bir sürece aittir; gerçek program içindeki penceredir.
unsafe fn front_path(own: HWND) -> Option<String> {
    let w = GetForegroundWindow();
    if w.is_invalid() || w == own {
        return None;
    }
    let mut class = [0u16; 32];
    let n = GetClassNameW(w, &mut class) as usize;
    if matches!(String::from_utf16_lossy(&class[..n]).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") {
        return None;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(w, Some(&mut pid));
    let path = path_of(pid);
    let name = file_of(&path).to_lowercase();
    if name == "applicationframehost.exe" {
        struct Find(u32, u32);
        unsafe extern "system" fn look(w: HWND, l: LPARAM) -> BOOL {
            let f = &mut *(l.0 as *mut Find);
            let mut pid = 0;
            GetWindowThreadProcessId(w, Some(&mut pid));
            if pid != f.0 {
                f.1 = pid;
            }
            (pid == f.0).into()
        }
        let mut f = Find(pid, 0);
        let _ = EnumChildWindows(Some(w), Some(look), LPARAM(&mut f as *mut Find as isize));
        return (f.1 != 0).then(|| path_of(f.1));
    }
    const SHELL: [&str; 8] =
        ["control-wheel.exe", "lockapp.exe", "logonui.exe", "searchhost.exe", "startmenuexperiencehost.exe", "shellexperiencehost.exe", "shellhost.exe", "control wheel.exe"];
    (!path.is_empty() && !SHELL.contains(&name.as_str())).then_some(path)
}

impl Usage {
    pub fn load(today: i64) -> Usage {
        let text = fs::read_to_string(path()).unwrap_or_default();
        let list = text
            .lines()
            .filter_map(|l| {
                let v: Vec<&str> = l.splitn(3, '\t').collect();
                let [day, secs, path] = v[..] else { return None };
                Some(Spent { day: day.parse().ok()?, secs: secs.parse().ok()?, path: path.into() })
            })
            .filter(|s| s.day > today - KEEP)
            .collect();
        Usage { list, mark: awake(), ..Default::default() }
    }

    pub fn save(&mut self) {
        if std::mem::take(&mut self.fresh) > 0 {
            replace(path(), &self.list.iter().map(|s| format!("{}\t{}\t{}\r\n", s.day, s.secs, s.path)).collect::<String>());
        }
    }

    fn add(&mut self, day: i64, path: &str, secs: u32) {
        let file = file_of(path);
        self.fresh += secs;
        match self.list.iter_mut().find(|s| s.day == day && file_of(&s.path).eq_ignore_ascii_case(file)) {
            Some(s) => {
                s.secs += secs;
                // Güncellenen programın klasörü değişebilir; simge için son yeri tutulur.
                if s.path != path {
                    s.path = path.into();
                }
            }
            None => self.list.push(Spent { day, secs, path: path.into() }),
        }
    }

    fn total(&self, day: i64) -> u32 {
        self.list.iter().filter(|s| s.day == day).map(|s| s.secs).sum()
    }

    /// Seçili günün ya da son yedi günün programları, çok kullanılandan aza.
    fn rows(&self, today: i64) -> Vec<(String, u32)> {
        let mut v: Vec<(String, u32)> = Vec::new();
        for s in self.list.iter().filter(|s| self.day.map_or(s.day > today - 7, |d| s.day == d)) {
            match v.iter_mut().find(|r| file_of(&r.0).eq_ignore_ascii_case(file_of(&s.path))) {
                Some(r) => r.1 += s.secs,
                None => v.push((s.path.clone(), s.secs)),
            }
        }
        v.retain(|r| r.1 >= 60);
        v.sort_by_key(|r| std::cmp::Reverse(r.1));
        v
    }

    pub fn count(&self) -> usize {
        self.rows(today()).len()
    }
}

pub fn long(secs: u32) -> String {
    match (secs / 3600, secs / 60 % 60) {
        (0, m) => tf!("{m} dk", "{m} min"),
        (h, 0) => tf!("{h} sa", "{h} h"),
        (h, m) => tf!("{h} sa {m} dk", "{h} h {m} min"),
    }
}

impl Ui {
    /// Öndeki programın süresini işler. Pencere değişince ve dakikada bir çağrılır.
    pub fn count_usage(&mut self) {
        if !self.set.usage {
            return;
        }
        let u = &mut self.usage;
        let t = awake();
        let secs = t.saturating_sub(u.mark).min(24 * 3600) as u32;
        u.mark = t;
        if let Some(p) = u.now.take() {
            // Oyun kolu ve video fareye dokunmadan da sürer; tam ekranda boşta sayılmaz.
            if secs > 0 && (self.full || idle() < IDLE) {
                u.add(today(), &p, secs);
            }
        }
        u.now = unsafe { front_path(self.hwnd) };
        if u.fresh > 600 {
            u.save();
        }
    }

    pub fn save_usage(&mut self) {
        self.count_usage();
        self.usage.save();
    }

    pub fn enter_usage(&mut self) {
        self.count_usage();
        self.usage.save();
        self.usage.day = Some(today());
        self.usage_icons();
    }

    pub fn usage_icons(&mut self) {
        let first = self.scroll_to.max(0.0) as usize;
        let need: Vec<String> = self.usage.rows(today()).into_iter().skip(first).take(8).map(|r| r.0).collect();
        for f in &need {
            if !self.data.titles.contains_key(f) {
                self.data.titles.insert(f.clone(), String::new());
                self.ask(&format!("ad {f}"));
            }
        }
        self.want_icons(need);
    }

    /// Programın görünen adı: önce kendi listemizdeki, sonra dosyasındaki.
    fn title(&self, path: &str) -> String {
        if let Some(a) = self.index.apps.iter().find(|a| a.target.eq_ignore_ascii_case(path)) {
            return a.name.clone();
        }
        let known = self.data.titles.get(path).filter(|t| !t.is_empty());
        known.cloned().unwrap_or_else(|| file_of(path).trim_end_matches(".exe").to_string())
    }

    pub fn draw_usage(&mut self, p: &mut Pen) {
        let (u, today, w) = (&self.usage, today(), 262.0);
        // Son yedi gün
        p.card(0.0, 0.0, w, BODY_H, None);
        let sum = u.day.map_or_else(|| (0..7).map(|i| u.total(today - i)).sum(), |d| u.total(d));
        p.text(&u.day.map_or(t!("Son 7 gün", "Last 7 days").into(), |d| day_name(d, today)), 16.0, 21.0, 12.5, MUTE, 150.0);
        p.bold(&long(sum), 16.0, 47.0, 24.0, INK, w - 30.0);
        let most = (0..7).map(|i| u.total(today - i)).max().unwrap_or(0).max(3600);
        let (base, tall, bw) = (174.0, 92.0, 20.0);
        let step = (w - 32.0) / 7.0;
        p.rect(16.0, base, w - 32.0, 1.0, 0.5, WHITE, 0.16);
        for i in 0..7 {
            let d = today - 6 + i as i64;
            let (cx, secs, act) = (16.0 + (i as f32 + 0.5) * step, u.total(d), Act::UsageDay(d));
            let (on, heat) = (u.day == Some(d) || u.day.is_none(), p.heat(act));
            let h = tall * secs as f32 / most as f32;
            if h >= 1.0 {
                // Üst uçları yuvarlak, taban çizgisine oturan çubuk.
                let old = p.clip(0.0, 0.0, w, base);
                p.rect(cx - bw / 2.0, base - h, bw, h + 6.0, 4.0, if on { accent() } else { WHITE }, if on { 0.85 + 0.15 * heat } else { 0.22 + 0.16 * heat });
                p.c.clip = old;
            }
            if heat > 0.0 && secs > 0 {
                p.center(&long(secs), cx.clamp(44.0, w - 44.0), base - h - 10.0, 11.0, true, INK, heat, 90.0);
            }
            p.center(short_word(weekday(d)), cx, 188.0, 11.0, u.day == Some(d), if on { INK } else { MUTE }, 1.0, step);
            p.hot(cx - step / 2.0, 66.0, step, BODY_H - 66.0, act);
        }

        // Programlar
        let (x, w) = (w + 12.0, BODY_W - w - 12.0);
        if !self.set.usage {
            p.center(t!("Ekran süresi sayılmıyor", "Screen time is not counted"), x + w / 2.0, 84.0, 13.5, false, MUTE, 1.0, w);
            p.chip(t!("Saymaya başla", "Start counting"), x + w / 2.0 - 60.0, 104.0, 120.0, 28.0, Act::UsageOn, true);
            return;
        }
        p.bold(t!("Programlar", "Apps"), x + 4.0, 13.0, 13.5, INK, 120.0);
        p.chip(t!("7 gün", "7 days"), BODY_W - 182.0, 0.0, 64.0, 26.0, Act::UsageWeek, u.day.is_none());
        p.chip(if u.sure { t!("Emin misin?", "Sure?") } else { t!("Kaydı sil", "Clear") }, BODY_W - 114.0, 0.0, 84.0, 26.0, Act::UsageClear, u.sure);
        p.rect(BODY_W - 26.0, 0.0, 26.0, 26.0, 13.0, WHITE, 0.09 + 0.1 * p.heat(Act::UsageOn));
        p.glyph('\u{E769}', BODY_W - 13.0, 13.0, 11.0, INK, 1.0);
        p.hot(BODY_W - 28.0, 0.0, 28.0, 28.0, Act::UsageOn);
        let rows = u.rows(today);
        if rows.is_empty() {
            p.center(t!("Bu gün için kayıt yok", "Nothing recorded on this day"), x + w / 2.0, 110.0, 13.0, false, MUTE, 1.0, w);
        }
        let longest = rows.first().map_or(1, |r| r.1) as f32;
        let (rh, top) = (33.5, 36.0);
        let old = p.clip(x, top, w, BODY_H - top);
        let first = self.scroll.floor().max(0.0) as usize;
        for (i, (path, secs)) in rows.iter().enumerate().skip(first).take(USAGE_ROWS as usize + 2) {
            let y = top + (i as f32 - self.scroll) * rh;
            self.file_icon(p, path, x + 4.0, y + 5.0, 22.0);
            let tw = p.right(&long(*secs), BODY_W - 2.0, y + 11.0, 12.0, MUTE, 100.0);
            p.text(&self.title(path), x + 36.0, y + 11.0, 12.5, INK, w - 50.0 - tw);
            p.rect(x + 36.0, y + 23.0, w - 38.0, 4.0, 2.0, WHITE, 0.12);
            p.rect(x + 36.0, y + 23.0, ((w - 38.0) * *secs as f32 / longest).max(4.0), 4.0, 2.0, accent(), 1.0);
        }
        p.c.clip = old;
    }

    pub fn usage_act(&mut self, a: Act) {
        let sure = std::mem::take(&mut self.usage.sure);
        match a {
            Act::UsageClear if !sure => self.usage.sure = true,
            Act::UsageDay(d) => self.usage.day = Some(d),
            Act::UsageWeek => self.usage.day = if self.usage.day.is_none() { Some(today()) } else { None },
            Act::UsageClear => {
                self.usage = Usage { mark: awake(), day: Some(today()), ..Default::default() };
                let _ = fs::remove_file(path());
            }
            Act::UsageOn => {
                self.set.usage ^= true;
                self.usage.now = None;
                self.usage.mark = awake();
                self.save_settings();
                self.count_usage();
            }
            _ => {}
        }
        self.scroll_to = 0.0;
        self.usage_icons();
    }

    #[cfg(feature = "dev")]
    pub fn sample_usage(&mut self) {
        let t = today();
        self.usage = Usage { day: Some(t), ..Default::default() };
        for i in 0..7 {
            for (n, m) in [("Tarayıcı.exe", 130), ("Oyun.exe", 95), ("Sohbet.exe", 42), ("Müzik.exe", 12)] {
                self.usage.add(t - i, &format!("C:\\{n}"), (m * 60 * (3 + (i * 5 % 7)) / 6) as u32);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sureler_toplanir_ve_klasoru_degisen_program_bolunmez() {
        let t = today();
        let mut u = Usage::default();
        u.add(t, "C:\\A\\app-1.0\\Discord.exe", 100);
        u.add(t, "C:\\A\\app-1.1\\Discord.exe", 50);
        u.add(t - 3, "C:\\A\\discord.exe", 600);
        u.add(t - 3, "C:\\kisa.exe", 20);
        u.day = Some(t);
        assert_eq!(u.rows(t), [("C:\\A\\app-1.1\\Discord.exe".to_string(), 150)]);
        u.day = None;
        assert_eq!(u.rows(t).iter().map(|r| r.1).collect::<Vec<_>>(), [750]);
        assert_eq!((u.total(t), u.total(t - 3)), (150, 620));
        assert_eq!((long(59 * 60), long(7200), long(7500)), ("59 dk".into(), "2 sa".into(), "2 sa 5 dk".into()));
    }
}
