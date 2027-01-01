//! `--yardimci <pencere>`: yalnızca ada açıkken yaşayan süreç.
//!
//! Müzik, ses, parlaklık, kablosuz ağ, hava durumu ve dosya simgeleri buradan gelir. Bunların
//! ağır kütüphaneleri sürekli duran sürece hiç girmez; ada kapanınca bu süreç de biter.
//!
//! Ada komutları satır satır standart girdiye yazar, yanıtlar WM_COPYDATA ile döner.

use crate::launch::wide;
use crate::net::{encode, text};
use crate::scan;
use std::io::{BufRead, Write};
use std::os::windows::process::CommandExt;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};
use windows::core::{Result, HSTRING, PCWSTR};
use windows::Data::Json::JsonObject;
use windows::Devices::Radios::*;
use windows::Media::Control::*;
use windows::Storage::Streams::DataReader;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const MEDIA: usize = 1;
pub const ART: usize = 2;
pub const VOLUME: usize = 3;
pub const BRIGHT: usize = 4;
pub const RADIO: usize = 5;
pub const WEATHER: usize = 6;
pub const LYRICS: usize = 7;
pub const ICON: usize = 8;
pub const EVENTS: usize = 9;
pub const TASKS: usize = 10;
pub const TITLE: usize = 11;
pub const TOASTS: usize = 12;
pub const THUMB: usize = 13;
pub const SHOTS: usize = 14;
pub const WALLS: usize = 15;
pub const WALLSET: usize = 16;
pub const CONVERT: usize = 17;
pub const SWITCH: usize = 18;
pub const MIX: usize = 19;
// Nöbetçi süreçten gelenler.
pub const NOW: usize = 20;
pub const NOWART: usize = 21;
pub const LEVEL: usize = 22;
pub const BLUE: usize = 23;
pub const TOAST: usize = 24;
// Kısa ömürlü süreçlerden gelenler.
pub const CLIPPED: usize = 25;
pub const FOUND: usize = 26;
/// Kapalı adada görünecek söz satırı (nöbetçiden).
pub const WORDS: usize = 27;
/// Mikrofonu ve kamerayı kullananlar (nöbetçiden).
pub const EYES: usize = 28;
/// İndirmesi biten dosya (nöbetçiden).
pub const GOT: usize = 29;
pub const FRESH: usize = 30;
/// Ekrandan alınan yazı ya da renk.
pub const SNIP: usize = 31;
pub const NET: usize = 32;
/// Oyun sürerken gelen bildirim sayısı.
pub const MISSED: usize = 33;
/// Ekran kaydından haberler.
pub const RECORD: usize = 35;
/// Telefon bağlantısından haberler.
pub const PHONE: usize = 34;
/// Yeni sürümden haberler.
pub const UPDATE: usize = 36;
/// Caps Lock açıldı ya da kapandı (nöbetçiden).
pub const CAPS: usize = 37;
/// Başka bir programın gönderdiği haber (`--haber`).
pub const SAY: usize = 38;
/// Claude Code'dan izin isteği ya da haber.
pub const CLAUDE: usize = 39;

/// Albüm kapağı ve dosya simgelerinin kenar uzunluğu (piksel).
pub const ART_PX: usize = 192;
pub const ICON_PX: usize = 96;

// ---- ada tarafı ----

/// Çalışan yardımcının girdisi. Bırakılınca süreç elindeki işi bitirip kapanır.
pub struct Helper {
    input: ChildStdin,
    _child: Child,
}

impl Helper {
    pub fn start(hwnd: HWND) -> Option<Helper> {
        Self::spawn("--yardimci", hwnd, &[], 0)
    }

    /// Ada kapalıyken haber veren süreç; bırakılınca hemen kapanır.
    pub fn watcher(hwnd: HWND, jobs: &str) -> Option<Helper> {
        Self::spawn("--nobetci", hwnd, &[jobs], 0)
    }

