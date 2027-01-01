//! Uygulamalar sayfası: arama kutusu, favoriler, klasörler ve bütün programlar.

use crate::draw::Rgb;
use crate::find;
use crate::lang::{pick, plural};
use crate::pages::{file_name, COLS};
use crate::pen::*;
use crate::store::{fold, is_game, Config, Entry};
use crate::ui::{Item, Live, Ui, BODY_H, BODY_W, T_FIND};
use std::fs::File;
use std::path::Path;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Clone, Copy, PartialEq, Default)]
enum View {
    #[default]
    Root,
    Folder(usize),
}

#[derive(Clone, Copy, PartialEq)]
enum Tile {
    App(usize),
    Folder(usize),
    Back,
    /// Hesabın sonucu.
    Answer,
    /// Windows ayar sayfası.
    Page(usize),
    File(usize),
    /// Aranan sözü internette ara.
    Web,
}

#[derive(Default)]
pub struct Apps {
    view: View,
    query: String,
    rename: Option<(usize, String)>,
    toast: Option<String>,
    tiles: Vec<Tile>,
    answer: String,
    files: Vec<String>,
    pub sel: usize,
}

impl Apps {
    pub fn rows(&self) -> f32 {
        self.tiles.len().div_ceil(COLS) as f32
    }

    pub fn typing(&self) -> bool {
        self.rename.is_some() || !self.query.is_empty()
    }

    /// Sayfadan çıkınca arama ve açık klasör unutulur.
    pub fn leave(&mut self) {
        self.view = View::Root;
        self.query.clear();
        self.rename = None;
        self.toast = None;
    }

    pub fn release(&mut self) {
        *self = Apps::default();
    }

    /// Seçili olan bir dosyaysa yolu.
    pub fn file(&self) -> Option<&String> {
        match self.tiles.get(self.sel) {
            Some(Tile::File(i)) => self.files.get(*i),
            _ => None,
        }
    }
}

const FAV: usize = 1;
const OUT: usize = 2;
const NEW_FOLDER: usize = 3;
const LEFT: usize = 4;
const RIGHT: usize = 5;
const FRESH: usize = 6;
const ADMIN: usize = 7;
const WHERE: usize = 8;
const HIDE: usize = 9;
const ENTER: usize = 10;
const RENAME: usize = 11;
const DISBAND: usize = 12;
const NEW_SET: usize = 13;
const OPEN_ALL: usize = 14;
const MOVE: usize = 100;
/// Toplu açma listesine ekle: sayıya klasörün sırası eklenir.
const ADD: usize = 10_000;

/// Arama kutusunun yüksekliği ve ızgaranın başladığı yer.
const FIELD_H: f32 = 32.0;
const GRID_Y: f32 = 40.0;
const CELL_W: f32 = BODY_W / COLS as f32;
const CELL_H: f32 = (BODY_H - GRID_Y) / 2.0;

fn shift<T>(v: &mut [T], i: usize, d: i32) -> Option<()> {
    let j = usize::try_from(i as i32 + d).ok().filter(|j| *j < v.len())?;
    v.swap(i, j);
    Some(())
}

impl Ui {
    pub fn cfg(&mut self) -> &mut Config {
        let index = &self.index;
        self.cfg.get_or_insert_with(|| Config::seed(index))
    }

    pub fn save(&mut self) {
        self.cfg().save();
    }

    // ---- içerik ----

