//! Görev yöneticisi sayfasının ölçümleri. Yalnızca o sayfa açıkken, yardımcı süreçte çalışır.

use crate::helper::{send, TASKS};
use crate::launch::{path_of, wide};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Performance::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn NtQuerySystemInformation(class: u32, buf: *mut u8, len: u32, need: *mut u32) -> i32;
}

pub struct Proc {
    pub pid: u32,
    pub name: String,
    /// Kullanılan işlemci süresi (100 ns).
    time: u64,
    mem: u64,
}

pub fn processes() -> Vec<Proc> {
    let mut buf: Vec<u64> = vec![0; 64 << 10];
    let mut need = 0;
    unsafe {
        loop {
            let r = NtQuerySystemInformation(5, buf.as_mut_ptr() as *mut u8, (buf.len() * 8) as u32, &mut need);
            if r >= 0 {
                break;
            }
            // STATUS_INFO_LENGTH_MISMATCH
            if r as u32 != 0xC000_0004 || need > 64 << 20 {
                return Vec::new();
            }
            buf = vec![0; need as usize / 8 + 8192];
        }
        let base = buf.as_ptr() as *const u8;
        let mut out = Vec::new();
        let mut at = 0usize;
        loop {
            let p = base.add(at);
            let u32at = |o: usize| (p.add(o) as *const u32).read_unaligned();
            let u64at = |o: usize| (p.add(o) as *const u64).read_unaligned();
            let len = (p.add(56) as *const u16).read_unaligned() as usize / 2;
            let text = u64at(64) as *const u16;
            let name = if text.is_null() { String::new() } else { String::from_utf16_lossy(std::slice::from_raw_parts(text, len)) };
            let pid = u64at(80) as u32;
            if pid != 0 && !name.is_empty() {
                out.push(Proc { pid, name, time: u64at(40) + u64at(48), mem: u64at(8) });
            }
            match u32at(0) {
                0 => break,
                n => at += n as usize,
            }
        }
        out
    }
}

fn ticks(f: FILETIME) -> u64 {
    (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64
}

/// Boşta ve toplam işlemci süresi.
fn cpu_times() -> (u64, u64) {
    let (mut idle, mut kernel, mut user) = Default::default();
    unsafe {
        let _ = GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user));
    }
    (ticks(idle), ticks(kernel) + ticks(user))
}

/// Fiziksel ağ bağdaştırıcılarından inen ve giden bayt.
fn net() -> (u64, u64) {
    unsafe {
        let mut t = std::ptr::null_mut();
        if GetIfTable2(&mut t).is_err() || t.is_null() {
            return (0, 0);
        }
        let rows = std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize);
        // İlk bit donanım arayüzü, ikinci bit üstündeki süzgeç katmanı.
        let sum = rows.iter().filter(|r| r.InterfaceAndOperStatusFlags._bitfield & 3 == 1).fold((0, 0), |s, r| (s.0 + r.InOctets, s.1 + r.OutOctets));
        FreeMibTable(t as *const _);
        sum
    }
}

struct Counters {
    query: PDH_HQUERY,
    gpu: Option<PDH_HCOUNTER>,
    disk: Option<PDH_HCOUNTER>,
}

