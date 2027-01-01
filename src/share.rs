//! `--telefon <pencere>`: raftaki dosyaları aynı ağdaki telefona veren, ondan gelenleri alan küçük sunucu.
//!
//! Yalnızca kullanıcı açınca çalışır, tek bir ağ adresini dinler ve adresinde tahmin edilemeyen bir
//! anahtar vardır. Anahtarı bilmeyene hiçbir şey söylemez. Dosyalar internete çıkmaz.

use crate::helper::{send, PHONE};
use crate::json::{quote, Json};
use crate::launch::wide;
use crate::net::encode;
use crate::pages::file_name;
use crate::usage::awake;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, Read, Result, Seek, SeekFrom, Write};
use std::net::{IpAddr, Ipv4Addr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
use windows::Win32::Security::Cryptography::ProcessPrng;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Power::{SetThreadExecutionState, ES_SYSTEM_REQUIRED};

const PAGE: &str = include_str!("../assets/telefon.html");
/// Boşsa başka bir numara seçilir.
const PORT: u16 = 47_800;
/// Bu kadar saniye kullanılmayan bağlantı kapanır.
const IDLE: u64 = 600;
const MOST: usize = 12;
/// Gidip gelen yazının en uzunu (bayt).
pub const TEXT_MAX: usize = 64 << 10;
/// Telefonda duran en çok yazı.
const NOTES: usize = 5;

struct Hub {
    to: isize,
    key: String,
    files: Mutex<Vec<String>>,
    /// Bilgisayardan gönderilen yazılar, en yenisi başta.
    notes: Mutex<Vec<String>>,
    last: AtomicU64,
    open: AtomicUsize,
    /// Haberler sık gönderilmesin.
    told: Mutex<Option<Instant>>,
}

/// Bilgisayarın yerel ağdaki adresi. Sanal ağların ve VPN'in adresine telefon ulaşamaz.
fn address() -> Option<Ipv4Addr> {
    #[cfg(feature = "dev")]
    if std::env::var_os("DENEME_AG").is_none() {
        return Some(Ipv4Addr::LOCALHOST);
    }
    let mut best: Option<(u32, Ipv4Addr)> = None;
    unsafe {
        let mut n = 32 << 10;
        let mut buf = Vec::new();
        for _ in 0..3 {
            buf = vec![0u64; n as usize / 8 + 1];
            match GetAdaptersAddresses(AF_INET.0 as u32, GAA_FLAG_INCLUDE_GATEWAYS, None, Some(buf.as_mut_ptr() as *mut _), &mut n) {
                0 => break,
                // Liste büyüdüyse gereken boy `n` içinde döner.
                111 => continue,
                _ => return guess(),
            }
        }
        let mut at = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while let Some(a) = at.as_ref() {
            at = a.Next;
            // 6 kablolu, 71 kablosuz.
            if a.OperStatus != IfOperStatusUp || !matches!(a.IfType, 6 | 71) || a.FirstGatewayAddress.is_null() {
                continue;
            }
            let mut u = a.FirstUnicastAddress;
            while let Some(one) = u.as_ref() {
                u = one.Next;
                let Some(s) = (one.Address.lpSockaddr as *const SOCKADDR_IN).as_ref().filter(|s| s.sin_family == AF_INET) else { continue };
                let ip = Ipv4Addr::from(s.sin_addr.S_un.S_addr.to_ne_bytes());
                let cost = a.Ipv4Metric + if ip.is_private() { 0 } else { 100_000 };
                if best.is_none_or(|b| cost < b.0) {
                    best = Some((cost, ip));
                }
            }
        }
    }
    best.map(|b| b.1).or_else(guess)
}

/// Dışarı çıkarken kullanılan adres. Hiçbir şey gönderilmez, yalnızca yol sorulur.
fn guess() -> Option<Ipv4Addr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    match s.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

fn key() -> String {
    // Karıştırılan harfler yok; elle yazmak da mümkün olsun.
    const SET: &[u8; 32] = b"abcdefghjkmnpqrstuvwxyz23456789z";
    let mut b = [0u8; 20];
    unsafe {
        let _ = ProcessPrng(&mut b);
    }
    b.iter().map(|x| SET[(x & 31) as usize] as char).collect()
}

pub fn run(to: isize) {
    let tell = |s: &str| send(to, PHONE, s.as_bytes());
    let Some(ip) = address() else { return tell(t!("hata\tAğ bağlantısı yok", "hata\tNo network connection")) };
    let Ok(l) = TcpListener::bind((ip, PORT)).or_else(|_| TcpListener::bind((ip, 0))) else { return tell(t!("hata\tBağlantı açılamadı", "hata\tCould not open the connection")) };
    let port = l.local_addr().map_or(PORT, |a| a.port());
    let hub = Arc::new(Hub { to, key: key(), files: Mutex::default(), notes: Mutex::default(), last: AtomicU64::new(awake()), open: AtomicUsize::new(0), told: Mutex::new(None) });
    tell(&format!("adres\thttp://{ip}:{port}/{}", hub.key));
    let h = hub.clone();
    // Ada girdiden dosya listesini yazar; girdi kapanınca sunucu da biter.
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if let (Some(l), Ok(mut f)) = (line.strip_prefix("liste "), h.files.lock()) {
                *f = l.split('\t').filter(|p| Path::new(p).is_file()).map(String::from).collect();
                h.last.store(awake(), Relaxed);
            }
            if let (Some(Json::Str(t)), Ok(mut n)) = (line.strip_prefix("yazi ").and_then(Json::parse), h.notes.lock()) {
                n.retain(|o| *o != t);
                n.insert(0, t);
                n.truncate(NOTES);
                h.last.store(awake(), Relaxed);
            }
        }
        std::process::exit(0);
    });
    let h = hub.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(30));
        if h.open.load(Relaxed) == 0 && awake().saturating_sub(h.last.load(Relaxed)) > IDLE {
            send(h.to, PHONE, b"bitti");
            std::process::exit(0);
        }
    });
    for s in l.incoming() {
        let Ok(s) = s else { continue };
        let h = hub.clone();
        if h.open.fetch_add(1, Relaxed) >= MOST {
            h.open.fetch_sub(1, Relaxed);
            continue;
        }
        let made = std::thread::Builder::new().stack_size(256 << 10).spawn(move || {
            let _ = h.serve(s);
            h.open.fetch_sub(1, Relaxed);
        });
        if made.is_err() {
            hub.open.fetch_sub(1, Relaxed);
        }
    }
}

