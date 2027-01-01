//! Kendini yenileme. Günde bir kez GitHub'daki son sürüme bakılır; yenisi varsa ada haber verir.
//!
//! Hiçbir şey sorulmadan kurulmaz. Düğmeye basılınca ayrı bir süreç dosyayı indirir, özetini GitHub'ın
//! bildirdiğiyle karşılaştırır, ada kapanınca yerine koyup yeniden açar. Yenisi açılmazsa eskisi geri konur.

use crate::helper::{send, UPDATE};
use crate::launch::wide;
use crate::net;
use crate::time::today;
use crate::ui::{Live, Ui, APP_QUIT};
use crate::pen::Later;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Data::Json::JsonObject;
use windows::Win32::Foundation::*;
use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const PAGE: &str = "https://github.com/controltools/control-wheel/releases/latest";
/// Bundan büyük dosya indirilmez.
const MOST: usize = 64 << 20;
/// Aynı sürüm bu kadar günde bir hatırlatılır.
const REMIND: i64 = 3;

type Version = (u32, u32, u32);

/// "v1.4.0" ya da "1.4.0".
fn version(s: &str) -> Option<Version> {
    let v: Vec<u32> = s.strip_prefix('v').unwrap_or(s).split('.').map(|n| n.parse().ok()).collect::<Option<_>>()?;
    let [a, b, c] = v[..] else { return None };
    Some((a, b, c))
}

fn current() -> Version {
    version(env!("CARGO_PKG_VERSION")).unwrap_or_default()
}

// ---- GitHub ----

struct Latest {
    version: Version,
    url: String,
    /// SHA-256, küçük harfli onaltılık.
    hash: String,
}

fn repo() -> String {
    #[cfg(feature = "dev")]
    if let Ok(r) = std::env::var("DENEME_DEPO") {
        return r;
    }
    "controltools/control-wheel".into()
}

fn asset() -> String {
    #[cfg(feature = "dev")]
    if let Ok(r) = std::env::var("DENEME_DOSYA") {
        return r;
    }
    "Control-Wheel.exe".into()
}

/// Son sürüm. Hiç yayın yoksa boş, siteye ulaşılamadıysa hata.
fn latest() -> Result<Option<Latest>, &'static str> {
    #[cfg(feature = "dev")]
    if let Ok(dir) = std::env::var("DENEME_YAYIN") {
        let text = fs::read_to_string(Path::new(&dir).join("latest.json")).map_err(|_| "ag")?;
        return parse(&text, &repo(), &asset()).map(Some).ok_or("bozuk");
    }
    match net::ask(&format!("https://api.github.com/repos/{}/releases/latest", repo())) {
        Ok(t) => parse(&t, &repo(), &asset()).map(Some).ok_or("bozuk"),
        Err(404) => Ok(None),
        Err(_) => Err("ag"),
    }
}

fn parse(text: &str, repo: &str, asset: &str) -> Option<Latest> {
    let o = JsonObject::Parse(&HSTRING::from(text)).ok()?;
    let s = |o: &JsonObject, k: &str| o.GetNamedString(&HSTRING::from(k)).ok().map(|s| s.to_string_lossy());
    let version = version(&s(&o, "tag_name")?)?;
    let files = o.GetNamedArray(&HSTRING::from("assets")).ok()?;
    let file = (0..files.Size().ok()?).filter_map(|i| files.GetObjectAt(i).ok()).find(|f| s(f, "name").as_deref() == Some(asset))?;
    let url = s(&file, "browser_download_url")?;
    let hash = s(&file, "digest")?.strip_prefix("sha256:")?.to_lowercase();
    // Yalnızca bu deponun kendi yayınından ve özeti belli olan dosya indirilir.
    let ours = url.starts_with(&format!("https://github.com/{repo}/releases/download/"));
    (ours && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then_some(Latest { version, url, hash })
}

fn download(url: &str) -> Option<Vec<u8>> {
    #[cfg(feature = "dev")]
    if let Ok(dir) = std::env::var("DENEME_YAYIN") {
        return fs::read(Path::new(&dir).join(asset())).ok();
    }
    net::bytes(url, MOST)
}

fn sha256(data: &[u8]) -> Option<String> {
    let mut out = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out) }.ok().ok()?;
    Some(out.iter().map(|b| format!("{b:02x}")).collect())
}