    pub fn rebuild(&mut self) {
        self.cfg();
        let cfg = self.cfg.as_ref().unwrap();
        let ix = &self.index;
        let mut t = Vec::new();
        let q = fold(self.apps.query.trim());
        if !q.is_empty() {
            let mut hits: Vec<(u8, u32, usize)> = Vec::new();
            for (i, a) in ix.apps.iter().enumerate() {
                if cfg.is_hidden(&a.id) || !q.split_whitespace().all(|p| a.key.contains(p)) {
                    continue;
                }
                let rank = if a.key.starts_with(&q) {
                    0
                } else if a.key.split(|c: char| !c.is_alphanumeric()).any(|p| p.starts_with(&q)) {
                    1
                } else {
                    2
                };
                hits.push((rank, u32::MAX - a.score, i));
            }
            hits.sort_unstable();
            let answer = find::calc(&self.apps.query);
            if answer.is_some() {
                t.push(Tile::Answer);
            }
            self.apps.answer = answer.unwrap_or_default();
            t.extend(hits.into_iter().map(|h| Tile::App(h.2)));
            t.extend(find::pages(&q).into_iter().map(Tile::Page));
            t.extend((0..self.apps.files.len()).map(Tile::File));
            t.push(Tile::Web);
        } else if let View::Folder(f) = self.apps.view {
            t.push(Tile::Back);
            if let Some(Entry::Folder { ids, .. }) = cfg.entries.get(f) {
                t.extend(ids.iter().filter(|id| !cfg.is_hidden(id)).filter_map(|id| ix.find(id)).map(Tile::App));
            }
        } else {
            // Önce favoriler ve klasörler, sonra sık kullanılanlar, sonra geri kalan her şey.
            let mut used = vec![false; ix.apps.len()];
            for (e, entry) in cfg.entries.iter().enumerate() {
                match entry {
                    Entry::App(id) => {
                        if let Some(i) = ix.find(id).filter(|_| !cfg.is_hidden(id)) {
                            used[i] = true;
                            t.push(Tile::App(i));
                        }
                    }
                    Entry::Folder { ids, all, .. } => {
                        if !all {
                            ids.iter().filter_map(|id| ix.find(id)).for_each(|i| used[i] = true);
                        }
                        t.push(Tile::Folder(e));
                    }
                }
            }
            let mut rest: Vec<usize> = (0..ix.apps.len()).filter(|&i| !used[i] && !cfg.is_hidden(&ix.apps[i].id)).collect();
            rest.sort_by_key(|&i| std::cmp::Reverse(ix.apps[i].score));
            t.extend(rest.into_iter().map(Tile::App));
        }
        self.apps.tiles = t;
        self.apps.sel = self.apps.sel.min(self.apps.tiles.len().saturating_sub(1));
        self.scroll_to = self.scroll_to.clamp(0.0, (self.apps.rows() - 2.0).max(0.0));
    }

    fn view(&mut self, view: View, sel: usize) {
        self.apps.view = view;
        self.apps.query.clear();
        self.apps.sel = sel;
        self.scroll_to = 0.0;
        self.scroll = 0.0;
        self.rebuild();
    }

    fn back(&mut self) {
        let from = self.apps.view;
        self.view(View::Root, 0);
        if let View::Folder(f) = from {
            if let Some(i) = self.apps.tiles.iter().position(|t| *t == Tile::Folder(f)) {
                self.apps.sel = i;
                self.reveal();
            }
        }
    }

    /// Seçili öğeyi görünen iki satırın içine getirir.
    fn reveal(&mut self) {
        let row = (self.apps.sel / COLS) as f32;
        self.scroll_to = self.scroll_to.clamp(row - 1.0, row).max(0.0);
    }

    fn folder_name(&self, f: usize) -> String {
        match self.cfg.as_ref().and_then(|c| c.entries.get(f)) {
            Some(Entry::Folder { name, .. }) => name.clone(),
            _ => String::new(),
        }
    }

    /// Tıklanınca hepsini açan klasör mü?
    fn is_set(&self, f: usize) -> bool {
        matches!(self.cfg.as_ref().and_then(|c| c.entries.get(f)), Some(Entry::Folder { all: true, .. }))
    }

    /// Listedeki programların hepsini açar; zaten açık olanlara dokunulmaz.
    fn open_all(&mut self, f: usize) {
        let ids = match self.cfg.as_ref().and_then(|c| c.entries.get(f)) {
            Some(Entry::Folder { ids, .. }) => ids.iter().filter(|id| self.index.find(id).is_some()).cloned().collect::<Vec<_>>(),
            _ => return,
        };
        if ids.is_empty() {
            self.apps.toast = Some(t!("Bu listede program yok", "There are no apps in this list").into());
            return;
        }
        let live = Live { glyph: '\u{E768}', text: self.folder_name(f), note: tf!("{} program", "{} apps", ids.len()), ..Default::default() };
        self.launch("hepsi", &ids.join("\t"), live);
    }

