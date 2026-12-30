//! Kısa HTTPS istekleri. Yalnızca kısa ömürlü yardımcı süreçlerde kullanılır.

use crate::launch::wide;
use windows::core::PCWSTR;
use windows::Win32::Networking::WinHttp::*;

pub fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

pub fn text(url: &str) -> Option<String> {
    String::from_utf8(bytes(url, 4 << 20)?).ok()
}

/// Bağlantı o an kurulamadıysa ya da site yoğunsa kısa aralarla yeniden dener. Hata: yanıtın kodu, bağlantı yoksa 0.
pub fn ask(url: &str) -> Result<String, u32> {
    let mut last = 0;
    for wait in [0, 600, 1800] {
        std::thread::sleep(std::time::Duration::from_millis(wait));
        last = 0;
        if let Some(b) = fetch(url, 4 << 20, &mut last) {
            return String::from_utf8(b).map_err(|_| 0);
        }
        if (400..500).contains(&last) && last != 408 && last != 429 {
            break;
        }
    }
    Err(last)
}

/// Adresi indirir; `most` bayttan uzunsa vazgeçer.
pub fn bytes(url: &str, most: usize) -> Option<Vec<u8>> {
    fetch(url, most, &mut 0)
}

fn fetch(url: &str, most: usize, status: &mut u32) -> Option<Vec<u8>> {
    struct H(*mut std::ffi::c_void);
    impl Drop for H {
        fn drop(&mut self) {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
    let wrap = |p: *mut std::ffi::c_void| (!p.is_null()).then_some(H(p));
    let rest = url.strip_prefix("https://")?;
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let path = if path.is_empty() { "/" } else { path };
    unsafe {
        let agent = wide("desktop-widget/1.0");
        let (host, path, verb) = (wide(host), wide(path), wide("GET"));
        let s = wrap(WinHttpOpen(PCWSTR(agent.as_ptr()), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        let _ = WinHttpSetTimeouts(s.0, 4000, 4000, 4000, 10_000);
        let c = wrap(WinHttpConnect(s.0, PCWSTR(host.as_ptr()), 443, 0))?;
        let r = wrap(WinHttpOpenRequest(
            c.0,
            PCWSTR(verb.as_ptr()),
            PCWSTR(path.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        WinHttpSendRequest(r.0, None, None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut()).ok()?;
        let (mut code, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(
            r.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut code as *mut u32 as *mut _),
            &mut n,
            std::ptr::null_mut(),
        )
        .ok()?;
        *status = code;
        if code != 200 {
            return None;
        }
        let mut out = Vec::new();
        let mut buf = vec![0u8; 64 << 10];
        loop {
            let mut got = 0;
            WinHttpReadData(r.0, buf.as_mut_ptr() as *mut _, buf.len() as u32, &mut got).ok()?;
            if got == 0 {
                break;
            }
            out.extend_from_slice(&buf[..got as usize]);
            if out.len() > most {
                return None;
            }
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn adres_kodlama() {
        assert_eq!(super::encode("Şırnak & co"), "%C5%9E%C4%B1rnak%20%26%20co");
    }
}
