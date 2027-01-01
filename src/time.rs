//! Tarih hesapları ve "yarın 9:30 dişçi" gibi cümlelerden zaman çıkarma.
//!
//! Zamanlar, yerel saatle 1970'ten beri geçen saniyedir.

use crate::lang::{pick, Two};
use crate::store::fold;
use windows::Win32::System::SystemInformation::GetLocalTime;

pub const DAY: i64 = 86_400;
/// Pazartesi ile başlar.
pub const DAYS: [Two; 7] =
    [("Pazartesi", "Monday"), ("Salı", "Tuesday"), ("Çarşamba", "Wednesday"), ("Perşembe", "Thursday"), ("Cuma", "Friday"), ("Cumartesi", "Saturday"), ("Pazar", "Sunday")];
const SHORT: [Two; 7] = [("Pzt", "Mon"), ("Sal", "Tue"), ("Çar", "Wed"), ("Per", "Thu"), ("Cum", "Fri"), ("Cmt", "Sat"), ("Paz", "Sun")];
pub const MONTHS: [Two; 12] = [
    ("Ocak", "January"),
    ("Şubat", "February"),
    ("Mart", "March"),
    ("Nisan", "April"),
    ("Mayıs", "May"),
    ("Haziran", "June"),
    ("Temmuz", "July"),
    ("Ağustos", "August"),
    ("Eylül", "September"),
    ("Ekim", "October"),
    ("Kasım", "November"),
    ("Aralık", "December"),
];

pub fn day_word(weekday: usize) -> &'static str {
    pick(DAYS[weekday])
}

pub fn short_word(weekday: usize) -> &'static str {
    pick(SHORT[weekday])
}

/// `m` 1 ile 12 arası.
pub fn month_word(m: i64) -> &'static str {
    pick(MONTHS[m as usize - 1])
}

/// Dilin sırasıyla: "14 Ocak Cuma", "Friday 14 January".
pub fn date_words(d: i64, month: &str, day: &str) -> String {
    tf!("{d} {month} {day}", "{day} {d} {month}")
}

/// Takvim gününün 1970'ten beri kaçıncı gün olduğu.
pub fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = y - (m <= 2) as i64;
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// Gün sayısından yıl, ay, gün.
pub fn civil(n: i64) -> (i64, i64, i64) {
    let z = n + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64, m, doy - (153 * mp + 2) / 5 + 1)
}

/// 0 = Pazartesi.
pub fn weekday(n: i64) -> usize {
    (n + 3).rem_euclid(7) as usize
}

pub fn month_len(y: i64, m: i64) -> i64 {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    days(ny, nm, 1) - days(y, m, 1)
}

pub fn now() -> i64 {
    let t = unsafe { GetLocalTime() };
    days(t.wYear as i64, t.wMonth as i64, t.wDay as i64) * DAY + t.wHour as i64 * 3600 + t.wMinute as i64 * 60 + t.wSecond as i64
}

pub fn today() -> i64 {
    now().div_euclid(DAY)
}

pub fn clock(t: i64) -> String {
    let s = t.rem_euclid(DAY);
    format!("{:02}:{:02}", s / 3600, s / 60 % 60)
}

/// "Bugün", "Yarın", "Cuma" ya da "14 Ocak".
pub fn day_name(day: i64, today: i64) -> String {
    match day - today {
        0 => t!("Bugün", "Today").into(),
        1 => t!("Yarın", "Tomorrow").into(),
        -1 => t!("Dün", "Yesterday").into(),
        2..=6 => day_word(weekday(day)).into(),
        _ => {
            let (y, m, d) = civil(day);
            let s = format!("{d} {}", month_word(m));
            if y == civil(today).0 { s } else { format!("{s} {y}") }
        }
    }
}

/// Yineleme aralığı.
#[derive(Debug, PartialEq, Default, Clone, Copy)]
pub enum Every {
    #[default]
    Once,
    Day,
    /// Hafta içi her gün.
    Work,
    Week,
    Month,
    Year,
}