    fn folder_icons(&self, f: usize) -> Vec<usize> {
        match self.cfg.as_ref().and_then(|c| c.entries.get(f)) {
            Some(Entry::Folder { ids, .. }) => ids.iter().filter_map(|id| self.index.find(id)).take(4).collect(),
            _ => Vec::new(),
        }
    }

    /// Program simgesini diskten okuyup `icons` içinde tutar.
    pub fn load_icon(&mut self, i: usize) {
        if self.icons.contains_key(&i) {
            return;
        }
        if self.file.is_none() {
            self.file = File::open(crate::store::index_path()).ok();
        }
        let Some(f) = self.file.as_mut() else { return };
        if let Some(d) = self.index.read_icon(f, i) {
            if self.icons.len() > 40 {
                self.icons.clear();
            }
            self.icons.insert(i, d);
        }
    }

    // ---- çizim ----

    pub fn draw_apps(&mut self, p: &mut Pen) {
        let n = self.apps.tiles.len();
        let first = self.scroll.floor().max(0.0) as usize * COLS;
        let last = (first + 3 * COLS).min(n);
        for i in first..last {
            match self.apps.tiles[i] {
                Tile::App(a) => self.load_icon(a),
                Tile::Folder(f) => self.folder_icons(f).into_iter().for_each(|a| self.load_icon(a)),
                _ => {}
            }
        }
        self.draw_field(p);
        let old = p.clip(0.0, GRID_Y, BODY_W, BODY_H - GRID_Y);
        for i in first..last {
            let x = (i % COLS) as f32 * CELL_W;
            let y = GRID_Y + ((i / COLS) as f32 - self.scroll) * CELL_H;
            self.draw_tile(p, i, x, y);
        }
        if n == 0 {
            let s = if self.scanning || self.index.apps.is_empty() { t!("Programlar taranıyor…", "Looking for apps…") } else { t!("Sonuç yok", "No results") };
            p.center(s, BODY_W / 2.0, GRID_Y + 78.0, 14.0, false, MUTE, 1.0, 400.0);
        }
        p.c.clip = old;
        let rows = self.apps.rows();
        if rows > 2.0 {
            // İnce kaydırma göstergesi.
            let track = BODY_H - GRID_Y - 8.0;
            let h = (track * 2.0 / rows).max(18.0);
            p.rect(BODY_W + 4.0, GRID_Y + 4.0 + (track - h) * self.scroll / (rows - 2.0), 3.0, h, 1.5, WHITE, 0.28);
        }
    }

    fn draw_field(&mut self, p: &mut Pen) {
        let my = FIELD_H / 2.0;
        p.rect(0.0, 0.0, BODY_W, FIELD_H, FIELD_H / 2.0, WHITE, 0.09 + 0.03 * p.heat(Act::Field));
        p.hot(0.0, 0.0, BODY_W, FIELD_H, Act::Field);
        p.glyph('\u{E721}', 18.0, my, 13.0, MUTE, 1.0);
        let (s, c, typed): (String, Rgb, bool) = match &self.apps.rename {
            Some((f, s)) if s.is_empty() => (if self.is_set(*f) { t!("Toplu açmaya ad ver, Enter ile kaydet", "Name the launch set, Enter saves it") } else { t!("Klasör adını yaz, Enter ile kaydet", "Type a folder name, Enter saves it") }.into(), MUTE, false),
            Some((_, s)) => (s.clone(), INK, true),
            None if self.apps.query.is_empty() => (t!("Program, dosya, ayar ara ya da hesap yap", "Search apps, files and settings, or calculate").into(), MUTE, false),
            None => (self.apps.query.clone(), INK, true),
        };
        let w = p.text(&s, 34.0, my - 0.5, 13.5, c, BODY_W - 260.0);
        // İmleç yanıp sönmez; yanıp sönmek boş yere çizim yaptırırdı.
        let x = if typed { 34.0 + w } else { 32.5 };
        p.line(x, my - 7.0, x, my + 7.0, 1.3, INK, 0.85);
        let mut right = BODY_W - 14.0;
        if !self.apps.query.is_empty() && self.apps.rename.is_none() {
            p.glyph('\u{E711}', BODY_W - 17.0, my, 10.0, INK, 0.6 + 0.4 * p.heat(Act::Clear));
            p.hot(BODY_W - 34.0, 0.0, 34.0, FIELD_H, Act::Clear);
            right -= 20.0;
        }
        let status = if let Some(t) = &self.apps.toast {
            t.clone()
        } else if !self.apps.query.is_empty() {
            let n = self.apps.tiles.len();
            let s = plural(n);
            tf!("{n} sonuç", "{n} result{s}")
        } else if let View::Folder(f) = self.apps.view {
            self.folder_name(f)
        } else {
            String::new()
        };
        p.right(&status, right, my - 0.5, 12.0, MUTE, 240.0);
    }

