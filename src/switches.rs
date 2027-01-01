//! Hızlı ayarların yardımcı süreçteki işi: gece ışığı, koyu tema, mikrofon, etkin nokta, ses karıştırıcısı.

use crate::helper::{send, MIX, SWITCH};
use crate::launch::{path_of, wide};
use std::collections::HashMap;
use windows::core::{interface, w, IUnknown, Interface, GUID, HRESULT, HSTRING, PCWSTR};
use windows::Networking::Connectivity::NetworkInformation;
use windows::Networking::NetworkOperators::*;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Yanıt: gece ışığı, koyu tema, mikrofon kapalı mı, etkin nokta. 1 açık, 0 kapalı, -1 yok.
pub fn report(to: isize) {
    let n = |b: Option<bool>| b.map_or(-1, |b| b as i32);
    let line = format!("{}\t{}\t{}\t{}", n(night()), n(dark()), n(mic()), n(hotspot()));
    send(to, SWITCH, line.as_bytes());
}

pub fn set(to: isize, what: &str, on: bool) {
    match what {
        "gece" => {
            set_night(on);
        }
        "koyu" => set_dark(on),
        "mik" => set_mic(on),
        _ => {
            if let Some(t) = tethering() {
                let op = if on { t.StartTetheringAsync() } else { t.StopTetheringAsync() };
                let _ = op.and_then(|o| o.join());
            }
        }
    }
    report(to);
}

// ---- kayıt defteri ----

fn read(key: PCWSTR, name: PCWSTR) -> Option<Vec<u8>> {
    unsafe {
        let mut n = 4096;
        let mut b = vec![0u8; n as usize];
        RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_ANY, None, Some(b.as_mut_ptr() as *mut _), Some(&mut n)).ok().ok()?;
        b.truncate(n as usize);
        Some(b)
    }
}

fn write(key: PCWSTR, name: PCWSTR, kind: REG_VALUE_TYPE, data: &[u8]) -> bool {
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key, name, kind.0, Some(data.as_ptr() as *const _), data.len() as u32).is_ok() }
}

// ---- koyu tema ----

const THEME: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");

fn dark() -> Option<bool> {
    Some(read(THEME, w!("AppsUseLightTheme"))?.first() == Some(&0))
}

fn set_dark(on: bool) {
    let v = (!on as u32).to_le_bytes();
    for name in [w!("AppsUseLightTheme"), w!("SystemUsesLightTheme")] {
        write(THEME, name, REG_DWORD, &v);
    }
    let what = wide("ImmersiveColorSet");
    unsafe {
        SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(what.as_ptr() as isize), SMTO_ABORTIFHUNG, 200, None);
    }
}

// ---- gece ışığı ----
//
// Windows'un bunun için açık bir çağrısı yok; durumu kayıt defterindeki küçük bir kayıtta tutar.
// Biçim PixelPerch'ten öğrenildi (MIT, bkz. UCUNCU-TARAF.md). Tanınmayan kayda dokunulmaz.

const NIGHT: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\CloudStore\\Store\\DefaultAccount\\Current\\default$windows.data.bluelightreduction.bluelightreductionstate\\windows.data.bluelightreduction.bluelightreductionstate");
const HEAD: [u8; 10] = [0x43, 0x42, 0x01, 0x00, 0x0A, 0x02, 0x01, 0x00, 0x2A, 0x06];
const MID: [u8; 3] = [0x2A, 0x2B, 0x0E];
const INNER: [u8; 4] = [0x43, 0x42, 0x01, 0x00];
const ON: [u8; 2] = [0x10, 0x00];
const STAMP: [u8; 5] = [0xD0, 0x0A, 0x02, 0xC6, 0x14];

