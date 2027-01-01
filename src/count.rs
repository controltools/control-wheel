//! Gün sayacı: doğum günü, tatil ya da sınav gibi bir güne kaç gün kaldığı ana sayfada durur.
//!
//! Günler `gunler.txt` dosyasındadır. Yalnızca sayfa açılınca hesaplanır.

use crate::lang::plural;
use crate::pen::*;
use crate::store::{data_dir, fold, replace};
use crate::time::*;
use crate::ui::Ui;

#[derive(Debug, PartialEq, Clone)]
pub struct Mark {
    day: i64,
    /// Her yıl yinelenir.
    yearly: bool,
    title: String,
}

#[derive(Default)]
pub struct Count {
    list: Vec<Mark>,
    /// Gösterilen sıra.
    at: usize,
    /// Kutuya yeni gün yazılıyor.
    pub adding: bool,
}

const MOST: usize = 20;

fn path() -> std::path::PathBuf {
    data_dir().join("gunler.txt")
}

fn parse(text: &str) -> Vec<Mark> {
    text.lines()
        .filter_map(|l| {
            let v: Vec<&str> = l.splitn(3, '\t').collect();
            let [day, yearly, title] = v[..] else { return None };
            Some(Mark { day: day.parse().ok()?, yearly: yearly == "1", title: title.into() })
        })
        .collect()
}

fn format(list: &[Mark]) -> String {
    list.iter().map(|m| format!("{}\t{}\t{}\r\n", m.day, m.yearly as u8, m.title)).collect()
}

/// "doğum günüm 12 mayıs", "yılbaşı", "sınav 40 gün sonra". Gün anlaşılmazsa `None`.
fn read(text: &str, now: i64) -> Option<Mark> {
    let h = hear(text, now);
    let key = fold(text);
    let today = now.div_euclid(DAY);
    let new_year = key.contains("yilbasi") || key.contains("new year");
    let day = h.day.or_else(|| new_year.then(|| days(civil(today).0 + 1, 1, 1))).filter(|d| *d >= today)?;
    let yearly = h.every == Every::Year || new_year || ["dogum", "yildonum", "yil donum", "birthday", "anniversary"].iter().any(|w| key.contains(w));
    let (_, m, d) = civil(day);
    let title = if h.title.is_empty() { format!("{d} {}", month_word(m)) } else { h.title };
    Some(Mark { day, yearly, title: title.replace(['\t', '\n', '\r'], " ") })
}

/// Geçmiş günler düşer, her yıl olanlar gelecek yıla geçer. En yakını başa gelir.
fn refresh(list: &mut Vec<Mark>, today: i64) {
    for m in list.iter_mut().filter(|m| m.yearly && m.day < today) {
        let (_, _, dom) = civil(m.day);
        m.day = Every::Year.after(m.day * DAY, dom, today * DAY - 1).div_euclid(DAY);
    }
    list.retain(|m| m.day >= today);
    list.sort_by_key(|m| m.day);
}

impl Ui {
    pub fn enter_count(&mut self) {
        let c = &mut self.count;
        c.list = std::fs::read_to_string(path()).map(|t| parse(&t)).unwrap_or_default();
        refresh(&mut c.list, today());
        (c.at, c.adding) = (0, false);
    }

    pub fn count_entered(&mut self) {
        let Some(m) = read(&self.line.text, now()) else { return };
        let c = &mut self.count;
        c.list.push(m.clone());
        refresh(&mut c.list, today());
        c.at = c.list.iter().position(|x| *x == m).unwrap_or(0);
        self.save_count();
        self.stop_adding();
    }

    pub fn stop_adding(&mut self) {
        self.count.adding = false;
        self.line.clear();
    }

    fn save_count(&self) {
        replace(path(), &format(&self.count.list));
    }

