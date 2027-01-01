//! `--sec yazi|renk|kayit <pencere>`: ekranın donmuş görüntüsü üstünde alan ya da nokta seçtiren kısa ömürlü süreç.
//!
//! Yazı, Windows'un kendi yazı tanımasıyla bu bilgisayarda okunur; hiçbir şey internete gitmez.

use crate::draw::{Bitmap, Canvas};
use crate::helper::{send, SNIP};
use crate::launch::unlock_foreground;
use crate::pen::*;
use std::cell::RefCell;
use windows::core::{w, Result};
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

struct Sheet {
    dc: HDC,
    bmp: Bitmap,
    w: i32,
    h: i32,
}

impl Sheet {
    unsafe fn new(w: i32, h: i32) -> Option<Sheet> {
        let bmp = Bitmap::new(w as usize, h as usize)?;
        let dc = CreateCompatibleDC(None);
        SelectObject(dc, bmp.handle.into());
        Some(Sheet { dc, bmp, w, h })
    }
}

struct Pick {
    to: isize,
    /// Alan mı seçiliyor, nokta mı?
    text: bool,
    /// Seçilen alan kaydedilecek.
    film: bool,
    /// Görüntünün sol üst köşesinin ekrandaki yeri.
    corner: (i32, i32),
    k: f32,
    shot: Sheet,
    /// Yazı seçerken karartılmış görüntü, renk seçerken büyüteç.
    aid: Sheet,
    from: Option<(i32, i32)>,
    now: (i32, i32),
}

thread_local! {
    static PICK: RefCell<Option<Pick>> = const { RefCell::new(None) };
}

/// Büyüteçte bir kenardaki piksel sayısı.
const CELLS: i32 = 11;

impl Pick {
    unsafe fn new(to: isize, mode: &str, k: f32, mut shot: Sheet, now: (i32, i32), corner: (i32, i32)) -> Option<Pick> {
        let (text, film) = (mode != "renk", mode == "kayit");
        let side = (CELLS as f32 * 11.0 * k) as i32 / CELLS * CELLS + 2;
        let mut aid = if text { Sheet::new(shot.w, shot.h)? } else { Sheet::new(side, side + (34.0 * k) as i32)? };
        if text {
            for (d, s) in aid.bmp.pixels_mut().iter_mut().zip(shot.bmp.pixels()) {
                *d = (s >> 1 & 0x7F_7F7F) | 0xFF00_0000;
            }
        } else {
            shot.bmp.pixels_mut().iter_mut().for_each(|p| *p |= 0xFF00_0000);
        }
        let mut p = Pick { to, text, film, corner, k, shot, aid, from: None, now };
        if text {
            p.hint(corner.0, corner.1);
        } else {
            p.draw_lens();
        }
        Some(p)
    }

    fn area(&self) -> Option<RECT> {
        let (a, b) = (self.from?, self.now);
        Some(RECT { left: a.0.min(b.0), top: a.1.min(b.1), right: a.0.max(b.0), bottom: a.1.max(b.1) })
    }

    /// Büyüteç imlecin sağ altında durur, kenarda öbür yana geçer.
    fn lens(&self) -> RECT {
        let (w, h, gap) = (self.aid.w, self.aid.h, (18.0 * self.k) as i32);
        let x = if self.now.0 + gap + w > self.shot.w { self.now.0 - gap - w } else { self.now.0 + gap };
        let y = if self.now.1 + gap + h > self.shot.h { self.now.1 - gap - h } else { self.now.1 + gap };
        RECT { left: x, top: y, right: x + w, bottom: y + h }
    }

    fn color(&self, x: i32, y: i32) -> Option<u32> {
        ((0..self.shot.w).contains(&x) && (0..self.shot.h).contains(&y)).then(|| self.shot.bmp.pixels()[(y * self.shot.w + x) as usize] & 0xFF_FFFF)
    }