/// İstek satırı ve gövdeden önce gereken başlıklar.
#[derive(Debug, PartialEq, Default)]
struct Ask {
    verb: String,
    path: Vec<String>,
    query: String,
    len: Option<u64>,
    range: Option<(u64, Option<u64>)>,
}

fn decode(s: &str) -> Option<String> {
    let (b, mut out, mut i) = (s.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        if b[i] == b'%' {
            out.push(u8::from_str_radix(std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?, 16).ok()?);
            i += 2;
        } else {
            out.push(b[i]);
        }
        i += 1;
    }
    String::from_utf8(out).ok()
}

fn parse(head: &str) -> Option<Ask> {
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let (verb, url) = (first.next()?, first.next()?);
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let mut a = Ask { verb: verb.into(), path: path.strip_prefix('/')?.split('/').filter(|p| !p.is_empty()).map(decode).collect::<Option<_>>()?, query: query.into(), ..Default::default() };
    for l in lines {
        let Some((name, v)) = l.split_once(':') else { continue };
        let v = v.trim();
        match name.to_ascii_lowercase().as_str() {
            "content-length" => a.len = v.parse().ok(),
            "range" => {
                a.range = v.strip_prefix("bytes=").and_then(|r| r.split_once('-')).and_then(|(x, y)| Some((x.parse().ok()?, if y.is_empty() { None } else { Some(y.parse().ok()?) })));
            }
            _ => {}
        }
    }
    Some(a)
}