fn leb(mut v: u64) -> Vec<u8> {
    let mut out = Vec::new();
    while v > 0x7F {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
    out
}

fn unleb(b: &[u8]) -> Option<(u64, &[u8])> {
    let mut v = 0u64;
    for (i, x) in b.iter().take(10).enumerate() {
        v |= ((x & 0x7F) as u64) << (7 * i);
        if x & 0x80 == 0 {
            return Some((v, &b[i + 1..]));
        }
    }
    None
}

/// Açık mı, kayıt saati (sn) ve durum saati (100 ns).
fn read_night(b: &[u8]) -> Option<(bool, u64, u64)> {
    let (secs, rest) = unleb(b.strip_prefix(&HEAD)?)?;
    let (n, rest) = unleb(rest.strip_prefix(&MID)?)?;
    let (inner, tail) = rest.split_at_checked(n as usize)?;
    let inner = inner.strip_prefix(&INNER)?;
    let on = inner.starts_with(&ON);
    let (stamp, end) = unleb(inner.strip_prefix(&ON).unwrap_or(inner).strip_prefix(&STAMP)?)?;
    (end == [0] && tail == [0, 0, 0]).then_some((on, secs, stamp))
}

fn write_night(on: bool, secs: u64, stamp: u64) -> Vec<u8> {
    let mut inner = INNER.to_vec();
    if on {
        inner.extend(ON);
    }
    inner.extend(STAMP);
    inner.extend(leb(stamp));
    inner.push(0);
    [&HEAD[..], &leb(secs), &MID, &leb(inner.len() as u64), &inner, &[0, 0, 0]].concat()
}

fn night() -> Option<bool> {
    read_night(&read(NIGHT, w!("Data"))?).map(|n| n.0)
}

fn set_night(on: bool) -> Option<()> {
    let (_, secs, stamp) = read_night(&read(NIGHT, w!("Data"))?)?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?;
    // Windows yalnızca eskisinden yeni kaydı dikkate alır.
    let secs = now.as_secs().max(secs + 1);
    let stamp = ((now.as_nanos() / 100) as u64 + 116_444_736_000_000_000).max(stamp + 1);
    write(NIGHT, w!("Data"), REG_BINARY, &write_night(on, secs, stamp)).then_some(())
}

/// Gece ışığını açar ya da kapatır; zaten istenen haldeyse ya da bilinmiyorsa `false`.
pub fn night_light(on: bool) -> bool {
    // Deneme sürümü gerçek ekrana dokunmasın.
    if cfg!(feature = "dev") {
        let f = crate::store::data_dir().join("gece-isigi.txt");
        return std::fs::write(f, (on as u8).to_string()).is_ok();
    }
    night() == Some(!on) && set_night(on).is_some()
}

// ---- ses ----

fn endpoint(flow: EDataFlow, role: ERole) -> Option<IAudioEndpointVolume> {
    unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        e.GetDefaultAudioEndpoint(flow, role).ok()?.Activate(CLSCTX_ALL, None).ok()
    }
}

fn mic() -> Option<bool> {
    unsafe { Some(endpoint(eCapture, eMultimedia)?.GetMute().ok()?.as_bool()) }
}

/// Görüşmelerde kullanılan mikrofon ayrı olabilir; ikisi birlikte kapanır.
fn set_mic(mute: bool) {
    for role in [eMultimedia, eCommunications] {
        if let Some(v) = endpoint(eCapture, role) {
            unsafe {
                let _ = v.SetMute(mute, std::ptr::null());
            }
        }
    }
}

struct Session {
    path: String,
    name: String,
    level: f32,
    mute: bool,
    active: bool,
    volume: ISimpleAudioVolume,
}

fn sessions() -> windows::core::Result<Vec<Session>> {
    unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let m: IAudioSessionManager2 = e.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None)?;
        let list = m.GetSessionEnumerator()?;
        let mut out = Vec::new();
        for i in 0..list.GetCount()? {
            let Ok(c) = list.GetSession(i).and_then(|s| s.cast::<IAudioSessionControl2>()) else { continue };
            let state = c.GetState().unwrap_or(AudioSessionStateExpired);
            if state == AudioSessionStateExpired {
                continue;
            }
            let system = c.IsSystemSoundsSession() == S_OK;
            let path = if system { String::new() } else { path_of(c.GetProcessId().unwrap_or(0)) };
            if path.is_empty() && !system {
                continue;
            }
            let name = if system {
                t!("Sistem sesleri", "System sounds").into()
            } else {
                let exe = path.rsplit('\\').next().unwrap_or("").to_string();
                crate::sample::title_of(&path).unwrap_or(exe)
            };
            let volume: ISimpleAudioVolume = c.cast()?;
            out.push(Session { path, name, level: volume.GetMasterVolume()?, mute: volume.GetMute()?.as_bool(), active: state == AudioSessionStateActive, volume });
        }
        Ok(out)
    }
}

/// Yanıt: çıkışlar "cikis\tkimlik\tad\tseçili", programlar "prog\tyol\tad\tdüzey\tkapalı\tçalıyor".
pub fn mixer(to: isize) {
    let clean = |s: String| s.replace(['\t', '\n', '\r'], " ");
    let mut out = String::new();
    let outs = || -> windows::core::Result<String> {
        unsafe {
            let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let id = |d: &IMMDevice| {
                d.GetId().map(|p| {
                    let s = p.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(p.0 as *const _));
                    s
                })
            };
            let now = e.GetDefaultAudioEndpoint(eRender, eMultimedia).and_then(|d| id(&d)).unwrap_or_default();
            let list = e.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            let mut out = String::new();
            for i in 0..list.GetCount()? {
                let d = list.Item(i)?;
                let store: IPropertyStore = d.OpenPropertyStore(STGM_READ)?;
                let name = store.GetValue(&PKEY_Device_FriendlyName).map(|v| v.to_string()).unwrap_or_default();
                let key = id(&d)?;
                out += &format!("cikis\t{key}\t{}\t{}\n", clean(name), (key == now) as u8);
            }
            Ok(out)
        }
    };
    out += &outs().unwrap_or_default();
    // Aynı programın birkaç ses kanalı tek satırdır.
    let mut rows: Vec<Session> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for s in sessions().unwrap_or_default() {
        match at.get(&s.path) {
            Some(i) => {
                let r = &mut rows[*i];
                r.level = r.level.max(s.level);
                r.mute &= s.mute;
                r.active |= s.active;
            }
            None => {
                at.insert(s.path.clone(), rows.len());
                rows.push(s);
            }
        }
    }
    rows.sort_by_key(|r| (!r.active, r.path.is_empty(), r.name.to_lowercase()));
    for r in rows {
        out += &format!("prog\t{}\t{}\t{:.0}\t{}\t{}\n", r.path, clean(r.name), r.level * 100.0, r.mute as u8, r.active as u8);
    }
    send(to, MIX, out.as_bytes());
}

