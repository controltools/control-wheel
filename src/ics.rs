//! Google, Outlook ya da başka bir takvimin gizli iCal adresini okur.
//!
//! Adres, Windows'un kullanıcıya özel şifrelemesiyle (DPAPI) saklanır; yalnızca takvimin kendi
//! sunucusuna istek gider.

use crate::store::data_dir;
use crate::time::*;
use std::collections::HashMap;
use std::fs;
use windows::core::PCWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::Security::Cryptography::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Time::*;

fn path() -> std::path::PathBuf {
    data_dir().join("baglanti.bin")
}

pub fn linked() -> bool {
    path().exists()
}

pub fn unlink() {
    let _ = fs::remove_file(path());
    let _ = fs::remove_file(crate::calendar::events_path());
}

unsafe fn seal(data: &[u8], open: bool) -> Option<Vec<u8>> {
    let from = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut to = CRYPT_INTEGER_BLOB::default();
    if open {
        CryptUnprotectData(&from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to).ok()?;
    } else {
        CryptProtectData(&from, PCWSTR::null(), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to).ok()?;
    }
    let v = std::slice::from_raw_parts(to.pbData, to.cbData as usize).to_vec();
    let _ = LocalFree(Some(HLOCAL(to.pbData as *mut _)));
    Some(v)
}

/// Adresi şifreleyip saklar. Yalnızca güvenli (https) adres kabul edilir.
pub fn link(url: &str) -> bool {
    let url = url.trim();
    let url = url.strip_prefix("webcal://").map_or(url.to_string(), |r| format!("https://{r}"));
    if !url.starts_with("https://") || url.contains(char::is_whitespace) {
        return false;
    }
    unsafe { seal(url.as_bytes(), false) }.is_some_and(|d| fs::write(path(), d).is_ok())
}

/// Bağlı takvimi indirir; "başlangıç\tbitiş\ttüm gün\tad\ttoplantı bağlantısı" satırları ya da "hata\t…" döner.
pub fn fetch() -> String {
    let url = fs::read(path()).ok().and_then(|d| unsafe { seal(&d, true) }).and_then(|d| String::from_utf8(d).ok());
    let Some(text) = url.and_then(|u| crate::net::text(&u)) else { return format!("hata\t{}", t!("Takvim okunamadı", "Could not read the calendar")) };
    if !text.contains("BEGIN:VCALENDAR") {
        return format!("hata\t{}", t!("Bu adreste takvim yok", "There is no calendar at this address"));
    }
    let mut zones = Zones::default();
    let now = now();
    let out = read(&text, now - 31 * DAY, now + 100 * DAY, &mut |t, z| zones.local(t, z));
    crate::store::replace(crate::calendar::events_path(), &out);
    out
}

/// Zaman dilimi: yerel (hiçbiri), UTC ya da adı.
#[derive(Clone, PartialEq, Debug)]
enum Zone {
    Local,
    Utc,
    Name(String),
}

type Calendar = *mut std::ffi::c_void;

/// Windows'un ICU kitaplığı "Europe/Istanbul" gibi adları tanır; yalnızca gerekince yüklenir.
#[derive(Default)]
struct Zones {
    icu: Option<Option<Icu>>,
    open: HashMap<String, Calendar>,
}

struct Icu {
    open: unsafe extern "C" fn(*const u16, i32, *const u8, i32, *mut i32) -> Calendar,
    set: unsafe extern "C" fn(Calendar, i32, i32, i32, i32, i32, i32, *mut i32),
    get: unsafe extern "C" fn(Calendar, *mut i32) -> f64,
}

impl Zones {
    /// `t` o dilimin duvar saati; yerel saate çevrilir.
    fn local(&mut self, t: i64, zone: &Zone) -> i64 {
        match zone {
            Zone::Local => t,
            Zone::Utc => utc_to_local(t),
            Zone::Name(n) => self.utc(t, n).map_or(t, utc_to_local),
        }
    }

