//! Takvim sayfası, anımsatıcılar ve bağlı takvimlerin etkinlikleri.
//!
//! Anımsatıcılar `takvim.txt` dosyasında durur. Beklerken yalnızca bir Windows zamanlayıcısı kuruludur.

use crate::pen::*;
use crate::store::{data_dir, replace};
use crate::time::*;
use crate::ui::{Live, Ui, BODY_H, BODY_W, T_DUE};
use std::fs;

pub struct Reminder {
    pub at: i64,
    pub every: Every,
    /// Ayın kaçında kurulduğu.
    dom: i64,
    pub done: bool,
    pub title: String,
}

/// Bağlı takvimden gelen etkinlik.
pub struct Event {
    pub at: i64,
    pub end: i64,
    pub whole_day: bool,
    pub title: String,
}

#[derive(Default)]
pub struct Agenda {
    pub list: Vec<Reminder>,
    pub events: Vec<Event>,
    /// Seçili gün.
    pub day: i64,
    month: (i64, i64),
    /// Etkinlik uyarılarında en son bakılan zaman.
    seen: i64,
    /// Kutuya takvim bağlantısı yazılıyor.
    pub linking: bool,
    pub note: String,
}

/// Etkinlikten kaç saniye önce haber verilir.
const AHEAD: i64 = 600;
const KEEP: i64 = 30 * DAY;

fn path() -> std::path::PathBuf {
    data_dir().join("takvim.txt")
}

pub fn events_path() -> std::path::PathBuf {
    data_dir().join("etkinlikler.txt")
}

fn parse(text: &str) -> Vec<Reminder> {
    text.lines()
        .filter_map(|l| {
            let v: Vec<&str> = l.splitn(5, '\t').collect();
            let [at, every, dom, done, title] = v[..] else { return None };
            Some(Reminder { at: at.parse().ok()?, every: Every::from_tag(every), dom: dom.parse().ok()?, done: done == "1", title: title.into() })
        })
        .collect()
}

fn format(list: &[Reminder]) -> String {
    list.iter().map(|r| format!("{}\t{}\t{}\t{}\t{}\r\n", r.at, r.every.tag(), r.dom, r.done as u8, r.title)).collect()
}

pub fn parse_events(text: &str) -> Vec<Event> {
    text.lines()
        .filter_map(|l| {
            let v: Vec<&str> = l.splitn(4, '\t').collect();
            let [at, end, whole, title] = v[..] else { return None };
            Some(Event { at: at.parse().ok()?, end: end.parse().ok()?, whole_day: whole == "1", title: title.into() })
        })
        .collect()
}

impl Agenda {
    pub fn load(now: i64) -> Agenda {
        let mut a = Agenda { seen: now, ..Default::default() };
        a.list = fs::read_to_string(path()).map(|t| parse(&t)).unwrap_or_default();
        a.list.retain(|r| !r.done || r.at > now - KEEP);
        a.events = fs::read_to_string(events_path()).map(|t| parse_events(&t)).unwrap_or_default();
        a
    }

    fn save(&self) {
        replace(path(), &format(&self.list));
    }

    pub fn show(&mut self, day: i64) {
        let (y, m, _) = civil(day);
        self.day = day;
        self.month = (y, m);
    }

    /// Yazıdan anımsatıcı kurar; zaman anlaşılmazsa `None`.
    fn add(&mut self, text: &str, now: i64) -> Option<i64> {
        let (at, title, every) = when(text, self.day, now)?;
        self.list.push(Reminder { at, every, dom: civil(at.div_euclid(DAY)).2, done: false, title: title.replace(['\t', '\n', '\r'], " ") });
        self.list.sort_by_key(|r| r.at);
        self.save();
        Some(at)
    }

