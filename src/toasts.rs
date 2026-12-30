//! Windows bildirimleri.
//!
//! Windows kendi bildirim merkezini kullanıcının klasöründeki küçük bir veritabanında tutar. Burada
//! yalnızca okunur; hiçbir şey değiştirilmez ve hiçbir yere gönderilmez.

use crate::ics::utc_to_local;
use crate::launch::wide;
use std::ffi::{c_char, c_int, c_void, CString};
use windows::core::{s, w, PCWSTR};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::Shell::*;

pub struct Toast {
    pub order: i64,
    /// Geldiği yerel zaman (saniye).
    pub at: i64,
    pub app: String,
    pub title: String,
    pub body: String,
}

type Db = *mut c_void;

/// Windows'un içindeki SQLite.
struct Sql {
    open: unsafe extern "C" fn(*const c_char, *mut Db, c_int, *const c_char) -> c_int,
    prepare: unsafe extern "C" fn(Db, *const c_char, c_int, *mut Db, *mut *const c_char) -> c_int,
    step: unsafe extern "C" fn(Db) -> c_int,
    int: unsafe extern "C" fn(Db, c_int) -> i64,
    blob: unsafe extern "C" fn(Db, c_int) -> *const u8,
    len: unsafe extern "C" fn(Db, c_int) -> c_int,
    done: unsafe extern "C" fn(Db) -> c_int,
    close: unsafe extern "C" fn(Db) -> c_int,
}

type Raw = unsafe extern "system" fn() -> isize;

impl Sql {
    fn load() -> Option<Sql> {
        unsafe {
            let lib = LoadLibraryW(w!("winsqlite3.dll")).ok()?;
            let f = |n| GetProcAddress(lib, n);
            Some(Sql {
                open: std::mem::transmute::<Raw, _>(f(s!("sqlite3_open_v2"))?),
                prepare: std::mem::transmute::<Raw, _>(f(s!("sqlite3_prepare_v2"))?),
                step: std::mem::transmute::<Raw, _>(f(s!("sqlite3_step"))?),
                int: std::mem::transmute::<Raw, _>(f(s!("sqlite3_column_int64"))?),
                blob: std::mem::transmute::<Raw, _>(f(s!("sqlite3_column_blob"))?),
                len: std::mem::transmute::<Raw, _>(f(s!("sqlite3_column_bytes"))?),
                done: std::mem::transmute::<Raw, _>(f(s!("sqlite3_finalize"))?),
                close: std::mem::transmute::<Raw, _>(f(s!("sqlite3_close"))?),
            })
        }
    }
}

/// `after` sırasından sonra gelen bildirimler, en yeni başta. Okunamazsa `None`.
pub fn read(after: i64, most: usize) -> Option<Vec<Toast>> {
    let sql = Sql::load()?;
    let file = std::env::var("LOCALAPPDATA").ok()? + "\\Microsoft\\Windows\\Notifications\\wpndatabase.db";
    let (file, ask) = (
        CString::new(file).ok()?,
        CString::new(format!(
            "SELECT n.[Order], n.ArrivalTime, h.PrimaryId, n.Payload FROM Notification n JOIN NotificationHandler h ON h.RecordId = n.HandlerId \
             WHERE n.Type = 'toast' AND n.[Order] > {after} ORDER BY n.[Order] DESC LIMIT {most}"
        ))
        .ok()?,
    );
    unsafe {
        let (mut db, mut q) = (std::ptr::null_mut(), std::ptr::null_mut());
        // 1: yalnızca okuma.
        let mut out = None;
        if (sql.open)(file.as_ptr(), &mut db, 1, std::ptr::null()) == 0 && (sql.prepare)(db, ask.as_ptr(), -1, &mut q, std::ptr::null_mut()) == 0 {
            let mut list = Vec::new();
            let text = |i: c_int| -> String {
                let (p, n) = ((sql.blob)(q, i), (sql.len)(q, i).max(0) as usize);
                if p.is_null() { String::new() } else { String::from_utf8_lossy(std::slice::from_raw_parts(p, n)).into_owned() }
            };
            // 100: satır var.
            while (sql.step)(q) == 100 {
                let (title, body) = words(&text(3));
                if !title.is_empty() || !body.is_empty() {
                    let at = utc_to_local((sql.int)(q, 1) / 10_000_000 - 11_644_473_600);
                    list.push(Toast { order: (sql.int)(q, 0), at, app: text(2), title, body });
                }
            }
            out = Some(list);
            (sql.done)(q);
        }
        (sql.close)(db);
        out
    }
}

