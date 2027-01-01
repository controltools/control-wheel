//! `--nobetci <pencere> <işler>`: ada kapalıyken çalan şarkıyı, ses değişikliğini, bağlanan aygıtları ve
//! yeni bildirimleri haber veren küçük süreç.
//!
//! Hiçbir şeyi yoklamaz; Windows haber verince uyanır. Oyun tam ekrana geçince ada bu süreci kapatır.

use crate::helper::*;
use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{implement, w, Interface, Ref, Result, HSTRING, PCWSTR};
use windows::Devices::Bluetooth::*;
use windows::Devices::Enumeration::*;
use windows::Foundation::*;
use windows::Media::Control::*;
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

pub enum Sig {
    Media,
    /// Bulunan sözler: hangi şarkının, (ms, satır).
    Words(String),
    /// Mikrofon mu, düzey, kapalı mı.
    Level(bool, f32, bool),
    /// Varsayılan ses aygıtı değişti.
    Device,
    Blue(String, bool, Option<u8>),
    Toast,
    /// Bir mikrofon oturumu değişti.
    Look,
    /// Kamerayı kullanan süreçler.
    Cams(Vec<u32>),
    /// İndirmesi biten dosya.
    Got(String),
    /// Caps Lock açık mı?
    Caps(bool),
    /// Ada kapandı ya da işi bitirdi.
    End,
}

/// Kapalı adada gösterilen kapağın kenarı (piksel).
pub const NOW_PX: usize = 64;