    pub fn draw_count(&self, p: &mut Pen, x: f32, y: f32, w: f32, h: f32) {
        let (c, mid, today) = (&self.count, x + w / 2.0, today());
        p.card(x, y, w, h, (!c.adding).then_some(if c.list.is_empty() { Act::CountAdd } else { Act::CountNext }));
        if c.adding {
            p.field(&self.line, t!("tatil 12 mayıs", "holiday 12 may"), x + 8.0, y + 9.0, w - 16.0, 30.0, Act::Line, self.focused);
            let (a, b) = match read(&self.line.text, now()) {
                Some(m) => (left(m.day - today), format!("{}{}", date(m.day), if m.yearly { t!(", her yıl", ", every year") } else { "" })),
                None => (t!("Adını ve gününü yaz", "Type a name and a date").into(), t!("Enter kaydeder", "Enter saves it").into()),
            };
            p.center(&a, mid, y + 54.0, 12.0, true, if b == t!("Enter kaydeder", "Enter saves it") { MUTE } else { accent() }, 1.0, w - 16.0);
            p.center(&b, mid, y + 71.0, 11.0, false, MUTE, 1.0, w - 16.0);
            return;
        }
        let Some(m) = c.list.get(c.at) else {
            p.glyph('\u{E787}', mid, y + 27.0, 18.0, MUTE, 0.9);
            p.center(t!("Gün sayacı ekle", "Add a countdown"), mid, y + 51.0, 12.5, true, INK, 1.0, w - 16.0);
            p.center(t!("Tatile kaç gün kaldı?", "How long until the holiday?"), mid, y + 69.0, 11.0, false, MUTE, 1.0, w - 12.0);
            return;
        };
        p.bold(&m.title, x + 14.0, y + 18.0, 12.5, INK, w - 48.0);
        p.glyph('\u{E710}', x + w - 19.0, y + 18.0, 11.0, INK, 0.5 + 0.5 * p.heat(Act::CountAdd));
        p.hot(x + w - 34.0, y + 2.0, 32.0, 30.0, Act::CountAdd);
        match m.day - today {
            0 => {
                p.bold(t!("Bugün!", "Today!"), x + 14.0, y + 46.0, 22.0, accent(), w - 28.0);
            }
            n => {
                let nw = p.bold(&n.to_string(), x + 14.0, y + 45.0, 27.0, accent(), 100.0);
                p.text(if n == 1 { t!("gün kaldı", "day left") } else { t!("gün kaldı", "days left") }, x + 20.0 + nw, y + 50.0, 12.0, MUTE, w - 34.0 - nw);
            }
        }
        let (more, over) = (c.list.len() > 1, p.heat(Act::CountDrop).max(p.heat(Act::CountNext)));
        p.text(&if more { format!("{} · {}/{}", date(m.day), c.at + 1, c.list.len()) } else { date(m.day) }, x + 14.0, y + 73.0, 11.0, MUTE, w - 44.0);
        if over > 0.0 {
            p.glyph('\u{E711}', x + w - 19.0, y + 73.0, 9.0, INK, over * (0.5 + 0.5 * p.heat(Act::CountDrop)));
            p.hot(x + w - 34.0, y + 58.0, 32.0, 30.0, Act::CountDrop);
        }
    }

    pub fn count_act(&mut self, a: Act) {
        let c = &mut self.count;
        match a {
            Act::CountAdd if c.list.len() < MOST => {
                c.adding = true;
                self.line.clear();
                self.write = crate::ui::Write::Line;
                self.focus();
            }
            Act::CountNext => c.at = (c.at + 1) % c.list.len().max(1),
            Act::CountDrop if c.at < c.list.len() => {
                c.list.remove(c.at);
                c.at = 0;
                self.save_count();
            }
            _ => {}
        }
    }

    #[cfg(feature = "dev")]
    pub fn sample_count(&mut self, step: u32) {
        let t = today();
        self.count = Count::default();
        self.line.clear();
        match step {
            0 => {}
            1 => self.count.list = vec![Mark { day: t + 12, yearly: true, title: "Annemin doğum günü".into() }, Mark { day: t + 140, yearly: false, title: "Tatil".into() }],
            _ => {
                self.count.adding = true;
                self.line.insert("sınav 20 haziran", 100);
            }
        }
    }
}

fn left(n: i64) -> String {
    let s = plural(n as usize);
    if n == 0 { t!("Bugün", "Today").into() } else { tf!("{n} gün kaldı", "{n} day{s} left") }
}

fn date(day: i64) -> String {
    let (y, m, d) = civil(day);
    let s = date_words(d, month_word(m), short_word(weekday(day)));
    if y == civil(today()).0 { s } else { format!("{d} {} {y}", month_word(m)) }
}

#[cfg(feature = "dev")]
impl Count {
    pub fn state(&self) -> String {
        format!("gun {}/{} yaziliyor {} {:?}", self.at, self.list.len(), self.adding, self.list.iter().map(|m| (left(m.day - today()), m.title.as_str(), m.yearly)).collect::<Vec<_>>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gun_yazidan_anlasilir() {
        let t = days(2026, 12, 30);
        let is = |s: &str, day: i64, yearly: bool, title: &str| assert_eq!(read(s, t * DAY + 3600), Some(Mark { day, yearly, title: title.into() }), "{s}");
        is("doğum günüm 12 mayıs", days(2027, 5, 12), true, "doğum günüm");
        is("tatil 12.07.2027", days(2027, 7, 12), false, "tatil");
        is("yılbaşı", days(2027, 1, 1), true, "yılbaşı");
        is("sınav 40 gün sonra", t + 40, false, "sınav");
        is("29 ekim", days(2027, 10, 29), false, "29 Ekim");
        assert_eq!(read("tatil", t * DAY), None);
        assert_eq!(read("", t * DAY), None);
    }

    #[test]
    fn gecen_gun_duser_yillik_ilerler() {
        let t = days(2027, 5, 13);
        let mut l = parse(&format!("{}\t1\tdoğum\r\n{}\t0\teski\r\n{}\t0\tbugün\r\nbozuk\r\n", t - 1, t - 1, t));
        refresh(&mut l, t);
        assert_eq!(l.iter().map(|m| (m.day, m.title.as_str())).collect::<Vec<_>>(), [(t, "bugün"), (days(2028, 5, 12), "doğum")]);
        assert_eq!(parse(&format(&l)), l);
        // Yıllar sonra açılınca da doğru yıla gelir.
        refresh(&mut l, days(2031, 1, 1));
        assert_eq!(l[0].day, days(2031, 5, 12));
    }
}