/// `arg`: "düzey yol" ya da "sessiz 0/1 yol".
pub fn set_app(arg: &str, mute: bool) {
    let Some((v, path)) = arg.split_once(' ') else { return };
    for s in sessions().unwrap_or_default().iter().filter(|s| s.path == path) {
        unsafe {
            if mute {
                let _ = s.volume.SetMute(v == "1", std::ptr::null());
            } else {
                let _ = s.volume.SetMasterVolume((v.parse().unwrap_or(100.0f32) / 100.0).clamp(0.0, 1.0), std::ptr::null());
                let _ = s.volume.SetMute(false, std::ptr::null());
            }
        }
    }
}

/// Belgelenmemiş; Windows'un ses ayarları da bunu kullanır. Yalnızca son çağrı kullanılır,
/// öncekiler tablodaki yerini tutar.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn a(&self) -> HRESULT;
    fn b(&self) -> HRESULT;
    fn c(&self) -> HRESULT;
    fn d(&self) -> HRESULT;
    fn e(&self) -> HRESULT;
    fn f(&self) -> HRESULT;
    fn g(&self) -> HRESULT;
    fn h(&self) -> HRESULT;
    fn i(&self) -> HRESULT;
    fn j(&self) -> HRESULT;
    fn set_default(&self, id: PCWSTR, role: ERole) -> HRESULT;
}

pub fn set_output(id: &str) {
    let id = HSTRING::from(id);
    unsafe {
        let Ok(p) = CoCreateInstance::<_, IPolicyConfig>(&GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9), None, CLSCTX_ALL) else { return };
        for role in [eConsole, eMultimedia, eCommunications] {
            let _ = p.set_default(PCWSTR(id.as_ptr()), role);
        }
    }
}

// ---- mobil etkin nokta ----

fn tethering() -> Option<NetworkOperatorTetheringManager> {
    let p = NetworkInformation::GetInternetConnectionProfile().ok()?;
    let can = NetworkOperatorTetheringManager::GetTetheringCapabilityFromConnectionProfile(&p).ok()?;
    (can == TetheringCapability::Enabled).then(|| NetworkOperatorTetheringManager::CreateFromConnectionProfile(&p).ok()).flatten()
}

fn hotspot() -> Option<bool> {
    Some(tethering()?.TetheringOperationalState().ok()? == TetheringOperationalState::On)
}

/// Geliştirme: ses çalan programlar ve düzeyleri.
#[cfg(feature = "dev")]
pub fn print_sessions(want: &str) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    for s in sessions().unwrap_or_default().iter().filter(|s| s.path.to_lowercase().ends_with(want)) {
        print!("{:.3} ", s.level);
    }
    println!();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gece_isigi_kaydi() {
        // Windows 11'in yazdığı gerçek bir "kapalı" kaydı.
        let real = [
            0x43, 0x42, 0x01, 0x00, 0x0A, 0x02, 0x01, 0x00, 0x2A, 0x06, 0x80, 0xE3, 0xCB, 0xD9, 0x06, 0x2A, 0x2B, 0x0E, 0x13, 0x43, 0x42, 0x01, 0x00, 0xD0, 0x0A, 0x02,
            0xC6, 0x14, 0xEA, 0xF4, 0x80, 0xDD, 0xBA, 0xE4, 0xE5, 0xEE, 0x01, 0x00, 0x00, 0x00, 0x00,
        ];
        let (on, secs, stamp) = read_night(&real).unwrap();
        assert!(!on);
        assert_eq!(write_night(false, secs, stamp), real);
        let lit = write_night(true, secs + 1, stamp + 1);
        assert_eq!(read_night(&lit), Some((true, secs + 1, stamp + 1)));
        // Tanınmayan kayıt reddedilir.
        assert_eq!(read_night(&real[..real.len() - 1]), None);
        assert_eq!(read_night(&[0x43, 0x42, 0x01, 0x00, 0x0A, 0x02, 0x01, 0x00, 0x2A, 0x2A, 0, 0, 0]), None);
    }
}