    /// Oyun modunu uygulayan süreç; bırakılınca her şeyi geri alıp kapanır.
    pub fn hush(hwnd: HWND, level: u32, night: bool, names: &str) -> Option<Helper> {
        Self::spawn("--oyun", hwnd, &[&level.to_string(), if night { "1" } else { "0" }, names], 0)
    }

    /// Telefonla dosya alışverişi yapan sunucu; bırakılınca kapanır.
    pub fn phone(hwnd: HWND) -> Option<Helper> {
        Self::spawn("--telefon", hwnd, &[], 0)
    }

    /// Ekranı kaydeden süreç; bırakılınca videoyu tamamlayıp kapanır.
    pub fn film(hwnd: HWND, area: [&str; 4], what: &str) -> Option<Helper> {
        let [x, y, w, h] = area;
        Self::spawn("--kayit", hwnd, &[x, y, w, h, what], 0)
    }

    /// Süreci bırakır ve işini bitirmesini en çok `ms` kadar bekler.
    pub fn finish(self, ms: u32) {
        use std::os::windows::io::AsRawHandle;
        drop(self.input);
        unsafe {
            windows::Win32::System::Threading::WaitForSingleObject(windows::Win32::Foundation::HANDLE(self._child.as_raw_handle()), ms);
        }
    }

    /// Geliştirme: örnek resimler için hiçbir iş yapmadan kapanan süreç.
    #[cfg(feature = "dev")]
    pub fn dummy() -> Option<Helper> {
        Self::spawn("--bos", HWND::default(), &[], 0)
    }

    /// Dosya çeviren süreç: önce biçim, sonra dosyalar. Bırakılınca yarım işi silip kapanır.
    pub fn converter(hwnd: HWND, args: &[&str]) -> Option<Helper> {
        const BELOW_NORMAL: u32 = 0x4000;
        Self::spawn("--cevir", hwnd, args, BELOW_NORMAL)
    }

    fn spawn(mode: &str, hwnd: HWND, more: &[&str], flags: u32) -> Option<Helper> {
        const NO_WINDOW: u32 = 0x0800_0000;
        let exe = std::env::current_exe().ok()?;
        let mut child = Command::new(exe)
            .args([mode, &(hwnd.0 as isize).to_string()])
            .args(more)
            .stdin(Stdio::piped())
            .creation_flags(NO_WINDOW | flags)
            .spawn()
            .ok()?;
        Some(Helper { input: child.stdin.take()?, _child: child })
    }

    pub fn ask(&mut self, line: &str) -> bool {
        self.input.write_all(format!("{}\n", line.replace(['\n', '\r'], " ")).as_bytes()).is_ok()
    }
}

// ---- yardımcı süreç ----

pub fn send(to: isize, kind: usize, data: &[u8]) {
    reach(to, kind, data);
}

/// Adaya ileti bırakır; alındıysa `true`.
pub fn reach(to: isize, kind: usize, data: &[u8]) -> bool {
    let c = COPYDATASTRUCT { dwData: kind, cbData: data.len() as u32, lpData: data.as_ptr() as *mut _ };
    unsafe {
        SendMessageTimeoutW(HWND(to as _), WM_COPYDATA, WPARAM(0), LPARAM(&c as *const _ as isize), SMTO_ABORTIFHUNG, 2000, None).0 != 0
    }
}

/// Süreç bitince adaya `CLAUDE` iletisiyle "gitti" bırakır.
pub fn deliver_gone(hwnd: HWND, pid: u32) {
    let hwnd = hwnd.0 as isize;
    let _ = std::thread::Builder::new().stack_size(64 << 10).spawn(move || {
        unsafe {
            if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                WaitForSingleObject(p, INFINITE);
                let _ = CloseHandle(p);
            }
        }
        crate::ui::deliver(hwnd, CLAUDE, format!("gitti\u{1}{pid}").into_bytes());
    });
}