    fn draw_lens(&mut self) {
        let (k, w, h) = (self.k, self.aid.w, self.aid.h);
        let cell = (w - 2) / CELLS;
        let near: Vec<u32> = (0..CELLS * CELLS).map(|i| self.color(self.now.0 + i % CELLS - CELLS / 2, self.now.1 + i / CELLS - CELLS / 2).unwrap_or(0)).collect();
        let now = near[near.len() / 2];
        let px = self.aid.bmp.pixels_mut();
        px.fill(0xFF14_1416);
        for y in 0..cell * CELLS {
            for x in 0..cell * CELLS {
                px[((y + 1) * w + x + 1) as usize] = near[(y / cell * CELLS + x / cell) as usize] | 0xFF00_0000;
            }
        }
        let (mut words, mut hot) = (Vec::new(), Vec::new());
        let mut p = Pen { c: Canvas::new(w as usize, h as usize, px), k, ox: 0.0, oy: 0.0, words: &mut words, hot: &mut hot, heat: &[] };
        let rgb = ((now >> 16) as u8, (now >> 8) as u8, now as u8);
        let (c, m) = (cell as f32 / k, (cell * (CELLS / 2) + 1) as f32 / k);
        let ink = if rgb.0 as u32 * 3 + rgb.1 as u32 * 6 + rgb.2 as u32 > 1280 { BLACK } else { WHITE };
        for (x, y, w, h) in [(m, m, c, 1.5), (m, m + c - 1.5, c, 1.5), (m, m, 1.5, c), (m + c - 1.5, m, 1.5, c)] {
            p.rect(x, y, w, h, 0.0, ink, 1.0);
        }
        let (w, h) = (w as f32 / k, h as f32 / k);
        for (x, y, w, h) in [(0.0, 0.0, w, 1.0), (0.0, h - 1.0, w, 1.0), (0.0, 0.0, 1.0, h), (w - 1.0, 0.0, 1.0, h)] {
            p.rect(x, y, w, h, 0.0, WHITE, 0.6);
        }
        p.rect(10.0, h - 25.0, 17.0, 17.0, 8.5, WHITE, 0.4);
        p.rect(11.0, h - 24.0, 15.0, 15.0, 7.5, rgb, 1.0);
        p.bold(&format!("#{now:06X}"), 35.0, h - 17.0, 13.0, INK, 100.0);
    }

    unsafe fn paint(&self, dc: HDC, dirty: RECT) {
        let copy = |r: RECT, from: &Sheet, x: i32, y: i32| {
            let _ = BitBlt(dc, r.left, r.top, r.right - r.left, r.bottom - r.top, Some(from.dc), x, y, SRCCOPY);
        };
        if !self.text {
            let l = self.lens();
            copy(l, &self.aid, 0, 0);
            ExcludeClipRect(dc, l.left, l.top, l.right, l.bottom);
            copy(dirty, &self.shot, dirty.left, dirty.top);
            return;
        }
        if let Some(r) = self.area() {
            let t = (2.0 * self.k) as i32;
            let c = accent();
            let brush = CreateSolidBrush(COLORREF(c.0 as u32 | (c.1 as u32) << 8 | (c.2 as u32) << 16));
            // Çerçeve seçilen yerin dışında durur, yazıyı kapatmaz.
            let o = RECT { left: r.left - t, top: r.top - t, right: r.right + t, bottom: r.bottom + t };
            copy(r, &self.shot, r.left, r.top);
            ExcludeClipRect(dc, r.left, r.top, r.right, r.bottom);
            FillRect(dc, &o, brush);
            ExcludeClipRect(dc, o.left, o.top, o.right, o.bottom);
            let _ = DeleteObject(brush.into());
        }
        copy(dirty, &self.aid, dirty.left, dirty.top);
    }