    /// Uyarıyı `secs` saniye sonraya erteler.
    pub fn again(&mut self, title: &str, now: i64, secs: i64) {
        // Tek seferlik anımsatıcı ileri alınır; yinelenen ve bağlı takvimden gelen için yenisi kurulur.
        match self.list.iter_mut().rev().find(|r| r.done && r.title == title) {
            Some(r) => (r.at, r.done) = (now + secs, false),
            None => self.list.push(Reminder { at: now + secs, every: Every::Once, dom: civil(now.div_euclid(DAY)).2, done: false, title: title.into() }),
        }
        self.list.sort_by_key(|r| r.at);
        self.save();
    }

    /// Zamanı gelenler: başlık, zamanı ve kaçırılmış mı.
    fn due(&mut self, now: i64) -> Vec<(String, i64, bool)> {
        let mut out = Vec::new();
        for r in self.list.iter_mut().filter(|r| !r.done && r.at <= now) {
            out.push((r.title.clone(), r.at, now - r.at > 180));
            if r.every == Every::Once {
                r.done = true;
            } else {
                r.at = r.every.after(r.at, r.dom, now);
            }
        }
        if !out.is_empty() {
            self.list.sort_by_key(|r| r.at);
            self.save();
        }
        for e in self.events.iter().filter(|e| !e.whole_day) {
            let t = e.at - AHEAD;
            if t > self.seen && t <= now && e.at > now {
                out.push((e.title.clone(), e.at, false));
            }
        }
        self.seen = now;
        out
    }

    /// Sıradaki uyarının zamanı.
    fn next(&self, now: i64) -> Option<i64> {
        let own = self.list.iter().filter(|r| !r.done).map(|r| r.at);
        let events = self.events.iter().filter(|e| !e.whole_day && e.at - AHEAD > now).map(|e| e.at - AHEAD);
        own.chain(events).min()
    }

    /// Yakındaki ilk iş; ana sayfada gösterilir.
    pub fn upcoming(&self, now: i64) -> Option<(i64, &str)> {
        let own = self.list.iter().filter(|r| !r.done && r.at >= now).map(|r| (r.at, r.title.as_str()));
        let events = self.events.iter().filter(|e| !e.whole_day && e.at >= now).map(|e| (e.at, e.title.as_str()));
        own.chain(events).min_by_key(|e| e.0)
    }

    fn busy(&self, day: i64) -> bool {
        self.list.iter().any(|r| r.at.div_euclid(DAY) == day) || self.events.iter().any(|e| on_day(e, day))
    }

    /// Günün satırları: saat, başlık, yineleme, bitmiş mi, silinebilir sıra.
    fn rows(&self, day: i64) -> Vec<(String, &str, &'static str, bool, Option<usize>)> {
        let mut v: Vec<(i64, _)> = Vec::new();
        for (i, r) in self.list.iter().enumerate().filter(|(_, r)| r.at.div_euclid(DAY) == day) {
            v.push((r.at, (clock(r.at), r.title.as_str(), r.every.name(), r.done, Some(i))));
        }
        for e in self.events.iter().filter(|e| on_day(e, day)) {
            let when = if e.whole_day || e.at.div_euclid(DAY) < day { "Gün boyu".into() } else { clock(e.at) };
            v.push((if e.whole_day { 0 } else { e.at }, (when, e.title.as_str(), "takvim", false, None)));
        }
        v.sort_by_key(|r| r.0);
        v.into_iter().map(|r| r.1).collect()
    }

    pub fn count(&self) -> usize {
        self.rows(self.day).len()
    }
}

fn on_day(e: &Event, day: i64) -> bool {
    e.at < (day + 1) * DAY && e.end.max(e.at + 1) > day * DAY
}

pub const AGENDA_ROWS: f32 = 4.0;

impl Ui {
    pub fn enter_calendar(&mut self) {
        self.agenda.show(today());
        self.agenda.linking = false;
        self.agenda.note.clear();
        self.refresh_events();
    }

