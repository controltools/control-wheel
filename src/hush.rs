//! Oyun modu: `--oyun <pencere> <yüzde> <gece> <programlar>` süreci oyun boyunca uyur.
//!
//! Başlarken seçilen programların sesini kısar, istenirse gece ışığını kapatır. Ada girdiyi kapatınca,
//! ya da ada herhangi bir nedenle kapanınca, her şeyi eski haline getirir. Elektrik kesilirse diye eski
//! değerler `oyun-modu.txt` dosyasında da durur ve sonraki açılışta geri yüklenir.

use crate::eyes::on_session;
use crate::launch::path_of;
use crate::store::{data_dir, replace};
use crate::usage::file_of;
use crate::watch::{notes, Sig};
use std::collections::HashMap;
use std::io::Read;
use std::sync::mpsc::{channel, Sender};
use std::time::Duration;
use windows::core::{Interface, Result};
use windows::Win32::Foundation::S_OK;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

/// Windows'un kendi seslerinin listedeki adı.
pub const SYSTEM: &str = "*sistem";

fn path() -> std::path::PathBuf {
    data_dir().join("oyun-modu.txt")
}

/// Kısılmış bir programın ses ayarı, eski ve verilen düzeyi.
struct Held {
    key: String,
    exe: String,
    old: f32,
    set: f32,
    volume: ISimpleAudioVolume,
}

struct Hush {
    devices: IMMDeviceEnumerator,
    tx: Sender<Sig>,
    rooms: Vec<(IAudioSessionManager2, IAudioSessionNotification)>,
    held: Vec<Held>,
    names: Vec<String>,
    level: f32,
    night: bool,
    /// Önceki oyundan geri yüklenememiş olanlar: program ve eski düzeyi.
    owed: Vec<(String, f32)>,
}

/// Bütün ses çıkışlarındaki programlar. Bazı kulaklıklar her tür ses için ayrı çıkış kurar.
unsafe fn managers(e: &IMMDeviceEnumerator) -> Result<Vec<IAudioSessionManager2>> {
    let all = e.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
    Ok((0..all.GetCount()?).filter_map(|i| all.Item(i).ok()?.Activate(CLSCTX_ALL, None).ok()).collect())
}

/// Oturumun kimliği, programı ve ses ayarı.
unsafe fn sessions(m: &IAudioSessionManager2) -> Result<Vec<(String, String, ISimpleAudioVolume)>> {
    let list = m.GetSessionEnumerator()?;
    let mut out = Vec::new();
    for i in 0..list.GetCount()? {
        let Ok(c) = list.GetSession(i).and_then(|s| s.cast::<IAudioSessionControl2>()) else { continue };
        if c.GetState() == Ok(AudioSessionStateExpired) {
            continue;
        }
        let exe = if c.IsSystemSoundsSession() == S_OK { SYSTEM.into() } else { file_of(&path_of(c.GetProcessId().unwrap_or(0))).to_lowercase() };
        let key = c.GetSessionInstanceIdentifier().map(|p| {
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const _));
            s
        });
        if let (Ok(key), Ok(v), false) = (key, c.cast(), exe.is_empty()) {
            out.push((key, exe, v));
        }
    }
    Ok(out)
}

impl Hush {
    unsafe fn listen(&mut self) {
        for (m, n) in self.rooms.drain(..) {
            let _ = m.UnregisterSessionNotification(&n);
        }
        for m in managers(&self.devices).unwrap_or_default() {
            let n = on_session(&self.tx);
            if m.RegisterSessionNotification(&n).is_ok() {
                self.rooms.push((m, n));
            }
        }
    }

    /// Listedeki programlardan henüz kısılmamış olanları kısar.
    unsafe fn lower(&mut self) {
        let mut new = false;
        for (m, _) in &self.rooms {
            for (key, exe, volume) in sessions(m).unwrap_or_default() {
                if !self.names.contains(&exe) || self.held.iter().any(|h| h.key == key) {
                    continue;
                }
                let Ok(mut old) = volume.GetMasterVolume() else { continue };
                // Program kısıkken kapanıp yeniden açıldıysa gerçek düzeyi ilk oturumununkidir.
                if let Some(h) = self.held.iter().find(|h| h.exe == exe && (h.set - old).abs() < 0.005) {
                    old = h.old;
                }
                let set = old * self.level;
                if volume.SetMasterVolume(set, std::ptr::null()).is_ok() {
                    self.held.push(Held { key, exe, old, set, volume });
                    new = true;
                }
            }
        }
        if new {
            self.save();
        }
    }