impl Every {
    const ALL: [(Every, &'static str, Two); 6] = [
        (Every::Once, "-", ("", "")),
        (Every::Day, "gun", ("her gün", "every day")),
        (Every::Work, "is", ("hafta içi", "weekdays")),
        (Every::Week, "hafta", ("her hafta", "every week")),
        (Every::Month, "ay", ("her ay", "every month")),
        (Every::Year, "yil", ("her yıl", "every year")),
    ];

    pub fn tag(self) -> &'static str {
        Self::ALL.iter().find(|e| e.0 == self).map_or("-", |e| e.1)
    }

    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|e| e.0 == self).map_or("", |e| pick(e.2))
    }

    pub fn from_tag(s: &str) -> Every {
        Self::ALL.iter().find(|e| e.1 == s).map_or(Every::Once, |e| e.0)
    }

    /// `at` zamanından sonraki ilk yineleme, `now` geçilene kadar ilerletilir. `dom` ayın kaçı olduğudur:
    /// 31'inde kurulan aylık anımsatıcı şubattan sonra yine 31'ine döner.
    pub fn after(self, at: i64, dom: i64, now: i64) -> i64 {
        let (mut day, rest) = (at.div_euclid(DAY), at.rem_euclid(DAY));
        for _ in 0..100_000 {
            let (y, m, _) = civil(day);
            let clamp = |y: i64, m: i64| days(y, m, dom.min(month_len(y, m)));
            day = match self {
                Every::Once => return at,
                Every::Day => day + 1,
                Every::Work => day + [1, 1, 1, 1, 3, 2, 1][weekday(day)],
                Every::Week => day + 7,
                Every::Month => if m == 12 { clamp(y + 1, 1) } else { clamp(y, m + 1) },
                Every::Year => clamp(y + 1, m),
            };
            if day * DAY + rest > now {
                break;
            }
        }
        day * DAY + rest
    }
}

/// Günün bölümü; saatin öğleden önce mi sonra mı olduğunu ve saat söylenmemişse saati belirler.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Part {
    /// Saat tam söylenmiş.
    Exact,
    Morning,
    Noon,
    /// Yalnızca İngilizcede: "afternoon".
    Afternoon,
    Evening,
    Night,
}

/// Cümlede bulunanlar: gün, günün dakikası, yineleme, kalan yazı.
#[derive(Debug, PartialEq, Default)]
pub struct Heard {
    pub day: Option<i64>,
    pub min: Option<i64>,
    pub every: Every,
    pub title: String,
}

fn number(s: &str) -> Option<i64> {
    match s {
        "bir" | "one" => Some(1),
        "iki" | "two" => Some(2),
        "uc" => Some(3),
        "dort" => Some(4),
        "bes" => Some(5),
        "on" => Some(10),
        _ => s.parse().ok().filter(|n| (0..=9999).contains(n)),
    }
}

/// `ay` ve `gun` adlarında ek olabilir: "ocakta", "cumaya".
fn find(list: &[Two], w: &str) -> Option<usize> {
    let hit = |n: &Two| {
        let n = fold(n.0);
        w == n || (w.len() > n.len() && w.starts_with(&n) && w.len() <= n.len() + 4)
    };
    // "cumartesi" ile "cuma", "pazartesi" ile "pazar" karışmasın diye en uzun ad kazanır.
    (0..list.len()).filter(|i| hit(&list[*i])).max_by_key(|i| list[*i].0.len())
}

