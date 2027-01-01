//! Araçlar sayfası: dosya dönüştürme ve son ekran görüntüleri.

use crate::convert::{formats, kind, Kind};
use crate::helper::Helper;
use crate::pages::file_name;
use crate::pen::*;
use crate::ui::{Live, Page, Ui, BODY_H, BODY_W};
use std::path::Path;
use std::time::{Duration, Instant};

pub const SHOT_ROWS: f32 = 2.0;
const SHOT_COLS: usize = 3;
const MAX_FILES: usize = 60;

#[derive(Default)]
pub struct Tools {
    files: Vec<String>,
    /// Süren iş: kaçıncı dosya, kaç dosya, yüzde.
    run: Option<(u32, u32, u32)>,
    job: Option<Helper>,
    /// Son iş: çevrilen, istenen, son dosya.
    done: Option<(u32, u32, String)>,
    /// Sayfadan ayrılınca bir süre daha sürüklenen dosya buraya gelsin.
    until: Option<Instant>,
    shots: Option<Vec<String>>,
}

impl Tools {
    fn kind(&self) -> Option<Kind> {
        self.files.first().and_then(|f| kind(f))
    }

    /// Ekran görüntüleri kapanınca bırakılır; süren dönüştürme ve seçilen dosyalar durur.
    pub fn release(&mut self) {
        self.shots = None;
    }

    pub fn wants_drop(&self) -> bool {
        self.until.is_some_and(|t| t > Instant::now())
    }
}

/// Küçük resmin sayfadaki ölçüsü.
const SHOT: (f32, f32) = (99.0, 70.0);

impl Ui {
    pub fn enter_tools(&mut self) {
        self.tools.until = Some(Instant::now() + Duration::from_secs(120));
        self.ask("ekranlar");
        let files = self.tools.files.clone();
        self.want_icons(files);
    }

    /// Dönüştürülecek dosyaları alır; ilk dosyanın türünde olmayanlar bırakılır.
    pub fn tools_take(&mut self, files: Vec<String>) {
        if self.tools.run.is_some() {
            return;
        }
        let Some(k) = files.iter().find_map(|f| kind(f)) else { return };
        self.tools.files = files.into_iter().filter(|f| kind(f) == Some(k)).take(MAX_FILES).collect();
        self.tools.done = None;
        self.want_icons(self.tools.files.iter().take(3).cloned().collect());
    }

    pub fn shots_came(&mut self, text: &str) {
        self.tools.shots = Some(text.lines().map(String::from).collect());
        self.shot_thumbs();
    }

    pub fn shot_thumbs(&mut self) {
        let first = self.scroll_to.max(0.0) as usize * SHOT_COLS;
        let need = self.tools.shots.iter().flatten().skip(first).take(4 * SHOT_COLS).cloned().collect();
        self.want_thumbs(need, SHOT);
    }

    pub fn shot_rows(&self) -> f32 {
        (self.tools.shots.as_ref().map_or(0, Vec::len) as f32 / SHOT_COLS as f32).ceil()
    }

    pub fn shot_pick(&self, i: usize) -> Vec<String> {
        self.tools.shots.as_ref().and_then(|s| s.get(i)).cloned().into_iter().collect()
    }

    pub fn converted(&mut self, text: &str) {
        let v: Vec<&str> = text.splitn(4, '\t').collect();
        let num = |i: usize| v.get(i).and_then(|n| n.parse().ok()).unwrap_or(0);
        match v[0] {
            "suruyor" if self.tools.job.is_some() => self.tools.run = Some((num(1), num(2), num(3))),
            "bitti" => {
                let (ok, all) = (num(1), num(2));
                self.tools.run = None;
                self.tools.job = None;
                self.tools.files.clear();
                self.tools.done = Some((ok, all, v.get(3).unwrap_or(&"").to_string()));
                // Sayfaya bakılmıyorsa kapalı adada haber verilir.
                if !self.open {
                    let text = if ok > 0 { t!("Dönüştürme bitti", "Conversion finished") } else { t!("Dönüştürülemedi", "Could not convert") };
                    self.brief(Live { glyph: '\u{E8AB}', text: text.into(), note: format!("{ok}/{all}"), ..Default::default() }, 4000);
                }
            }
            _ => {}
        }
    }

    pub fn draw_tools(&mut self, p: &mut Pen) {
        self.draw_convert(p);
        self.draw_shots(p);
    }