pub fn run(to: isize, jobs: &str) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    // Ada kapanınca girdi de kapanır.
    std::thread::spawn(|| {
        let mut b = [0u8; 16];
        while std::io::stdin().read(&mut b).is_ok_and(|n| n > 0) {}
        std::process::exit(0);
    });
    let (tx, rx) = channel::<Sig>();
    let has = |j: &str| jobs.split(',').any(|x| x == j);
    let mut music = has("muzik").then(|| Music::new(tx.clone(), has("sozler")).ok()).flatten();
    let mut sound = has("ses").then(|| Sound::new(tx.clone()).ok()).flatten();
    let _blue = has("ses").then(|| bluetooth(&tx).ok());
    let mut seen = 0;
    if has("bildirim") {
        seen = crate::toasts::read(0, 1).and_then(|v| v.first().map(|t| t.order)).unwrap_or(0);
        on_toast(tx.clone());
    }
    if sound.is_some() {
        std::thread::spawn(hide_flyout);
    }
    let mut eyes = has("goz").then(|| crate::eyes::Eyes::new(tx.clone()).ok()).flatten();
    let mut told = crate::fresh::Told::default();
    if has("inen") {
        let tx = tx.clone();
        let _ = std::thread::Builder::new().stack_size(128 << 10).spawn(move || crate::fresh::listen(tx));
    }
    if has("caps") {
        let tx = tx.clone();
        let _ = std::thread::Builder::new().stack_size(64 << 10).spawn(move || crate::caps::listen(tx));
    }
    let mut next = None;
    if let Some(m) = &mut music {
        m.bind();
        m.send(to);
        next = m.words(to);
    }
    let (mut media, mut toast, mut look) = (false, false, eyes.is_some());
    loop {
        let wait = if media || toast || look { Duration::from_millis(150) } else { next.map_or(Duration::from_secs(1 << 30), |t: Instant| t.saturating_duration_since(Instant::now())) };
        match rx.recv_timeout(wait) {
            Ok(Sig::Media) => media = true,
            Ok(Sig::Toast) => toast = true,
            Ok(Sig::Look) => look = true,
            Ok(Sig::End) => return,
            Ok(Sig::Cams(pids)) => {
                if let Some(e) = &mut eyes {
                    e.cams = pids;
                    look = true;
                }
            }
            Ok(Sig::Got(f)) => {
                if told.first(&f) {
                    send(to, GOT, f.as_bytes());
                }
            }
            Ok(Sig::Caps(on)) => {
                send(to, CAPS, if on { b"1" } else { b"0" });
            }
            Ok(Sig::Words(text)) => {
                if let Some((m, lines)) = music.as_mut().and_then(|m| m.lines_for.answer(&text).map(|(_, l)| (m, l))) {
                    m.lines = lines;
                    next = m.words(to);
                }
            }
            Ok(Sig::Device) => {
                if let Some(s) = &mut sound {
                    s.bind();
                }
                if let Some(e) = &mut eyes {
                    e.bind();
                    look = true;
                }
            }
            Ok(Sig::Level(mic, level, mute)) => {
                if let Some(s) = &mut sound {
                    let new = ((level * 100.0).round() as i32, mute);
                    let old = &mut s.last[mic as usize];
                    // Mikrofonun düzeyi değil, yalnızca açılıp kapanması haberdir.
                    let news = if mic { old.1 != new.1 } else { *old != new };
                    *old = new;
                    if news {
                        send(to, LEVEL, format!("{}\t{}\t{}", mic as u8, new.0, mute as u8).as_bytes());
                        if !mic {
                            keep_away();
                        }
                    }
                }
            }
            Ok(Sig::Blue(name, on, battery)) => {
                send(to, BLUE, format!("{name}\t{}\t{}", on as u8, battery.map_or(String::new(), |b| b.to_string())).as_bytes());
            }
            Err(RecvTimeoutError::Timeout) => {
                if let Some(m) = &mut music {
                    if std::mem::take(&mut media) {
                        m.bind();
                        m.send(to);
                    }
                    next = m.words(to);
                }
                if std::mem::take(&mut look) {
                    if let Some(e) = &mut eyes {
                        e.look(to);
                    }
                }
                if std::mem::take(&mut toast) {
                    for t in crate::toasts::read(seen, 4).unwrap_or_default().iter().rev() {
                        seen = seen.max(t.order);
                        send(to, TOAST, crate::toasts::line(t).as_bytes());
                    }
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

// ---- müzik ----

struct Music {
    manager: GlobalSystemMediaTransportControlsSessionManager,
    tx: Sender<Sig>,
    bound: Option<(GlobalSystemMediaTransportControlsSession, i64, i64, i64)>,
    last: String,
    art: Vec<u8>,
    /// Sözler de isteniyor mu?
    sing: bool,
    lines: Vec<(i64, String)>,
    lines_for: crate::lyrics::Asked,
    shown: String,
}

impl Music {
    fn new(tx: Sender<Sig>, sing: bool) -> Result<Music> {
        let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()?.join()?;
        let t = tx.clone();
        manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
            let _ = t.send(Sig::Media);
            Ok(())
        }))?;
        Ok(Music { manager, tx, bound: None, last: "-".into(), art: Vec::new(), sing, lines: Vec::new(), lines_for: Default::default(), shown: String::new() })
    }

    /// Olayları şu anki oturuma bağlar.
    fn bind(&mut self) {
        let now = session_of(&self.manager).ok();
        if let (Some((old, ..)), Some(n)) = (&self.bound, &now) {
            if old == n {
                return;
            }
        }
        if let Some((s, a, b, c)) = self.bound.take() {
            let _ = s.RemoveMediaPropertiesChanged(a);
            let _ = s.RemovePlaybackInfoChanged(b);
            if self.sing {
                let _ = s.RemoveTimelinePropertiesChanged(c);
            }
        }
        let Some(s) = now else { return };
        let (t1, t2) = (self.tx.clone(), self.tx.clone());
        let a = s.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
            let _ = t1.send(Sig::Media);
            Ok(())
        }));
        let b = s.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
            let _ = t2.send(Sig::Media);
            Ok(())
        }));
        // İleri geri sarılınca söz satırı da değişir.
        let t3 = self.tx.clone();
        let c = if self.sing {
            s.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
                let _ = t3.send(Sig::Media);
                Ok(())
            }))
        } else {
            Ok(0)
        };
        self.bound = Some((s, a.unwrap_or(0), b.unwrap_or(0), c.unwrap_or(0)));
    }

    fn read(&mut self, to: isize) -> Result<String> {
        let Some((s, ..)) = &self.bound else { return Ok(String::new()) };
        let playing = s.GetPlaybackInfo()?.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        let p = s.TryGetMediaPropertiesAsync()?.join()?;
        let title = clean(p.Title()?);
        if title.is_empty() {
            return Ok(String::new());
        }
        if playing {
            let art = art(&p, NOW_PX as u32).unwrap_or_default();
            if art != self.art {
                send(to, NOWART, &art);
                self.art = art;
            }
        }
        Ok(format!("{title}\t{}", playing as u8))
    }

    /// Söylenen satırı bildirir; bir sonrakinin zamanını döndürür.
    fn words(&mut self, to: isize) -> Option<Instant> {
        if !self.sing {
            return None;
        }
        let (line, next) = self.line_now().unwrap_or_default();
        if line != self.shown {
            send(to, WORDS, line.as_bytes());
            self.shown = line;
        }
        next.map(|ms| Instant::now() + Duration::from_millis(ms.max(40) as u64))
    }

    fn line_now(&mut self) -> Option<(String, Option<i64>)> {
        let s = &self.bound.as_ref()?.0;
        if s.GetPlaybackInfo().ok()?.PlaybackStatus().ok()? != GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing {
            return None;
        }
        let p = s.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
        let song = format!("{}\t{}", clean(p.Title().ok()?), clean(p.Artist().ok()?));
        let (pos, end) = place_in(s, true).ok()?;
        if self.lines_for.is_new(&song) {
            self.lines.clear();
        }
        if let Some(ask) = self.lines_for.next(&song, end) {
            // Adsız şarkı ya da videolar için internete gidilmez.
            if !song.starts_with('\t') && !song.ends_with('\t') {
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    let out = std::env::current_exe().and_then(|e| std::process::Command::new(e).args(["--sozler", &ask]).output());
                    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
                    let _ = tx.send(Sig::Words(text));
                });
            }
        }
        if self.lines.is_empty() {
            return None;
        }
        Some(line_at(&self.lines, pos))
    }

    fn send(&mut self, to: isize) {
        let line = self.read(to).unwrap_or_default();
        if line.is_empty() {
            // Ada kapağı da unutur; aynı şarkı dönerse yeniden gönderilsin.
            self.art.clear();
        }
        if line != self.last {
            send(to, NOW, line.as_bytes());
            self.last = line;
        }
    }
}