/// `now` şimdiki zaman. Zamanla ilgili sözcükler başlıktan çıkarılır.
pub fn hear(text: &str, now: i64) -> Heard {
    if crate::lang::en() {
        return crate::english::hear(text, now);
    }
    let raw: Vec<&str> = text.split_whitespace().collect();
    let words: Vec<String> = raw.iter().map(|w| fold(w).trim_end_matches([',', '.', ';']).to_string()).collect();
    let bare = |i: usize| -> &str { words.get(i).map_or("", |w| w.split(['\'', '’']).next().unwrap_or("")) };
    let suffix = |i: usize| -> &str { words.get(i).and_then(|w| w.split_once(['\'', '’'])).map_or("", |s| s.1) };
    let today = now.div_euclid(DAY);
    let mut used = vec![false; raw.len()];
    let (mut day, mut hour, mut min, mut part): (Option<i64>, Option<i64>, i64, Option<Part>) = (None, None, 0, None);

    let mut every = Every::Once;
    let mut i = 0;
    while i < raw.len() {
        let w = bare(i);
        let next = bare(i + 1);
        let n = number(w);
        let mut take = 0;
        if w == "her" {
            let (e, t) = match next {
                "gun" => (Every::Day, 2),
                "sabah" | "aksam" | "gece" | "oglen" => (Every::Day, 1),
                "hafta" => (Every::Week, 2),
                "ay" => (Every::Month, 2),
                "yil" => (Every::Year, 2),
                _ if find(&DAYS, next).is_some() => (Every::Week, 1),
                _ => (Every::Once, 0),
            };
            if t > 0 && every != Every::Work {
                every = e;
            }
            take = t;
        } else if w == "hafta" && next.starts_with("ici") {
            every = Every::Work;
            take = 2;
        }
        // "5 dk sonra", "yarım saat sonra", "in 5 min"
        let half = w == "yarim" && next == "saat";
        if take == 0 && (n.is_some() || half) {
            let unit = match next {
                "dk" | "dakika" | "min" | "mins" | "minutes" => 60,
                "saat" | "sa" | "hour" | "hours" => 3600,
                "gun" | "day" | "days" => DAY,
                "hafta" | "week" | "weeks" => 7 * DAY,
                _ => 0,
            };
            let later = matches!(bare(i + 2), "sonra" | "later");
            let into = i > 0 && words[i - 1] == "in";
            if unit > 0 && (later || into) {
                let at = now + if half { 1800 } else { n.unwrap_or(1) * unit };
                day = Some(at.div_euclid(DAY));
                if unit < DAY {
                    let m = (at.rem_euclid(DAY) + 59) / 60;
                    (hour, min, part) = (Some(m / 60), m % 60, Some(Part::Exact));
                }
                if into {
                    used[i - 1] = true;
                }
                take = 2 + later as usize;
            }
        }
        if take == 0 {
            if let Some((h, m)) = w.split_once([':', '.']).and_then(|(a, b)| Some((a.parse::<i64>().ok()?, b))) {
                let two: Option<i64> = m.parse().ok();
                let is_time = w.contains(':') || (i > 0 && words[i - 1] == "saat") || (m.len() == 2 && two.is_some_and(|x| x > 12 || x == 0));
                if let (true, Some(x), 0..=23) = (is_time && m.len() == 2, two, h) {
                    if x < 60 {
                        (hour, min) = (Some(h), x);
                        part = part.or(Some(Part::Exact));
                        take = 1;
                        if i > 0 && words[i - 1] == "saat" {
                            used[i - 1] = true;
                        }
                    }
                } else if !w.contains(':') {
                    // 14.01 ya da 14.01.2027
                    let v: Vec<i64> = w.split('.').filter_map(|p| p.parse().ok()).collect();
                    if v.len() == w.split('.').count() && v.len() <= 3 && (1..=31).contains(&v[0]) && v.len() >= 2 && (1..=12).contains(&v[1]) {
                        day = Some(date(v[0], v[1], v.get(2).copied(), today));
                        take = 1;
                    }
                }
            } else if let (Some(d), Some(m)) = (n, find(&MONTHS, next)) {
                if (1..=31).contains(&d) {
                    let year = number(bare(i + 2)).filter(|y| *y > 2000);
                    day = Some(date(d, m as i64 + 1, year, today));
                    take = 2 + year.is_some() as usize;
                }
            } else if let Some(p) = match w {
                "sabah" | "sabahi" | "sabaha" => Some(Part::Morning),
                "oglen" | "ogle" | "ogleden" => Some(Part::Noon),
                "aksam" | "aksama" | "aksami" => Some(Part::Evening),
                "gece" | "geceye" => Some(Part::Night),
                _ => None,
            } {
                part = Some(p);
                take = 1 + (w == "ogleden" && matches!(next, "sonra" | "once")) as usize;
                if w == "ogleden" && next == "once" {
                    part = Some(Part::Morning);
                }
            } else if let Some(d) = match w {
                "bugun" | "today" => Some(0),
                "yarin" | "tomorrow" => Some(1),
                "obur" if next == "gun" => {
                    take = 1;
                    Some(2)
                }
                "haftaya" => Some(7),
                _ => None,
            } {
                // "haftaya cuma" günü ayrıca söyler.
                if !(w == "haftaya" && find(&DAYS, next).is_some()) {
                    day = Some(today + d);
                }
                take += 1;
            } else if let Some(d) = find(&DAYS, w) {
                let ahead = (d as i64 - weekday(today) as i64).rem_euclid(7);
                let far = i > 0 && words[i - 1] == "haftaya";
                day = Some(today + if ahead == 0 { 7 } else { ahead } + if far && ahead > 0 { 7 } else { 0 });
                take = 1 + (next == "gunu") as usize;
            } else if w == "saat" && number(next).is_some_and(|h| h < 24) {
                hour = number(next);
                take = 2;
            } else if let Some(h) = n.filter(|h| *h < 24 && w.chars().all(|c| c.is_ascii_digit())) {
                let said = matches!(suffix(i), "te" | "ta" | "de" | "da" | "e" | "a" | "ye" | "ya");
                if said || (i > 0 && used[i - 1] && matches!(bare(i - 1), "sabah" | "aksam" | "gece" | "sonra" | "oglen")) {
                    hour = Some(h);
                    take = 1;
                } else if matches!(next, "pm" | "am") {
                    (hour, part) = (Some(h), Some(if next == "pm" { Part::Evening } else { Part::Morning }));
                    take = 2;
                }
            } else if let Some(h) = w.strip_suffix("pm").or(w.strip_suffix("am")).and_then(|h| h.parse::<i64>().ok()).filter(|h| *h <= 12) {
                (hour, part) = (Some(h), Some(if w.ends_with("pm") { Part::Evening } else { Part::Morning }));
                take = 1;
            }
            if take > 0 && hour.is_some() && matches!(bare(i + take), "bucuk" | "bucukta" | "bucuga") {
                min = 30;
                take += 1;
            }
        }
        for u in used.iter_mut().skip(i).take(take) {
            *u = true;
        }
        i += take.max(1);
    }

    let title: Vec<&str> = raw.iter().zip(&used).filter(|(_, u)| !**u).map(|(w, _)| *w).collect();
    let zero = raw.iter().any(|w| w.starts_with('0'));
    Heard { day, min: minute_of(hour.map(|h| (h, min)), part, day.is_none_or(|d| d == today) && every == Every::Once && !zero, now), every, title: title.join(" ") }
}

