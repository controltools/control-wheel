//! Küçük yazılım çizicisi: yuvarlak köşeli kutu, simge, çizgi ve yazı.
//! Ekran kartı sürücüsü yüklenmediği için hem RAM hem oyunların FPS'i etkilenmez.

use std::ffi::c_void;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, SIZE};
use windows::Win32::Graphics::Gdi::*;

pub type Rgb = (u8, u8, u8);

/// Pikseller ön çarpılmış 0xAARRGGBB.
pub struct Canvas<'a> {
    pub w: usize,
    pub h: usize,
    pub px: &'a mut [u32],
    /// Çizimin sınırlandığı dikdörtgen: sol, üst, sağ, alt.
    pub clip: [f32; 4],
    /// Bütün çizimlerin saydamlığıyla çarpılır.
    pub fade: f32,
}

#[inline]
fn over(dst: &mut u32, c: Rgb, a: f32) {
    let a = (a * 255.0 + 0.5) as u32;
    if a == 0 {
        return;
    }
    let mul = |v: u32, m: u32| (v * m + 127) / 255;
    add(dst, (a << 24) | (mul(c.0 as u32, a) << 16) | (mul(c.1 as u32, a) << 8) | mul(c.2 as u32, a));
}

/// Ön çarpılmış `s` rengini `dst` üstüne bindirir.
#[inline]
fn add(dst: &mut u32, s: u32) {
    let inv = 255 - (s >> 24);
    if inv == 0 {
        *dst = s;
        return;
    }
    let d = *dst;
    let ch = |sh: u32| (((s >> sh) & 255) + (((d >> sh) & 255) * inv + 127) / 255).min(255) << sh;
    *dst = ch(24) | ch(16) | ch(8) | ch(0);
}

fn sdf(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - hw + r;
    let qy = (py - cy).abs() - hh + r;
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r
}

impl<'a> Canvas<'a> {
    pub fn new(w: usize, h: usize, px: &'a mut [u32]) -> Canvas<'a> {
        Canvas { w, h, px, clip: [0.0, 0.0, w as f32, h as f32], fade: 1.0 }
    }

    fn span(&self, x: f32, y: f32, w: f32, h: f32) -> (usize, usize, usize, usize) {
        let [l, t, r, b] = self.clip;
        let c = |v: f32, lo: f32, hi: f32, m: usize| v.min(hi).max(lo).clamp(0.0, m as f32) as usize;
        let (x0, y0) = (c(x.floor(), l, r, self.w), c(y.floor(), t, b, self.h));
        (x0, y0, c((x + w).ceil(), l, r, self.w).max(x0), c((y + h).ceil(), t, b, self.h).max(y0))
    }

    pub fn rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgb, a: f32) {
        let a = a * self.fade;
        if a <= 0.002 || w <= 0.0 || h <= 0.0 {
            return;
        }
        let r = r.min(w / 2.0).min(h / 2.0);
        let (x0, y0, x1, y1) = self.span(x, y, w, h);
        for j in y0..y1 {
            for i in x0..x1 {
                let d = sdf(i as f32 + 0.5, j as f32 + 0.5, x + w / 2.0, y + h / 2.0, w / 2.0, h / 2.0, r);
                over(&mut self.px[j * self.w + i], c, a * (0.5 - d).clamp(0.0, 1.0));
            }
        }
    }