    fn utc(&mut self, t: i64, name: &str) -> Option<i64> {
        let icu = self.icu.get_or_insert_with(|| unsafe {
            let lib = LoadLibraryW(windows::core::w!("icu.dll")).ok()?;
            let f = |n: windows::core::PCSTR| GetProcAddress(lib, n);
            Some(Icu {
                open: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(f(windows::core::s!("ucal_open"))?),
                set: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(f(windows::core::s!("ucal_setDateTime"))?),
                get: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(f(windows::core::s!("ucal_getMillis"))?),
            })
        });
        let icu = icu.as_ref()?;
        let mut st = 0;
        unsafe {
            let cal = *self.open.entry(name.into()).or_insert_with(|| {
                let id: Vec<u16> = name.encode_utf16().collect();
                (icu.open)(id.as_ptr(), id.len() as i32, c"en".as_ptr() as *const u8, 1, &mut st)
            });
            if cal.is_null() || st > 0 {
                return None;
            }
            let (y, m, d) = civil(t.div_euclid(DAY));
            let s = t.rem_euclid(DAY);
            // ICU milisaniyeyi olduğu gibi bırakır; saniyeye yuvarlarken düşer.
            (icu.set)(cal, y as i32, m as i32 - 1, d as i32, (s / 3600) as i32, (s / 60 % 60) as i32, (s % 60) as i32, &mut st);
            let ms = (icu.get)(cal, &mut st);
            (st <= 0).then_some((ms / 1000.0).floor() as i64)
        }
    }
}

pub fn utc_to_local(t: i64) -> i64 {
    let (y, m, d) = civil(t.div_euclid(DAY));
    let s = t.rem_euclid(DAY);
    let utc = SYSTEMTIME { wYear: y as u16, wMonth: m as u16, wDay: d as u16, wHour: (s / 3600) as u16, wMinute: (s / 60 % 60) as u16, wSecond: (s % 60) as u16, ..Default::default() };
    let mut l = SYSTEMTIME::default();
    unsafe {
        if SystemTimeToTzSpecificLocalTime(None, &utc, &mut l).is_err() {
            return t;
        }
    }
    days(l.wYear as i64, l.wMonth as i64, l.wDay as i64) * DAY + l.wHour as i64 * 3600 + l.wMinute as i64 * 60 + l.wSecond as i64
}

/// "20261229" ya da "20261229T093000Z".
fn stamp(s: &str) -> Option<(i64, bool)> {
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let day = days(n(0, 4)?, n(4, 6)?, n(6, 8)?) * DAY;
    if s.len() < 15 {
        return Some((day, true));
    }
    Some((day + n(9, 11)? * 3600 + n(11, 13)? * 60 + n(13, 15)?, false))
}

/// "PT1H30M", "P1D", "P2W" saniyeye.
fn span(s: &str) -> i64 {
    let (mut n, mut out) = (0, 0);
    for c in s.chars() {
        match c {
            '0'..='9' => n = n * 10 + c as i64 - '0' as i64,
            _ => {
                out += n * match c {
                    'W' => 7 * DAY,
                    'D' => DAY,
                    'H' => 3600,
                    'M' => 60,
                    'S' => 1,
                    _ => 0,
                };
                n = 0;
            }
        }
    }
    out
}

struct Raw {
    uid: String,
    at: i64,
    zone: Zone,
    len: i64,
    whole: bool,
    title: String,
    link: String,
    rule: String,
    skip: Vec<i64>,
    /// Yinelenenin tek bir gününü değiştiren kayıt: hangi günü.
    moved: Option<i64>,
}

const CODES: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];

/// Ayın `n`. `wd` günü; eksi `n` sondan sayar.
fn nth(y: i64, m: i64, wd: usize, n: i64) -> Option<i64> {
    let len = month_len(y, m);
    let first = days(y, m, 1);
    let lead = (wd as i64 - weekday(first) as i64).rem_euclid(7);
    let count = (len - lead - 1) / 7 + 1;
    let k = if n > 0 { n - 1 } else { count + n };
    (0..count).contains(&k).then_some(first + lead + 7 * k)
}

