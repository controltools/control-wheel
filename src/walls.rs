//! Duvar kağıtları sayfası ve yardımcı süreçteki işi.
//!
//! Resimler Wallhaven, Bing ve Picsum'un herkese açık adreslerinden gelir; bu sitelere yalnızca konu
//! adı gider. Değiştirilmeden önceki duvar kağıdı saklanır ve geri konabilir.

use crate::helper::{cover, send, THUMB, WALLS, WALLSET};
use crate::lang::{pick, Two};
use crate::launch::wide;
use crate::net::{bytes, encode, text};
use crate::pen::*;
use crate::store::{data_dir, replace};
use crate::ui::{Live, Ui, BODY_H, BODY_W};
use std::fs;
use std::path::{Path, PathBuf};
use windows::core::{Result, HSTRING, PCWSTR};
use windows::Data::Json::{JsonArray, JsonObject};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;

pub const WALL_ROWS: f32 = 2.0;
const COLS: usize = 4;
const PIC: (f32, f32) = (155.0, 80.0);

/// Bölüm adı ve arama; ilk ikisi kendi kaynağından gelir.
const SECTIONS: [(Two, &str); 8] = [
    (("Bugün", "Today"), ""),
    (("Fotoğraf", "Photo"), ""),
    (("Doğa", "Nature"), "100&q=nature landscape"),
    (("Sakin", "Calm"), "100&q=calm lake"),
    (("Şehir", "City"), "100&q=city night"),
    (("Uzay", "Space"), "100&q=space"),
    (("Anime", "Anime"), "010&q=scenery"),
    (("Sade", "Minimal"), "100&q=minimalism"),
];

#[derive(Default)]
pub struct Walls {
    section: usize,
    page: u32,
    /// Küçük resim, büyük resim, açıklama.
    rows: Vec<[String; 3]>,
    /// Yanıt bekleniyor.
    busy: bool,
    ended: bool,
    failed: bool,
    /// Duvar kağıdı yapılmakta olan resim.
    setting: Option<usize>,
    pub undo: bool,
}

impl Walls {
    pub fn count(&self) -> f32 {
        (self.rows.len() as f32 / COLS as f32).ceil()
    }

    pub fn release(&mut self) {
        *self = Walls { section: self.section, undo: self.undo, ..Default::default() };
    }
}

impl Ui {
    pub fn enter_walls(&mut self) {
        self.walls.undo = dir().join("eski.txt").exists();
        if self.walls.rows.is_empty() && !self.walls.busy {
            self.more_walls();
        }
        self.wall_thumbs();
    }

    fn more_walls(&mut self) {
        let w = &mut self.walls;
        if w.busy || w.ended {
            return;
        }
        w.busy = true;
        w.page += 1;
        let line = format!("duvar {} {} {} {}", w.section, w.page, self.area.right - self.area.left, self.area.bottom - self.area.top);
        self.ask(&line);
    }

    pub fn walls_came(&mut self, text: &str) {
        let mut lines = text.lines();
        let head = lines.next().unwrap_or("");
        let w = &mut self.walls;
        // Bölüm bu arada değiştiyse eski yanıt atılır.
        if head != format!("{} {}", w.section, w.page) {
            return;
        }
        w.busy = false;
        let new: Vec<[String; 3]> = lines.filter_map(|l| <[&str; 3]>::try_from(l.splitn(3, '\t').collect::<Vec<_>>()).ok()).map(|v| v.map(String::from)).collect();
        w.failed = new.is_empty() && w.page == 1;
        // Günün resimleri tek sayfadır.
        w.ended = new.is_empty() || w.section == 0;
        w.rows.extend(new);
        self.wall_thumbs();
    }

    /// Görünen satırların küçük resimleri; sona yaklaşınca sonraki sayfa istenir.
    pub fn wall_thumbs(&mut self) {
        let first = self.scroll_to.max(0.0) as usize * COLS;
        let need = self.walls.rows.iter().skip(first).take(3 * COLS).map(|r| r[0].clone()).collect();
        self.want_thumbs(need, PIC);
        if !self.walls.rows.is_empty() && first + 4 * COLS > self.walls.rows.len() {
            self.more_walls();
        }
    }

    pub fn wall_set(&mut self, text: &str) {
        self.walls.setting = None;
        self.walls.undo = dir().join("eski.txt").exists();
        if text != "1" {
            self.walls.failed = true;
        }
    }