    /// Bağlı takvim varsa yenisini ister.
    pub fn refresh_events(&mut self) {
        if crate::ics::linked() {
            self.ask("takvim");
        }
    }

    /// Zamanı gelenleri haber verir, sonraki için zamanlayıcı kurar.
    pub fn check_due(&mut self) {
        let now = now();
        let due = self.agenda.due(now);
        if !due.is_empty() {
            self.ring();
        }
        for (title, at, missed) in due {
            let note = if missed { format!("{} kaçtı", clock(at)) } else { clock(at) };
            self.alarm(Live { glyph: '\u{EA8F}', text: title.clone(), note, alarm: true, later: Some(Later::Remind(title)), ..Default::default() });
        }
        // Uyku ve saat değişikliği şaşırtmasın diye en geç altı saatte bir yeniden bakılır.
        let wait = self.agenda.next(now).map_or(0, |t| ((t - now).clamp(0, 6 * 3600) * 1000 + 300) as u32);
        self.timer(T_DUE, wait);
    }

    pub fn calendar_entered(&mut self) {
        let text = self.line.text.trim().to_string();
        if text.is_empty() {
            return;
        }
        if self.agenda.linking {
            self.agenda.linking = false;
            self.line.clear();
            self.agenda.note = if crate::ics::link(&text) { "Takvim okunuyor…".into() } else { "Bu bir takvim adresi değil".into() };
            self.refresh_events();
            return;
        }
        match self.agenda.add(&text, now()) {
            Some(at) => {
                self.line.clear();
                self.agenda.note.clear();
                self.agenda.show(at.div_euclid(DAY));
                self.scroll_to = 0.0;
                self.check_due();
            }
            None => self.agenda.note = "Zamanı da yaz: yarın 9:30, cuma, 5 dk sonra".into(),
        }
    }