impl Counters {
    fn new() -> Option<Counters> {
        unsafe {
            let mut query = PDH_HQUERY::default();
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                return None;
            }
            let add = |path: PCWSTR| {
                let mut c = PDH_HCOUNTER::default();
                (PdhAddEnglishCounterW(query, path, 0, &mut c) == 0).then_some(c)
            };
            let c = Counters { query, gpu: add(w!("\\GPU Engine(*)\\Utilization Percentage")), disk: add(w!("\\PhysicalDisk(_Total)\\Disk Bytes/sec")) };
            PdhCollectQueryData(query);
            Some(c)
        }
    }

    /// Ekran kartının toplam yüzdesi, süreç başına yüzdesi ve diskin bayt/sn hızı.
    fn read(&self) -> (f64, HashMap<u32, f64>, f64) {
        let mut by_pid: HashMap<u32, f64> = HashMap::new();
        let mut engines: HashMap<String, f64> = HashMap::new();
        let mut disk = 0.0;
        unsafe {
            PdhCollectQueryData(self.query);
            if let Some(c) = self.disk {
                let mut v = PDH_FMT_COUNTERVALUE::default();
                if PdhGetFormattedCounterValue(c, PDH_FMT_DOUBLE, None, &mut v) == 0 {
                    disk = v.Anonymous.doubleValue;
                }
            }
            if let Some(c) = self.gpu {
                let (mut size, mut n) = (0, 0);
                PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut size, &mut n, None);
                let mut buf: Vec<u64> = vec![0; size as usize / 8 + 1];
                let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
                if size > 0 && PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut size, &mut n, Some(items)) == 0 {
                    for i in std::slice::from_raw_parts(items, n as usize) {
                        let v = i.FmtValue.Anonymous.doubleValue;
                        if i.FmtValue.CStatus > 1 || v <= 0.0 {
                            continue;
                        }
                        // "pid_1234_luid_0x..._phys_0_eng_3_engtype_3D"
                        let name = i.szName.to_string().unwrap_or_default();
                        let Some((pid, engine)) = name.strip_prefix("pid_").and_then(|s| s.split_once('_')) else { continue };
                        *engines.entry(engine.into()).or_default() += v;
                        if let Ok(pid) = pid.parse() {
                            let e = by_pid.entry(pid).or_default();
                            *e = e.max(v);
                        }
                    }
                }
            }
        }
        (engines.values().fold(0.0f64, |a, b| a.max(*b)).min(100.0), by_pid, disk)
    }
}

impl Drop for Counters {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}

/// Programın dosyasındaki görünen adı: "Google Chrome".
pub fn title_of(path: &str) -> Option<String> {
    unsafe {
        let w = wide(path);
        let file = PCWSTR(w.as_ptr());
        let n = GetFileVersionInfoSizeW(file, None);
        if n == 0 {
            return None;
        }
        let mut buf = vec![0u8; n as usize];
        GetFileVersionInfoW(file, None, n, buf.as_mut_ptr() as *mut _).ok()?;
        let get = |key: &str| -> Option<Vec<u16>> {
            let (mut p, mut len) = (std::ptr::null_mut(), 0);
            let k = wide(key);
            VerQueryValueW(buf.as_ptr() as *const _, PCWSTR(k.as_ptr()), &mut p, &mut len).as_bool().then(|| std::slice::from_raw_parts(p as *const u16, len as usize).to_vec())
        };
        let lang = {
            let (mut p, mut len) = (std::ptr::null_mut(), 0);
            let ok = VerQueryValueW(buf.as_ptr() as *const _, w!("\\VarFileInfo\\Translation"), &mut p, &mut len).as_bool();
            if ok && len >= 4 { format!("{:04x}{:04x}", *(p as *const u16), *(p as *const u16).add(1)) } else { "040904b0".into() }
        };
        let s = get(&format!("\\StringFileInfo\\{lang}\\FileDescription"))?;
        let s = String::from_utf16_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())]);
        let s = s.trim().replace(['\t', '\n', '\r'], " ");
        (!s.is_empty()).then_some(s)
    }
}

/// Kapatılınca Windows'u ya da adayı bozacak süreçler.
fn vital(name: &str) -> bool {
    const LIST: [&str; 22] = [
        "system", "registry", "smss.exe", "csrss.exe", "wininit.exe", "services.exe", "lsass.exe", "lsaiso.exe", "winlogon.exe", "dwm.exe",
        "fontdrvhost.exe", "svchost.exe", "memory compression", "secure system", "explorer.exe", "sihost.exe", "ctfmon.exe", "audiodg.exe",
        "control-wheel.exe", "control wheel.exe", "msmpeng.exe", "vmmem",
    ];
    LIST.contains(&name.to_lowercase().as_str())
}