    pub fn draw_walls(&mut self, p: &mut Pen) {
        let w = &self.walls;
        let mut x = 0.0;
        for (i, (name, _)) in SECTIONS.iter().enumerate() {
            let name = pick(*name);
            let cw = p.width(name, 12.0) + 21.0;
            p.chip(name, x, 1.0, cw, 26.0, Act::WallSection(i), w.section == i);
            x += cw + 4.0;
        }
        let day = self.set.daily_wall;
        p.chip(t!("Her gün", "Daily"), BODY_W - 74.0, 1.0, 74.0, 26.0, Act::WallDaily, day);
        if w.undo {
            p.chip(t!("Eskisi", "Undo"), BODY_W - 144.0, 1.0, 64.0, 26.0, Act::WallUndo, false);
        }
        let top = 34.0;
        if w.rows.is_empty() {
            let s = if w.busy { t!("Resimler geliyor…", "Pictures are loading…") } else { t!("Resimlere ulaşılamadı", "Could not reach the pictures") };
            p.center(s, BODY_W / 2.0, 112.0, 13.5, false, MUTE, 1.0, 400.0);
            return;
        }
        let (cw, rh) = (BODY_W / COLS as f32, 86.0);
        let old = p.clip(0.0, top, BODY_W, BODY_H - top);
        let first = self.scroll.floor().max(0.0) as usize * COLS;
        for (i, r) in w.rows.iter().enumerate().skip(first).take(4 * COLS) {
            let (x, y) = ((i % COLS) as f32 * cw + (cw - PIC.0) / 2.0, top + ((i / COLS) as f32 - self.scroll) * rh + 3.0);
            let heat = p.heat(Act::Wall(i));
            if heat > 0.0 {
                p.rect(x - 2.0, y - 2.0, PIC.0 + 4.0, PIC.1 + 4.0, 12.0, accent(), 0.9 * heat);
            }
            self.thumb(p, &r[0], x, y, PIC, 10.0);
            if w.setting == Some(i) {
                p.rect(x, y, PIC.0, PIC.1, 10.0, BLACK, 0.6);
                p.center(t!("İndiriliyor…", "Downloading…"), x + PIC.0 / 2.0, y + PIC.1 / 2.0, 12.0, true, INK, 1.0, 140.0);
            } else if heat > 0.0 && !r[2].is_empty() {
                p.rect(x, y + PIC.1 - 22.0, PIC.0, 22.0, 10.0, BLACK, 0.72 * heat);
                p.center(&r[2], x + PIC.0 / 2.0, y + PIC.1 - 11.5, 10.5, false, INK, heat, PIC.0 - 14.0);
            }
            p.hot(x - 3.0, y - 3.0, PIC.0 + 6.0, PIC.1 + 6.0, Act::Wall(i));
        }
        p.c.clip = old;
    }

    pub fn walls_act(&mut self, a: Act) {
        match a {
            Act::WallSection(i) => {
                self.walls = Walls { section: i, undo: self.walls.undo, ..Default::default() };
                (self.scroll, self.scroll_to) = (0.0, 0.0);
                self.more_walls();
            }
            Act::Wall(i) => {
                let Some(url) = self.walls.rows.get(i).filter(|_| self.walls.setting.is_none()).map(|r| r[1].clone()) else { return };
                self.walls.setting = Some(i);
                self.ask(&format!("duvarkoy {url}"));
            }
            Act::WallUndo => {
                // Eskisi geri gelince ertesi gün yeniden değişmesin.
                self.set.daily_wall = false;
                self.save_settings();
                self.ask("duvargeri");
            }
            Act::WallDaily => {
                self.set.daily_wall ^= true;
                self.set.wall_day = 0;
                self.save_settings();
                self.daily_wall();
            }
            _ => {}
        }
    }

    /// "Her gün" açıksa günde bir kez Bing'in o günkü resmini koyar. İnternet yoksa sonraki saat yeniden denenir.
    pub fn daily_wall(&mut self) {
        let today = crate::time::today();
        if !self.set.daily_wall || self.set.wall_day == today || self.full {
            return;
        }
        if let Ok(exe) = std::env::current_exe() {
            use std::os::windows::process::CommandExt;
            const BELOW_NORMAL: u32 = 0x4000;
            let _ = std::process::Command::new(exe).args(["--duvar", &(self.hwnd.0 as isize).to_string()]).creation_flags(BELOW_NORMAL).spawn();
        }
    }

    pub fn wall_daily_done(&mut self) {
        self.set.wall_day = crate::time::today();
        self.save_settings();
        self.brief(Live { glyph: '\u{E91B}', text: t!("Duvar kağıdı yenilendi", "Wallpaper changed").into(), note: t!("Bugün", "Today").into(), ..Default::default() }, 3000);
    }