    fn draw_tile(&self, p: &mut Pen, i: usize, x: f32, y: f32) {
        let on = p.heat(Act::Tile(i)).max((self.apps.sel == i && self.apps.typing()) as u8 as f32);
        p.rect(x + 3.0, y + 2.0, CELL_W - 6.0, CELL_H - 4.0, 13.0, WHITE, 0.05 + 0.11 * on);
        p.hot(x, y, CELL_W, CELL_H, Act::Tile(i));
        let (cx, cy) = (x + CELL_W / 2.0, y + 31.0);
        let size = 34.0 + 4.0 * on;
        let (ix, iy) = (cx - size / 2.0, cy - size / 2.0);
        let name = match self.apps.tiles[i] {
            Tile::App(a) => {
                if let Some(d) = self.icons.get(&a) {
                    p.image(d, self.index.icon_px, ix, iy, size, 1.0, 0.0);
                }
                let app = &self.index.apps[a];
                if self.cfg.as_ref().is_some_and(|c| c.is_favorite(&app.id)) {
                    p.glyph('\u{E735}', x + CELL_W - 13.0, y + 13.0, 9.0, (240, 180, 60), 1.0);
                }
                app.name.clone()
            }
            Tile::Folder(f) => {
                p.rect(ix, iy, size, size, size * 0.24, WHITE, 0.14);
                let m = size * 0.36;
                let g = (size - 2.0 * m) / 3.0;
                for (q, a) in self.folder_icons(f).into_iter().enumerate() {
                    if let Some(d) = self.icons.get(&a) {
                        let (qx, qy) = ((q % 2) as f32, (q / 2) as f32);
                        p.image(d, self.index.icon_px, ix + g + qx * (m + g), iy + g + qy * (m + g), m, 1.0, 0.0);
                    }
                }
                if self.is_set(f) {
                    let (bx, by) = (ix + size - 2.0, iy + size - 2.0);
                    p.rect(bx - 8.0, by - 8.0, 16.0, 16.0, 8.0, accent(), 1.0);
                    p.glyph('\u{F5B0}', bx + 0.5, by, 7.5, BLACK, 1.0);
                }
                self.folder_name(f)
            }
            Tile::Back => {
                p.rect(ix, iy, size, size, size * 0.24, WHITE, 0.14);
                p.glyph('\u{E72B}', cx, cy, 14.0, INK, 1.0);
                t!("Geri", "Back").into()
            }
            Tile::Answer => {
                p.rect(ix, iy, size, size, size * 0.24, accent(), 1.0);
                p.glyph('\u{E8EF}', cx, cy, 17.0, BLACK, 1.0);
                format!("= {}", self.apps.answer)
            }
            Tile::Page(i) => {
                p.rect(ix, iy, size, size, size * 0.24, WHITE, 0.14);
                p.glyph('\u{E713}', cx, cy, 17.0, INK, 1.0);
                pick(find::PAGES[i].0).into()
            }
            Tile::File(i) => {
                let f = &self.apps.files[i];
                self.file_icon(p, f, ix + 1.0, iy + 1.0, size - 2.0);
                file_name(f).into()
            }
            Tile::Web => {
                p.rect(ix, iy, size, size, size * 0.24, WHITE, 0.14);
                p.glyph('\u{E774}', cx, cy, 17.0, INK, 1.0);
                t!("Web'de ara", "Search the web").into()
            }
        };
        p.center(&name, cx, y + 65.0, 11.0, false, INK, 0.9, CELL_W - 14.0);
    }