/// Yinelenen etkinliğin `to` zamanına kadarki başlangıçları, kendi diliminin saatiyle.
fn expand(at: i64, rule: &str, to: i64) -> Vec<i64> {
    let get = |k: &str| rule.split(';').find_map(|p| p.strip_prefix(k)?.strip_prefix('='));
    let step = get("INTERVAL").and_then(|v| v.parse::<i64>().ok()).unwrap_or(1).max(1);
    let most = get("COUNT").and_then(|v| v.parse::<usize>().ok()).unwrap_or(usize::MAX);
    let until = get("UNTIL").and_then(stamp).map_or(i64::MAX, |(t, whole)| if whole { t + DAY - 1 } else { t + DAY / 2 });
    let by: Vec<(i64, usize)> = get("BYDAY")
        .map(|v| {
            v.split(',')
                .filter_map(|d| {
                    let (n, c) = d.split_at(d.len().checked_sub(2)?);
                    Some((n.parse().unwrap_or(0), CODES.iter().position(|x| *x == c)?))
                })
                .collect()
        })
        .unwrap_or_default();
    let nums = |k: &str| -> Vec<i64> { get(k).map(|v| v.split(',').filter_map(|n| n.parse().ok()).collect()).unwrap_or_default() };
    let (mdays, months) = (nums("BYMONTHDAY"), nums("BYMONTH"));
    let (d0, rest) = (at.div_euclid(DAY), at.rem_euclid(DAY));
    let (y0, m0, dom) = civil(d0);
    // Bir ayın kurala uyan günleri.
    let in_month = |y: i64, m: i64| -> Vec<i64> {
        let mut v: Vec<i64> = if !by.is_empty() {
            by.iter()
                .flat_map(|(n, wd)| if *n == 0 { (1..=5).filter_map(|k| nth(y, m, *wd, k)).collect() } else { nth(y, m, *wd, *n).into_iter().collect::<Vec<_>>() })
                .collect()
        } else {
            let list = if mdays.is_empty() { vec![dom] } else { mdays.clone() };
            let len = month_len(y, m);
            list.into_iter().map(|d| if d < 0 { len + 1 + d } else { d }).filter(|d| (1..=len).contains(d)).map(|d| days(y, m, d)).collect()
        };
        if let Some(p) = get("BYSETPOS").and_then(|p| p.parse::<i64>().ok()) {
            v.sort_unstable();
            let i = if p > 0 { p - 1 } else { v.len() as i64 + p };
            v = usize::try_from(i).ok().and_then(|i| v.get(i).copied()).into_iter().collect();
        }
        v
    };
    let mut out: Vec<i64> = Vec::new();
    // Hiç gün üretmeyen bozuk kurallar sonsuza gitmesin.
    for i in 0..20_000i64 {
        let k = i * step;
        let mut set: Vec<i64> = match get("FREQ") {
            Some("DAILY") => {
                let d = d0 + k;
                let ok = by.is_empty() || by.iter().any(|b| b.1 == weekday(d));
                if ok { vec![d] } else { vec![] }
            }
            Some("WEEKLY") => {
                let week = d0 - weekday(d0) as i64 + k * 7;
                if by.is_empty() { vec![d0 + k * 7] } else { by.iter().map(|b| week + b.1 as i64).collect() }
            }
            Some("MONTHLY") => {
                let n = y0 * 12 + m0 - 1 + k;
                in_month(n.div_euclid(12), n.rem_euclid(12) + 1)
            }
            Some("YEARLY") => {
                let list = if months.is_empty() { vec![m0] } else { months.clone() };
                list.into_iter().flat_map(|m| in_month(y0 + k, m)).collect()
            }
            _ => return vec![at],
        };
        set.sort_unstable();
        for d in set {
            let t = d * DAY + rest;
            if t < at {
                continue;
            }
            if t > to || t > until || out.len() >= most {
                return out;
            }
            out.push(t);
        }
    }
    out
}