    /// Yazı seçerken üstte duran kısa açıklama; ana ekranın ortasında.
    fn hint(&mut self, left: i32, top: i32) {
        let (k, w, h) = (self.k, self.aid.w, self.aid.h);
        let mid = (unsafe { GetSystemMetrics(SM_CXSCREEN) } / 2 - left) as f32;
        let (mut words, mut hot) = (Vec::new(), Vec::new());
        let c = Canvas::new(w as usize, h as usize, self.aid.bmp.pixels_mut());
        let mut p = Pen { c, k, ox: mid, oy: (60 - top) as f32, words: &mut words, hot: &mut hot, heat: &[] };
        let (text, w) = if self.film { (t!("Kaydedilecek alanı çiz  ·  tüm ekran için tıkla  ·  vazgeçmek için Esc", "Draw the area to record  ·  click for full screen  ·  Esc to cancel"), 510.0) } else { (t!("Yazının üstünü çiz  ·  vazgeçmek için Esc", "Draw over the text  ·  Esc to cancel"), 340.0) };
        p.rect(-w / 2.0, 0.0, w, 38.0, 19.0, BLACK, 0.85);
        p.center(text, 0.0, 18.5, 13.5, true, INK, 1.0, w - 20.0);
    }
}

fn with<R>(f: impl FnOnce(&mut Pick) -> R) -> Option<R> {
    PICK.with(|p| p.try_borrow_mut().ok().and_then(|mut p| p.as_mut().map(f)))
}

fn grown(r: RECT, n: i32) -> RECT {
    RECT { left: r.left - n, top: r.top - n, right: r.right + n, bottom: r.bottom + n }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
    let at = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            with(|p| p.paint(dc, ps.rcPaint));
            let _ = EndPaint(h, &ps);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEMOVE => {
            with(|p| {
                let old = if p.text { p.area() } else { Some(p.lens()) };
                p.now = at;
                if !p.text {
                    p.draw_lens();
                }
                let new = if p.text { p.area() } else { Some(p.lens()) };
                for r in [old, new].into_iter().flatten() {
                    let _ = InvalidateRect(Some(h), Some(&grown(r, (3.0 * p.k) as i32)), false);
                }
            });
        }
        WM_LBUTTONDOWN => {
            with(|p| {
                p.now = at;
                if p.text {
                    p.from = Some(at);
                    SetCapture(h);
                }
            });
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            let found = with(|p| {
                p.now = at;
                if !p.text {
                    return p.color(at.0, at.1).map(|c| (p.to, format!("renk\t#{c:06X}")));
                }
                let r = p.area();
                p.from = None;
                let r = r.filter(|r| r.right - r.left > 5 && r.bottom - r.top > 5);
                if p.film {
                    let (l, t) = p.corner;
                    // Çizmeden tıklandıysa o ekranın tamamı kaydedilir.
                    let a = r.map_or_else(|| monitor(at.0 + l, at.1 + t), |r| (r.left + l, r.top + t, r.right - r.left, r.bottom - r.top));
                    let _ = ShowWindow(h, SW_HIDE);
                    return Some((p.to, format!("kayit\t{}\t{}\t{}\t{}", a.0, a.1, a.2, a.3)));
                }
                if r.is_none() {
                    let _ = InvalidateRect(Some(h), None, false);
                }
                let r = r?;
                let _ = ShowWindow(h, SW_HIDE);
                let (l, t, r, b) = (r.left.max(0), r.top.max(0), r.right.min(p.shot.w), r.bottom.min(p.shot.h));
                let px: Vec<u32> = (t..b).flat_map(|y| p.shot.bmp.pixels()[(y * p.shot.w + l) as usize..(y * p.shot.w + r) as usize].to_vec()).collect();
                Some((p.to, match read(&px, (r - l) as usize, (b - t) as usize) {
                    Ok(s) => format!("yazi\t{s}"),
                    Err(_) => "yok".into(),
                }))
            });
            if let Some((to, text)) = found.flatten() {
                send(to, SNIP, text.as_bytes());
                PostQuitMessage(0);
            }
        }
        WM_KEYDOWN => {
            // Oklar imleci tek piksel oynatır; ince ayar için.
            let step = match VIRTUAL_KEY(wp.0 as u16) {
                VK_LEFT => (-1, 0),
                VK_RIGHT => (1, 0),
                VK_UP => (0, -1),
                VK_DOWN => (0, 1),
                VK_ESCAPE => {
                    PostQuitMessage(0);
                    return LRESULT(0);
                }
                _ => return LRESULT(0),
            };
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let _ = SetCursorPos(p.x + step.0, p.y + step.1);
        }
        WM_RBUTTONUP | WM_CLOSE => PostQuitMessage(0),
        // Başka pencereye geçildiyse seçim de biter.
        WM_ACTIVATE if wp.0 & 0xFFFF == 0 => PostQuitMessage(0),
        _ => return DefWindowProcW(h, msg, wp, l),
    }
    LRESULT(0)
}