/// Bildirimin XML'indeki yazılar: ilki başlık, kalanı metin.
fn words(xml: &str) -> (String, String) {
    let mut all = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find("<text") {
        rest = &rest[i + 5..];
        let Some(open) = rest.find('>') else { break };
        let (head, tail) = rest.split_at(open);
        rest = &tail[1..];
        // <text/> boştur; <textbox> gibi başka etiketler sayılmaz.
        if head.ends_with('/') || !(head.is_empty() || head.starts_with(char::is_whitespace)) {
            continue;
        }
        let Some(end) = rest.find("</text>") else { break };
        // "via Chrome" gibi kaynak satırları asıl yazı değildir.
        if !head.contains("attribution") {
            let s = unescape(&rest[..end]);
            if !s.is_empty() {
                all.push(s);
            }
        }
        rest = &rest[end..];
    }
    let title = if all.is_empty() { String::new() } else { all.remove(0) };
    (title, all.join(" · "))
}

fn unescape(s: &str) -> String {
    let s = s.trim().trim_start_matches("<![CDATA[").trim_end_matches("]]>");
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out += &rest[..i];
        rest = &rest[i..];
        let Some(end) = rest.find(';').filter(|e| *e < 12) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let code = &rest[1..end];
        match code {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            _ => {
                let n = code.strip_prefix("#x").map_or_else(|| code.strip_prefix('#').and_then(|d| d.parse().ok()), |h| u32::from_str_radix(h, 16).ok());
                out.extend(n.and_then(char::from_u32));
            }
        }
        rest = &rest[end + 1..];
    }
    out += rest;
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Bildirimi gönderen programın adı.
pub fn app_name(id: &str) -> String {
    unsafe {
        let path = wide(&format!("shell:AppsFolder\\{id}"));
        if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(path.as_ptr()), None) {
            if let Ok(p) = item.GetDisplayName(SIGDN_NORMALDISPLAY) {
                let s = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as *const _));
                if !s.is_empty() {
                    return s;
                }
            }
        }
    }
    if id.contains("SystemToast") || id.starts_with("Windows.") {
        return "Windows".into();
    }
    let tail = id.split('!').next_back().unwrap_or(id);
    tail.rsplit(['.', '\\']).find(|p| !p.is_empty() && !p.eq_ignore_ascii_case("exe")).unwrap_or(tail).to_string()
}

/// Adaya gönderilen satır: sıra, zaman, program kimliği, program adı, başlık, metin.
pub fn line(t: &Toast) -> String {
    let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
    format!("{}\t{}\t{}\t{}\t{}\t{}\n", t.order, t.at, t.app, clean(&app_name(&t.app)), clean(&t.title), clean(&t.body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bildirim_yazilari_ayiklanir() {
        let x = "<toast><visual><binding template=\"ToastGeneric\"><text hint-maxLines=\"1\">Ay&#x15F;e &amp; Ali</text><text/><text>Merhaba\n dünya</text><text placement=\"attribution\">via Chrome</text></binding></visual><actions><input id=\"t\" type=\"text\"/></actions></toast>";
        assert_eq!(words(x), ("Ayşe & Ali".into(), "Merhaba dünya".into()));
        assert_eq!(words("<toast/>"), (String::new(), String::new()));
    }

    #[test]
    fn windows_veritabani_okunur() {
        // İçerik yazdırılmaz; yalnızca açılabildiği denenir.
        assert!(read(0, 3).is_some_and(|v| v.len() <= 3));
    }
}