    #[cfg(feature = "dev")]
    pub fn sample_walls(&mut self) {
        let row = |i: usize| [format!("https://ornek/{i}"), String::new(), "Örnek manzara (© Örnek)".to_string()];
        self.walls = Walls { rows: (0..12).map(row).collect(), ended: true, undo: true, ..Default::default() };
        for i in 0..7 {
            self.sample_thumb(&format!("https://ornek/{i}"), PIC, i as u8 + 3);
        }
    }
}

// ---- yardımcı süreç ----

fn dir() -> PathBuf {
    data_dir().join("duvar")
}

fn h(s: &str) -> HSTRING {
    HSTRING::from(s)
}

/// Yanıtın ilk satırı bölüm ve sayfa, sonrakiler "küçük\tbüyük\taçıklama".
pub fn list(to: isize, arg: &str) {
    let v: Vec<u32> = arg.split(' ').filter_map(|n| n.parse().ok()).collect();
    let [section, page, w, h] = v[..] else { return };
    let rows = find(section as usize, page, w, h).unwrap_or_default();
    let mut out = format!("{section} {page}\n");
    for r in rows {
        out += &r.map(|s| s.replace(['\t', '\n', '\r'], " ")).join("\t");
        out.push('\n');
    }
    send(to, WALLS, out.as_bytes());
}

fn find(section: usize, page: u32, w: u32, hh: u32) -> Option<Vec<[String; 3]>> {
    let str = |o: &JsonObject, k: &str| o.GetNamedString(&h(k)).ok().map(|s| s.to_string_lossy());
    let objects = |a: JsonArray| (0..a.Size().unwrap_or(0)).filter_map(move |i| a.GetObjectAt(i).ok());
    match section {
        0 => {
            let t = text("https://www.bing.com/HPImageArchive.aspx?format=js&idx=0&n=8&mkt=en-US")?;
            let list = JsonObject::Parse(&h(&t)).ok()?.GetNamedArray(&h("images")).ok()?;
            Some(
                objects(list)
                    .filter_map(|o| {
                        let base = str(&o, "urlbase")?;
                        let at = |s: &str| format!("https://www.bing.com{base}_{s}");
                        Some([at("400x240.jpg"), at(&format!("UHD.jpg&w={w}&h={hh}&rs=1&c=4")), str(&o, "copyright").unwrap_or_default()])
                    })
                    .collect(),
            )
        }
        1 => {
            let t = text(&format!("https://picsum.photos/v2/list?page={page}&limit=24"))?;
            Some(
                objects(JsonArray::Parse(&h(&t)).ok()?)
                    .filter_map(|o| {
                        let id = str(&o, "id")?;
                        let at = |w: u32, h: u32| format!("https://picsum.photos/id/{}/{w}/{h}.jpg", encode(&id));
                        Some([at(320, 180), at(w.min(5000), hh.min(5000)), format!("© {}", str(&o, "author").unwrap_or_default())])
                    })
                    .collect(),
            )
        }
        _ => {
            let (cat, q) = SECTIONS.get(section)?.1.split_once("&q=")?;
            let wide = w as f32 / hh.max(1) as f32;
            let ratio = [("16x9", 16.0 / 9.0), ("16x10", 1.6), ("21x9", 21.0 / 9.0), ("32x9", 32.0 / 9.0), ("4x3", 4.0 / 3.0)]
                .into_iter()
                .min_by(|a, b| (a.1 - wide).abs().total_cmp(&(b.1 - wide).abs()))?
                .0;
            // purity=100: yalnızca herkese uygun resimler.
            let t = text(&format!(
                "https://wallhaven.cc/api/v1/search?q={}&categories={cat}&purity=100&sorting=favorites&atleast={w}x{hh}&ratios={ratio}&page={page}",
                encode(q)
            ))?;
            let list = JsonObject::Parse(&h(&t)).ok()?.GetNamedArray(&h("data")).ok()?;
            Some(
                objects(list)
                    .filter_map(|o| {
                        let small = str(&o.GetNamedObject(&h("thumbs")).ok()?, "small")?;
                        Some([small, str(&o, "path")?, str(&o, "resolution").unwrap_or_default()])
                    })
                    .collect(),
            )
        }
    }
}