/// Noktanın bulunduğu ekran.
unsafe fn monitor(x: i32, y: i32) -> crate::film::Area {
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST), &mut mi);
    let r = mi.rcMonitor;
    (r.left, r.top, r.right - r.left, r.bottom - r.top)
}

unsafe fn capture(x: i32, y: i32, w: i32, h: i32) -> Option<Sheet> {
    let shot = Sheet::new(w, h)?;
    let screen = GetDC(None);
    let _ = BitBlt(shot.dc, 0, 0, w, h, Some(screen), x, y, SRCCOPY | CAPTUREBLT);
    ReleaseDC(None, screen);
    let _ = GdiFlush();
    Some(shot)
}

/// Geliştirme: ekranı hiçbir şey göstermeden ve kaydetmeden yakalar, yalnızca doluluğunu basar.
#[cfg(feature = "dev")]
pub fn try_capture() {
    unsafe {
        let (w, h) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
        let t = std::time::Instant::now();
        let Some(s) = capture(GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), w, h) else { return println!("olmadi") };
        let lit = s.bmp.pixels().iter().filter(|p| **p & 0xFF_FFFF != 0).count();
        println!("{w}x{h}, dolu %{}, {} ms", lit * 100 / (w * h) as usize, t.elapsed().as_millis());
    }
}

pub fn run(mode: &str, to: isize) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        set_accent(crate::store::Settings::load().accent);
        // Ada küçülüp ekran yenilensin.
        std::thread::sleep(std::time::Duration::from_millis(80));
        let m = |i| GetSystemMetrics(i);
        let (x, y, w, h) = (m(SM_XVIRTUALSCREEN), m(SM_YVIRTUALSCREEN), m(SM_CXVIRTUALSCREEN), m(SM_CYVIRTUALSCREEN));
        let k = GetDpiForSystem() as f32 / 96.0;
        #[allow(unused_mut)]
        let Some(mut shot) = capture(x, y, w, h) else { return };
        #[cfg(feature = "dev")]
        if let Some(f) = std::env::var_os("DENEME_RESIM") {
            put_bmp(&mut shot, &f);
        }
        let mut c = POINT::default();
        let _ = GetCursorPos(&mut c);
        let Some(pick) = Pick::new(to, mode, k, shot, (c.x - x, c.y - y), (x, y)) else { return };
        PICK.with(|p| *p.borrow_mut() = Some(pick));

        let inst = GetModuleHandleW(None).unwrap_or_default();
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: inst.into(),
            lpszClassName: w!("ControlWheel.Sec"),
            hCursor: LoadCursorW(None, IDC_CROSS).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&class);
        let style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
        let Ok(win) = CreateWindowExW(style, w!("ControlWheel.Sec"), w!("Control Wheel"), WS_POPUP, x, y, w, h, None, None, Some(inst.into()), None) else { return };
        let _ = ShowWindow(win, SW_SHOW);
        unlock_foreground();
        let _ = SetForegroundWindow(win);
        let _ = SetFocus(Some(win));
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            DispatchMessageW(&m);
        }
        let _ = ShowWindow(win, SW_HIDE);
    }
}

