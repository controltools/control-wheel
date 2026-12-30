//! Mikrofonu ve kamerayı kullanan programlar. Nöbetçi süreçte çalışır, Windows haber verince bakılır.

use crate::helper::{send, EYES};
use crate::launch::path_of;
use crate::sample::title_of;
use crate::usage::file_of;
use crate::watch::{notes, Sig};
use std::sync::mpsc::Sender;
use std::sync::Mutex;
use windows::core::{implement, s, w, Interface, Ref, Result, BOOL, GUID, HRESULT, PCWSTR};
use windows::Win32::Foundation::E_NOINTERFACE;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

pub struct Eyes {
    devices: IMMDeviceEnumerator,
    _notes: IMMNotificationClient,
    tx: Sender<Sig>,
    rooms: Vec<(IAudioSessionManager2, IAudioSessionNotification)>,
    bound: Vec<(IAudioSessionControl2, IAudioSessionEvents)>,
    pub cams: Vec<u32>,
    _cam: Option<IMFSensorActivityMonitor>,
    last: String,
}

#[implement(IAudioSessionNotification)]
struct OnSession(Mutex<Sender<Sig>>);

impl IAudioSessionNotification_Impl for OnSession_Impl {
    fn OnSessionCreated(&self, _: Ref<IAudioSessionControl>) -> Result<()> {
        poke(&self.0);
        Ok(())
    }
}

#[implement(IAudioSessionEvents)]
struct OnState(Mutex<Sender<Sig>>);

impl IAudioSessionEvents_Impl for OnState_Impl {
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnSimpleVolumeChanged(&self, _: f32, _: BOOL, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnChannelVolumeChanged(&self, _: u32, _: *const f32, _: u32, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnStateChanged(&self, _: AudioSessionState) -> Result<()> {
        poke(&self.0);
        Ok(())
    }
    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> Result<()> {
        poke(&self.0);
        Ok(())
    }
}

#[implement(IMFSensorActivitiesReportCallback)]
struct OnCam(Mutex<Sender<Sig>>);

impl IMFSensorActivitiesReportCallback_Impl for OnCam_Impl {
    fn OnActivitiesReport(&self, r: Ref<IMFSensorActivitiesReport>) -> Result<()> {
        let mut pids = Vec::new();
        if let Some(r) = r.as_ref() {
            unsafe {
                for i in 0..r.GetCount()? {
                    let one = r.GetActivityReport(i)?;
                    for j in 0..one.GetProcessCount()? {
                        let p = one.GetProcessActivity(j)?;
                        if p.GetStreamingState()?.as_bool() {
                            pids.push(p.GetProcessId()?);
                        }
                    }
                }
            }
        }
        if let Ok(tx) = self.0.lock() {
            let _ = tx.send(Sig::Cams(pids));
        }
        Ok(())
    }
}

/// Aygıtta yeni bir ses oturumu açılınca `Sig::Look` gönderen dinleyici.
pub fn on_session(tx: &Sender<Sig>) -> IAudioSessionNotification {
    OnSession(Mutex::new(tx.clone())).into()
}

fn poke(tx: &Mutex<Sender<Sig>>) {
    if let Ok(tx) = tx.lock() {
        let _ = tx.send(Sig::Look);
    }
}

/// Mikrofonu sürekli açık tutan ses sürücüsü programları sayılmaz, yoksa nokta hiç sönmezdi.
fn driver(name: &str) -> bool {
    ["steelseries", "nvidia broadcast", "voicemeeter", "rtkaud", "nahimic", "audiodg", "svchost", "control wheel", "control-wheel"].iter().any(|d| name.starts_with(d))
}

/// Kameranın kütüphanesi elle yüklenir; adanın kendi sürecine hiç girmez.
fn cameras(tx: &Sender<Sig>) -> Result<IMFSensorActivityMonitor> {
    type Make = unsafe extern "system" fn(*mut std::ffi::c_void, *mut *mut std::ffi::c_void) -> HRESULT;
    unsafe {
        let lib = LoadLibraryW(w!("mfsensorgroup.dll"))?;
        let f = GetProcAddress(lib, s!("MFCreateSensorActivityMonitor")).ok_or(E_NOINTERFACE)?;
        let f: Make = std::mem::transmute(f);
        let cb: IMFSensorActivitiesReportCallback = OnCam(Mutex::new(tx.clone())).into();
        let mut out = std::ptr::null_mut();
        f(cb.as_raw(), &mut out).ok()?;
        let m = IMFSensorActivityMonitor::from_raw(out);
        m.Start()?;
        Ok(m)
    }
}

impl Eyes {
    pub fn new(tx: Sender<Sig>) -> Result<Eyes> {
        unsafe {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let notes = notes(&tx);
            devices.RegisterEndpointNotificationCallback(&notes)?;
            let cam = cameras(&tx).ok();
            let mut e = Eyes { devices, _notes: notes, tx, rooms: Vec::new(), bound: Vec::new(), cams: Vec::new(), _cam: cam, last: String::new() };
            e.bind();
            Ok(e)
        }
    }

    /// Takılı mikrofonların hepsine kulak verir.
    pub fn bind(&mut self) {
        self.forget();
        unsafe {
            for (m, n) in self.rooms.drain(..) {
                let _ = m.UnregisterSessionNotification(&n);
            }
            let Ok(all) = self.devices.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE) else { return };
            for i in 0..all.GetCount().unwrap_or(0) {
                let go = || -> Result<_> {
                    let m: IAudioSessionManager2 = all.Item(i)?.Activate(CLSCTX_ALL, None)?;
                    let n = on_session(&self.tx);
                    m.RegisterSessionNotification(&n)?;
                    Ok((m, n))
                };
                self.rooms.extend(go());
            }
        }
    }

    fn forget(&mut self) {
        for (c, e) in self.bound.drain(..) {
            unsafe {
                let _ = c.UnregisterAudioSessionNotification(&e);
            }
        }
    }

    /// Şu an kullananları bulur, değiştiyse adaya yazar.
    pub fn look(&mut self, to: isize) {
        self.forget();
        let mut pids = Vec::new();
        for (m, _) in &self.rooms {
            unsafe {
                let Ok(all) = m.GetSessionEnumerator() else { continue };
                for i in 0..all.GetCount().unwrap_or(0) {
                    let Ok(c) = all.GetSession(i).and_then(|c| c.cast::<IAudioSessionControl2>()) else { continue };
                    let e: IAudioSessionEvents = OnState(Mutex::new(self.tx.clone())).into();
                    if c.RegisterAudioSessionNotification(&e).is_err() {
                        continue;
                    }
                    if c.GetState() == Ok(AudioSessionStateActive) {
                        pids.extend(c.GetProcessId().ok());
                    }
                    self.bound.push((c, e));
                }
            }
        }
        let mut out = String::new();
        for (tag, pids) in [("mikrofon", &pids), ("kamera", &self.cams)] {
            for pid in pids {
                let path = path_of(*pid);
                let name = file_of(&path).trim_end_matches(".exe").to_string();
                if name.is_empty() || driver(&name.to_lowercase()) {
                    continue;
                }
                let line = format!("{tag}\t{}\n", title_of(&path).filter(|t| !t.is_empty()).unwrap_or(name));
                if !out.contains(&line) {
                    out += &line;
                }
            }
        }
        if out != self.last {
            send(to, EYES, out.as_bytes());
            self.last = out;
        }
    }
}