pub fn run(to: isize) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let (tx, rx) = channel::<String>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let (dim_tx, dim_rx) = channel::<Option<u32>>();
    let dim = std::thread::spawn(move || brightness(to, dim_rx));
    let mut jobs = Vec::new();
    let mut media: Option<Watch> = None;
    let mut volume = Volume::default();
    let mut sampler: Option<std::sync::mpsc::Sender<()>> = None;
    let mut next_poll = Instant::now();
    loop {
        let wait = if media.is_some() { next_poll.saturating_duration_since(Instant::now()) } else { Duration::from_secs(3600) };
        match rx.recv_timeout(wait) {
            Ok(line) => {
                let (cmd, arg) = line.split_once(' ').unwrap_or((&line, ""));
                let arg = arg.to_string();
                match cmd {
                    "medya" if media.is_none() => {
                        media = Watch::new().ok();
                        next_poll = Instant::now();
                        if media.is_none() {
                            send(to, MEDIA, b"");
                        }
                    }
                    "oynat" | "sonraki" | "onceki" | "sar" => {
                        if let Some(m) = &media {
                            let _ = m.control(cmd, &arg);
                        }
                        next_poll = Instant::now() + Duration::from_millis(120);
                    }
                    "oturum" => {
                        if let Some(m) = &mut media {
                            m.pick(arg.parse().unwrap_or(0));
                        }
                        next_poll = Instant::now();
                    }
                    "ses" => volume.set(to, arg.parse().ok(), None),
                    "sessiz" => volume.set(to, None, Some(arg == "1")),
                    "sesoku" => volume.report(to),
                    "parlak" => {
                        let _ = dim_tx.send(arg.parse().ok());
                    }
                    "radyo" => jobs.push(std::thread::spawn(move || radio(to, &arg))),
                    "sehir" => jobs.push(std::thread::spawn(move || city(to, &arg))),
                    "hava" => jobs.push(std::thread::spawn(move || weather(to, &arg))),
                    "soz" => jobs.push(std::thread::spawn(move || send(to, LYRICS, crate::lyrics::look(&arg).as_bytes()))),
                    "simge" => file_icon(to, &arg),
                    "ad" => {
                        let title = crate::sample::title_of(&arg).unwrap_or_default();
                        send(to, TITLE, format!("{arg}\t{title}").as_bytes());
                    }
                    "bildirimler" => {
                        let list = crate::toasts::read(0, 40).unwrap_or_default();
                        send(to, TOASTS, list.iter().map(crate::toasts::line).collect::<String>().as_bytes());
                    }
                    "inenler" => jobs.push(std::thread::spawn(move || crate::fresh::list(to))),
                    "ping" => jobs.push(std::thread::spawn(move || crate::ping::run(to))),
                    "sayi" => {
                        let from = arg.parse().unwrap_or(i64::MAX);
                        let n = crate::toasts::read(0, 200).unwrap_or_default().iter().filter(|t| t.at >= from).count();
                        send(to, MISSED, n.to_string().as_bytes());
                    }
                    "ekranlar" => jobs.push(std::thread::spawn(move || screenshots(to))),
                    "kucuk" => jobs.push(std::thread::spawn(move || crate::walls::thumbs(to, &arg))),
                    "duvar" => jobs.push(std::thread::spawn(move || crate::walls::list(to, &arg))),
                    "duvarkoy" => jobs.push(std::thread::spawn(move || crate::walls::set(to, &arg))),
                    "duvargeri" => jobs.push(std::thread::spawn(move || crate::walls::restore(to))),
                    "anahtar" => jobs.push(std::thread::spawn(move || crate::switches::report(to))),
                    "gece" | "koyu" | "mik" | "nokta" => {
                        let what = cmd.to_string();
                        jobs.push(std::thread::spawn(move || crate::switches::set(to, &what, arg == "1")));
                    }
                    "karisim" => crate::switches::mixer(to),
                    "pses" => crate::switches::set_app(&arg, false),
                    "psus" => crate::switches::set_app(&arg, true),
                    "cikis" => {
                        crate::switches::set_output(&arg);
                        // Ses düzeyi artık yeni aygıtın.
                        volume = Volume::default();
                        crate::switches::mixer(to);
                        volume.report(to);
                    }
                    "dosya" => jobs.push(std::thread::spawn(move || crate::find::files(to, &arg))),
                    "gorev" => {
                        sampler = None;
                        if arg == "1" {
                            let (tx, rx) = channel();
                            sampler = Some(tx);
                            jobs.push(std::thread::spawn(move || crate::sample::watch(to, rx)));
                        }
                    }
                    "kapat" | "zorla" => crate::sample::end(&arg, cmd == "zorla"),
                    "takvim" => jobs.push(std::thread::spawn(move || send(to, EVENTS, crate::ics::fetch().as_bytes()))),
                    _ => {}
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if let Some(m) = &mut media {
                    m.poll(to);
                }
                next_poll = Instant::now() + Duration::from_millis(500);
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    drop(sampler);
    drop(dim_tx);
    let _ = dim.join();
    for j in jobs {
        let _ = j.join();
    }
}

// ---- müzik ----

struct Watch {
    manager: GlobalSystemMediaTransportControlsSessionManager,
    last: String,
    /// Kullanıcının noktalardan seçtiği program.
    picked: Option<String>,
    song: String,
    art_tries: u32,
    start: i64,
}

pub fn clean(s: HSTRING) -> String {
    s.to_string_lossy().replace(['\t', '\n', '\r'], " ")
}

impl Watch {
    fn new() -> Result<Watch> {
        let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()?.join()?;
        Ok(Watch { manager, last: "-".into(), picked: None, song: String::new(), art_tries: 0, start: 0 })
    }

    /// Seçilen programın oturumu; seçim yoksa ya da program kapandıysa Windows'un öne çıkardığı.
    fn session(&self) -> Result<GlobalSystemMediaTransportControlsSession> {
        if let Some(id) = &self.picked {
            if let Some(s) = sessions_of(&self.manager).into_iter().find(|s| s.1 == *id) {
                return Ok(s.0);
            }
        }
        session_of(&self.manager)
    }

    fn pick(&mut self, i: usize) {
        self.picked = sessions_of(&self.manager).get(i).map(|s| s.1.clone());
        // Kapak yeniden gönderilsin.
        self.song.clear();
    }

    fn control(&self, cmd: &str, arg: &str) -> Result<()> {
        let s = self.session()?;
        match cmd {
            "oynat" => s.TryTogglePlayPauseAsync()?.join()?,
            "sonraki" => s.TrySkipNextAsync()?.join()?,
            "onceki" => s.TrySkipPreviousAsync()?.join()?,
            _ => s.TryChangePlaybackPositionAsync(arg.parse::<i64>().unwrap_or(0) * 10_000)?.join()?,
        };
        Ok(())
    }

    fn poll(&mut self, to: isize) {
        let line = self.read(to).unwrap_or_default();
        if line != self.last {
            send(to, MEDIA, line.as_bytes());
            self.last = line;
        }
    }

    /// Başlık, sanatçı, çalıyor mu, konum ve süre (ms), konum değiştirilebilir mi, kaç program çalıyor, kaçıncısı.
    fn read(&mut self, to: isize) -> Result<String> {
        let s = self.session()?;
        let p = s.TryGetMediaPropertiesAsync()?.join()?;
        let info = s.GetPlaybackInfo()?;
        let playing = info.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        let seek = info.Controls().and_then(|c| c.IsPlaybackPositionEnabled()).unwrap_or(false);
        let (title, artist) = (clean(p.Title()?), clean(p.Artist()?));
        if title.is_empty() {
            return Ok(String::new());
        }
        let (pos, end) = place_in(&s, playing)?;
        let song = format!("{title}\t{artist}");
        if song != self.song {
            self.song = song.clone();
            self.art_tries = 8;
        }
        if self.art_tries > 0 {
            self.art_tries -= 1;
            // Kapak, şarkı adından biraz sonra gelebilir.
            match art(&p, ART_PX as u32) {
                Ok(px) => {
                    send(to, ART, &px);
                    self.art_tries = 0;
                }
                Err(_) if self.art_tries == 0 => send(to, ART, b""),
                Err(_) => {}
            }
        }
        // Çalarken konum yerine şarkının başladığı an gönderilir; böylece her yoklamada değil,
        // yalnızca ileri geri sarılınca yeni ileti gider.
        let mut start = pos;
        if playing {
            start = clock_ms() - pos;
            if (start - self.start).abs() < 350 {
                start = self.start;
            }
            self.start = start;
        }
        let all = sessions_of(&self.manager);
        let id = s.SourceAppUserModelId()?.to_string_lossy();
        let which = all.iter().position(|a| a.1 == id).unwrap_or(0);
        Ok(format!("{song}\t{}\t{start}\t{end}\t{}\t{}\t{which}", playing as u8, seek as u8, all.len()))
    }
}

/// Windows'un şu an öne çıkardığı müzik oturumu.
pub fn session_of(manager: &GlobalSystemMediaTransportControlsSessionManager) -> Result<GlobalSystemMediaTransportControlsSession> {
    #[cfg(feature = "dev")]
    if std::env::var("ADA_OTURUM").is_ok() {
        return sessions_of(manager).into_iter().next().map(|s| s.0).ok_or_else(|| E_FAIL.into());
    }
    manager.GetCurrentSession()
}

/// Şarkı adı bildiren tüm oturumlar ve programlarının kimliği.
fn sessions_of(manager: &GlobalSystemMediaTransportControlsSessionManager) -> Vec<(GlobalSystemMediaTransportControlsSession, String)> {
    let named = |s: &GlobalSystemMediaTransportControlsSession| Some(!s.TryGetMediaPropertiesAsync().ok()?.join().ok()?.Title().ok()?.is_empty());
    let id = |s: &GlobalSystemMediaTransportControlsSession| s.SourceAppUserModelId().map(|i| i.to_string_lossy()).unwrap_or_default();
    // Geliştirme: denemeler kullanıcının çaldığı şarkıya dokunmasın diye oturumlar süzülebilir.
    #[cfg(feature = "dev")]
    let want = std::env::var("ADA_OTURUM").unwrap_or_default();
    #[cfg(not(feature = "dev"))]
    let want = "";
    let Ok(all) = manager.GetSessions() else { return Vec::new() };
    all.into_iter().filter(|s| named(s) == Some(true)).map(|s| { let i = id(&s); (s, i) }).filter(|s| s.1.contains(&*want)).collect()
}

/// Şarkının neresinde olunduğu ve uzunluğu (ms).
pub fn place_in(s: &GlobalSystemMediaTransportControlsSession, playing: bool) -> Result<(i64, i64)> {
    let t = s.GetTimelineProperties()?;
    let end = t.EndTime()?.duration / 10_000;
    let mut pos = t.Position()?.duration / 10_000;
    let at = t.LastUpdatedTime()?.universal_time;
    if playing && at > 0 {
        // Tarayıcılar konumu seyrek bildirir; aradaki süre üstüne eklenir.
        let now = unsafe { GetSystemTimeAsFileTime() };
        let now = ((now.dwHighDateTime as i64) << 32) | now.dwLowDateTime as i64;
        pos += ((now - at) / 10_000).max(0);
    }
    if end > 0 {
        pos = pos.clamp(0, end);
    }
    Ok((pos, end))
}

/// Süreçler arasında ortak saat.
pub fn clock_ms() -> i64 {
    unsafe { windows::Win32::System::SystemInformation::GetTickCount64() as i64 }
}

pub fn art(p: &GlobalSystemMediaTransportControlsSessionMediaProperties, n: u32) -> Result<Vec<u8>> {
    let stream = p.Thumbnail()?.OpenReadAsync()?.join()?;
    let size = stream.Size()? as u32;
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    let got = reader.LoadAsync(size.min(8 << 20))?.join()?;
    let mut raw = vec![0u8; got as usize];
    reader.ReadBytes(&mut raw)?;
    unsafe { cover(Some(&raw), "", n, n) }
}

/// Resmi ortadan kırpıp `n` x `m` alanı dolduran ön çarpılmış BGRA'ya çevirir. `raw` yoksa `file` okunur.
pub unsafe fn cover(raw: Option<&[u8]>, file: &str, n: u32, m: u32) -> Result<Vec<u8>> {
    let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
    let dec = match raw {
        Some(raw) => {
            let stream = SHCreateMemStream(Some(raw)).ok_or_else(windows::core::Error::from_thread)?;
            wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?
        }
        None => wic.CreateDecoderFromFilename(PCWSTR(wide(file).as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?,
    };
    let frame = dec.GetFrame(0)?;
    let (mut w, mut h) = (0, 0);
    frame.GetSize(&mut w, &mut h)?;
    let k = (w as f64 / n as f64).min(h as f64 / m as f64);
    let (cw, ch) = (((n as f64 * k) as u32).clamp(1, w), ((m as f64 * k) as u32).clamp(1, h));
    let crop = wic.CreateBitmapClipper()?;
    crop.Initialize(&frame, &WICRect { X: ((w - cw) / 2) as i32, Y: ((h - ch) / 2) as i32, Width: cw as i32, Height: ch as i32 })?;
    let scale = wic.CreateBitmapScaler()?;
    scale.Initialize(&crop, n, m, WICBitmapInterpolationModeFant)?;
    let conv = wic.CreateFormatConverter()?;
    conv.Initialize(&scale, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
    let mut out = vec![0u8; (n * m * 4) as usize];
    conv.CopyPixels(std::ptr::null(), n * 4, &mut out)?;
    Ok(out)
}

// ---- ses ve parlaklık ----

#[derive(Default)]
struct Volume(Option<IAudioEndpointVolume>);

impl Volume {
    fn get(&mut self) -> Option<&IAudioEndpointVolume> {
        if self.0.is_none() {
            unsafe {
                let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
                self.0 = e.GetDefaultAudioEndpoint(eRender, eMultimedia).and_then(|d| d.Activate(CLSCTX_ALL, None)).ok();
            }
        }
        self.0.as_ref()
    }

    fn set(&mut self, to: isize, level: Option<f32>, mute: Option<bool>) {
        if let Some(v) = self.get() {
            unsafe {
                if let Some(l) = level {
                    let _ = v.SetMasterVolumeLevelScalar((l / 100.0).clamp(0.0, 1.0), std::ptr::null());
                }
                if let Some(m) = mute {
                    let _ = v.SetMute(m, std::ptr::null());
                }
            }
        }
        if mute.is_some() {
            self.report(to);
        }
    }

    fn report(&mut self, to: isize) {
        let s = self.get().and_then(|v| unsafe {
            let l = v.GetMasterVolumeLevelScalar().ok()?;
            Some(format!("{}\t{}", (l * 100.0).round(), v.GetMute().ok()?.as_bool() as u8))
        });
        send(to, VOLUME, s.unwrap_or_default().as_bytes());
    }
}

/// Ekran parlaklığı monitöre kablodan (DDC/CI) söylenir ve yavaştır; hep son istenen değer yazılır.
fn brightness(to: isize, rx: Receiver<Option<u32>>) {
    unsafe {
        let mut screen: Option<(PHYSICAL_MONITOR, u32, u32)> = None;
        while let Ok(mut want) = rx.recv() {
            while let Ok(newer) = rx.try_recv() {
                want = newer.or(want);
            }
            if screen.is_none() {
                // Ada hangi ekrandaysa onun parlaklığı.
                let m = MonitorFromWindow(HWND(to as _), MONITOR_DEFAULTTOPRIMARY);
                let mut n = 0;
                let _ = GetNumberOfPhysicalMonitorsFromHMONITOR(m, &mut n);
                let mut list = vec![PHYSICAL_MONITOR { hPhysicalMonitor: HANDLE::default(), szPhysicalMonitorDescription: [0; 128] }; n as usize];
                if n > 0 && GetPhysicalMonitorsFromHMONITOR(m, &mut list).is_ok() {
                    let (mut lo, mut now, mut hi) = (0, 0, 0);
                    if GetMonitorBrightness(list[0].hPhysicalMonitor, &mut lo, &mut now, &mut hi) != 0 && hi > lo {
                        screen = Some((list[0], lo, hi));
                    }
                }
                if screen.is_none() {
                    send(to, BRIGHT, b"-1");
                    continue;
                }
            }
            if let Some((m, lo, hi)) = &screen {
                if let Some(v) = want {
                    SetMonitorBrightness(m.hPhysicalMonitor, lo + v.min(100) * (hi - lo) / 100);
                    continue;
                }
                let (mut a, mut now, mut b) = (0, 0, 0);
                if GetMonitorBrightness(m.hPhysicalMonitor, &mut a, &mut now, &mut b) != 0 {
                    send(to, BRIGHT, (now.saturating_sub(*lo) * 100 / (hi - lo)).to_string().as_bytes());
                }
            }
        }
        if let Some((m, ..)) = screen {
            let _ = DestroyPhysicalMonitors(&[m]);
        }
    }
}

// ---- Wi-Fi ve Bluetooth ----

/// `arg` boşsa yalnızca durumu bildirir; `wifi 1`, `bt 0` gibi komutlarla açıp kapatır.
fn radio(to: isize, arg: &str) {
    let go = || -> Result<String> {
        let (which, on) = arg.split_once(' ').unwrap_or(("", ""));
        let (mut wifi, mut bt) = (-1, -1);
        for r in Radio::GetRadiosAsync()?.join()? {
            let (slot, name) = match r.Kind()? {
                RadioKind::WiFi => (&mut wifi, "wifi"),
                RadioKind::Bluetooth => (&mut bt, "bt"),
                _ => continue,
            };
            if which == name {
                let _ = Radio::RequestAccessAsync()?.join()?;
                r.SetStateAsync(if on == "1" { RadioState::On } else { RadioState::Off })?.join()?;
            }
            *slot = (r.State()? == RadioState::On) as i32;
        }
        Ok(format!("{wifi}\t{bt}"))
    };
    send(to, RADIO, go().unwrap_or_else(|_| "-1\t-1".into()).as_bytes());
}

// ---- internet ----

fn h(s: &str) -> HSTRING {
    HSTRING::from(s)
}

fn city(to: isize, name: &str) {
    let find = || -> Option<String> {
        let text = text(&format!("https://geocoding-api.open-meteo.com/v1/search?name={}&count=1&language={}", encode(name), t!("tr", "en")))?;
        let o = JsonObject::Parse(&h(&text)).ok()?.GetNamedArray(&h("results")).ok()?.GetObjectAt(0).ok()?;
        let num = |k: &str| o.GetNamedNumber(&h(k)).ok();
        Some(format!("{}\t{:.2}\t{:.2}", clean(o.GetNamedString(&h("name")).ok()?), num("latitude")?, num("longitude")?))
    };
    match find() {
        Some(c) => weather(to, &c),
        None => send(to, WEATHER, t!("hata\tŞehir bulunamadı", "hata\tCity not found").as_bytes()),
    }
}

/// `arg`: ad, enlem, boylam. Yanıt: bu üçü, sıcaklık, hissedilen, hava kodu, gündüz mü, günler.
fn weather(to: isize, arg: &str) {
    let find = || -> Option<String> {
        let v: Vec<&str> = arg.split('\t').collect();
        let [_, lat, lon] = v[..] else { return None };
        let text = text(
            &format!(
                "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&current=temperature_2m,apparent_temperature,weather_code,is_day\
                 &daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=4",
                encode(lat),
                encode(lon)
            ),
        )?;
        let o = JsonObject::Parse(&h(&text)).ok()?;
        let now = o.GetNamedObject(&h("current")).ok()?;
        let num = |k: &str| now.GetNamedNumber(&h(k)).ok();
        let mut out = format!(
            "{arg}\t{:.0}\t{:.0}\t{}\t{}",
            num("temperature_2m")?,
            num("apparent_temperature")?,
            num("weather_code")?,
            num("is_day")?
        );
        let days = o.GetNamedObject(&h("daily")).ok()?;
        let col = |k: &str| days.GetNamedArray(&h(k)).ok();
        let (code, hi, lo) = (col("weather_code")?, col("temperature_2m_max")?, col("temperature_2m_min")?);
        for i in 0..4 {
            let at = |a: &windows::Data::Json::JsonArray| a.GetNumberAt(i).ok();
            out += &format!("\t{}\t{:.0}\t{:.0}", at(&code)?, at(&hi)?, at(&lo)?);
        }
        Some(out)
    };
    let r = find().unwrap_or_else(|| t!("hata\tHava durumu alınamadı", "hata\tCould not get the weather").into());
    send(to, WEATHER, r.as_bytes());
}

// ---- dosya simgesi ----

/// Yanıt: yol, sıfır baytı, `ICON_PX` kenarlı simge.
fn file_icon(to: isize, path: &str) {
    let w = wide(path);
    let mut out = path.as_bytes().to_vec();
    out.push(0);
    unsafe {
        if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(w.as_ptr()), None) {
            if let Some(px) = scan::icon(&item, ICON_PX) {
                out.extend_from_slice(&px);
            }
        }
    }
    send(to, ICON, &out);
}

/// Son ekran görüntüleri, en yeni başta: Windows'un kendi klasörü ve oyun çubuğununki.
fn screenshots(to: isize) {
    let mut all = Vec::new();
    for (id, sub) in [(FOLDERID_Screenshots, ""), (FOLDERID_Videos, "Captures")] {
        let dir = unsafe {
            let Ok(p) = SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None) else { continue };
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const _));
            std::path::Path::new(&s).join(sub)
        };
        for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = f.file_name().to_string_lossy().to_lowercase();
            if [".png", ".jpg", ".jxr"].iter().any(|e| name.ends_with(e)) {
                if let Ok(t) = f.metadata().and_then(|m| m.modified()) {
                    all.push((t, f.path().display().to_string()));
                }
            }
        }
    }
    all.sort_by_key(|f| std::cmp::Reverse(f.0));
    all.truncate(60);
    send(to, SHOTS, all.iter().map(|f| format!("{}\n", f.1)).collect::<String>().as_bytes());
}

/// `--takvim`: ada kapalıyken bağlı takvimi arada bir yeniler.
pub fn calendar(to: isize) {
    send(to, EVENTS, crate::ics::fetch().as_bytes());
}

/// Çalma sesini beklemeden başlatır.
pub fn ring_aside() -> Option<Child> {
    if cfg!(feature = "dev") && std::env::var_os("SESSIZ").is_some() {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    Command::new(exe).arg("--cal").spawn().ok()
}

/// `--cal`: süre dolunca çalan ses. Ses kütüphanesi ana sürece girmesin diye ayrı süreçte.
pub fn ring() {
    let file = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()) + "\\Media\\Alarm01.wav";
    let w = wide(&file);
    unsafe {
        let _ = PlaySoundW(PCWSTR(w.as_ptr()), None, SND_FILENAME | SND_SYNC);
    }
}