    /// Programın eski düzeyi; kullanıcı arada kendisi değiştirdiyse dokunulmaz.
    unsafe fn raise(&mut self) {
        for h in self.held.drain(..) {
            if h.volume.GetMasterVolume().is_ok_and(|v| (v - h.set).abs() < 0.01) {
                let _ = h.volume.SetMasterVolume(h.old, std::ptr::null());
            }
        }
        if std::mem::take(&mut self.night) {
            crate::switches::night_light(true);
        }
        self.save();
    }

    /// Önceki oyundan kalan borçlar. Programı çalışmayan borç bekler.
    unsafe fn repay(&mut self) {
        let Ok(text) = std::fs::read_to_string(path()) else { return };
        let mut now: HashMap<String, Vec<ISimpleAudioVolume>> = HashMap::new();
        for m in managers(&self.devices).unwrap_or_default() {
            for (_, exe, v) in sessions(&m).unwrap_or_default() {
                now.entry(exe).or_default().push(v);
            }
        }
        for line in text.lines() {
            match line.split_once('\t') {
                Some(("gece", _)) => {
                    crate::switches::night_light(true);
                }
                Some((exe, old)) => {
                    let Ok(old) = old.parse::<f32>() else { continue };
                    match now.get(exe) {
                        Some(all) => all.iter().for_each(|v| {
                            let _ = v.SetMasterVolume(old.clamp(0.0, 1.0), std::ptr::null());
                        }),
                        None => self.owed.push((exe.into(), old)),
                    }
                }
                None => {}
            }
        }
        self.save();
    }

    fn save(&self) {
        let mut out: String = self.owed.iter().map(|(e, o)| format!("{e}\t{o}\r\n")).collect();
        for h in &self.held {
            out += &format!("{}\t{}\r\n", h.exe, h.old);
        }
        if self.night {
            out += "gece\t1\r\n";
        }
        if out.is_empty() {
            let _ = std::fs::remove_file(path());
        } else {
            replace(path(), &out);
        }
    }
}

/// Yarım kalmış bir oyun modu var mı?
pub fn left_over() -> bool {
    path().exists()
}

/// `names` boş ve `night` kapalıysa yalnızca önceki oyundan kalanlar geri yüklenir.
pub fn run(level: u32, night: bool, names: &str) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let (tx, rx) = channel::<Sig>();
        let Ok(devices) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return };
        let names: Vec<String> = names.split('|').filter(|n| !n.is_empty()).map(str::to_lowercase).collect();
        let mut h = Hush { devices, tx: tx.clone(), rooms: Vec::new(), held: Vec::new(), names, level: level.min(100) as f32 / 100.0, night: false, owed: Vec::new() };
        h.repay();
        if h.names.is_empty() && !night {
            return;
        }
        let (end, device) = (tx.clone(), notes(&tx));
        std::thread::spawn(move || {
            let mut b = [0u8; 16];
            while std::io::stdin().read(&mut b).is_ok_and(|n| n > 0) {}
            let _ = end.send(Sig::End);
        });
        if night && crate::switches::night_light(false) {
            h.night = true;
            h.save();
        }
        if !h.names.is_empty() {
            let _ = h.devices.RegisterEndpointNotificationCallback(&device);
            h.listen();
            h.lower();
        }
        loop {
            match rx.recv() {
                Ok(Sig::Look) => {
                    // Yeni oturumun programı ve düzeyi biraz sonra belli olur.
                    std::thread::sleep(Duration::from_millis(150));
                    h.lower();
                }
                Ok(Sig::Device) => {
                    h.listen();
                    h.lower();
                }
                Ok(Sig::End) | Err(_) => break,
                _ => {}
            }
        }
        h.raise();
    }
}