/// Saniyede bir ölçüp gönderir; kanal kapanınca biter.
pub fn watch(to: isize, stop: Receiver<()>) {
    let counters = Counters::new();
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
    let mut names: HashMap<String, (String, String)> = HashMap::new();
    let mut old: HashMap<u32, u64> = processes().into_iter().map(|p| (p.pid, p.time)).collect();
    let (mut idle, mut all, mut net0, mut at) = { let c = cpu_times(); (c.0, c.1, net(), Instant::now()) };
    let mut wait = Duration::from_millis(350);
    while let Err(RecvTimeoutError::Timeout) = stop.recv_timeout(wait) {
        wait = Duration::from_millis(1000);
        let secs = at.elapsed().as_secs_f64().max(0.05);
        at = Instant::now();
        let (i, a) = cpu_times();
        let cpu = (1.0 - (i - idle) as f64 / (a - all).max(1) as f64) * 100.0;
        (idle, all) = (i, a);
        let n = net();
        let (down, up) = ((n.0.saturating_sub(net0.0)) as f64 / secs, (n.1.saturating_sub(net0.1)) as f64 / secs);
        net0 = n;
        let (gpu, gpu_of, disk) = counters.as_ref().map_or((0.0, HashMap::new(), 0.0), |c| c.read());
        let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        unsafe {
            let _ = GlobalMemoryStatusEx(&mut m);
        }
        // Aynı programın süreçleri toplanır: işlemci, bellek, ekran kartı, ilk süreç.
        let mut sum: HashMap<String, (f64, u64, f64, u32)> = HashMap::new();
        let mut now = HashMap::new();
        for p in processes() {
            let used = p.time.saturating_sub(*old.get(&p.pid).unwrap_or(&p.time)) as f64 / 1e7 / secs / cores * 100.0;
            now.insert(p.pid, p.time);
            let e = sum.entry(p.name).or_insert((0.0, 0, 0.0, p.pid));
            e.0 += used;
            e.1 += p.mem;
            e.2 += gpu_of.get(&p.pid).copied().unwrap_or(0.0);
        }
        old = now;
        let mut rows: Vec<_> = sum.into_iter().collect();
        rows.sort_by(|a, b| (b.1 .1).cmp(&a.1 .1));
        let mut out = format!("{cpu:.0}\t{}\t{}\t{gpu:.0}\t{disk:.0}\t{down:.0}\t{up:.0}\n", m.ullTotalPhys - m.ullAvailPhys, m.ullTotalPhys);
        for (i, (exe, (c, mem, g, pid))) in rows.iter().enumerate() {
            if i >= 40 && *c < 0.3 && *g < 0.5 {
                continue;
            }
            let (title, path) = names.entry(exe.clone()).or_insert_with(|| {
                let path = path_of(*pid);
                (title_of(&path).unwrap_or_else(|| exe.trim_end_matches(".exe").into()), path)
            });
            out += &format!("{exe}\t{title}\t{c:.1}\t{mem}\t{:.0}\t{}\t{path}\n", g.min(100.0), vital(exe) as u8);
        }
        send(to, TASKS, out.as_bytes());
    }
}

struct Close {
    pids: Vec<u32>,
    found: bool,
}

unsafe extern "system" fn ask_to_close(w: HWND, l: LPARAM) -> BOOL {
    let c = &mut *(l.0 as *mut Close);
    let mut pid = 0;
    GetWindowThreadProcessId(w, Some(&mut pid));
    if c.pids.contains(&pid) && IsWindowVisible(w).as_bool() && GetWindow(w, GW_OWNER).unwrap_or_default().is_invalid() {
        c.found = true;
        let _ = PostMessageW(Some(w), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
    true.into()
}

/// Programı kapatır. `hard` değilse önce pencerelerine kibarca "kapan" denir; penceresi yoksa sonlandırılır.
pub fn end(exe: &str, hard: bool) {
    if vital(exe) {
        return;
    }
    let mut c = Close { pids: processes().into_iter().filter(|p| p.name.eq_ignore_ascii_case(exe)).map(|p| p.pid).collect(), found: false };
    unsafe {
        if !hard {
            let _ = EnumWindows(Some(ask_to_close), LPARAM(&mut c as *mut Close as isize));
            if c.found {
                return;
            }
        }
        for pid in c.pids {
            if let Ok(p) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                let _ = TerminateProcess(p, 1);
                let _ = CloseHandle(p);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surecler_ve_sayaclar_okunur() {
        let me = std::process::id();
        let all = processes();
        let mine = all.iter().find(|p| p.pid == me).expect("kendi sürecimiz listede yok");
        assert!(mine.mem > 100 << 10 && mine.name.starts_with("control_wheel"));
        assert!(all.len() > 20);
        let c = Counters::new().unwrap();
        std::thread::sleep(Duration::from_millis(150));
        let (gpu, _, disk) = c.read();
        assert!((0.0..=100.0).contains(&gpu) && disk >= 0.0);
        assert!(net().0 > 0);
        assert!(title_of("C:\\Windows\\explorer.exe").is_some());
        assert!(vital("SVCHOST.exe") && !vital("chrome.exe"));
    }
}