    // ---- klavye ----

    fn step(&mut self, d: i32) {
        let n = self.apps.tiles.len() as i32;
        if n > 0 && self.apps.rename.is_none() {
            self.apps.toast = None;
            self.apps.sel = (self.apps.sel as i32 + d).clamp(0, n - 1) as usize;
            self.point_at_selection();
            self.reveal();
        }
    }

    /// Klavyeyle gezerken vurgu seçimi izler.
    fn point_at_selection(&mut self) {
        self.pin(Act::Tile(self.apps.sel));
    }

    pub fn apps_key(&mut self, vk: VIRTUAL_KEY) {
        let cols = COLS as i32;
        match vk {
            VK_LEFT => self.step(-1),
            VK_RIGHT => self.step(1),
            VK_UP => self.step(-cols),
            VK_DOWN => self.step(cols),
            VK_TAB => self.step(if unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0 { -1 } else { 1 }),
            VK_HOME => self.step(i32::MIN / 2),
            VK_END => self.step(i32::MAX / 2),
            VK_RETURN => self.activate(),
            VK_ESCAPE => {
                if self.apps.rename.take().is_some() {
                } else if !self.apps.query.is_empty() {
                    self.clear_query();
                } else if self.apps.view != View::Root {
                    self.back();
                } else {
                    self.close();
                }
            }
            VK_BACK => {
                if let Some((_, s)) = &mut self.apps.rename {
                    s.pop();
                } else if self.apps.query.pop().is_some() {
                    self.typed();
                } else if self.apps.view != View::Root {
                    self.back();
                }
            }
            _ => {}
        }
    }

    pub fn apps_chr(&mut self, c: char) {
        if let Some((_, s)) = &mut self.apps.rename {
            if s.chars().count() < 40 {
                s.push(c);
            }
        } else if self.apps.query.len() < 60 && !(c == ' ' && self.apps.query.is_empty()) {
            self.apps.query.push(c);
            self.typed();
        }
    }

    fn typed(&mut self) {
        self.apps.toast = None;
        self.apps.files.clear();
        // Dosya araması, yazma durunca bir kez yapılır.
        self.timer(T_FIND, if self.apps.query.trim().chars().count() > 1 { 250 } else { 0 });
        self.apps.sel = 0;
        self.scroll_to = 0.0;
        self.scroll = 0.0;
        self.rebuild();
        self.point_at_selection();
    }

    pub fn find_files(&mut self) {
        self.timer(T_FIND, 0);
        let q = self.apps.query.trim().to_string();
        if !q.is_empty() {
            self.ask(&format!("dosya {q}"));
        }
    }

    pub fn files_found(&mut self, text: &str) {
        let (q, rest) = text.split_once('\n').unwrap_or((text, ""));
        if q == self.apps.query.trim() {
            self.apps.files = rest.lines().map(String::from).collect();
            self.want_icons(self.apps.files.clone());
            self.rebuild();
        }
    }

    /// Kopyalanan sonuçta binlik noktası olmaz; başka programlara öyle yapıştırılabilir.
    fn use_answer(&mut self) {
        let s = find::plain(&self.apps.answer);
        if crate::dnd::write_clipboard(self.hwnd, &s) {
            self.show_live(Live { glyph: '\u{E8EF}', text: self.apps.answer.clone(), note: t!("Kopyalandı", "Copied").into(), ..Default::default() }, 1800);
        }
    }

    pub fn clear_query(&mut self) {
        self.apps.query.clear();
        self.typed();
    }