    fn draw_convert(&self, p: &mut Pen) {
        let (w, t) = (316.0, &self.tools);
        p.card(0.0, 0.0, w, BODY_H, None);
        p.bold(t!("Dönüştür", "Convert"), 16.0, 21.0, 13.5, INK, 150.0);
        let mid = w / 2.0;
        if let Some((i, n, pct)) = t.run {
            let name = t.files.get(i.max(1) as usize - 1).map_or("", |f| file_name(f));
            p.center(name, mid, 74.0, 13.0, true, INK, 1.0, w - 40.0);
            p.rect(24.0, 96.0, w - 48.0, 6.0, 3.0, WHITE, 0.16);
            p.rect(24.0, 96.0, ((w - 48.0) * pct as f32 / 100.0).max(6.0), 6.0, 3.0, accent(), 1.0);
            p.text(&if n > 1 { tf!("{i} / {n} dosya", "{i} / {n} files") } else { t!("Çevriliyor…", "Converting…").into() }, 24.0, 117.0, 11.5, MUTE, 140.0);
            p.right(&crate::lang::pct(pct), w - 24.0, 117.0, 11.5, MUTE, 60.0);
            p.chip(t!("Durdur", "Stop"), mid - 45.0, 150.0, 90.0, 30.0, Act::ConvertStop, false);
        } else if let Some((ok, all, _)) = &t.done {
            let good = *ok > 0;
            p.glyph(if good { '\u{E73E}' } else { '\u{E783}' }, mid, 66.0, 26.0, if good { accent() } else { ORANGE }, 1.0);
            let s = match (ok, all) {
                (0, _) => t!("Dönüştürülemedi", "Could not convert").to_string(),
                (1, 1) => t!("Hazır", "Ready").into(),
                (a, b) if a == b => tf!("{a} dosya hazır", "{a} files ready"),
                (a, b) => tf!("{b} dosyadan {a} tanesi hazır", "{a} of {b} files ready"),
            };
            p.center(&s, mid, 98.0, 14.0, true, INK, 1.0, w - 40.0);
            let note = if good { t!("Asıl dosyanın yanına kaydedildi", "Saved next to the original") } else { t!("Windows bu dosyayı okuyamadı", "Windows could not read this file") };
            p.center(note, mid, 119.0, 12.0, false, MUTE, 1.0, w - 40.0);
            if good {
                p.chip(t!("Klasörde göster", "Show in folder"), mid - 122.0, 150.0, 124.0, 30.0, Act::ConvertShow, true);
                p.chip(t!("Yeni dosya", "New file"), mid + 10.0, 150.0, 104.0, 30.0, Act::ConvertClear, false);
            } else {
                p.chip(t!("Yeni dosya", "New file"), mid - 52.0, 150.0, 104.0, 30.0, Act::ConvertClear, false);
            }
        } else if let Some(k) = t.kind() {
            p.chip(t!("Vazgeç", "Cancel"), w - 82.0, 8.0, 70.0, 26.0, Act::ConvertClear, false);
            let n = t.files.len();
            let shown = if n > 3 { 2 } else { n };
            for (i, f) in t.files.iter().take(shown).enumerate() {
                let y = 55.0 + i as f32 * 27.0;
                self.file_icon(p, f, 16.0, y - 10.0, 20.0);
                p.text(file_name(f), 44.0, y, 12.5, INK, w - 60.0);
            }
            if n > shown {
                p.text(&tf!("ve {} dosya daha", "and {} more files", n - shown), 44.0, 109.0, 12.0, MUTE, 200.0);
            }
            p.text(if k == Kind::Image && n > 1 { t!("Neye çevrilsin? PDF seçilirse hepsi tek belge olur.", "Convert to? PDF puts them all in one document.") } else { t!("Neye çevrilsin?", "Convert to?") }, 16.0, 140.0, 11.5, MUTE, w - 28.0);
            let list = formats(k);
            let cw = (w - 32.0 - 6.0 * (list.len() - 1) as f32) / list.len() as f32;
            for (i, (name, _)) in list.iter().enumerate() {
                p.chip(name, 16.0 + i as f32 * (cw + 6.0), 158.0, cw, 32.0, Act::Convert(i), false);
            }
        } else {
            p.glyph('\u{E8AB}', mid, 76.0, 28.0, MUTE, 0.8);
            p.center(t!("Dosyayı buraya sürükle", "Drag a file here"), mid, 110.0, 13.5, true, INK, 1.0, w - 30.0);
            p.center(t!("Fotoğraf, video, ses ya da PDF", "Photo, video, audio or PDF"), mid, 131.0, 12.0, false, MUTE, 1.0, w - 30.0);
            if self.set.shelf.iter().any(|f| kind(f).is_some()) {
                p.chip(t!("Raftakileri al", "Take from shelf"), mid - 60.0, 154.0, 120.0, 30.0, Act::ConvertShelf, false);
            }
        }
    }