/// Söylenen saatin günün kaçıncı dakikası olduğu. `loose`: "7:30" akşamki de olabilir.
pub fn minute_of(said: Option<(i64, i64)>, part: Option<Part>, loose: bool, now: i64) -> Option<i64> {
    let Some((h, min)) = said else {
        return part.and_then(|p| match p {
            Part::Exact => None,
            Part::Morning => Some(9 * 60),
            Part::Noon => Some(12 * 60),
            Part::Afternoon => Some(15 * 60),
            Part::Evening => Some(19 * 60),
            Part::Night => Some(22 * 60),
        });
    };
    let h = match part {
        Some(Part::Exact) => h,
        Some(Part::Morning) => h % 12,
        Some(Part::Noon) => if h < 10 { h + 12 } else { h },
        Some(Part::Afternoon | Part::Evening) => if h < 12 { h + 12 } else { h },
        Some(Part::Night) => match h {
            12 => 0,
            6..=11 => h + 12,
            _ => h,
        },
        // "saat 3'te" denince öğleden sonra anlaşılır.
        None => if (1..=6).contains(&h) { h + 12 } else { h },
    };
    let m = h * 60 + min;
    // Yalnızca "7:30" denmiş ve sabah 7:30 geçmişse akşamki kastedilmiştir.
    let late = now.rem_euclid(DAY) / 60;
    let evening = loose && matches!(part, None | Some(Part::Exact)) && m < late && m < 720 && m + 720 > late;
    Some(if evening { m + 720 } else { m })
}

/// Yılı söylenmemiş gün, geçmişse gelecek yıldır.
pub fn date(d: i64, m: i64, y: Option<i64>, today: i64) -> i64 {
    let year = civil(today).0;
    let y = y.map(|y| if y < 100 { 2000 + y } else { y });
    let at = |y: i64| days(y, m, d.min(month_len(y, m)));
    match y {
        Some(y) => at(y),
        None if at(year) < today => at(year + 1),
        None => at(year),
    }
}