/// Tarayıcıda açılabilecek türler. Geri kalan her şey yalnızca indirilir.
fn mime(name: &str) -> Option<&'static str> {
    Some(match name.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "wav" => "audio/wav",
        "pdf" => "application/pdf",
        _ => return None,
    })
}

/// Telefondan gelen adı Windows'ta kullanılabilir hale getirir; klasör yolu taşıyamaz.
fn safe_name(s: &str) -> String {
    let s = s.rsplit(['/', '\\']).next().unwrap_or("");
    let mut n: String = s.chars().map(|c| if c.is_control() || "<>:\"|?*".contains(c) { '_' } else { c }).collect();
    // Çok uzun adın uzantısı korunur.
    if n.chars().count() > 120 {
        let ext = n.rsplit_once('.').map(|e| e.1.to_string()).filter(|e| e.chars().count() < 12);
        n = n.chars().take(100).collect();
        if let Some(e) = ext {
            n = format!("{n}.{e}");
        }
    }
    let n = n.trim().trim_end_matches(['.', ' ']).to_string();
    let stem = n.split('.').next().unwrap_or("").trim().to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit());
    if n.is_empty() || n.starts_with('.') || device { format!("_{n}") } else { n }
}

/// Aynı adda dosya varsa "ad (2).uzantı".
fn free_name(dir: &Path, name: &str) -> PathBuf {
    let (stem, ext) = name.rsplit_once('.').map_or((name, String::new()), |(s, e)| (s, format!(".{e}")));
    (1..).map(|i| dir.join(if i == 1 { name.to_string() } else { format!("{stem} ({i}){ext}") })).find(|p| !p.exists()).unwrap_or_default()
}

/// Çalıştırılabilir dosya internetten inmiş sayılır; açarken Windows uyarır.
fn runs(name: &str) -> bool {
    const LIST: [&str; 18] = ["exe", "msi", "bat", "cmd", "com", "scr", "ps1", "vbs", "js", "jse", "wsf", "hta", "lnk", "reg", "jar", "msix", "appx", "iso"];
    name.rsplit_once('.').is_some_and(|e| LIST.contains(&e.1.to_ascii_lowercase().as_str()))
}

/// Telefondaki sayfa, adanın dilinde.
fn page() -> String {
    if crate::lang::en() { PAGE.replacen("lang=\"tr\"", "lang=\"en\"", 1) } else { PAGE.into() }
}

impl Hub {
    fn reply(&self, s: &mut TcpStream, code: &str, kind: &str, more: &str, body: &[u8]) -> Result<()> {
        let head = format!(
            "HTTP/1.1 {code}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\n{more}Connection: close\r\n\r\n",
            body.len()
        );
        s.write_all(head.as_bytes())?;
        s.write_all(body)
    }

    fn missing(&self, s: &mut TcpStream) -> Result<()> {
        self.reply(s, "404 Not Found", "text/plain", "", b"")
    }

    /// Süren aktarımın yüzdesi; saniyede en çok dört kez.
    fn progress(&self, text: &str, done: u64, all: u64) {
        self.last.store(awake(), Relaxed);
        let Ok(mut t) = self.told.lock() else { return };
        if t.is_none_or(|t| t.elapsed() > Duration::from_millis(250)) {
            *t = Some(Instant::now());
            unsafe {
                // Aktarım sürerken bilgisayar uyumasın.
                SetThreadExecutionState(ES_SYSTEM_REQUIRED);
            }
            send(self.to, PHONE, format!("durum\t{text}\t{}", done * 100 / all.max(1)).as_bytes());
        }
    }