fn read(text: &str, from: i64, to: i64, local: &mut dyn FnMut(i64, &Zone) -> i64) -> String {
    let flat = text.replace("\r\n", "\n").replace("\n ", "").replace("\n\t", "");
    let mut all: Vec<Raw> = Vec::new();
    let mut cur: Option<(HashMap<&str, (&str, &str)>, Vec<(&str, &str)>)> = None;
    let mut depth = 0;
    for line in flat.lines() {
        let Some((name, val)) = split(line) else { continue };
        let (key, param) = name.split_once(';').unwrap_or((name, ""));
        match (key, val) {
            ("BEGIN", "VEVENT") => cur = Some(Default::default()),
            // Etkinliğin içindeki alarm gibi bölümler atlanır.
            ("BEGIN", _) if cur.is_some() => depth += 1,
            ("END", "VEVENT") => {
                if let Some(e) = cur.take().and_then(|(m, skip)| event(&m, &skip)) {
                    all.push(e);
                }
                depth = 0;
            }
            ("END", _) if depth > 0 => depth -= 1,
            _ if depth == 0 => {
                if let Some((m, skip)) = &mut cur {
                    if key == "EXDATE" {
                        skip.push((param, val));
                    } else {
                        m.insert(key, (param, val));
                    }
                }
            }
            _ => {}
        }
    }
    let mut out: Vec<(i64, i64, bool, String, String)> = Vec::new();
    for e in &all {
        let starts = if e.rule.is_empty() || e.moved.is_some() { vec![e.at] } else { expand(e.at, &e.rule, to + DAY) };
        for t in starts {
            if e.moved.is_none() && (e.skip.contains(&t) || all.iter().any(|o| o.uid == e.uid && o.moved == Some(t))) {
                continue;
            }
            let at = if e.whole { t } else { local(t, &e.zone) };
            let end = at + e.len;
            if end.max(at + 1) > from && at < to {
                out.push((at, end, e.whole, e.title.clone(), e.link.clone()));
            }
        }
    }
    out.sort();
    out.truncate(600);
    out.into_iter().map(|(a, b, w, t, l)| format!("{a}\t{b}\t{}\t{t}\t{l}\n", w as u8)).collect()
}

/// Satırı ilk tırnak dışındaki iki noktadan ayırır.
fn split(line: &str) -> Option<(&str, &str)> {
    let mut quoted = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ':' if !quoted => return Some((&line[..i], line[i + 1..].trim_end())),
            _ => {}
        }
    }
    None
}

/// Yazıdaki ilk çevrimiçi toplantı adresi. Davetin içine her şey yazılabildiği için yalnızca bilinen
/// hizmetlerin katılma adresleri alınır.
fn meeting(text: &str) -> Option<String> {
    let text = text.replace("\\n", " ").replace("\\N", " ").replace("\\,", ",").replace("\\;", ";").replace("&amp;", "&");
    text.match_indices("https://").find_map(|(i, _)| {
        let url = text[i..].split(|c: char| c.is_whitespace() || c.is_control() || "\"'<>()[]{}|\\".contains(c)).next()?.trim_end_matches(['.', ',', ';']);
        let (host, path) = url[8..].split_once('/')?;
        let host = host.to_ascii_lowercase();
        let of = |d: &str| host == d || host.strip_suffix(d).is_some_and(|h| h.ends_with('.'));
        let begins = |list: &[&str]| list.iter().any(|p| path.len() > p.len() && path.starts_with(p));
        let ok = match host.as_str() {
            "meet.google.com" => path.len() >= 10 && path.starts_with(|c: char| c.is_ascii_lowercase()),
            "teams.microsoft.com" | "teams.live.com" | "teams.cloud.microsoft" => begins(&["l/meetup-join/", "meet/"]),
            "whereby.com" | "meet.jit.si" => !path.is_empty(),
            _ if of("zoom.us") || of("zoom.com") => begins(&["j/", "my/", "s/", "w/", "wc/join/"]),
            _ if of("webex.com") => begins(&["meet/", "join/"]) || path.contains("/j.php?"),
            _ => false,
        };
        ok.then(|| url.to_string())
    })
}