    pub fn draw_calendar(&mut self, p: &mut Pen) {
        let a = &self.agenda;
        let (y, m) = a.month;
        let today = today();
        // Ay
        let (gw, rh) = (296.0, 25.5);
        let cw = gw / 7.0;
        p.bold(&format!("{} {y}", MONTHS[m as usize - 1]), 6.0, 13.0, 14.0, INK, 160.0);
        if a.day != today || (y, m) != { let c = civil(today); (c.0, c.1) } {
            p.chip("Bugün", gw - 122.0, 1.0, 58.0, 24.0, Act::Month(0), false);
        }
        for (d, g, x) in [(-1, '\u{E76B}', gw - 44.0), (1, '\u{E76C}', gw - 14.0)] {
            p.rect(x - 13.0, 0.0, 26.0, 26.0, 13.0, WHITE, 0.12 * p.heat(Act::Month(d)));
            p.glyph(g, x, 13.0, 11.0, INK, 0.9);
            p.hot(x - 14.0, 0.0, 28.0, 28.0, Act::Month(d));
        }
        for (i, n) in SHORT.iter().enumerate() {
            p.center(n, (i as f32 + 0.5) * cw, 40.0, 11.0, false, MUTE, 1.0, cw);
        }
        let first = days(y, m, 1);
        let start = first - weekday(first) as i64;
        for i in 0..42 {
            let d = start + i;
            let (cx, cy) = (((i % 7) as f32 + 0.5) * cw, 63.0 + (i / 7) as f32 * rh);
            let (_, dm, dd) = civil(d);
            let (on, heat) = (d == a.day, p.heat(Act::Day(d)));
            if d == today {
                p.rect(cx - 12.0, cy - 12.0, 24.0, 24.0, 12.0, accent(), 1.0);
            } else if on {
                p.rect(cx - 12.0, cy - 12.0, 24.0, 24.0, 12.0, WHITE, 0.22);
            } else if heat > 0.0 {
                p.rect(cx - 12.0, cy - 12.0, 24.0, 24.0, 12.0, WHITE, 0.12 * heat);
            }
            let c = if d == today { BLACK } else if dm == m { INK } else { MUTE };
            p.center(&dd.to_string(), cx, cy - 0.5, 12.5, d == today, c, if dm == m { 1.0 } else { 0.45 }, cw);
            if a.busy(d) {
                p.rect(cx - 1.5, cy + 8.0, 3.0, 3.0, 1.5, if d == today { BLACK } else { ORANGE }, 1.0);
            }
            p.hot(cx - cw / 2.0, cy - rh / 2.0, cw, rh, Act::Day(d));
        }

        // Seçili gün
        let (x, w) = (316.0, BODY_W - 316.0);
        let hint = if a.linking { "Takviminin gizli iCal adresini yapıştır" } else { "yarın 9:30 dişçi" };
        p.field(&self.line, hint, x, 0.0, w, 32.0, Act::Line, self.focused);
        let heard = (!a.linking).then(|| when(&self.line.text, a.day, now())).flatten();
        let head = match &heard {
            Some((at, _, e)) => {
                let s = format!("{} {}", day_name(at.div_euclid(DAY), today), clock(*at));
                if *e == Every::Once { s } else { format!("{s}, {}", e.name()) }
            }
            None if !a.note.is_empty() => a.note.clone(),
            None => {
                let (_, m, d) = civil(a.day);
                format!("{d} {} {}", MONTHS[m as usize - 1], DAYS[weekday(a.day)])
            }
        };
        p.bold(&head, x + 6.0, 51.0, 13.0, if heard.is_some() { accent() } else { INK }, w - 130.0);
        let link = if a.linking { "Vazgeç" } else if crate::ics::linked() { "Bağlantıyı kaldır" } else { "Takvim bağla" };
        p.chip(link, BODY_W - 118.0, 39.0, 118.0, 24.0, Act::CalLink, false);

        let (rh, top) = (33.0, 70.0);
        let rows = a.rows(a.day);
        if rows.is_empty() {
            p.center("Bu gün için bir şey yok", x + w / 2.0, 122.0, 13.0, false, MUTE, 1.0, w);
        }
        let old = p.clip(x, top, w, BODY_H - top);
        let first = self.scroll.floor().max(0.0) as usize;
        for (i, (at, title, every, done, own)) in rows.iter().enumerate().skip(first).take(AGENDA_ROWS as usize + 2) {
            let y = top + (i as f32 - self.scroll) * rh;
            let heat = own.map_or(0.0, |i| p.heat(Act::RemindDrop(i)));
            p.rect(x, y + 1.5, w, rh - 3.0, 10.0, WHITE, 0.06 + 0.06 * heat);
            p.rect(x + 10.0, y + 9.0, 3.0, rh - 18.0, 1.5, if own.is_some() { ORANGE } else { accent() }, if *done { 0.35 } else { 1.0 });
            let c = if *done { MUTE } else { INK };
            let tw = p.bold(at, x + 21.0, y + rh / 2.0 - 0.5, 12.5, c, 70.0);
            let cut = if own.is_some() { 34.0 } else { 14.0 };
            let ew = p.right(every, x + w - cut, y + rh / 2.0 - 0.5, 11.0, MUTE, 80.0);
            p.text(title, x + 29.0 + tw, y + rh / 2.0 - 0.5, 12.5, c, w - 45.0 - tw - ew - cut);
            if let Some(i) = own {
                p.glyph('\u{E711}', x + w - 18.0, y + rh / 2.0, 9.0, INK, 0.45 + 0.55 * heat);
                p.hot(x + w - 32.0, y, 32.0, rh, Act::RemindDrop(*i));
            }
        }
        p.c.clip = old;
    }

