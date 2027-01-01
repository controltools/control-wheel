//! Pano geçmişi: kopyalanan yazılar, resimler ve dosyalar.
//!
//! Yazılar yalnızca bellekte durur. Resimler veri klasöründeki `pano` içine yazılır ve çıkışta silinir.
//! Yalnızca sabitlenenler kalıcıdır.

use crate::convert;
use crate::dnd::{read_clipboard, write_clipboard, write_files, Copied, OWN_MARK};
use crate::helper::{send, CLIPPED};
use crate::launch::wide;
use crate::pages::{ago, file_name};
use crate::pen::*;
use crate::store::{data_dir, fold, replace};
use crate::time::now;
use crate::ui::{Live, Page, Ui, BODY_H, BODY_W, T_CLIP, T_PASTE};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::{CF_DIB, CF_DIBV5};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{SHCreateMemStream, SHCreateStreamOnFileEx};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CLIP_ROWS: f32 = 5.0;
const MAX_CLIPS: usize = 200;
const MAX_IMAGES: usize = 20;

#[derive(Clone, PartialEq)]
pub enum Body {
    Text(String),
    /// Kayıtlı PNG, en ve boy.
    Image(String, u32, u32),
    Files(Vec<String>),
}

pub struct Clip {
    body: Body,
    at: i64,
    pin: bool,
}

#[derive(Default)]
pub struct Clips {
    /// En yeni başta.
    list: Vec<Clip>,
    /// Ekranda gösterilenlerin sırası: önce sabitlenenler, arama varsa yalnızca uyanlar.
    shown: Vec<usize>,
    pub tries: u32,
    /// Oyun sırasında kopyalanan resim, oyundan çıkınca kaydedilir.
    late: bool,
}

fn dir() -> PathBuf {
    data_dir().join("pano")
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "\\r").replace('\t', "\\t")
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match c {
            '\\' => match it.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some(o) => out.push(o),
                None => {}
            },
            _ => out.push(c),
        }
    }
    out
}

impl Clip {
    fn line(&self) -> String {
        match &self.body {
            Body::Text(s) => format!("yazi\t{}\t{}\r\n", self.at, escape(s)),
            Body::Image(p, w, h) => format!("resim\t{}\t{w}\t{h}\t{p}\r\n", self.at),
            Body::Files(f) => format!("dosya\t{}\t{}\r\n", self.at, f.join("|")),
        }
    }

    fn parse(l: &str) -> Option<Clip> {
        let (tag, rest) = l.split_once('\t')?;
        let (at, val) = rest.split_once('\t')?;
        let body = match tag {
            "yazi" => Body::Text(unescape(val)),
            "resim" => {
                let v: Vec<&str> = val.splitn(3, '\t').collect();
                Body::Image(v.get(2)?.to_string(), v[0].parse().ok()?, v[1].parse().ok()?)
            }
            "dosya" => Body::Files(val.split('|').map(String::from).collect()),
            _ => return None,
        };
        Some(Clip { body, at: at.parse().ok()?, pin: true })
    }

    /// Aranan ve satırda görünen yazı.
    fn label(&self) -> String {
        match &self.body {
            // Uzun yazının yalnızca başına bakılır; tamamını ölçmek boşa iş olur.
            Body::Text(s) => s.chars().take(400).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" "),
            Body::Image(_, w, h) => tf!("Resim  {w} × {h}", "Image  {w} × {h}"),
            Body::Files(f) if f.len() == 1 => file_name(&f[0]).into(),
            Body::Files(f) => tf!("{} dosya: {}", "{} files: {}", f.len(), f.iter().map(|p| file_name(p)).collect::<Vec<_>>().join(", ")),
        }
    }
}

impl Clips {
    pub fn load() -> Clips {
        let text = fs::read_to_string(data_dir().join("pano.txt")).unwrap_or_default();
        let mut c = Clips { list: text.lines().filter_map(Clip::parse).collect(), ..Default::default() };
        c.list.retain(|c| !matches!(&c.body, Body::Image(p, ..) if !std::path::Path::new(p).exists()));
        c.sweep();
        c
    }

    fn save(&self) {
        let text: String = self.list.iter().filter(|c| c.pin).map(Clip::line).collect();
        let path = data_dir().join("pano.txt");
        if !text.is_empty() || path.exists() {
            replace(path, &text);
        }
    }