fn event(m: &HashMap<&str, (&str, &str)>, skip: &[(&str, &str)]) -> Option<Raw> {
    if m.get("STATUS").is_some_and(|s| s.1 == "CANCELLED") {
        return None;
    }
    let (param, val) = *m.get("DTSTART")?;
    let (at, whole) = stamp(val)?;
    let zone = if val.ends_with('Z') {
        Zone::Utc
    } else {
        param.split(';').find_map(|p| p.strip_prefix("TZID=")).map_or(Zone::Local, |z| Zone::Name(z.trim_matches('"').into()))
    };
    let len = match (m.get("DTEND"), m.get("DURATION")) {
        (Some(e), _) => stamp(e.1).map_or(0, |e| (e.0 - at).max(0)),
        (_, Some(d)) => span(d.1),
        _ if whole => DAY,
        _ => 0,
    };
    let title = m.get("SUMMARY").map_or(t!("Adsız etkinlik", "Untitled event"), |s| s.1);
    let title = title.replace("\\n", " ").replace("\\N", " ").replace("\\,", ",").replace("\\;", ";").replace("\\\\", "\\").replace('\t', " ");
    Some(Raw {
        uid: m.get("UID").map_or("", |u| u.1).into(),
        at,
        zone,
        len,
        whole,
        title: title.trim().into(),
        link: ["X-GOOGLE-CONFERENCE", "X-MICROSOFT-SKYPETEAMSMEETINGURL", "LOCATION", "URL", "DESCRIPTION", "X-ALT-DESC"].iter().find_map(|k| meeting(m.get(k)?.1)).unwrap_or_default(),
        rule: m.get("RRULE").map_or("", |r| r.1).into(),
        skip: skip.iter().flat_map(|s| s.1.split(',')).filter_map(|s| stamp(s).map(|s| s.0)).collect(),
        moved: m.get("RECURRENCE-ID").and_then(|r| stamp(r.1)).map(|r| r.0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(y: i64, m: i64, d: i64, h: i64) -> i64 {
        days(y, m, d) * DAY + h * 3600
    }

    #[test]
    fn takvim_dosyasi_okunur() {
        let t = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nDTSTART;TZID=\"Europe/Istanbul\":20261201T090000\r\nDTEND;TZID=\"Europe/Istanbul\":20261201T100000\r\nRRULE:FREQ=WEEKLY;BYDAY=TU,TH;COUNT=5\r\nEXDATE;TZID=Europe/Istanbul:20261203T090000\r\nSUMMARY:Toplantı\\, uzun\r\n  ad\r\nBEGIN:VALARM\r\nSUMMARY:alarm\r\nEND:VALARM\r\nEND:VEVENT\r\n\
                 BEGIN:VEVENT\r\nUID:a\r\nRECURRENCE-ID;TZID=Europe/Istanbul:20261208T090000\r\nDTSTART;TZID=Europe/Istanbul:20261208T140000\r\nDURATION:PT30M\r\nSUMMARY:Kaydı\r\nEND:VEVENT\r\n\
                 BEGIN:VEVENT\r\nUID:b\r\nDTSTART;VALUE=DATE:20261231\r\nSUMMARY:Yılbaşı\r\nEND:VEVENT\r\n\
                 BEGIN:VEVENT\r\nUID:c\r\nDTSTART:20261210T100000Z\r\nSTATUS:CANCELLED\r\nSUMMARY:iptal\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let out = read(t, at(2026, 12, 1, 0), at(2027, 1, 30, 0), &mut |t, _| t);
        let want = [
            (at(2026, 12, 1, 9), "Toplantı, uzun ad"),
            (at(2026, 12, 8, 14), "Kaydı"),
            (at(2026, 12, 10, 9), "Toplantı, uzun ad"),
            (at(2026, 12, 15, 9), "Toplantı, uzun ad"),
            (at(2026, 12, 31, 0), "Yılbaşı"),
        ];
        let got: Vec<(i64, String)> = crate::calendar::parse_events(&out).into_iter().map(|e| (e.at, e.title)).collect();
        assert_eq!(got, want.map(|w| (w.0, w.1.to_string())));
    }

    #[test]
    fn toplanti_baglantisi_bulunur() {
        let find = |s: &str| meeting(s).unwrap_or_default();
        assert_eq!(find("https://meet.google.com/abc-defg-hij"), "https://meet.google.com/abc-defg-hij");
        // Açıklamanın içindeki kaçışlar ve HTML bağlantıyı bozmaz.
        assert_eq!(find("Katıl:\\nhttps://us02web.zoom.us/j/123?pwd=a\\,b\\nKimlik: 123"), "https://us02web.zoom.us/j/123?pwd=a,b");
        assert_eq!(find("<a href=\"https://teams.microsoft.com/l/meetup-join/19%3ax/0?a=1&amp;b=2\">Katıl</a>"), "https://teams.microsoft.com/l/meetup-join/19%3ax/0?a=1&b=2");
        assert_eq!(find("Ayarlar https://teams.microsoft.com/meetingOptions/?x=1 giriş https://teams.live.com/meet/93?p=k."), "https://teams.live.com/meet/93?p=k");
        assert_eq!(find("https://sirket.webex.com/sirket/j.php?MTID=m1"), "https://sirket.webex.com/sirket/j.php?MTID=m1");
        // Benzer görünen ya da toplantı olmayan adresler düğme çıkarmaz.
        for bad in ["https://meet.google.com.kotu.com/abc-defg-hij", "https://meet.google.com@kotu.com/abc", "https://kotuzoom.us/j/1", "http://meet.google.com/abc-defg-hij", "https://zoom.us/", "https://meet.google.com/", "https://ornek.com/zoom.us/j/1", "Toplantı odası 3", ""] {
            assert_eq!(find(bad), "", "{bad}");
        }
    }

    #[test]
    fn etkinligin_baglantisi_satira_girer() {
        let day = "DTSTART:20261201T090000\r\nDTEND:20261201T100000\r\n";
        let t = format!(
            "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\n{day}SUMMARY:Bir\r\nDESCRIPTION:Not https://zoom.us/j/9\r\nX-GOOGLE-CONFERENCE:https://meet.google.com/abc-defg-hij\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:b\r\n{day}SUMMARY:İki\r\nLOCATION:Oda 3\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        );
        let out = read(&t, at(2026, 12, 1, 0), at(2026, 12, 2, 0), &mut |t, _| t);
        let got: Vec<(String, String)> = crate::calendar::parse_events(&out).into_iter().map(|e| (e.title, e.link)).collect();
        assert_eq!(got, [("Bir".to_string(), "https://meet.google.com/abc-defg-hij".to_string()), ("İki".into(), String::new())]);
    }

    #[test]
    fn yineleme_kurallari() {
        let d = |v: Vec<i64>| v.into_iter().map(|t| civil(t / DAY)).collect::<Vec<_>>();
        assert_eq!(d(expand(at(2026, 1, 31, 9), "FREQ=MONTHLY", at(2026, 6, 1, 0))), [(2026, 1, 31), (2026, 3, 31), (2026, 5, 31)]);
        assert_eq!(d(expand(at(2026, 1, 30, 9), "FREQ=MONTHLY;BYDAY=-1FR", at(2026, 3, 30, 0))), [(2026, 1, 30), (2026, 2, 27), (2026, 3, 27)]);
        assert_eq!(d(expand(at(2024, 5, 6, 9), "FREQ=YEARLY;UNTIL=20260101T000000Z", at(2030, 1, 1, 0))), [(2024, 5, 6), (2025, 5, 6)]);
        assert_eq!(d(expand(at(2026, 12, 29, 9), "FREQ=DAILY;INTERVAL=2;COUNT=3", at(2030, 1, 1, 0))), [(2026, 12, 29), (2026, 12, 31), (2027, 1, 2)]);
        // On yıl önce başlayan haftalık etkinlik bugünde de bulunur.
        assert!(expand(at(2016, 12, 27, 9), "FREQ=WEEKLY", at(2027, 1, 1, 0)).contains(&at(2026, 12, 29, 9)));
        assert_eq!((span("PT1H30M"), span("P1DT2H"), span("P2W")), (5400, DAY + 7200, 14 * DAY));
    }

    #[test]
    fn zaman_dilimi_windows_kitapligiyla() {
        let mut z = Zones::default();
        // New York kışın UTC'den 5, yazın 4 saat geridedir.
        assert_eq!(z.utc(at(2026, 12, 29, 9), "America/New_York"), Some(at(2026, 12, 29, 14)));
        assert_eq!(z.utc(at(2026, 7, 1, 9), "America/New_York"), Some(at(2026, 7, 1, 13)));
        assert_eq!(z.utc(at(2026, 7, 1, 9), "Europe/Istanbul"), Some(at(2026, 7, 1, 6)));
    }

    #[test]
    fn adres_sifreli_saklanir() {
        let secret = b"https://ornek.com/gizli.ics";
        let s = unsafe { seal(secret, false) }.unwrap();
        assert!(!s.windows(5).any(|w| w == b"gizli"));
        assert_eq!(unsafe { seal(&s, true) }.unwrap(), secret);
    }
}