/// `pos` anında söylenen satır ve sonrakine kalan süre (ms). Satırlar yetişsin diye biraz erken geçilir.
fn line_at(lines: &[(i64, String)], pos: i64) -> (String, Option<i64>) {
    let i = lines.partition_point(|l| l.0 <= pos + 150);
    let text = if i == 0 || lines[i - 1].1.is_empty() { "♪".into() } else { lines[i - 1].1.clone() };
    (text, lines.get(i).map(|l| l.0 - pos - 150))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soylenen_satir() {
        let l = vec![(1000, "bir".to_string()), (3000, String::new()), (5000, "iki".into())];
        assert_eq!(line_at(&l, 0), ("♪".into(), Some(850)));
        assert_eq!(line_at(&l, 900), ("bir".into(), Some(1950)));
        assert_eq!(line_at(&l, 3100), ("♪".into(), Some(1750)));
        assert_eq!(line_at(&l, 9000), ("iki".into(), None));
    }
}

// ---- ses ----

struct Sound {
    devices: IMMDeviceEnumerator,
    _notes: IMMNotificationClient,
    tx: Sender<Sig>,
    bound: Vec<(IAudioEndpointVolume, IAudioEndpointVolumeCallback)>,
    /// Hoparlör ve mikrofon: düzey, kapalı mı.
    last: [(i32, bool); 2],
}

#[implement(IAudioEndpointVolumeCallback)]
struct OnLevel {
    tx: Mutex<Sender<Sig>>,
    mic: bool,
}

