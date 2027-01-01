//! İngilizce arayüzde "tomorrow 9:30 dentist" gibi cümlelerden zaman çıkarma. Türkçesi `time.rs` içindedir.

use crate::time::{date, minute_of, weekday, Every, Heard, Part, DAY, DAYS, MONTHS};

fn number(w: &str) -> Option<i64> {
    const WORDS: [&str; 10] = ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];
    WORDS.iter().position(|n| *n == w).map(|i| i as i64 + 1).or_else(|| w.parse().ok().filter(|n| (0..=9999).contains(n)))
}

/// "14", "14th", "3rd".
fn day_number(w: &str) -> Option<i64> {
    let bare = ["st", "nd", "rd", "th"].iter().find_map(|e| w.strip_suffix(e)).unwrap_or(w);
    bare.parse().ok().filter(|d| (1..=31).contains(d))
}

/// Ayın sırası, 1'den başlar: "january", "jan".
fn month(w: &str) -> Option<i64> {
    let w = if w == "sept" { "sep" } else { w };
    MONTHS.iter().position(|m| m.1.eq_ignore_ascii_case(w) || (w.len() == 3 && m.1[..3].eq_ignore_ascii_case(w))).map(|i| i as i64 + 1)
}

fn day_of_week(w: &str) -> Option<i64> {
    let w = match w {
        "tues" => "tue",
        "thur" | "thurs" => "thu",
        w => w,
    };
    DAYS.iter().position(|d| d.1.eq_ignore_ascii_case(w) || (w.len() == 3 && d.1[..3].eq_ignore_ascii_case(w))).map(|i| i as i64)
}

fn part_of_day(w: &str) -> Option<Part> {
    match w {
        "morning" => Some(Part::Morning),
        "afternoon" => Some(Part::Afternoon),
        "evening" => Some(Part::Evening),
        "night" => Some(Part::Night),
        _ => None,
    }
}

/// "5 min", "an hour", "half an hour": süre, birimin saniyesi ve kaç sözcük olduğu.
fn span(w: &[String]) -> Option<(i64, i64, usize)> {
    let at = |i: usize| w.get(i).map_or("", String::as_str);
    if (at(0), at(1), at(2)) == ("half", "an", "hour") {
        return Some((1800, 60, 3));
    }
    let unit = match at(1) {
        "min" | "mins" | "minute" | "minutes" => 60,
        "h" | "hr" | "hrs" | "hour" | "hours" => 3600,
        "day" | "days" => DAY,
        "week" | "weeks" => 7 * DAY,
        _ => return None,
    };
    let n = if matches!(at(0), "a" | "an") { 1 } else { number(at(0))? };
    Some((n * unit, unit, 2))
}

/// "9:30", "9:30pm", "3pm". Yalın sayı saat sayılmaz.
fn clock(w: &str, next: &str) -> Option<(i64, i64, Option<Part>, usize)> {
    let half = |s: &str| if s == "pm" { Part::Evening } else { Part::Morning };
    let (digits, part, take) = match (w.strip_suffix("am").or(w.strip_suffix("pm")), next) {
        (Some(d), _) => (d, Some(half(&w[d.len()..])), 1),
        (None, "am" | "pm") => (w, Some(half(next)), 2),
        _ => (w, None, 1),
    };
    let (h, m) = match digits.split_once(':') {
        Some((h, m)) if m.len() == 2 => (h.parse().ok()?, m.parse().ok()?),
        None if part.is_some() => (digits.parse().ok()?, 0),
        _ => return None,
    };
    let most = if part.is_some() { 12 } else { 23 };
    ((0..=most).contains(&h) && (0..60).contains(&m)).then_some((h, m, part, take))
}