    /// Listede olmayan kayıtlı resimleri siler; yalnızca buranın yazdığı dosyalara dokunur.
    fn sweep(&self) {
        for f in fs::read_dir(dir()).into_iter().flatten().flatten() {
            let path = f.path().display().to_string();
            let ours = f.file_name().to_string_lossy().starts_with("kopya-");
            if ours && !self.list.iter().any(|c| matches!(&c.body, Body::Image(p, ..) if *p == path)) {
                let _ = fs::remove_file(f.path());
            }
        }
    }

    /// Çıkışta sabitlenmeyen her şey gider.
    pub fn quit(&mut self) {
        self.list.retain(|c| c.pin);
        self.sweep();
    }

    pub fn forget(&mut self) {
        self.quit();
        self.shown = Vec::new();
    }

    fn add(&mut self, body: Body) {
        // Aynı şey yeniden kopyalanınca başa taşınır, sabitliği korunur.
        let pin = self.list.iter().position(|c| c.body == body).map(|i| self.list.remove(i).pin).unwrap_or(false);
        self.list.insert(0, Clip { body, at: now(), pin });
        let mut images = 0;
        let mut plain = 0;
        self.list.retain(|c| {
            images += (!c.pin && matches!(c.body, Body::Image(..))) as usize;
            plain += !c.pin as usize;
            c.pin || (plain <= MAX_CLIPS && !(images > MAX_IMAGES && matches!(c.body, Body::Image(..))))
        });
        self.sweep();
        if pin {
            self.save();
        }
    }

    /// Kopyalananlar içindeki en yeni web adresi.
    pub fn last_link(&self) -> Option<String> {
        self.list.iter().find_map(|c| match &c.body {
            Body::Text(s) if s.len() < 2000 => crate::kit::link_of(s),
            _ => None,
        })
    }

    pub fn count(&self) -> f32 {
        self.shown.len() as f32
    }

    fn arrange(&mut self, query: &str) {
        let q = fold(query.trim());
        let hit = |c: &Clip| q.is_empty() || fold(&c.label()).contains(&q);
        let pick = |pin: bool| self.list.iter().enumerate().filter(move |(_, c)| c.pin == pin).filter(|(_, c)| hit(c)).map(|(i, _)| i).collect::<Vec<_>>();
        self.shown = [pick(true), pick(false)].concat();
    }
}

impl Ui {
    pub fn clip_changed(&mut self, hwnd: HWND) {
        self.timer(T_CLIP, 0);
        if !self.set.clips {
            return;
        }
        match read_clipboard(hwnd) {
            Copied::Text(s) => self.clips.add(Body::Text(s)),
            Copied::Files(f) => self.clips.add(Body::Files(f)),
            // Resmi sıkıştırmak oyun sırasında yapılmaz.
            Copied::Image if self.full => self.clips.late = true,
            Copied::Image => {
                let _ = fs::create_dir_all(dir());
                let to = dir().join(format!("kopya-{}.png", crate::helper::clock_ms()));
                if let Ok(exe) = std::env::current_exe() {
                    let _ = Command::new(exe).args(["--pano", &(self.hwnd.0 as isize).to_string()]).arg(to).spawn();
                }
            }
            Copied::Busy if self.clips.tries > 0 => {
                self.clips.tries -= 1;
                self.timer(T_CLIP, 60);
            }
            _ => {}
        }
        self.clips_show();
        if self.open && self.page == Page::Kit {
            self.find_link();
            self.wake();
        }
    }

    pub fn clip_late(&mut self) {
        if std::mem::take(&mut self.clips.late) {
            self.clip_changed(self.hwnd);
        }
    }

    /// Kaydedilen resim: yol, en, boy.
    pub fn clip_saved(&mut self, text: &str) {
        let v: Vec<&str> = text.split('\t').collect();
        if let [path, w, h] = v[..] {
            self.clips.add(Body::Image(path.into(), w.parse().unwrap_or(0), h.parse().unwrap_or(0)));
            self.clips_show();
        }
    }

    pub fn clips_show(&mut self) {
        if self.open && self.page == Page::Clips {
            let q = self.line.text.clone();
            self.clips.arrange(&q);
            self.scroll_to = self.scroll_to.clamp(0.0, (self.clips.count() - CLIP_ROWS).max(0.0));
            self.clip_pictures();
            self.wake();
        }
    }

    pub fn clip_pictures(&mut self) {
        let first = self.scroll_to.max(0.0) as usize;
        let (mut thumbs, mut icons) = (Vec::new(), Vec::new());
        for i in self.clips.shown.iter().skip(first).take(CLIP_ROWS as usize + 2) {
            match &self.clips.list[*i].body {
                Body::Image(p, ..) => thumbs.push(p.clone()),
                Body::Files(f) => icons.push(f[0].clone()),
                Body::Text(_) => {}
            }
        }
        self.want_thumbs(thumbs, THUMB);
        self.want_icons(icons);
    }