    /// Gölgesi ve ince kenarlığı olan zemin.
    #[allow(clippy::too_many_arguments)]
    pub fn panel(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, glow: f32, bg: Rgb, bg_a: f32, edge: Rgb, edge_a: f32, shade: f32) {
        let (x0, y0, x1, y1) = self.span(x - glow, y - glow, w + 2.0 * glow, h + 2.0 * glow);
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        // İç bölge tek renktir; köşe hesabı yalnızca kenarlarda yapılır.
        let mut solid = 0;
        over(&mut solid, bg, bg_a);
        for j in y0..y1 {
            let near = ((j as f32 + 0.5 - cy).abs() - (h / 2.0 - r)).max(0.0);
            let (mut s0, mut s1) = (x1, x1);
            if near < r - 3.0 {
                let cut = r - ((r - 3.0).powi(2) - near * near).max(0.0).sqrt();
                s0 = ((x + cut).ceil().max(0.0) as usize).clamp(x0, x1);
                s1 = ((x + w - cut).floor().max(0.0) as usize).clamp(s0, x1);
                self.px[j * self.w + s0..j * self.w + s1].fill(solid);
            }
            for i in (x0..s0).chain(s1..x1) {
                let (fx, fy) = (i as f32 + 0.5, j as f32 + 0.5);
                let p = &mut self.px[j * self.w + i];
                let d = sdf(fx, fy, cx, cy, w / 2.0, h / 2.0, r);
                let inside = (0.5 - d).clamp(0.0, 1.0);
                if inside < 1.0 {
                    let s = (1.0 - sdf(fx, fy, cx, cy + glow * 0.2, w / 2.0, h / 2.0, r).max(0.0) / (glow * 0.8)).clamp(0.0, 1.0);
                    over(p, (0, 0, 0), shade * s * s * (1.0 - inside));
                }
                over(p, bg, bg_a * inside);
                let ring = inside * (d + 1.5).clamp(0.0, 1.0);
                over(p, edge, edge_a * ring);
            }
        }
    }

    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, t: f32, c: Rgb, a: f32) {
        let a = a * self.fade;
        let (a0, b0, a1, b1) = self.span(x0.min(x1) - t, y0.min(y1) - t, (x1 - x0).abs() + 2.0 * t, (y1 - y0).abs() + 2.0 * t);
        let (dx, dy) = (x1 - x0, y1 - y0);
        let len = (dx * dx + dy * dy).max(1e-6);
        for j in b0..b1 {
            for i in a0..a1 {
                let (px, py) = (i as f32 + 0.5 - x0, j as f32 + 0.5 - y0);
                let u = ((px * dx + py * dy) / len).clamp(0.0, 1.0);
                let d = ((px - u * dx).powi(2) + (py - u * dy).powi(2)).sqrt() - t / 2.0;
                over(&mut self.px[j * self.w + i], c, a * (0.5 - d).clamp(0.0, 1.0));
            }
        }
    }

    /// `n` x `m` ön çarpılmış BGRA resmi alan ortalamasıyla `w` x `h` boyutuna ölçekleyip çizer;
    /// `r` köşe yarıçapıdır.
    #[allow(clippy::too_many_arguments)]
    pub fn image(&mut self, src: &[u8], (n, m): (usize, usize), x: f32, y: f32, w: f32, h: f32, alpha: f32, r: f32) {
        let alpha = alpha * self.fade;
        if n * m == 0 || src.len() < n * m * 4 || w < 1.0 || h < 1.0 || alpha <= 0.0 {
            return;
        }
        let (x0, y0, x1, y1) = self.span(x, y, w, h);
        let taps = |i: usize, o: f32, n: usize, size: f32| -> (usize, usize, [f32; 8]) {
            let k = n as f32 / size;
            let a = ((i as f32 - o) * k).clamp(0.0, n as f32);
            let b = ((i as f32 + 1.0 - o) * k).clamp(0.0, n as f32);
            let first = (a as usize).min(n - 1);
            let last = ((b.ceil() as usize).max(first + 1)).min(n).min(first + 8);
            let mut w = [0.0; 8];
            for (q, w) in w.iter_mut().enumerate().take(last - first) {
                let s = (first + q) as f32;
                *w = (b.min(s + 1.0) - a.max(s)).max(0.0) / k;
            }
            (first, last - first, w)
        };
        let cols: Vec<_> = (x0..x1).map(|i| taps(i, x, n, w)).collect();
        for j in y0..y1 {
            let (sy, ny, wy) = taps(j, y, m, h);
            for (i, (sx, nx, wx)) in (x0..x1).zip(&cols) {
                let mut s = [0.0f32; 4];
                for (q, wy) in wy.iter().enumerate().take(ny) {
                    let row = ((sy + q) * n + sx) * 4;
                    for (m, wx) in wx.iter().enumerate().take(*nx) {
                        let w = wx * wy;
                        let p = &src[row + m * 4..row + m * 4 + 4];
                        for c in 0..4 {
                            s[c] += p[c] as f32 * w;
                        }
                    }
                }
                let alpha = if r > 0.0 {
                    alpha * (0.5 - sdf(i as f32 + 0.5, j as f32 + 0.5, x + w / 2.0, y + h / 2.0, w / 2.0, h / 2.0, r)).clamp(0.0, 1.0)
                } else {
                    alpha
                };
                let v = |c: usize| (s[c] * alpha + 0.5).min(255.0) as u32;
                let a = v(3);
                if a > 0 {
                    add(&mut self.px[j * self.w + i], (a << 24) | (v(2).min(a) << 16) | (v(1).min(a) << 8) | v(0).min(a));
                }
            }
        }
    }

    pub fn text(&mut self, t: &Text, x: f32, y: f32, c: Rgb, a: f32) {
        let a = a * self.fade;
        if a <= 0.002 {
            return;
        }
        let (ox, oy) = (x.round(), y.round());
        let (x0, y0, x1, y1) = self.span(ox, oy, t.w as f32, t.h as f32);
        for j in y0..y1 {
            let row = (j as i32 - oy as i32) as usize * t.w;
            for i in x0..x1 {
                let m = t.mask[row + (i as i32 - ox as i32) as usize];
                if m > 0 {
                    over(&mut self.px[j * self.w + i], c, a * m as f32 / 255.0);
                }
            }
        }
    }
}

/// Bir satır yazının saydamlık maskesi.
pub struct Text {
    pub w: usize,
    pub h: usize,
    mask: Vec<u8>,
}

/// Yazı 4 kat büyük çizilip küçültülür; ince ve pürüzsüz harfler verir.
const SS: usize = 4;

#[derive(Clone, Copy, PartialEq)]
pub enum Face {
    Plain,
    Bold,
    /// Windows'un kendi simge yazı tipi.
    Icon,
}