    pub fn activate(&mut self) {
        if let Some((f, name)) = self.apps.rename.take() {
            let name = name.trim().to_string();
            if let Some(Entry::Folder { name: n, .. }) = self.cfg().entries.get_mut(f) {
                if !name.is_empty() {
                    *n = name;
                }
            }
            self.save();
            return;
        }
        match self.apps.tiles.get(self.apps.sel) {
            Some(&Tile::App(a)) => self.start_app(a, "ac"),
            Some(&Tile::Folder(f)) if self.is_set(f) => self.open_all(f),
            Some(&Tile::Folder(f)) => self.view(View::Folder(f), 0),
            Some(Tile::Back) => self.back(),
            Some(Tile::Answer) => self.use_answer(),
            Some(&Tile::Page(i)) => {
                let (name, _, uri) = find::PAGES[i];
                self.launch("git", uri, Live { glyph: '\u{E713}', text: pick(name).into(), note: t!("Açılıyor", "Opening").into(), ..Default::default() });
            }
            Some(&Tile::File(i)) => {
                let f = self.apps.files[i].clone();
                self.launch("git", &f, Live { glyph: '\u{E8A5}', text: file_name(&f).into(), note: t!("Açılıyor", "Opening").into(), ..Default::default() });
            }
            Some(Tile::Web) => {
                let q = self.apps.query.trim().to_string();
                let url = format!("https://www.google.com/search?q={}", crate::net::encode(&q));
                self.launch("git", &url, Live { glyph: '\u{E774}', text: q, note: t!("Web'de", "On the web").into(), ..Default::default() });
            }
            None => {}
        }
    }

    pub fn start_app(&mut self, a: usize, mode: &str) {
        self.load_icon(a);
        let app = &self.index.apps[a];
        let (id, text) = (app.id.clone(), app.name.clone());
        let icon = self.icons.get(&a).cloned();
        self.launch(mode, &id, Live { icon, glyph: '\u{E71D}', text, note: t!("Açılıyor", "Opening").into(), ..Default::default() });
    }

    // ---- sağ tık menüsü ----

    pub fn menu_items(&self) -> Vec<Item> {
        let mut m = Vec::new();
        let Some(cfg) = self.cfg.as_ref().filter(|_| self.apps.rename.is_none()) else { return m };
        match self.apps.tiles.get(self.apps.sel) {
            Some(&Tile::App(a)) => {
                let app = &self.index.apps[a];
                let fav = cfg.is_favorite(&app.id);
                m.push(Item::Cmd(FAV, if fav { t!("Favorilerden çıkar", "Remove from favourites") } else { t!("Favorilere ekle", "Add to favourites") }.into()));
                let (mut sub, mut sets) = (Vec::new(), Vec::new());
                for (f, e) in cfg.entries.iter().enumerate() {
                    if let Entry::Folder { name, ids, all } = e {
                        if !ids.contains(&app.id) {
                            let (list, base) = if *all { (&mut sets, ADD) } else { (&mut sub, MOVE) };
                            list.push(Item::Cmd(base + f, name.clone()));
                        }
                    }
                }
                for (list, new, name, title) in [(sub, NEW_FOLDER, t!("Yeni klasör", "New folder"), t!("Klasöre taşı", "Move to folder")), (sets, NEW_SET, t!("Yeni toplu açma", "New launch set"), t!("Toplu açmaya ekle", "Add to launch set"))] {
                    let mut list = list;
                    if !list.is_empty() {
                        list.push(Item::Line);
                    }
                    list.push(Item::Cmd(new, name.into()));
                    m.push(Item::Sub(title.into(), list));
                }
                let plain = self.apps.query.is_empty();
                let inside = plain && self.apps.view != View::Root;
                if inside {
                    let set = matches!(self.apps.view, View::Folder(f) if self.is_set(f));
                    m.push(Item::Cmd(OUT, if set { t!("Toplu açmadan çıkar", "Remove from launch set") } else { t!("Klasörden çıkar", "Remove from folder") }.into()));
                }
                if inside || (plain && fav) {
                    m.push(Item::Cmd(LEFT, t!("Öne taşı", "Move forward").into()));
                    m.push(Item::Cmd(RIGHT, t!("Arkaya taşı", "Move back").into()));
                }
                m.push(Item::Line);
                if !is_game(&app.id) {
                    m.push(Item::Cmd(FRESH, t!("Yeni pencerede aç", "Open new window").into()));
                }
                if !app.id.contains('!') && !app.id.contains("://") {
                    m.push(Item::Cmd(ADMIN, t!("Yönetici olarak aç", "Run as administrator").into()));
                }
                if Path::new(&app.target).is_file() {
                    m.push(Item::Cmd(WHERE, t!("Dosya konumuna git", "Open file location").into()));
                }
                m.push(Item::Line);
                m.push(Item::Cmd(HIDE, t!("Gizle", "Hide").into()));
            }
            Some(&Tile::Folder(f)) => {
                let set = self.is_set(f);
                if set {
                    m.push(Item::Cmd(OPEN_ALL, t!("Hepsini aç", "Open all").into()));
                }
                m.push(Item::Cmd(ENTER, if set { t!("İçindekiler", "Contents") } else { t!("Klasörü aç", "Open folder") }.into()));
                m.push(Item::Cmd(RENAME, t!("Yeniden adlandır", "Rename").into()));
                m.push(Item::Cmd(LEFT, t!("Öne taşı", "Move forward").into()));
                m.push(Item::Cmd(RIGHT, t!("Arkaya taşı", "Move back").into()));
                m.push(Item::Line);
                m.push(Item::Cmd(DISBAND, if set { t!("Toplu açmayı sil", "Delete launch set") } else { t!("Klasörü dağıt", "Ungroup folder") }.into()));
            }
            Some(Tile::File(_)) => m.push(Item::Cmd(WHERE, t!("Dosya konumuna git", "Open file location").into())),
            _ => {}
        }
        m
    }