/// Zamanla ilgili sözcükler başlıktan çıkarılır.
pub fn hear(text: &str, now: i64) -> Heard {
    let raw: Vec<&str> = text.split_whitespace().collect();
    let words: Vec<String> = raw.iter().map(|w| w.to_ascii_lowercase().trim_end_matches([',', '.', ';', '!', '?']).to_string()).collect();
    let at = |i: usize| words.get(i).map_or("", String::as_str);
    let today = now.div_euclid(DAY);
    let mut used = vec![false; raw.len()];
    let (mut day, mut said, mut part, mut every): (Option<i64>, Option<(i64, i64)>, Option<Part>, Every) = (None, None, None, Every::Once);
    let mut i = 0;
    while i < raw.len() {
        let (w, next) = (at(i), at(i + 1));
        let before = if i > 0 { at(i - 1) } else { "" };
        let near = i > 0 && used[i - 1];
        let mut take = 0;
        let mut into = false;
        if matches!(w, "every" | "each") {
            (every, take) = match next {
                "day" => (Every::Day, 2),
                "weekday" => (Every::Work, 2),
                "week" => (Every::Week, 2),
                "month" => (Every::Month, 2),
                "year" => (Every::Year, 2),
                _ if part_of_day(next).is_some() => (Every::Day, 1),
                _ if day_of_week(next).is_some() => (Every::Week, 1),
                _ => (every, 0),
            };
        } else if w == "weekdays" {
            (every, take) = (Every::Work, 1);
        } else if let Some((len, unit, n)) = span(&words[i..]).filter(|s| before == "in" || at(i + s.2) == "later") {
            let then = now + len;
            day = Some(then.div_euclid(DAY));
            if unit < DAY {
                let m = (then.rem_euclid(DAY) + 59) / 60;
                (said, part) = (Some((m / 60, m % 60)), Some(Part::Exact));
            }
            into = before == "in";
            take = n + (at(i + n) == "later") as usize;
        } else if let Some((h, m, p, n)) = clock(w, next) {
            said = Some((h, m));
            part = p.or(part).or(Some(Part::Exact));
            take = n;
        } else if let Some((d, m, n)) = day_number(w).and_then(|d| {
            let of = (next == "of") as usize;
            Some((d, month(at(i + 1 + of))?, 2 + of))
        }).or_else(|| Some((day_number(next)?, month(w)?, 2))) {
            let year = number(at(i + n)).filter(|y| *y > 2000);
            day = Some(date(d, m, year, today));
            take = n + year.is_some() as usize;
        } else if let [y, m, d] = w.split('-').map(|p| p.parse::<i64>().unwrap_or(0)).collect::<Vec<_>>()[..] {
            if y > 2000 && (1..=12).contains(&m) && (1..=31).contains(&d) {
                day = Some(date(d, m, Some(y), today));
                take = 1;
            }
        } else if let Some(h) = number(w).filter(|h| *h < 24 && w.starts_with(|c: char| c.is_ascii_digit())) {
            // Yalın sayı ancak "at 5", "5 o'clock" ya da "tonight 8" denince saattir.
            let clock = matches!(next, "o'clock" | "oclock");
            if clock || before == "at" || (near && (before == "tonight" || part_of_day(before).is_some())) {
                said = Some((h, 0));
                take = 1 + clock as usize;
            }
        } else if let Some(p) = part_of_day(w).filter(|_| near || before == "this" || (w, before) == ("night", "at") || (before == "the" && i > 1 && at(i - 2) == "in")) {
            part = Some(p);
            take = 1;
        } else if w == "tonight" {
            (day, part, take) = (Some(today), Some(Part::Evening), 1);
        } else if w == "noon" {
            (part, take) = (Some(Part::Noon), 1);
        } else if w == "midnight" {
            (said, part, take) = (Some((12, 0)), Some(Part::Night), 1);
        } else if matches!(w, "today" | "tomorrow") {
            (day, take) = (Some(today + (w == "tomorrow") as i64), 1);
        } else if (w, next, at(i + 2)) == ("day", "after", "tomorrow") {
            (day, take) = (Some(today + 2), 3);
        } else if (w, next) == ("next", "week") {
            (day, take) = (Some(today + 7), 2);
        } else if let Some(d) = day_of_week(next).filter(|_| w == "next") {
            // "next friday" gelecek haftanın cumasıdır.
            (day, take) = (Some(today - weekday(today) as i64 + 7 + d), 2);
        } else if let Some(d) = day_of_week(w) {
            // "sun" ve "sat" başka anlama da gelir; zaman sözcüklerinin yanında gün sayılır.
            let sure = !matches!(w, "sun" | "sat") || near || matches!(before, "on" | "this" | "by") || next.is_empty() || next == "at" || next.starts_with(|c: char| c.is_ascii_digit()) || part_of_day(next).is_some();
            if sure {
                let ahead = (d - weekday(today) as i64).rem_euclid(7);
                (day, take) = (Some(today + if ahead == 0 { 7 } else { ahead }), 1);
            }
        }
        if take > 0 {
            // Zamana bağlı "on", "at", "in the" gibi ekler de başlıkta kalmasın.
            let mut from = i;
            if before == "the" {
                from -= 1;
                if from > 0 && matches!(at(from - 1), "in" | "on" | "at" | "by") {
                    from -= 1;
                }
            } else if matches!(before, "on" | "at" | "by" | "this") || into {
                from -= 1;
            }
            used[from..(i + take).min(raw.len())].fill(true);
        }
        i += take.max(1);
    }
    let title: Vec<&str> = raw.iter().zip(&used).filter(|(_, u)| !**u).map(|(w, _)| *w).collect();
    let zero = raw.iter().any(|w| w.starts_with('0'));
    let loose = day.is_none_or(|d| d == today) && every == Every::Once && !zero;
    Heard { day, min: minute_of(said, part, loose, now), every, title: title.join(" ") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::{days, when};

    #[test]
    fn ingilizce_cumleden_zaman_cikar() {
        // 29 Aralık 2026 Salı, 14:20
        let t = days(2026, 12, 29);
        let now = t * DAY + 14 * 3600 + 20 * 60;
        let is = |text: &str, day: i64, h: i64, m: i64, title: &str| {
            let (at, got, _) = crate::lang::in_english(|| when(text, t, now)).unwrap_or_else(|| panic!("anlaşılmadı: {text}"));
            assert_eq!((at - day * DAY, got.as_str()), (h * 3600 + m * 60, title), "{text}");
        };
        is("tomorrow 9:30 dentist", t + 1, 9, 30, "dentist");
        is("Dentist tomorrow at 9:30", t + 1, 9, 30, "Dentist");
        is("call mum at 5", t, 17, 0, "call mum");
        is("call mum at 5pm", t, 17, 0, "call mum");
        is("7:30 pm dinner", t, 19, 30, "dinner");
        is("7:30 dinner", t, 19, 30, "dinner");
        is("dinner tonight", t, 19, 0, "dinner");
        is("tomorrow morning run", t + 1, 9, 0, "run");
        is("at 8 in the evening film", t, 20, 0, "film");
        is("tomorrow noon lunch", t + 1, 12, 0, "lunch");
        is("tomorrow 12am bus", t + 1, 0, 0, "bus");
        is("pay rent on friday", t + 3, 9, 0, "pay rent");
        is("tuesday meeting 10:00", t + 7, 10, 0, "meeting");
        is("next monday report", t + 6, 9, 0, "report");
        is("next friday report", t + 10, 9, 0, "report");
        is("sat 11:00 market", t + 4, 11, 0, "market");
        is("in 5 min tea", t, 14, 25, "tea");
        is("tea in half an hour", t, 14, 50, "tea");
        is("in an hour tea", t, 15, 20, "tea");
        is("in 2 weeks check", t + 14, 9, 0, "check");
        is("10 minutes later tea", t, 14, 30, "tea");
        is("14 january exam", days(2027, 1, 14), 9, 0, "exam");
        is("january 14th exam 13:00", days(2027, 1, 14), 13, 0, "exam");
        is("exam on 3rd of may 2028", days(2028, 5, 3), 9, 0, "exam");
        is("2027-02-03 trip", days(2027, 2, 3), 9, 0, "trip");
        is("tomorrow", t + 1, 9, 0, "Reminder");
    }

    #[test]
    fn ingilizce_yineleme() {
        // 29 Aralık 2026 Salı, 08:00
        let t = days(2026, 12, 29);
        let now = t * DAY + 8 * 3600;
        let got = |text: &str| crate::lang::in_english(|| when(text, t, now)).map(|(at, s, e)| ((at - t * DAY) / 3600, s, e));
        assert_eq!(got("every day 9:00 vitamins"), Some((9, "vitamins".into(), Every::Day)));
        assert_eq!(got("every morning vitamins"), Some((9, "vitamins".into(), Every::Day)));
        assert_eq!(got("every weekday 10:00 standup"), Some((10, "standup".into(), Every::Work)));
        assert_eq!(got("every thursday 10:00 class"), Some((58, "class".into(), Every::Week)));
        assert_eq!(got("every month rent"), Some((9, "rent".into(), Every::Month)));
    }

    #[test]
    fn siradan_sozcukler_zaman_sanilmaz() {
        let now = days(2026, 12, 29) * DAY + 8 * 3600;
        for s in ["buy sun cream", "i may march on", "read 3 books", "in the office", "good morning message", "meet at the cafe", "room 12", "second hand car"] {
            let h = hear(s, now);
            assert_eq!((h.day, h.min, h.every, h.title.as_str()), (None, None, Every::Once, s));
        }
    }
}