/// Dosyanın içine yazılmış sürüm.
fn version_of(path: &Path) -> Option<Version> {
    let file = wide(&path.to_string_lossy());
    unsafe {
        let n = GetFileVersionInfoSizeW(PCWSTR(file.as_ptr()), None);
        if n == 0 {
            return None;
        }
        let mut buf = vec![0u8; n as usize];
        GetFileVersionInfoW(PCWSTR(file.as_ptr()), None, n, buf.as_mut_ptr() as *mut _).ok()?;
        let (mut p, mut len) = (std::ptr::null_mut(), 0);
        let ok = VerQueryValueW(buf.as_ptr() as *const _, w!("\\"), &mut p, &mut len).as_bool();
        if !ok || (len as usize) < size_of::<VS_FIXEDFILEINFO>() {
            return None;
        }
        let v = std::ptr::read_unaligned(p as *const VS_FIXEDFILEINFO);
        Some((v.dwFileVersionMS >> 16, v.dwFileVersionMS & 0xFFFF, v.dwFileVersionLS >> 16))
    }
}

// ---- süreçler ----

/// `--surum <pencere>`: son sürüme bakıp haber verir.
pub fn check(to: isize) {
    let say = match latest() {
        Ok(Some(l)) if l.version > current() => format!("yeni\t{}.{}.{}", l.version.0, l.version.1, l.version.2),
        Ok(_) => "guncel".into(),
        Err(why) => why.into(),
    };
    send(to, UPDATE, say.as_bytes());
}

fn beside(exe: &Path, tail: &str) -> PathBuf {
    let mut s = exe.as_os_str().to_owned();
    s.push(".");
    s.push(tail);
    s.into()
}

/// Yarım kalmış ya da işi bitmiş dosyaları siler.
fn clean() {
    if let Ok(exe) = std::env::current_exe() {
        for tail in ["eski", "yeni"] {
            let _ = fs::remove_file(beside(&exe, tail));
        }
    }
}

/// `--guncelle <pencere>`: indirir, denetler, ada kapanınca yerine koyup açar.
pub fn install(to: isize) {
    let say = |s: &str| send(to, UPDATE, s.as_bytes());
    let Ok(exe) = std::env::current_exe() else { return say("klasor") };
    let new = beside(&exe, "yeni");
    // Klasöre yazılamıyorsa boşuna indirilmesin.
    if fs::write(&new, b"").is_err() {
        return say("klasor");
    }
    if let Err(why) = fetch(&new) {
        let _ = fs::remove_file(&new);
        return say(why);
    }
    // Açık olan adanın kapanması beklenir; meşgulse kapanmaz ve hiçbir şey değişmez.
    let closed = unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(HWND(to as _), Some(&mut pid));
        match OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            Ok(h) if pid != 0 => {
                say("hazir");
                let r = WaitForSingleObject(h, 15_000);
                let _ = CloseHandle(h);
                r == WAIT_OBJECT_0
            }
            _ => false,
        }
    };
    if !closed {
        let _ = fs::remove_file(&new);
        return;
    }
    let old = beside(&exe, "eski");
    let _ = fs::remove_file(&old);
    if !swap(&exe, &new, &old) {
        let _ = fs::remove_file(&new);
        let _ = start(&exe, "--geri");
        return;
    }
    if start(&exe, "--yenilendi").is_some_and(settled) {
        return;
    }
    // Yeni sürüm açılamadı: eskisi geri konur.
    let _ = retry(|| fs::remove_file(&exe));
    let _ = retry(|| fs::rename(&old, &exe));
    let _ = start(&exe, "--geri");
}

/// Son sürümü `to` dosyasına indirir; özeti ya da sürümü tutmazsa hata.
fn fetch(to: &Path) -> Result<(), &'static str> {
    let l = latest()?.filter(|l| l.version > current()).ok_or("guncel")?;
    let data = download(&l.url).ok_or("ag")?;
    if sha256(&data).as_deref() != Some(l.hash.as_str()) || !data.starts_with(b"MZ") {
        return Err("bozuk");
    }
    fs::write(to, &data).map_err(|_| "klasor")?;
    // Diske doğru yazıldığı da denetlenir.
    let ok = fs::read(to).is_ok_and(|d| d == data) && version_of(to) == Some(l.version);
    ok.then_some(()).ok_or("bozuk")
}