    fn serve(&self, mut s: TcpStream) -> Result<()> {
        s.set_read_timeout(Some(Duration::from_secs(30)))?;
        s.set_write_timeout(Some(Duration::from_secs(60)))?;
        let (mut buf, mut chunk) = (Vec::new(), [0u8; 4096]);
        let end = loop {
            let n = s.read(&mut chunk)?;
            if n == 0 || buf.len() > 16 << 10 {
                return Ok(());
            }
            buf.extend_from_slice(&chunk[..n]);
            if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break i;
            }
        };
        let Some(ask) = std::str::from_utf8(&buf[..end]).ok().and_then(parse) else { return self.missing(&mut s) };
        let path: Vec<&str> = ask.path.iter().map(String::as_str).collect();
        let Some((_, path)) = path.split_first().filter(|p| *p.0 == self.key) else { return self.missing(&mut s) };
        match (ask.verb.as_str(), path) {
            ("GET", []) => {
                self.last.store(awake(), Relaxed);
                send(self.to, PHONE, b"bagli");
                let safe = "Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'self'\r\n";
                self.reply(&mut s, "200 OK", "text/html; charset=utf-8", safe, page().as_bytes())
            }
            ("GET", ["liste"]) => {
                let files = self.files.lock().map(|f| f.clone()).unwrap_or_default();
                let all: Vec<String> = files
                    .iter()
                    .map(|f| format!("{{\"ad\":{},\"boy\":{},\"gor\":{}}}", quote(file_name(f)), std::fs::metadata(f).map_or(0, |m| m.len()), mime(f).is_some()))
                    .collect();
                let notes: Vec<String> = self.notes.lock().map(|n| n.iter().map(|t| quote(t)).collect()).unwrap_or_default();
                let body = format!("{{\"dosya\":[{}],\"yazi\":[{}]}}", all.join(","), notes.join(","));
                self.reply(&mut s, "200 OK", "application/json; charset=utf-8", "", body.as_bytes())
            }
            ("GET" | "HEAD", ["d", i, name]) => {
                let file = self.files.lock().ok().and_then(|f| f.get(i.parse::<usize>().ok()?).cloned()).filter(|f| file_name(f) == *name);
                match file {
                    Some(f) => self.give(&mut s, &f, &ask),
                    None => self.missing(&mut s),
                }
            }
            ("PUT", ["u", name]) => match ask.len {
                Some(len) => self.take(&mut s, name, len, &buf[end + 4..]),
                None => self.reply(&mut s, "411 Length Required", "text/plain", "", b""),
            },
            ("PUT", ["y"]) => self.hear(&mut s, ask.len.unwrap_or(0), &buf[end + 4..]),
            _ => self.missing(&mut s),
        }
    }

    /// Telefonda yazılanı adaya iletir.
    fn hear(&self, s: &mut TcpStream, len: u64, first: &[u8]) -> Result<()> {
        if len > TEXT_MAX as u64 {
            // Gelen okunmadan kapatılırsa telefon yanıtı göremez.
            let left = len.saturating_sub(first.len() as u64).min(4 << 20);
            std::io::copy(&mut Read::by_ref(s).take(left), &mut std::io::sink())?;
            return self.reply(s, "413 Content Too Large", "text/plain; charset=utf-8", "", t!("Yazı çok uzun", "The text is too long").as_bytes());
        }
        let mut body = first[..first.len().min(len as usize)].to_vec();
        let had = body.len();
        body.resize(len as usize, 0);
        s.read_exact(&mut body[had..])?;
        match String::from_utf8(body).ok().filter(|t| !t.trim().is_empty()) {
            Some(text) => {
                self.last.store(awake(), Relaxed);
                send(self.to, PHONE, format!("yazi\t{}", text.trim()).as_bytes());
                self.reply(s, "200 OK", "text/plain", "", b"")
            }
            None => self.reply(s, "400 Bad Request", "text/plain; charset=utf-8", "", t!("Yazı boş", "The text is empty").as_bytes()),
        }
    }

    /// Dosyayı telefona gönderir. Videolar parça parça istenebilir.
    fn give(&self, s: &mut TcpStream, path: &str, ask: &Ask) -> Result<()> {
        let mut f = File::open(path)?;
        let (all, name) = (f.metadata()?.len(), file_name(path));
        let (from, to) = match ask.range {
            Some((a, b)) if a < all => (a, b.map_or(all, |b| (b + 1).min(all)).max(a)),
            Some(_) => return self.reply(s, "416 Range Not Satisfiable", "text/plain", &format!("Content-Range: bytes */{all}\r\n"), b""),
            None => (0, all),
        };
        let show = mime(name).filter(|_| ask.query != "indir");
        let head = format!(
            "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\n{}Accept-Ranges: bytes\r\nContent-Disposition: {}; filename*=UTF-8''{}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
            if ask.range.is_some() { "206 Partial Content" } else { "200 OK" },
            show.unwrap_or("application/octet-stream"),
            to - from,
            if ask.range.is_some() { format!("Content-Range: bytes {from}-{}/{all}\r\n", (to - 1).max(from)) } else { String::new() },
            if show.is_some() { "inline" } else { "attachment" },
            encode(name)
        );
        s.write_all(head.as_bytes())?;
        if ask.verb == "HEAD" {
            return Ok(());
        }
        f.seek(SeekFrom::Start(from))?;
        let (mut buf, mut left) = (vec![0u8; 256 << 10], to - from);
        while left > 0 {
            let n = f.read(&mut buf[..left.min(256 << 10) as usize])?;
            if n == 0 {
                break;
            }
            s.write_all(&buf[..n])?;
            left -= n as u64;
            self.progress(&tf!("Gönderiliyor: {name}", "Sending: {name}"), to - from - left, to - from);
        }
        send(self.to, PHONE, format!("gitti\t{name}").as_bytes());
        Ok(())
    }

    /// Telefondan gelen dosyayı İndirilenler klasörüne yazar. Yarım kalan silinir.
    fn take(&self, s: &mut TcpStream, name: &str, len: u64, first: &[u8]) -> Result<()> {
        let refuse = |s: &mut TcpStream, why: &str| self.reply(s, "507 Insufficient Storage", "text/plain; charset=utf-8", "", why.as_bytes());
        let Some(dir) = crate::fresh::folder() else { return refuse(s, t!("İndirilenler klasörü bulunamadı", "The Downloads folder was not found")) };
        let mut room = 0;
        unsafe {
            let _ = GetDiskFreeSpaceExW(PCWSTR(wide(&dir.display().to_string()).as_ptr()), Some(&mut room), None, None);
        }
        if room < len.saturating_add(200 << 20) {
            return refuse(s, t!("Bilgisayarda yer kalmadı", "The computer has no space left"));
        }
        let name = safe_name(name);
        // Uzantısı bilerek farklı: yarım dosya "indi" diye haber verilmesin.
        let half = free_name(&dir, &format!("{name}.telefon"));
        let done = (|| -> Result<PathBuf> {
            let mut f = OpenOptions::new().write(true).create_new(true).open(&half)?;
            let first = &first[..first.len().min(len as usize)];
            f.write_all(first)?;
            let (mut buf, mut got) = (vec![0u8; 256 << 10], first.len() as u64);
            while got < len {
                let n = s.read(&mut buf[..(len - got).min(256 << 10) as usize])?;
                if n == 0 {
                    return Err(std::io::ErrorKind::UnexpectedEof.into());
                }
                f.write_all(&buf[..n])?;
                got += n as u64;
                self.progress(&tf!("Geliyor: {name}", "Receiving: {name}"), got, len);
            }
            drop(f);
            if runs(&name) {
                let mut mark = half.clone().into_os_string();
                mark.push(":Zone.Identifier");
                let _ = std::fs::write(mark, "[ZoneTransfer]\r\nZoneId=3\r\n");
            }
            let to = free_name(&dir, &name);
            std::fs::rename(&half, &to)?;
            Ok(to)
        })();
        match done {
            Ok(p) => {
                send(self.to, PHONE, format!("geldi\t{}", p.display()).as_bytes());
                self.reply(s, "200 OK", "text/plain", "", b"")
            }
            Err(e) => {
                let _ = std::fs::remove_file(&half);
                send(self.to, PHONE, format!("yarim\t{name}").as_bytes());
                let _ = refuse(s, t!("Dosya yazılamadı", "The file could not be written"));
                Err(e)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn istek_ayristirilir() {
        let a = parse("GET /abc/d/2/%C5%9Eark%C4%B1%20a.mp3?indir HTTP/1.1\r\nHost: x\r\nRANGE: bytes=5-\r\nContent-Length: 12").unwrap();
        assert_eq!(a.path, ["abc", "d", "2", "Şarkı a.mp3"]);
        assert_eq!((a.query.as_str(), a.range, a.len), ("indir", Some((5, None)), Some(12)));
        for bad in ["", "GET", "GET abc HTTP/1.1", "GET /%zz HTTP/1.1", "GET /%ff HTTP/1.1"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn gelen_ad_klasorden_cikamaz() {
        for (a, b) in [
            ("../../Windows/x.dll", "x.dll"),
            ("..\\..\\a.txt", "a.txt"),
            ("C:\\a.txt", "a.txt"),
            ("..", "_"),
            ("", "_"),
            ("con.txt", "_con.txt"),
            ("LPT1", "_LPT1"),
            ("a:gizli.txt", "a_gizli.txt"),
            ("Tatil fotoğrafı.jpg", "Tatil fotoğrafı.jpg"),
            ("nokta. . ", "nokta"),
        ] {
            assert_eq!(safe_name(a), b, "{a}");
        }
        let long = safe_name(&format!("{}.jpeg", "ş".repeat(300)));
        assert!(long.ends_with(".jpeg") && long.chars().count() < 120);
    }

    #[test]
    fn telefon_sayfasi_adanin_dilinde() {
        assert!(page().contains("<html lang=\"tr\">"));
        crate::lang::in_english(|| assert!(page().contains("<html lang=\"en\">")));
    }

    #[test]
    fn yazi_iki_yone_gider() {
        let hub = Hub { to: 0, key: "k".into(), files: Mutex::default(), notes: Mutex::new(vec!["https://a.co \"x\"".into()]), last: AtomicU64::new(0), open: AtomicUsize::new(0), told: Mutex::new(None) };
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let ask = |head: &str, body: &[u8]| {
            let mut c = TcpStream::connect(l.local_addr().unwrap()).unwrap();
            c.write_all(format!("{head} HTTP/1.1\r\nContent-Length: {}\r\n\r\n", body.len()).as_bytes()).unwrap();
            c.write_all(body).unwrap();
            let _ = hub.serve(l.accept().unwrap().0);
            let mut s = String::new();
            let _ = c.read_to_string(&mut s);
            s
        };
        assert!(ask("GET /k/liste", b"").ends_with("{\"dosya\":[],\"yazi\":[\"https://a.co \\\"x\\\"\"]}"));
        assert!(ask("PUT /k/y", "Merhaba ş".as_bytes()).starts_with("HTTP/1.1 200"));
        for bad in [&b""[..], b" \n", b"\xff\xfe"] {
            assert!(ask("PUT /k/y", bad).starts_with("HTTP/1.1 400"));
        }
        assert!(ask("PUT /baska/y", b"a").starts_with("HTTP/1.1 404"));
        assert!(ask("PUT /k/y", &vec![b'a'; TEXT_MAX + 1]).starts_with("HTTP/1.1 413"));
    }

    #[test]
    fn anahtar_her_seferinde_baska() {
        let (a, b) = (key(), key());
        assert!(a.len() == 20 && a != b && a.bytes().all(|c| c.is_ascii_alphanumeric()));
    }
}