    /// Sürüklenecek dosyalar.
    pub fn clip_pick(&self, i: usize) -> Vec<String> {
        match self.clips.list.get(i).map(|c| &c.body) {
            Some(Body::Image(p, ..)) => vec![p.clone()],
            Some(Body::Files(f)) => f.clone(),
            _ => Vec::new(),
        }
    }

    pub fn draw_clips(&mut self, p: &mut Pen) {
        let c = &self.clips;
        if c.list.is_empty() {
            p.glyph('\u{E77F}', BODY_W / 2.0, 74.0, 34.0, MUTE, 0.6);
            let s = if self.set.clips { t!("Kopyaladığın yazı, resim ve dosyalar burada durur", "Text, images and files you copy are kept here") } else { t!("Kopyaladıklarını hatırlama kapalı", "Clipboard history is off") };
            p.center(s, BODY_W / 2.0, 118.0, 14.0, false, MUTE, 1.0, 500.0);
            return;
        }
        p.field(&self.line, t!("Panoda ara", "Search clipboard"), 0.0, 0.0, 300.0, 28.0, Act::Line, self.focused);
        p.chip(t!("Temizle", "Clear"), BODY_W - 74.0, 1.0, 74.0, 26.0, Act::ClipClear, false);
        if c.shown.is_empty() {
            p.center(t!("Sonuç yok", "No results"), BODY_W / 2.0, 118.0, 14.0, false, MUTE, 1.0, 400.0);
        }
        let (rh, top) = (34.0, 34.0);
        let old = p.clip(0.0, top, BODY_W, BODY_H - top);
        let first = self.scroll.floor().max(0.0) as usize;
        for (row, i) in c.shown.iter().enumerate().skip(first).take(CLIP_ROWS as usize + 1) {
            let (i, clip) = (*i, &c.list[*i]);
            let y = top + (row as f32 - self.scroll) * rh;
            let cy = y + rh / 2.0;
            let heat = p.heat(Act::Clip(i)).max(p.heat(Act::ClipPin(i))).max(p.heat(Act::ClipDrop(i)));
            p.rect(0.0, y + 1.5, BODY_W, rh - 3.0, 10.0, WHITE, 0.06 + 0.1 * heat);
            p.hot(0.0, y, BODY_W, rh, Act::Clip(i));
            let x = match &clip.body {
                Body::Text(_) => 14.0,
                Body::Image(path, ..) => {
                    self.thumb(p, path, 8.0, cy - THUMB.1 / 2.0, THUMB, 5.0);
                    8.0 + THUMB.0 + 12.0
                }
                Body::Files(f) => {
                    self.file_icon(p, &f[0], 12.0, cy - 10.0, 20.0);
                    42.0
                }
            };
            let label: String = clip.label().chars().take(110).collect();
            p.text(&label, x, cy - 0.5, 12.5, INK, BODY_W - 86.0 - x);
            if heat > 0.0 {
                for (act, g, cx, on) in [(Act::ClipPin(i), if clip.pin { '\u{E77A}' } else { '\u{E718}' }, BODY_W - 46.0, clip.pin), (Act::ClipDrop(i), '\u{E711}', BODY_W - 20.0, false)] {
                    p.glyph(g, cx, cy, if g == '\u{E711}' { 10.0 } else { 13.0 }, if on { accent() } else { INK }, heat * (0.6 + 0.4 * p.heat(act)));
                    p.hot(cx - 13.0, y, 26.0, rh, act);
                }
            } else if clip.pin {
                p.glyph('\u{E718}', BODY_W - 22.0, cy, 12.0, accent(), 1.0);
            } else {
                p.right(&ago(now() - clip.at), BODY_W - 14.0, cy - 0.5, 11.5, MUTE, 60.0);
            }
        }
        p.c.clip = old;
    }