    pub fn command(&mut self, cmd: usize) {
        if let Some(f) = self.apps.file().filter(|_| cmd == WHERE).cloned() {
            return self.launch("goster", &f, Live { glyph: '\u{E8B7}', text: t!("Klasör", "Folder").into(), note: t!("Açılıyor", "Opening").into(), ..Default::default() });
        }
        let tile = self.apps.tiles.get(self.apps.sel).copied();
        // Sıra değişse de seçim aynı öğede kalsın.
        let mut follow = None;
        let folder = match self.apps.view {
            View::Folder(f) if self.apps.query.is_empty() => Some(f),
            _ => None,
        };
        match tile {
            Some(Tile::App(a)) => {
                let id = self.index.apps[a].id.clone();
                let name = self.index.apps[a].name.clone();
                match cmd {
                    FAV if self.cfg().is_favorite(&id) => {
                        self.unfavorite(&id);
                        self.apps.toast = Some(tf!("{name} favorilerden çıkarıldı", "{name} removed from favourites"));
                    }
                    // Listeden çıkan program zaten kendi yerinde de duruyor.
                    OUT if folder.is_some_and(|f| self.is_set(f)) => {
                        if let Some(Entry::Folder { ids, .. }) = folder.and_then(|f| self.cfg().entries.get_mut(f)) {
                            ids.retain(|i| *i != id);
                        }
                    }
                    FAV | OUT => {
                        let c = self.cfg();
                        if cmd == OUT {
                            c.unfile(&id);
                        }
                        if !c.is_favorite(&id) {
                            c.entries.push(Entry::App(id));
                        }
                        self.apps.toast = Some(tf!("{name} favorilere eklendi", "{name} added to favourites"));
                    }
                    NEW_FOLDER | NEW_SET => {
                        let (c, all) = (self.cfg(), cmd == NEW_SET);
                        if !all {
                            c.unfile(&id);
                            c.unfavorite(&id, 0);
                        }
                        c.entries.push(Entry::Folder { name: if all { t!("Toplu açma", "Launch set") } else { t!("Yeni klasör", "New folder") }.into(), ids: vec![id], all });
                        let f = c.entries.len() - 1;
                        self.save();
                        self.view(View::Root, 0);
                        if let Some(i) = self.apps.tiles.iter().position(|t| *t == Tile::Folder(f)) {
                            self.apps.sel = i;
                            self.reveal();
                        }
                        self.apps.rename = Some((f, String::new()));
                        self.focus();
                        return;
                    }
                    LEFT | RIGHT => {
                        let d = if cmd == LEFT { -1 } else { 1 };
                        let c = self.cfg();
                        let moved = match folder.map(|f| &mut c.entries[f]) {
                            Some(Entry::Folder { ids, .. }) => ids.iter().position(|i| *i == id).and_then(|i| shift(ids, i, d)),
                            _ => c.entries.iter().position(|e| matches!(e, Entry::App(i) if *i == id)).and_then(|i| shift(&mut c.entries, i, d)),
                        };
                        if moved.is_some() {
                            follow = tile;
                        }
                    }
                    FRESH => return self.start_app(a, "yeni"),
                    ADMIN => return self.start_app(a, "yonetici"),
                    WHERE => return self.start_app(a, "konum"),
                    HIDE => {
                        self.cfg().hidden.push(id);
                        self.apps.toast = Some(tf!("{name} gizlendi", "{name} hidden"));
                    }
                    f if f >= ADD => {
                        if let Some(Entry::Folder { name: to, ids, .. }) = self.cfg().entries.get_mut(f - ADD) {
                            ids.push(id);
                            let to = to.clone();
                            self.apps.toast = Some(tf!("{name}, {to} listesine eklendi", "{name} added to {to}"));
                        }
                    }
                    f if f >= MOVE => {
                        if let Some(to) = self.cfg().file_into(&id, f - MOVE) {
                            self.unfavorite(&id);
                            self.apps.toast = Some(tf!("{name}, {to} klasörüne taşındı", "{name} moved to {to}"));
                        }
                    }
                    _ => return,
                }
            }
            Some(Tile::Folder(f)) => match cmd {
                ENTER => return self.view(View::Folder(f), 0),
                OPEN_ALL => return self.open_all(f),
                RENAME => {
                    self.apps.rename = Some((f, self.folder_name(f)));
                    self.focus();
                    return;
                }
                LEFT | RIGHT => {
                    let d = if cmd == LEFT { -1 } else { 1 };
                    if shift(&mut self.cfg().entries, f, d).is_some() {
                        follow = Some(Tile::Folder((f as i32 + d) as usize));
                    }
                }
                DISBAND => {
                    let c = self.cfg();
                    if let Entry::Folder { ids, all: false, .. } = c.entries.remove(f) {
                        for (n, id) in ids.into_iter().enumerate() {
                            c.entries.insert(f + n, Entry::App(id));
                        }
                    }
                }
                _ => return,
            },
            _ => return,
        }
        self.save();
        self.rebuild();
        if let Some(i) = follow.and_then(|t| self.apps.tiles.iter().position(|x| *x == t)) {
            self.apps.sel = i;
            self.reveal();
        }
    }