/// Görüntüdeki yazı. Küçük harfler daha iyi okunsun diye büyütülür, kenarına boşluk konur.
pub fn read(px: &[u32], w: usize, h: usize) -> Result<String> {
    let k = if w.max(h) > 1600 { 1 } else if h < 60 || w.max(h) < 700 { 3 } else { 2 };
    let pad = 24;
    let (nw, nh) = (w * k + 2 * pad, h * k + 2 * pad);
    let at = |x: usize, y: usize, s: u32| (px[y.min(h - 1) * w + x.min(w - 1)] >> s & 255) as f32;
    let mut out = vec![255u8; nw * nh * 4];
    for y in 0..nh {
        for x in 0..nw {
            let sx = ((x as f32 - pad as f32 + 0.5) / k as f32 - 0.5).clamp(0.0, w as f32 - 1.0);
            let sy = ((y as f32 - pad as f32 + 0.5) / k as f32 - 0.5).clamp(0.0, h as f32 - 1.0);
            let (x0, y0, fx, fy) = (sx as usize, sy as usize, sx.fract(), sy.fract());
            for c in 0..3 {
                let s = c as u32 * 8;
                let a = at(x0, y0, s) * (1.0 - fx) + at(x0 + 1, y0, s) * fx;
                let b = at(x0, y0 + 1, s) * (1.0 - fx) + at(x0 + 1, y0 + 1, s) * fx;
                out[(y * nw + x) * 4 + c] = (a * (1.0 - fy) + b * fy) as u8;
            }
        }
    }
    let buf = DataWriter::new()?;
    buf.WriteBytes(&out)?;
    let img = SoftwareBitmap::CreateCopyFromBuffer(&buf.DetachBuffer()?, BitmapPixelFormat::Bgra8, nw as i32, nh as i32)?;
    let found = OcrEngine::TryCreateFromUserProfileLanguages()?.RecognizeAsync(&img)?.join()?;
    let mut lines = Vec::new();
    for l in found.Lines()? {
        lines.push(l.Text()?.to_string_lossy());
    }
    Ok(lines.join("\r\n"))
}

/// Geliştirme: ekran yerine verilen 32 bitlik, üstten başlayan BMP kullanılır.
#[cfg(feature = "dev")]
fn load_bmp(f: &std::ffi::OsStr) -> Option<(Vec<u32>, usize, usize)> {
    let b = std::fs::read(f).ok()?;
    let n = |i: usize| i32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let (w, h) = (n(18) as usize, n(22).unsigned_abs() as usize);
    let px = b[n(10) as usize..].chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], 255])).collect();
    Some((px, w, h))
}

#[cfg(feature = "dev")]
fn put_bmp(s: &mut Sheet, f: &std::ffi::OsStr) {
    let Some((px, w, h)) = load_bmp(f) else { return };
    let (sw, sh) = (s.w as usize, s.h as usize);
    for y in 0..h.min(sh) {
        let n = w.min(sw);
        s.bmp.pixels_mut()[y * sw..y * sw + n].copy_from_slice(&px[y * w..y * w + n]);
    }
}

/// Geliştirme: `--oku <bmp>` dosyadaki yazıyı basar.
#[cfg(feature = "dev")]
pub fn print(f: &str) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    match load_bmp(f.as_ref()).map(|(px, w, h)| read(&px, w, h)) {
        Some(Ok(s)) => println!("{s}"),
        e => println!("HATA {:?}", e.map(|e| e.err())),
    }
}

/// Geliştirme: seçim ekranının görünüşünü örnek görüntü üstünde BMP olarak yazar.
#[cfg(feature = "dev")]
pub fn sample(mode: &str, out: &str) {
    unsafe {
        let (w, h) = (1920, 1080);
        let (Some(mut shot), Some(to)) = (Sheet::new(w, h), Sheet::new(w, h)) else { return };
        put_bmp(&mut shot, &std::env::var_os("DENEME_RESIM").unwrap_or_default());
        let Some(mut p) = Pick::new(0, mode, 1.0, shot, (205, 305), (0, 0)) else { return };
        if p.text {
            (p.from, p.now) = (Some((190, 292)), (610, 360));
        }
        p.paint(to.dc, RECT { left: 0, top: 0, right: w, bottom: h });
        let _ = GdiFlush();
        let mut b = b"BM".to_vec();
        b.extend(((54 + w * h * 4) as u32).to_le_bytes());
        b.extend([0, 0, 0, 0, 54, 0, 0, 0, 40, 0, 0, 0]);
        b.extend(w.to_le_bytes());
        b.extend((-h).to_le_bytes());
        b.extend([1, 0, 32, 0]);
        b.extend([0; 24]);
        b.extend(to.bmp.pixels().iter().flat_map(|p| (p | 0xFF00_0000).to_le_bytes()));
        let _ = std::fs::write(out, b);
    }
}