    pub fn clips_act(&mut self, a: Act) {
        match a {
            Act::Clip(i) => {
                let Some(body) = self.clips.list.get(i).map(|c| c.body.clone()) else { return };
                let (ok, wait) = match &body {
                    Body::Text(s) => (write_clipboard(self.hwnd, s), 120),
                    Body::Files(f) => (write_files(self.hwnd, f), 120),
                    Body::Image(path, ..) => (
                        std::env::current_exe().and_then(|e| Command::new(e).args(["--panoya", path]).spawn()).is_ok(),
                        500,
                    ),
                };
                if ok {
                    let paste = self.set.paste;
                    let live = Live { glyph: '\u{E8C8}', text: t!("Yeniden kopyalandı", "Copied again").into(), note: if paste { t!("Yapıştırılıyor", "Pasting") } else { "Ctrl + V" }.into(), ..Default::default() };
                    self.show_live(live, 1500);
                    if paste {
                        self.timer(T_PASTE, wait);
                    }
                }
            }
            Act::ClipPin(i) => {
                if let Some(c) = self.clips.list.get_mut(i) {
                    c.pin ^= true;
                }
                self.clips.save();
            }
            Act::ClipDrop(i) if i < self.clips.list.len() => {
                self.clips.list.remove(i);
                self.clips.sweep();
                self.clips.save();
            }
            Act::ClipClear => {
                self.clips.quit();
                self.scroll_to = 0.0;
            }
            _ => {}
        }
        self.clips_show();
    }

    /// Öndeki programa Ctrl + V gönderir.
    pub fn paste(&mut self) {
        self.timer(T_PASTE, 0);
        unsafe {
            if GetForegroundWindow() == self.hwnd {
                return;
            }
            let key = |vk: VIRTUAL_KEY, up: bool| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, ..Default::default() } },
            };
            let all = [key(VK_CONTROL, false), key(VK_V, false), key(VK_V, true), key(VK_CONTROL, true)];
            SendInput(&all, std::mem::size_of::<INPUT>() as i32);
        }
    }

    #[cfg(feature = "dev")]
    pub fn sample_clips(&mut self) {
        let clip = |body, ago, pin| Clip { body, at: now() - ago, pin };
        let img = "C:\\Resimler\\kopya.png".to_string();
        self.sample_thumb(&img, THUMB, 6);
        self.clips.list = vec![
            clip(Body::Text("Kopyalanmış örnek yazı — https://ornek.com/sayfa/1".into()), 5, false),
            clip(Body::Image(img, 1920, 1080), 130, false),
            clip(Body::Files(vec!["C:\\Belgeler\\Rapor.docx".into(), "C:\\Belgeler\\Bütçe 2026.xlsx".into()]), 700, false),
            clip(Body::Text("Sık kullanılan adres metni".into()), 90_000, true),
            clip(Body::Text("fn main() {\n    println!(\"merhaba\");\n}".into()), 4000, false),
            clip(Body::Text("Altıncı satır".into()), 9000, false),
        ];
        self.clips.arrange("");
    }
}

const THUMB: (f32, f32) = (46.0, 26.0);

// ---- kısa ömürlü süreçler ----

unsafe fn grab(format: u32) -> Option<Vec<u8>> {
    let g = HGLOBAL(GetClipboardData(format).ok()?.0);
    let p = GlobalLock(g) as *const u8;
    let n = GlobalSize(g);
    // 200 MB'tan büyük resim alınmaz.
    let out = (!p.is_null() && n < 200 << 20).then(|| std::slice::from_raw_parts(p, n).to_vec());
    let _ = GlobalUnlock(g);
    out
}

/// Bellekteki DIB'in önüne dosya başlığı koyup BMP yapar.
fn bmp(dib: &[u8]) -> Option<Vec<u8>> {
    let u32at = |i: usize| Some(u32::from_le_bytes(dib.get(i..i + 4)?.try_into().ok()?));
    let head = u32at(0)?;
    let bits = u16::from_le_bytes(dib.get(14..16)?.try_into().ok()?) as u32;
    let (packing, used) = (u32at(16)?, u32at(32)?);
    let masks = if head == 40 && packing == 3 { 12 } else { 0 };
    let palette = if used > 0 { used } else if bits <= 8 { 1 << bits } else { 0 } * 4;
    let mut out = b"BM".to_vec();
    out.extend((dib.len() as u32 + 14).to_le_bytes());
    out.extend([0; 4]);
    out.extend((14 + head + masks + palette).to_le_bytes());
    out.extend_from_slice(dib);
    Some(out)
}

/// `--pano <pencere> <dosya>`: panodaki resmi PNG olarak kaydeder.
pub fn keep(to: isize, path: &str) {
    let go = || -> Option<(u32, u32)> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let png = RegisterClipboardFormatW(w!("PNG"));
            (0..12).find(|_| OpenClipboard(None).is_ok() || { std::thread::sleep(std::time::Duration::from_millis(40)); false })?;
            let raw = grab(png).filter(|b| b.starts_with(b"\x89PNG")).or_else(|| grab(CF_DIB.0 as u32).or_else(|| grab(CF_DIBV5.0 as u32)).and_then(|d| bmp(&d)));
            let _ = CloseClipboard();
            convert::save_png(&raw?, path).ok()
        }
    };
    match go() {
        Some((w, h)) => send(to, CLIPPED, format!("{path}\t{w}\t{h}").as_bytes()),
        None => {
            let _ = fs::remove_file(path);
        }
    }
}