    fn draw_shots(&self, p: &mut Pen) {
        let (x0, w) = (328.0, BODY_W - 328.0);
        p.bold(t!("Ekran görüntüleri", "Screenshots"), x0 + 4.0, 14.0, 13.5, INK, 150.0);
        p.chip(t!("Yeni al", "New"), BODY_W - 150.0, 1.0, 72.0, 26.0, Act::ShotNew, false);
        p.chip(t!("Klasör", "Folder"), BODY_W - 72.0, 1.0, 72.0, 26.0, Act::ShotFolder, false);
        let shots = self.tools.shots.as_deref().unwrap_or_default();
        if shots.is_empty() {
            let s = if self.tools.shots.is_some() { t!("Henüz ekran görüntüsü yok", "No screenshots yet") } else { t!("Aranıyor…", "Searching…") };
            p.center(s, x0 + w / 2.0, 110.0, 13.0, false, MUTE, 1.0, w);
            return;
        }
        let (cw, rh, top) = (w / SHOT_COLS as f32, 86.0, 34.0);
        let old = p.clip(x0, top, w, BODY_H - top);
        let first = self.scroll.floor().max(0.0) as usize * SHOT_COLS;
        for (i, f) in shots.iter().enumerate().skip(first).take(4 * SHOT_COLS) {
            let (x, y) = (x0 + (i % SHOT_COLS) as f32 * cw + (cw - SHOT.0) / 2.0, top + ((i / SHOT_COLS) as f32 - self.scroll) * rh + 3.0);
            let heat = p.heat(Act::Shot(i));
            if heat > 0.0 {
                p.rect(x - 2.0, y - 2.0, SHOT.0 + 4.0, SHOT.1 + 4.0, 11.0, accent(), 0.9 * heat);
            }
            self.thumb(p, f, x, y, SHOT, 9.0);
            p.hot(x - 3.0, y - 3.0, SHOT.0 + 6.0, SHOT.1 + 6.0, Act::Shot(i));
        }
        p.c.clip = old;
    }

    pub fn tools_act(&mut self, a: Act) {
        match a {
            Act::Convert(i) => {
                let Some((_, tag)) = self.tools.kind().and_then(|k| formats(k).get(i).copied()) else { return };
                let mut args = vec![tag];
                args.extend(self.tools.files.iter().map(String::as_str));
                self.tools.job = Helper::converter(self.hwnd, &args);
                self.tools.run = self.tools.job.is_some().then_some((1, self.tools.files.len() as u32, 0));
            }
            Act::ConvertStop => {
                self.tools.job = None;
                self.tools.run = None;
            }
            Act::ConvertClear => {
                self.tools.files.clear();
                self.tools.done = None;
            }
            Act::ConvertShow => {
                if let Some((.., path)) = self.tools.done.clone() {
                    self.launch("goster", &path, Live { glyph: '\u{E8B7}', text: t!("Klasör", "Folder").into(), note: t!("Açılıyor", "Opening").into(), ..Default::default() });
                }
            }
            Act::ConvertShelf => {
                self.tools_take(self.set.shelf.clone());
                self.go(Page::Tools);
            }
            Act::Shot(i) => {
                if let Some(f) = self.shot_pick(i).pop() {
                    let live = Live { glyph: '\u{E8B9}', text: file_name(&f).into(), note: t!("Açılıyor", "Opening").into(), ..Default::default() };
                    self.launch("git", &f, live);
                }
            }
            Act::ShotFolder => {
                let live = Live { glyph: '\u{E8B7}', text: t!("Ekran görüntüleri", "Screenshots").into(), note: t!("Açılıyor", "Opening").into(), ..Default::default() };
                let dir = self.shot_pick(0).pop().and_then(|f| Path::new(&f).parent().map(|d| d.display().to_string()));
                self.launch("git", dir.as_deref().unwrap_or("shell:Screenshots"), live);
            }
            Act::ShotNew => self.launch_quietly("git", "ms-screenclip:"),
            _ => {}
        }
    }

    #[cfg(feature = "dev")]
    pub fn sample_tools(&mut self) {
        self.tools.files = ["Tatil fotoğrafı.jpg", "Deniz kenarı uzun adlı bir fotoğraf dosyası.png", "Akşam.webp", "Yol.png"].map(|f| format!("C:\\Belgeler\\{f}")).to_vec();
        let shots: Vec<String> = (0..9).map(|i| format!("C:\\Resimler\\Ekran {i}.png")).collect();
        for (i, f) in shots.iter().enumerate().take(5) {
            self.sample_thumb(f, SHOT, i as u8);
        }
        self.tools.shots = Some(shots);
    }

    #[cfg(feature = "dev")]
    pub fn sample_tools_more(&mut self, step: u32) {
        self.tools.run = (step == 1).then_some((2, 4, 37));
        self.tools.done = (step == 2).then_some((3, 4, String::new()));
        if step == 0 {
            self.tools.files.clear();
        }
    }
}