    /// Favoriden çıkarınca klasörlerin sırası kayabilir; açık klasör görünümü onu izler.
    fn unfavorite(&mut self, id: &str) {
        match self.apps.view {
            View::Folder(f) => self.apps.view = View::Folder(self.cfg().unfavorite(id, f)),
            _ => {
                self.cfg().unfavorite(id, 0);
            }
        }
    }
}

#[cfg(feature = "dev")]
impl Ui {
    /// Kutular ve seçilinin menüsü.
    pub fn apps_state(&self) -> String {
        fn text(v: &[Item]) -> String {
            v.iter().map(|i| match i {
                Item::Cmd(n, s) => format!("{n}:{s}"),
                Item::Sub(s, v) => format!("{s}({})", text(v)),
                Item::Line => "-".into(),
            }).collect::<Vec<_>>().join(", ")
        }
        let tile = |t: &Tile| match *t {
            Tile::App(a) => self.index.apps[a].name.clone(),
            Tile::Folder(f) => format!("[{}{}]", if self.is_set(f) { ">" } else { "" }, self.folder_name(f)),
            _ => "?".into(),
        };
        format!("kutular {} menu {} not {:?}", self.apps.tiles.iter().take(12).map(tile).collect::<Vec<_>>().join(";"), text(&self.menu_items()), self.apps.toast)
    }
}