/// Çalışan bir dosyanın adı değiştirilebilir, bu yüzden eskisi silinmeden kenara alınır.
fn swap(exe: &Path, new: &Path, old: &Path) -> bool {
    if retry(|| fs::rename(exe, old)).is_err() {
        return false;
    }
    if retry(|| fs::rename(new, exe)).is_ok() {
        return true;
    }
    let _ = retry(|| fs::rename(old, exe));
    false
}

/// Virüs tarayıcı ya da OneDrive dosyayı kısa süre tutabilir.
fn retry(f: impl Fn() -> std::io::Result<()>) -> std::io::Result<()> {
    for _ in 0..20 {
        if f().is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    f()
}

fn start(exe: &Path, arg: &str) -> Option<Child> {
    use std::os::windows::process::CommandExt;
    const NORMAL: u32 = 0x20;
    Command::new(exe).arg(arg).creation_flags(NORMAL).spawn().ok()
}

/// Yeni sürüm penceresini açıp iki saniye ayakta kaldı mı?
fn settled(mut child: Child) -> bool {
    let begun = Instant::now();
    let mut seen: Option<Instant> = None;
    while begun.elapsed() < Duration::from_secs(20) {
        if let Ok(Some(code)) = child.try_wait() {
            // Açıldıktan sonra kullanıcı kapatmış olabilir.
            return code.success() && seen.is_some();
        }
        if seen.is_none() {
            let mut pid = 0;
            unsafe {
                if let Ok(h) = FindWindowW(crate::ui::CLASS, None) {
                    GetWindowThreadProcessId(h, Some(&mut pid));
                }
            }
            seen = (pid == child.id()).then(Instant::now);
        }
        if seen.is_some_and(|s| s.elapsed() > Duration::from_secs(2)) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    true
}

/// Geliştirme: bir deponun son yayınını okuyup dosyasını indirir, hiçbir şey kurmaz.
#[cfg(feature = "dev")]
pub fn try_download() {
    match latest() {
        Ok(Some(l)) => {
            let d = download(&l.url).unwrap_or_default();
            println!("{:?} {} bayt, ozet {}", l.version, d.len(), if sha256(&d).as_deref() == Some(l.hash.as_str()) { "tuttu" } else { "TUTMADI" });
        }
        Ok(None) => println!("yayin yok"),
        Err(e) => println!("hata: {e}"),
    }
}

// ---- ada ----

#[derive(Default, Clone, Copy, PartialEq)]
pub enum Step {
    #[default]
    Idle,
    /// Elle bakılıyor.
    Looking,
    Latest,
    Failed,
    Loading(Instant),
}

impl Ui {
    /// Bilinen yeni sürüm.
    fn newer(&self) -> Option<&str> {
        version(&self.set.update_new).filter(|v| *v > current()).map(|_| self.set.update_new.as_str())
    }

    fn loading(&self) -> bool {
        matches!(self.update, Step::Loading(at) if at.elapsed() < Duration::from_secs(600))
    }

    /// Saatte bir çağrılır, günde bir kez bakar. İnternet yoksa sonraki saat yeniden denenir.
    pub fn daily_update(&mut self) {
        if self.loading() {
            return;
        }
        clean();
        if !self.set.update || self.full {
            return;
        }
        if self.set.update_day != today() {
            self.update_run("--surum");
        } else {
            self.tell_update();
        }
    }

    fn update_run(&self, mode: &str) {
        use std::os::windows::process::CommandExt;
        const BELOW_NORMAL: u32 = 0x4000;
        if let Ok(exe) = std::env::current_exe() {
            let _ = Command::new(exe).args([mode, &(self.hwnd.0 as isize).to_string()]).creation_flags(BELOW_NORMAL).spawn();
        }
    }

    fn tell_update(&mut self) {
        let Some(v) = self.newer().map(String::from) else { return };
        if (today() - self.set.update_told).abs() < REMIND {
            return;
        }
        self.set.update_told = today();
        self.save_settings();
        self.show_or_wait(Live { glyph: '\u{E896}', text: t!("Yeni sürüm hazır", "New version ready").into(), note: v, later: Some(Later::Update), ..Default::default() }, 15_000);
    }

    pub fn update_came(&mut self, text: &str) {
        let by_hand = self.update == Step::Looking;
        let loading = self.loading();
        match text.split_once('\t').unwrap_or((text, "")) {
            ("yeni", v) => {
                if self.set.update_new != v {
                    self.set.update_told = 0;
                }
                self.set.update_new = v.into();
                self.set.update_day = today();
                self.update = Step::Idle;
                if by_hand {
                    // Düğmenin kendisi değişti; ayrıca bildirim gerekmez.
                    self.set.update_told = today();
                }
                self.save_settings();
                self.tell_update();
            }
            ("guncel", _) => {
                self.set.update_new.clear();
                self.set.update_day = today();
                self.update = if by_hand || loading { Step::Latest } else { Step::Idle };
                self.save_settings();
                if loading {
                    self.update_says(t!("Program güncel", "Up to date"), t!("Daha yeni bir sürüm yok", "There is no newer version"));
                }
            }
            ("hazir", _) => match self.update_waits() {
                Some(why) => {
                    self.update = Step::Idle;
                    self.update_says(t!("Şimdi güncellenemedi", "Could not update now"), why);
                }
                None => unsafe {
                    self.save_settings();
                    let _ = PostMessageW(Some(self.hwnd), APP_QUIT, WPARAM(0), LPARAM(0));
                },
            },
            (why, _) => {
                self.update = if by_hand { Step::Failed } else { Step::Idle };
                if loading {
                    match why {
                        "klasor" => {
                            self.launch("yeni", PAGE, Live { glyph: '\u{E896}', text: t!("İndirme sayfası açılıyor", "Opening the download page").into(), sub: t!("Programın klasörüne yazılamadı", "Could not write to the app's folder").into(), ..Default::default() });
                        }
                        "ag" => self.update_says(t!("Güncelleme indirilemedi", "Could not download the update"), t!("İnterneti denetleyip yeniden dene", "Check the internet and try again")),
                        _ => self.update_says(t!("Güncellenemedi", "Could not update"), t!("İnen dosya doğrulanamadı, kurulmadı", "The download could not be verified, not installed")),
                    }
                }
            }
        }
        self.wake();
    }

    fn update_says(&mut self, text: &str, sub: &str) {
        self.show_or_wait(Live { glyph: '\u{E896}', text: text.into(), sub: sub.into(), ..Default::default() }, 6000);
    }

    /// Kapanınca yarıda kalacak bir iş varsa ne yapılacağı.
    fn update_waits(&self) -> Option<&'static str> {
        if self.rec.on() {
            Some(t!("Önce ekran kaydını bitir", "Stop the screen recording first"))
        } else if self.phone.on() {
            Some(t!("Önce telefon bağlantısını kapat", "Close the phone connection first"))
        } else if self.data.timer.is_some() {
            Some(t!("Önce geri sayımın bitmesini bekle", "Wait for the timer to finish first"))
        } else if self.kit.waiting() {
            Some(t!("Önce bilgisayarı kapatmaktan vazgeç", "Cancel the shutdown first"))
        } else if self.full {
            Some(t!("Tam ekrandan çıkınca yeniden dene", "Try again after leaving full screen"))
        } else {
            None
        }
    }

    pub fn update_now(&mut self) {
        if self.loading() {
            return;
        }
        if let Some(why) = self.update_waits() {
            return self.show_live(Live { glyph: '\u{E896}', text: t!("Şimdi güncellenemez", "Cannot update now").into(), sub: why.into(), ..Default::default() }, 6000);
        }
        self.update = Step::Loading(Instant::now());
        self.update_run("--guncelle");
        self.show_live(Live { glyph: '\u{E896}', text: t!("Güncelleme indiriliyor", "Downloading the update").into(), sub: t!("Ada birazdan yeni sürümle açılacak", "The island will reopen with the new version").into(), ..Default::default() }, 30_000);
    }

    /// Ayarlardaki düğme: yeni sürüm varsa kurar, yoksa bakar.
    pub fn update_act(&mut self) {
        if self.newer().is_some() {
            self.update_now();
        } else if !self.loading() && self.update != Step::Looking {
            self.update = Step::Looking;
            self.update_run("--surum");
        }
    }

    /// Ayarlardaki düğmenin yazısı ve parlak olup olmadığı.
    pub fn update_label(&self) -> (String, bool) {
        let now = env!("CARGO_PKG_VERSION");
        if self.loading() {
            return (t!("İndiriliyor…", "Downloading…").into(), false);
        }
        if let Some(v) = self.newer() {
            return (tf!("{v} sürümüne güncelle", "Update to {v}"), true);
        }
        let s = match self.update {
            Step::Looking => t!("Bakılıyor…", "Checking…").into(),
            Step::Latest => tf!("Sürüm {now} güncel", "Version {now} is current"),
            Step::Failed => t!("GitHub'a ulaşılamadı", "Could not reach GitHub").into(),
            _ => tf!("Sürüm {now}, yenisine bak", "Version {now}, check for new"),
        };
        (s, false)
    }

    /// Güncellemeden sonraki ilk açılış.
    pub fn after_update(&mut self, ok: bool) {
        let l = if ok {
            Live { glyph: '\u{E73E}', text: t!("Güncellendi", "Updated").into(), note: env!("CARGO_PKG_VERSION").into(), ..Default::default() }
        } else {
            Live { glyph: '\u{E896}', text: t!("Güncellenemedi", "Could not update").into(), sub: t!("Eski sürüm yeniden açıldı", "The old version was opened again").into(), ..Default::default() }
        };
        self.show_live(l, 6000);
    }

    #[cfg(feature = "dev")]
    pub fn sample_update(&mut self, on: bool) {
        self.set.update_new = if on { "9.9.9".into() } else { String::new() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surumler_karsilastirilir() {
        assert_eq!(version("v1.4.0"), Some((1, 4, 0)));
        assert!(version("1.10.0") > version("1.9.9") && version("2.0.0") > version("1.99.99"));
        for bad in ["", "1.4", "1.4.0.1", "1.4.x", "v", "yeni", "1.4.-1"] {
            assert_eq!(version(bad), None, "{bad}");
        }
        assert!(current() > (0, 0, 0));
    }

    #[test]
    fn yalnizca_kendi_yayinindan_ve_ozetli_dosya_alinir() {
        let hash = "ab".repeat(32);
        let make = |tag: &str, name: &str, url: &str, digest: &str| format!(r#"{{"tag_name":"{tag}","assets":[{{"name":"SHA256.txt","browser_download_url":"x","digest":null}},{{"name":"{name}","browser_download_url":"{url}","digest":"{digest}"}}]}}"#);
        let url = "https://github.com/a/b/releases/download/v1.5.0/P.exe";
        let ok = parse(&make("v1.5.0", "P.exe", url, &format!("sha256:{hash}")), "a/b", "P.exe").unwrap();
        assert_eq!((ok.version, ok.url.as_str(), ok.hash.as_str()), ((1, 5, 0), url, hash.as_str()));
        for (tag, name, u, d) in [
            ("v1.5.0", "P.exe", "https://github.com/baska/b/releases/download/v1.5.0/P.exe", format!("sha256:{hash}")),
            ("v1.5.0", "P.exe", "http://github.com/a/b/releases/download/v1.5.0/P.exe", format!("sha256:{hash}")),
            ("v1.5.0", "P.exe", url, "sha256:kisa".into()),
            ("v1.5.0", "P.exe", url, format!("md5:{hash}")),
            ("v1.5.0", "Baska.exe", url, format!("sha256:{hash}")),
            ("son", "P.exe", url, format!("sha256:{hash}")),
        ] {
            assert!(parse(&make(tag, name, u, &d), "a/b", "P.exe").is_none(), "{tag} {name} {u} {d}");
        }
        assert!(parse("bozuk", "a/b", "P.exe").is_none());
    }

    /// Tutmazsa yayımlanan dosya "içindeki sürüm başka" diye hiç kurulmaz.
    #[test]
    fn dosyanin_surumu_programinkiyle_ayni() {
        let (rc, (a, b, c), v) = (include_str!("../assets/app.rc"), current(), env!("CARGO_PKG_VERSION"));
        for want in [format!("FILEVERSION {a},{b},{c},0"), format!("PRODUCTVERSION {a},{b},{c},0"), format!("\"FileVersion\", \"{v}\""), format!("\"ProductVersion\", \"{v}\"")] {
            assert!(rc.contains(&want), "app.rc içinde yok: {want}");
        }
    }

    #[test]
    fn ozet_dogru_hesaplanir() {
        assert_eq!(sha256(b"abc").unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