impl IAudioEndpointVolumeCallback_Impl for OnLevel_Impl {
    fn OnNotify(&self, d: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        if let (Some(d), Ok(tx)) = (unsafe { d.as_ref() }, self.tx.lock()) {
            let _ = tx.send(Sig::Level(self.mic, d.fMasterVolume, d.bMuted.as_bool()));
        }
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct OnDevice(Mutex<Sender<Sig>>);

impl IMMNotificationClient_Impl for OnDevice_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        // Takılıp çıkarılan mikrofon.
        if let Ok(tx) = self.0.lock() {
            let _ = tx.send(Sig::Device);
        }
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, _: EDataFlow, role: ERole, _: &PCWSTR) -> Result<()> {
        if let (true, Ok(tx)) = (role == eMultimedia, self.0.lock()) {
            let _ = tx.send(Sig::Device);
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

/// Ses aygıtı değişince `Sig::Device` gönderen dinleyici.
pub fn notes(tx: &Sender<Sig>) -> IMMNotificationClient {
    OnDevice(Mutex::new(tx.clone())).into()
}

impl Sound {
    fn new(tx: Sender<Sig>) -> Result<Sound> {
        unsafe {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let notes = notes(&tx);
            devices.RegisterEndpointNotificationCallback(&notes)?;
            let mut s = Sound { devices, _notes: notes, tx, bound: Vec::new(), last: [(-1, false); 2] };
            s.bind();
            Ok(s)
        }
    }

    fn bind(&mut self) {
        unsafe {
            for (v, c) in self.bound.drain(..) {
                let _ = v.UnregisterControlChangeNotify(&c);
            }
            for (flow, mic) in [(eRender, false), (eCapture, true)] {
                let go = || -> Result<_> {
                    let v: IAudioEndpointVolume = self.devices.GetDefaultAudioEndpoint(flow, eMultimedia)?.Activate(CLSCTX_ALL, None)?;
                    let c: IAudioEndpointVolumeCallback = OnLevel { tx: Mutex::new(self.tx.clone()), mic }.into();
                    let now = ((v.GetMasterVolumeLevelScalar()? * 100.0).round() as i32, v.GetMute()?.as_bool());
                    v.RegisterControlChangeNotify(&c)?;
                    Ok((v, c, now))
                };
                if let Ok((v, c, now)) = go() {
                    self.last[mic as usize] = now;
                    self.bound.push((v, c));
                }
            }
        }
    }
}

// ---- Bluetooth ----

/// Eşleştirilmiş aygıtların bağlanıp ayrılması. Yakından geçen yabancı aygıtlar sayılmaz.
fn bluetooth(tx: &Sender<Sig>) -> Result<Vec<DeviceWatcher>> {
    const BATTERY: &str = "{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2";
    let kinds = [
        BluetoothDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected)?,
        BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected)?,
    ];
    let mut out = Vec::new();
    for sel in kinds {
        let sel = HSTRING::from(format!("{} AND System.Devices.Aep.IsPaired:=System.StructuredQueryType.Boolean#True", sel.to_string_lossy()));
        let props: windows::Foundation::Collections::IIterable<HSTRING> = vec![HSTRING::from(BATTERY)].into();
        let w = DeviceInformation::CreateWatcherAqsFilterAndAdditionalProperties(&sel, &props)?;
        // Ayrılan aygıt yalnızca kimliğiyle bildirilir; adları burada tutulur. `ready` ilk listenin bittiğidir.
        let known: Arc<Mutex<(bool, Vec<(HSTRING, String)>)>> = Default::default();
        let (k1, k2, k3, t1, t2) = (known.clone(), known.clone(), known, tx.clone(), tx.clone());
        w.EnumerationCompleted(&TypedEventHandler::new(move |_, _| {
            if let Ok(mut k) = k1.lock() {
                k.0 = true;
            }
            Ok(())
        }))?;
        w.Added(&TypedEventHandler::new(move |_, i: Ref<DeviceInformation>| {
            if let (Some(i), Ok(mut k)) = (i.as_ref(), k2.lock()) {
                let name = clean(i.Name()?);
                k.1.push((i.Id()?, name.clone()));
                if k.0 && !name.is_empty() {
                    let battery = i.Properties()?.Lookup(&HSTRING::from(BATTERY)).and_then(|v| v.cast::<IReference<u8>>()).and_then(|v| v.Value()).ok();
                    let _ = t1.send(Sig::Blue(name, true, battery));
                }
            }
            Ok(())
        }))?;
        w.Removed(&TypedEventHandler::new(move |_, i: Ref<DeviceInformationUpdate>| {
            if let (Some(i), Ok(mut k)) = (i.as_ref(), k3.lock()) {
                let id = i.Id()?;
                if let Some(at) = k.1.iter().position(|d| d.0 == id) {
                    let (_, name) = k.1.remove(at);
                    if k.0 && !name.is_empty() {
                        let _ = t2.send(Sig::Blue(name, false, None));
                    }
                }
            }
            Ok(())
        }))?;
        w.Start()?;
        out.push(w);
    }
    Ok(out)
}

// ---- bildirimler ----

type WnfCall = unsafe extern "system" fn(u64, u32, *const std::ffi::c_void, *const std::ffi::c_void, *const std::ffi::c_void, u32) -> i32;

#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn RtlSubscribeWnfStateChangeNotification(
        sub: *mut *mut std::ffi::c_void,
        name: u64,
        stamp: u32,
        call: WnfCall,
        ctx: *const std::ffi::c_void,
        kind: *const std::ffi::c_void,
        group: u32,
        flags: u32,
    ) -> i32;
}