/// Anımsatıcının zamanı, başlığı ve yinelemesi. `picked` takvimde seçili gündür.
pub fn when(text: &str, picked: i64, now: i64) -> Option<(i64, String, Every)> {
    let h = hear(text, now);
    let today = now.div_euclid(DAY);
    if h.day.is_none() && h.min.is_none() && h.every == Every::Once {
        return None;
    }
    let mut day = h.day.unwrap_or(picked.max(today));
    if h.every == Every::Work && weekday(day) > 4 {
        day += 7 - weekday(day) as i64;
    }
    let mut at = day * DAY + h.min.unwrap_or(9 * 60) * 60;
    if at <= now {
        if h.every != Every::Once {
            at = h.every.after(at, civil(day).2, now);
        } else if h.day.is_none() {
            at += DAY;
        }
    }
    let title = if h.title.is_empty() { t!("Anımsatıcı", "Reminder").into() } else { h.title };
    (at > now - 60).then_some((at, title, h.every))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takvim_hesabi() {
        assert_eq!(days(1970, 1, 1), 0);
        assert_eq!(civil(days(2026, 12, 29)), (2026, 12, 29));
        assert_eq!(civil(days(2028, 2, 29)), (2028, 2, 29));
        assert_eq!(day_word(weekday(days(2026, 12, 29))), "Salı");
        assert_eq!((month_len(2026, 2), month_len(2028, 2), month_len(2026, 12)), (28, 29, 31));
    }

    #[test]
    fn cumleden_zaman_cikar() {
        // 29 Aralık 2026 Salı, 14:20
        let t = days(2026, 12, 29);
        let now = t * DAY + 14 * 3600 + 20 * 60;
        let is = |text: &str, d: i64, h: i64, m: i64, title: &str| {
            let want = (days(2026, 12, d), h, m, title.to_string());
            let (at, got, _) = when(text, t, now).unwrap_or_else(|| panic!("anlaşılmadı: {text}"));
            assert_eq!((at.div_euclid(DAY), at.rem_euclid(DAY) / 3600, at / 60 % 60, got), want, "{text}");
        };
        is("Toplantı 15:30", 29, 15, 30, "Toplantı");
        is("yarın saat 3'te toplantı", 30, 15, 0, "toplantı");
        is("yarın 9:30 dişçi", 30, 9, 30, "dişçi");
        is("5 dk sonra çay", 29, 14, 25, "çay");
        is("yarım saat sonra fırına bak", 29, 14, 50, "fırına bak");
        is("cuma 10:00 rapor", 32, 10, 0, "rapor");
        is("cumartesi maç", 33, 9, 0, "maç");
        is("akşam 8 annemi ara", 29, 20, 0, "annemi ara");
        is("sabah 7'de koşu", 30, 7, 0, "koşu");
        is("7:30 yemek", 29, 19, 30, "yemek");
        is("call mum 6pm", 29, 18, 0, "call mum");
        is("saat 4 buçukta kargo", 29, 16, 30, "kargo");
        is("31.12 saat 23.00 yılbaşı", 31, 23, 0, "yılbaşı");
        is("5 ocak kira", 36, 9, 0, "kira");
        assert_eq!(when("süt al", t, now), None);
        assert_eq!(when("3 ekmek al", t, now), None);
    }

    #[test]
    fn is_gununu_ayirir() {
        let now = days(2026, 12, 29) * DAY + 3600;
        assert_eq!(hear("kira öde cuma", now), Heard { day: Some(days(2027, 1, 1)), title: "kira öde".into(), ..Default::default() });
        assert_eq!(hear("2 ekmek 1 süt", now), Heard { title: "2 ekmek 1 süt".into(), ..Default::default() });
    }

    #[test]
    fn yinelenen_animsaticilar() {
        let t = days(2026, 12, 29);
        let now = t * DAY + 14 * 3600;
        let is = |text: &str, day: i64, h: i64, title: &str, every: Every| {
            assert_eq!(when(text, t, now), Some((day * DAY + h * 3600, title.to_string(), every)), "{text}");
        };
        is("her gün 22:00 ilaç", t, 22, "ilaç", Every::Day);
        is("her gün 9:00 ilaç", t + 1, 9, "ilaç", Every::Day);
        is("her sabah 7'de koşu", t + 1, 7, "koşu", Every::Day);
        is("her cuma 18:00 rapor", days(2027, 1, 1), 18, "rapor", Every::Week);
        is("hafta içi her gün 8'de kalk", t + 1, 8, "kalk", Every::Work);
        is("her ay kira", days(2027, 1, 29), 9, "kira", Every::Month);
        let at = days(2027, 1, 31) * DAY;
        let feb = Every::Month.after(at, 31, at);
        assert_eq!(feb, days(2027, 2, 28) * DAY);
        assert_eq!(Every::Month.after(feb, 31, feb), days(2027, 3, 31) * DAY);
        // Cumadan sonra pazartesi gelir.
        assert_eq!(Every::Work.after(days(2027, 1, 1) * DAY, 1, 0), days(2027, 1, 4) * DAY);
    }
}