/// `arg`: "en boy\tyer\tyer…". Her biri için THUMB: yer, sıfır baytı, en ve boy (u16), resim.
pub fn thumbs(to: isize, arg: &str) {
    let mut v = arg.split('\t');
    let size: Vec<u32> = v.next().unwrap_or("").split(' ').filter_map(|n| n.parse().ok()).collect();
    let [w, h] = size[..] else { return };
    let all: Vec<&str> = v.collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..4.min(all.len()) {
            s.spawn(|| {
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                }
                while let Some(id) = all.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let mut out = id.as_bytes().to_vec();
                    out.push(0);
                    if let Some(px) = thumb(id, w, h) {
                        out.extend((w as u16).to_le_bytes());
                        out.extend((h as u16).to_le_bytes());
                        out.extend(px);
                    }
                    send(to, THUMB, &out);
                }
            });
        }
    });
}

fn thumb(id: &str, w: u32, h: u32) -> Option<Vec<u8>> {
    if id.starts_with("https://") {
        let raw = bytes(id, 4 << 20)?;
        return unsafe { cover(Some(&raw), "", w, h).ok() };
    }
    // Buluttaki dosyayı küçük resim için indirtmeyelim.
    use std::os::windows::fs::MetadataExt;
    const RECALL: u32 = 0x0040_0000;
    if fs::metadata(id).ok()?.file_attributes() & RECALL != 0 {
        return None;
    }
    unsafe { cover(None, id, w, h).ok() }
}

fn desktop() -> Result<IDesktopWallpaper> {
    unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) }
}

fn place(path: &str, fit: DESKTOP_WALLPAPER_POSITION) -> Result<()> {
    unsafe {
        let d = desktop()?;
        d.SetWallpaper(PCWSTR::null(), PCWSTR(wide(path).as_ptr()))?;
        d.SetPosition(fit)
    }
}

/// İlk değişiklikten önce kullanıcının kendi duvar kağıdını saklar.
fn remember() -> Result<()> {
    let note = dir().join("eski.txt");
    if note.exists() {
        return Ok(());
    }
    let (path, fit) = unsafe {
        let d = desktop()?;
        let p = d.GetWallpaper(PCWSTR::null())?;
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        (s, d.GetPosition()?.0)
    };
    // Windows'un kendi kopyası bir sonraki değişiklikte ezilir; o yüzden dosyanın kendisi alınır.
    if !path.is_empty() {
        fs::copy(&path, dir().join("eski.resim"))?;
    }
    replace(note, &format!("{path}\t{fit}"));
    Ok(())
}

/// Resmi indirip duvar kağıdı yapar.
fn put(url: &str) -> Result<()> {
    let raw = bytes(url, 40 << 20).ok_or(windows::core::Error::from(E_FAIL))?;
    fs::create_dir_all(dir())?;
    remember()?;
    let ext = if raw.starts_with(b"\x89PNG") { "png" } else { "jpg" };
    let path = dir().join(format!("resim-{}.{ext}", crate::time::now()));
    fs::write(&path, raw)?;
    place(&path.display().to_string(), DWPOS_FILL)?;
    tidy(&path);
    Ok(())
}

/// Önceki indirilenleri siler; yalnızca buranın yazdığı `resim-` dosyaları.
fn tidy(keep: &Path) {
    for f in fs::read_dir(dir()).into_iter().flatten().flatten() {
        if f.file_name().to_string_lossy().starts_with("resim-") && f.path() != keep {
            let _ = fs::remove_file(f.path());
        }
    }
}

fn back() -> Result<()> {
    let note = dir().join("eski.txt");
    let text = fs::read_to_string(&note)?;
    let (path, fit) = text.trim_end().rsplit_once('\t').unwrap_or((&text, ""));
    let fit = DESKTOP_WALLPAPER_POSITION(fit.parse().unwrap_or(DWPOS_FILL.0));
    let own = path.contains("TranscodedWallpaper") || (!path.is_empty() && !Path::new(path).exists());
    if own {
        // Kopya, sonraki değişiklikte silinmesin diye adını değiştirerek kullanılır.
        let copy = dir().join("kendi-resmin.jpg");
        fs::copy(dir().join("eski.resim"), &copy)?;
        place(&copy.display().to_string(), fit)?;
    } else {
        place(path, fit)?;
    }
    fs::remove_file(note)?;
    let _ = fs::remove_file(dir().join("eski.resim"));
    tidy(Path::new(""));
    Ok(())
}

pub fn set(to: isize, url: &str) {
    send(to, WALLSET, if put(url).is_ok() { b"1" } else { b"0" });
}

pub fn restore(to: isize) {
    send(to, WALLSET, if back().is_ok() { b"1" } else { b"0" });
}

/// `--duvar <pencere>`: günün resmini koyar.
pub fn daily(to: isize) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    if find(0, 1, 3840, 2160).and_then(|r| put(&r.first()?[1]).ok()).is_some() {
        send(to, WALLSET, b"gun");
    }
}