unsafe extern "system" fn wnf(_: u64, _: u32, _: *const std::ffi::c_void, tx: *const std::ffi::c_void, _: *const std::ffi::c_void, _: u32) -> i32 {
    let _ = (*(tx as *const Sender<Sig>)).send(Sig::Toast);
    0
}

/// Bildirim merkezindeki sayı değişince haber alır.
fn on_toast(tx: Sender<Sig>) {
    const NOTIFICATIONS: u64 = 0x0D83_063E_A3BC_1035;
    let mut sub = std::ptr::null_mut();
    // Süreç bitene kadar yaşar.
    let ctx: &Sender<Sig> = Box::leak(Box::new(tx));
    unsafe {
        RtlSubscribeWnfStateChangeNotification(&mut sub, NOTIFICATIONS, 0, wnf, ctx as *const _ as *const _, std::ptr::null(), 0, 0);
    }
}

// ---- Windows'un kendi ses göstergesi ----
//
// Ses adada gösterilirken ekranın altındaki Windows göstergesi ikinci kez çıkmasın diye gizlenir.
// Yöntem PixelPerch'ten uyarlandı (MIT, bkz. UCUNCU-TARAF.md).

static UNTIL: AtomicU64 = AtomicU64::new(0);

fn shell_pid() -> u32 {
    let mut pid = 0;
    unsafe {
        if let Ok(t) = FindWindowW(w!("Shell_TrayWnd"), None) {
            GetWindowThreadProcessId(t, Some(&mut pid));
        }
    }
    pid
}

const FLYOUT: PCWSTR = w!("XamlExplorerHostIslandWindow");

/// Aynı sınıf Alt + Tab ve Görev Görünümü için de kullanılır; onlar çok daha büyüktür.
unsafe fn hide(h: HWND, pid: u32) {
    let (mut r, mut owner) = (RECT::default(), 0);
    GetWindowThreadProcessId(h, Some(&mut owner));
    if owner != pid || !IsWindowVisible(h).as_bool() || GetWindowRect(h, &mut r).is_err() {
        return;
    }
    let dip = |v: i32| v * 96 / GetDpiForWindow(h).max(96) as i32;
    let (w, t) = (dip(r.right - r.left), dip(r.bottom - r.top));
    if (1..=420).contains(&w) && (1..=130).contains(&t) {
        let _ = ShowWindowAsync(h, SW_HIDE);
    }
}

fn keep_away() {
    unsafe {
        UNTIL.store(clock_ms() as u64 + 1800, Relaxed);
        let pid = shell_pid();
        let mut at = None;
        for _ in 0..64 {
            let Ok(h) = FindWindowExW(None, at, FLYOUT, None) else { break };
            hide(h, pid);
            at = Some(h);
        }
    }
}

unsafe extern "system" fn shown(_: HWINEVENTHOOK, _: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
    if object != OBJID_WINDOW.0 || child != 0 || clock_ms() as u64 >= UNTIL.load(Relaxed) {
        return;
    }
    let mut b = [0u16; 64];
    let n = GetClassNameW(h, &mut b) as usize;
    if b[..n] == *FLYOUT.as_wide() {
        hide(h, shell_pid());
    }
}

fn hide_flyout() {
    unsafe {
        let pid = shell_pid();
        if pid == 0 {
            return;
        }
        let _hook = SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(shown), pid, 0, WINEVENT_OUTOFCONTEXT);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            DispatchMessageW(&m);
        }
    }
}