/// `--panoya <dosya>`: kayıtlı resmi yeniden panoya koyar.
pub fn put_back(path: &str) {
    let go = || -> Result<()> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let raw = fs::read(path)?;
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let s = SHCreateMemStream(Some(&raw)).ok_or(windows::core::Error::from(E_FAIL))?;
            let frame = wic.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
            let conv = wic.CreateFormatConverter()?;
            conv.Initialize(&frame, &GUID_WICPixelFormat32bppBGR, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
            let turn = wic.CreateBitmapFlipRotator()?;
            // DIB'in satırları alttan başlar.
            turn.Initialize(&wic.CreateBitmapFromSource(&conv, WICBitmapCacheOnLoad)?, WICBitmapTransformFlipVertical)?;
            let (mut w, mut h) = (0, 0);
            turn.GetSize(&mut w, &mut h)?;
            let mut dib = Vec::with_capacity((w * h * 4) as usize + 40);
            for v in [40, w, h, 1 | 32 << 16, 0, w * h * 4, 0, 0, 0, 0] {
                dib.extend(v.to_le_bytes());
            }
            dib.resize(40 + (w * h * 4) as usize, 0);
            turn.CopyPixels(std::ptr::null(), w * 4, &mut dib[40..])?;
            let own = CreateWindowExW(Default::default(), w!("STATIC"), None, Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None)?;
            for _ in 0..12 {
                if OpenClipboard(Some(own)).is_ok() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(40));
            }
            EmptyClipboard()?;
            for (format, data) in [(CF_DIB.0 as u32, &dib[..]), (RegisterClipboardFormatW(w!("PNG")), &raw[..]), (RegisterClipboardFormatW(OWN_MARK), &[1u8][..])] {
                crate::dnd::give(format, data);
            }
            CloseClipboard()
        }
    };
    let _ = go();
}

/// Resim baytlarını PNG dosyasına yazar.
pub unsafe fn stream_to(path: &str) -> Result<IStream> {
    let w = wide(path);
    SHCreateStreamOnFileEx(PCWSTR(w.as_ptr()), (STGM_WRITE | STGM_CREATE | STGM_SHARE_EXCLUSIVE).0, 0x80, true, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sabitlenen_satirlar_yazilip_okununca_ayni_kalir() {
        for body in [
            Body::Text("a\tb\\n\r\nüç".into()),
            Body::Image("C:\\x y\\kopya-1.png".into(), 10, 20),
            Body::Files(vec!["C:\\a.txt".into(), "D:\\b c.txt".into()]),
        ] {
            let c = Clip { body: body.clone(), at: 77, pin: true };
            let back = Clip::parse(c.line().trim_end_matches(['\r', '\n'])).unwrap();
            assert!(back.body == body && back.at == 77 && back.pin);
        }
    }

    #[test]
    fn sabitlenen_ustte_durur_ve_silinmez() {
        std::env::set_var("CONTROL_WHEEL_DATA", std::env::temp_dir().join(format!("cw-pano-{}", std::process::id())));
        let mut c = Clips::default();
        c.add(Body::Text("Ilk".into()));
        c.list[0].pin = true;
        for i in 0..MAX_CLIPS + 5 {
            c.add(Body::Text(format!("yazı {i}")));
        }
        assert_eq!(c.list.len(), MAX_CLIPS + 1);
        c.arrange("");
        assert!(c.list[c.shown[0]].body == Body::Text("Ilk".into()));
        c.arrange("YAZI 204");
        assert_eq!(c.shown.len(), 1);
        // Yeniden kopyalanan sabitliğini korur.
        c.add(Body::Text("Ilk".into()));
        assert!(c.list[0].pin);
        c.quit();
        assert_eq!(c.list.len(), 1);
        let _ = fs::remove_dir_all(std::env::var("CONTROL_WHEEL_DATA").unwrap());
        std::env::remove_var("CONTROL_WHEEL_DATA");
    }

    #[test]
    fn dib_basligi() {
        let mut dib = vec![0u8; 40 + 16];
        dib[0] = 40;
        dib[14] = 32;
        let b = bmp(&dib).unwrap();
        assert_eq!((&b[..2], b[10], b.len()), (&b"BM"[..], 54, 70));
    }
}
