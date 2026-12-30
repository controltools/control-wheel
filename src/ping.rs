//! İnternet testi: modeme ve internete kısa yoklamalar yollar. Yalnızca düğmeye basınca, yardımcı süreçte çalışır.

use crate::helper::{send, NET};
use std::time::Duration;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::IpHelper::*;

/// Herkese açık iki ad sunucusu; biri yanıt vermezse öbürü denenir.
const PLACES: [[u8; 4]; 2] = [[1, 1, 1, 1], [8, 8, 8, 8]];
const TRIES: usize = 12;

unsafe fn echo(h: HANDLE, to: u32) -> Option<i32> {
    let data = [0x61u8; 32];
    let mut out = [0u64; 32];
    let n = IcmpSendEcho(h, to, data.as_ptr() as *const _, data.len() as u16, None, out.as_mut_ptr() as *mut _, 256, 900);
    let r = &*(out.as_ptr() as *const ICMP_ECHO_REPLY);
    (n > 0 && r.Status == 0).then_some(r.RoundTripTime as i32)
}

pub fn run(to: isize) {
    unsafe {
        let Ok(h) = IcmpCreateFile() else { return send(to, NET, b"-1\t0\t100\t-1") };
        let mut row = MIB_IPFORWARDROW::default();
        let place = u32::from_ne_bytes;
        let modem = (GetBestRoute(place(PLACES[0]), None, &mut row) == 0 && row.dwForwardNextHop != 0)
            .then(|| (0..3).filter_map(|_| echo(h, row.dwForwardNextHop)).min())
            .flatten()
            .unwrap_or(-1);
        let out = PLACES.iter().find_map(|p| (0..2).any(|_| echo(h, place(*p)).is_some()).then_some(place(*p)));
        let mut got = Vec::new();
        if let Some(out) = out {
            for _ in 0..TRIES {
                got.extend(echo(h, out));
                std::thread::sleep(Duration::from_millis(80));
            }
        }
        let _ = IcmpCloseHandle(h);
        let ms = if got.is_empty() { -1 } else { got.iter().sum::<i32>() / got.len() as i32 };
        let lost = 100 - got.len() * 100 / TRIES;
        send(to, NET, format!("{ms}\t{}\t{lost}\t{modem}", got.iter().max().unwrap_or(&0)).as_bytes());
    }
}