/// Windows 11'in simge yazı tipi var mı? Windows 10'da aynı simgeler başka addadır.
fn fluent() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| unsafe {
        let dc = CreateCompatibleDC(None);
        let f = CreateFontW(-16, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_TT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, w!("Segoe Fluent Icons"));
        let old = SelectObject(dc, f.into());
        let mut b = [0u16; 32];
        let n = GetTextFaceW(dc, Some(&mut b)).max(0) as usize;
        SelectObject(dc, old);
        let _ = DeleteObject(f.into());
        let _ = DeleteDC(dc);
        String::from_utf16_lossy(&b[..n.min(32)]).starts_with("Segoe Fluent") && !(cfg!(feature = "dev") && std::env::var_os("DENEME_ESKI").is_some())
    })
}

unsafe fn font(px: f32, face: Face) -> HFONT {
    let name = match face {
        Face::Plain => w!("Segoe UI"),
        Face::Bold => w!("Segoe UI Semibold"),
        Face::Icon if fluent() => w!("Segoe Fluent Icons"),
        Face::Icon => w!("Segoe MDL2 Assets"),
    };
    let weight = if face == Face::Bold { 600 } else { 400 };
    CreateFontW(-((px * SS as f32) as i32), 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, OUT_TT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, name)
}

/// Her harfin bittiği yer (piksel), yazının başından ölçülür.
pub fn widths(s: &str, px: f32, face: Face) -> Vec<f32> {
    let t: Vec<u16> = s.encode_utf16().collect();
    if t.is_empty() {
        return Vec::new();
    }
    let mut dx = vec![0i32; t.len()];
    unsafe {
        let dc = CreateCompatibleDC(None);
        let f = font(px, face);
        let old = SelectObject(dc, f.into());
        let mut z = SIZE::default();
        let _ = GetTextExtentExPointW(dc, PCWSTR(t.as_ptr()), t.len() as i32, 0, None, Some(dx.as_mut_ptr()), &mut z);
        SelectObject(dc, old);
        let _ = DeleteObject(f.into());
        let _ = DeleteDC(dc);
    }
    let mut i = 0;
    s.chars()
        .map(|c| {
            i += c.len_utf16();
            dx[i - 1] as f32 / SS as f32
        })
        .collect()
}

pub fn text(s: &str, px: f32, face: Face, max_w: f32) -> Text {
    let empty = Text { w: 0, h: 0, mask: Vec::new() };
    if s.is_empty() {
        return empty;
    }
    unsafe {
        let dc = CreateCompatibleDC(None);
        let font = font(px, face);
        let old_font = SelectObject(dc, font.into());
        let measure = |t: &[u16]| {
            let mut z = SIZE::default();
            let _ = GetTextExtentPoint32W(dc, t, &mut z);
            z
        };
        let limit = (max_w * SS as f32) as i32;
        let mut t: Vec<u16> = s.encode_utf16().collect();
        let mut size = measure(&t);
        if size.cx > limit {
            let mut keep = s.chars().count();
            while size.cx > limit && keep > 1 {
                keep -= 1;
                let cut: String = s.chars().take(keep).collect();
                t = format!("{}…", cut.trim_end()).encode_utf16().collect();
                size = measure(&t);
            }
        }
        let w = (size.cx as usize).div_ceil(SS) + 2;
        let h = (size.cy as usize).div_ceil(SS);
        let (bw, bh) = (w * SS, h * SS);
        let mut out = empty;
        if let Some(b) = Bitmap::new(bw, bh) {
            let old = SelectObject(dc, b.handle.into());
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(0x00FF_FFFF));
            let _ = TextOutW(dc, SS as i32, 0, &t);
            let _ = GdiFlush();
            let src = b.pixels();
            let mut mask = vec![0u8; w * h];
            for j in 0..h {
                for i in 0..w {
                    let mut sum = 0;
                    for q in 0..SS {
                        for m in 0..SS {
                            sum += src[(j * SS + q) * bw + i * SS + m] & 255;
                        }
                    }
                    mask[j * w + i] = (sum / (SS * SS) as u32) as u8;
                }
            }
            out = Text { w, h, mask };
            SelectObject(dc, old);
        }
        SelectObject(dc, old_font);
        let _ = DeleteObject(font.into());
        let _ = DeleteDC(dc);
        out
    }
}

/// Belleği doğrudan çizilebilen Windows bit eşlemi.
pub struct Bitmap {
    pub handle: HBITMAP,
    bits: *mut u32,
    len: usize,
}

impl Bitmap {
    pub fn new(w: usize, h: usize) -> Option<Bitmap> {
        unsafe {
            let mut info = BITMAPINFO::default();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let handle = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            if bits.is_null() {
                return None;
            }
            Some(Bitmap { handle, bits: bits as *mut u32, len: w * h })
        }
    }

    pub fn pixels(&self) -> &[u32] {
        unsafe { std::slice::from_raw_parts(self.bits, self.len) }
    }

    pub fn pixels_mut(&mut self) -> &mut [u32] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, self.len) }
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.handle.into());
        }
    }
}