    pub fn calendar_act(&mut self, a: Act) {
        match a {
            Act::Day(d) => {
                self.agenda.show(d);
                self.agenda.note.clear();
                self.scroll_to = 0.0;
            }
            Act::Month(0) => self.agenda.show(today()),
            Act::Month(d) => {
                let (y, m) = self.agenda.month;
                let n = y * 12 + m - 1 + d as i64;
                self.agenda.month = (n.div_euclid(12), n.rem_euclid(12) + 1);
            }
            Act::RemindDrop(i) if i < self.agenda.list.len() => {
                self.agenda.list.remove(i);
                self.agenda.save();
                self.check_due();
            }
            Act::CalLink => {
                self.line.clear();
                self.agenda.note.clear();
                if self.agenda.linking {
                    self.agenda.linking = false;
                } else if crate::ics::linked() {
                    crate::ics::unlink();
                    self.agenda.events.clear();
                } else {
                    self.agenda.linking = true;
                    self.focus();
                }
            }
            _ => {}
        }
    }

    /// Yardımcıdan gelen etkinlikler. "hata" ile başlıyorsa eskiler kalır.
    pub fn events_came(&mut self, text: &str) {
        if let Some(e) = text.strip_prefix("hata\t") {
            self.agenda.note = e.into();
            return;
        }
        self.agenda.events = parse_events(text);
        self.agenda.note.clear();
        self.check_due();
    }

    #[cfg(feature = "dev")]
    pub fn sample_agenda(&mut self) {
        let t = today();
        self.agenda = Agenda::default();
        self.agenda.show(t);
        for (d, h, every, title) in [(0, 9, Every::Work, "Günlük toplantı"), (0, 15, Every::Once, "Dişçi randevusu"), (2, 10, Every::Once, "Kargo"), (5, 12, Every::Once, "Rapor")] {
            self.agenda.list.push(Reminder { at: (t + d) * DAY + h * 3600, every, dom: 1, done: d == 0 && h == 9, title: title.into() });
        }
        self.agenda.events = vec![
            Event { at: t * DAY, end: (t + 1) * DAY, whole_day: true, title: "Resmî tatil".into() },
            Event { at: t * DAY + 18 * 3600, end: t * DAY + 19 * 3600, whole_day: false, title: "Akşam yemeği, Deniz ile".into() },
        ];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn animsatici_bir_kez_calar_yinelenen_ilerler() {
        let t = days(2026, 12, 29);
        let now = t * DAY + 10 * 3600;
        let mut a = Agenda { day: t, seen: now, ..Default::default() };
        a.list = parse(&format!("{}\t-\t29\t0\tçay\r\n{}\tgun\t29\t0\tilaç\r\n", now + 60, now + 120));
        a.events = parse_events(&format!("{}\t{}\t0\ttoplantı", now + 900, now + 1800));
        assert_eq!(a.next(now), Some(now + 60));
        assert!(a.due(now).is_empty());
        let names = |v: Vec<(String, i64, bool)>| v.into_iter().map(|d| (d.0, d.2)).collect::<Vec<_>>();
        a.save_off(now + 60, |v| assert_eq!(names(v), [("çay".to_string(), false)]));
        a.save_off(now + 130, |v| assert_eq!(names(v), [("ilaç".to_string(), false)]));
        assert_eq!(a.list.iter().find(|r| r.title == "ilaç").unwrap().at, now + 120 + DAY);
        a.save_off(now + 301, |v| assert_eq!(names(v), [("toplantı".to_string(), false)]));
        a.save_off(now + 302, |v| assert!(v.is_empty()));
        assert_eq!(a.next(now + 302), Some(now + 120 + DAY));
        assert_eq!(format(&parse(&format(&a.list))), format(&a.list));
    }

    impl Agenda {
        /// Denemede gerçek dosyaya yazılmasın diye geçici klasör kullanılır.
        fn save_off(&mut self, now: i64, check: impl Fn(Vec<(String, i64, bool)>)) {
            std::env::set_var("CONTROL_WHEEL_DATA", std::env::temp_dir().join("cw-deneme"));
            check(self.due(now));
        }
    }
}
