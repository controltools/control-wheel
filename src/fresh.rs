//! Son inen dosyalar: indirme bitince kapalı adada görünür, rafın yanındaki listeden de sürüklenir.

use crate::helper::{send, FRESH};
use crate::launch::wide;
use crate::pages::{file_name, COLS};
use crate::pen::*;
use crate::ui::{Live, Page, Tap, Ui, BODY_H, BODY_W};
use crate::watch::Sig;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::*;

/// Listedeki simgenin kenarı.
const ICON_PX_CELL: f32 = 36.0;

#[derive(Default)]
pub struct Fresh {
    /// Raf yerine son inenler gösteriliyor.
    pub show: bool,
    pub list: Option<Vec<String>>,
}

pub fn folder() -> Option<PathBuf> {
    // Deneme kendi klasörüne baksın.
    #[cfg(feature = "dev")]
    if let Some(d) = std::env::var_os("DENEME_INEN") {
        return Some(d.into());
    }
    known(&FOLDERID_Downloads)
}

/// Windows'un bilinen klasörlerinden biri; taşınmışsa yeni yeri.
pub fn known(id: &windows::core::GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

/// Tarayıcıların indirme sürerken kullandığı adlar.
fn partial(name: &str) -> bool {
    let n = name.to_lowercase();
    [".crdownload", ".part", ".partial", ".tmp", ".temp", ".download", ".opdownload", ".ytdl", ".aria2", ".!ut"].iter().any(|e| n.ends_with(e)) || n == "desktop.ini"
}

/// Tarayıcı ve benzerleri internetten gelen dosyayı böyle işaretler.
fn from_web(p: &Path) -> bool {
    let mut s = p.as_os_str().to_os_string();
    s.push(":Zone.Identifier");
    std::fs::metadata(s).is_ok()
}

/// Dosya bitti mi: boş değil ve kimse yazmıyor.
fn whole(p: &Path) -> bool {
    let share = FILE_SHARE_READ.0 | FILE_SHARE_DELETE.0;
    p.metadata().is_ok_and(|m| m.is_file() && m.len() > 0) && std::fs::OpenOptions::new().read(true).share_mode(share).open(p).is_ok()
}

/// İndirilenler klasörünü dinler. Yalnızca ad değişince uyanır; süren indirme yük olmaz.
pub fn listen(tx: Sender<Sig>) {
    let Some(dir) = folder() else { return };
    unsafe {
        let name = wide(&dir.display().to_string());
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
        let Ok(h) = CreateFileW(PCWSTR(name.as_ptr()), FILE_LIST_DIRECTORY.0, share, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, None) else { return };
        let mut buf = vec![0u32; 2048];
        loop {
            let mut got = 0;
            if ReadDirectoryChangesW(h, buf.as_mut_ptr() as *mut _, (buf.len() * 4) as u32, false, FILE_NOTIFY_CHANGE_FILE_NAME, Some(&mut got), None, None).is_err() {
                return;
            }
            let base = buf.as_ptr() as *const u8;
            let (mut at, mut was_partial) = (0usize, false);
            while got > 0 {
                let e = &*(base.add(at) as *const FILE_NOTIFY_INFORMATION);
                let name = String::from_utf16_lossy(std::slice::from_raw_parts(e.FileName.as_ptr(), e.FileNameLength as usize / 2));
                match e.Action {
                    FILE_ACTION_RENAMED_OLD_NAME => was_partial = partial(&name),
                    // Yarım addan gerçek ada geçen dosya indirmedir; doğrudan çıkanın internetten geldiği ayrıca aranır.
                    FILE_ACTION_ADDED | FILE_ACTION_RENAMED_NEW_NAME if !partial(&name) => {
                        let sure = e.Action == FILE_ACTION_RENAMED_NEW_NAME && was_partial;
                        if sure || e.Action == FILE_ACTION_ADDED {
                            wait_whole(tx.clone(), dir.join(name), sure);
                        }
                    }
                    _ => {}
                }
                if e.NextEntryOffset == 0 {
                    break;
                }
                at += e.NextEntryOffset as usize;
            }
        }
    }
}

fn wait_whole(tx: Sender<Sig>, p: PathBuf, sure: bool) {
    let _ = std::thread::Builder::new().stack_size(64 << 10).spawn(move || {
        for i in 0..10 {
            std::thread::sleep(Duration::from_millis(if i == 0 { 400 } else { 1000 }));
            if !p.exists() {
                return;
            }
            if whole(&p) && (sure || from_web(&p)) {
                let _ = tx.send(Sig::Got(p.display().to_string()));
                return;
            }
        }
    });
}

/// Aynı dosyanın iki kez haber verilmesini önler.
#[derive(Default)]
pub struct Told(Vec<(String, Instant)>);

impl Told {
    pub fn first(&mut self, f: &str) -> bool {
        self.0.retain(|t| t.1.elapsed() < Duration::from_secs(15));
        let new = !self.0.iter().any(|t| t.0 == f);
        if new {
            self.0.push((f.into(), Instant::now()));
        }
        new
    }
}

/// Klasördeki en yeni dosyalar (yardımcı süreçte).
pub fn list(to: isize) {
    let mut all = Vec::new();
    for f in folder().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten() {
        let Ok(m) = f.metadata() else { continue };
        if m.is_file() && !partial(&f.file_name().to_string_lossy()) {
            let t = [m.created(), m.modified()].into_iter().flatten().max();
            all.push((t, f.path().display().to_string()));
        }
    }
    all.sort_by(|a, b| b.0.cmp(&a.0));
    all.truncate(24);
    send(to, FRESH, all.iter().map(|f| format!("{}\n", f.1)).collect::<String>().as_bytes());
}

impl Ui {
    /// İndirme bitti.
    pub fn got_file(&mut self, path: &str) {
        if self.open {
            if self.page == Page::Shelf && self.fresh.show {
                self.ask("inenler");
            }
            return;
        }
        self.file_news(path, t!("İndi · tutup istediğin yere sürükle", "Downloaded · drag it anywhere"));
    }

    /// Kapalı adada sürüklenebilen dosya haberi.
    pub fn file_news(&mut self, path: &str, sub: &str) {
        if self.open || self.full || self.alarmed() {
            return;
        }
        let live = Live { glyph: '\u{E896}', text: file_name(path).into(), sub: sub.into(), tap: Tap::File(path.into()), ..Default::default() };
        self.show_live(live, 8000);
        self.ask(&format!("simge {path}"));
    }

    /// Dosyanın simgesi geldi.
    pub fn live_icon(&mut self, raw: &[u8]) {
        let Some(z) = raw.iter().position(|b| *b == 0) else { return };
        if let Some(l) = self.live_mut() {
            if matches!(&l.tap, Tap::File(f) if f.as_bytes() == &raw[..z]) && raw.len() > z + 1 {
                l.icon = Some(raw[z + 1..].to_vec());
            }
        }
    }

    pub fn fresh_came(&mut self, text: &str) {
        let list: Vec<String> = text.lines().map(String::from).collect();
        self.want_icons(list.clone());
        self.fresh.list = Some(list);
    }

    pub fn fresh_pick(&self, i: usize) -> Vec<String> {
        self.fresh.list.iter().flatten().nth(i).cloned().into_iter().collect()
    }

    pub fn fresh_rows(&self) -> f32 {
        (self.fresh.list.as_ref().map_or(0, Vec::len) as f32 / COLS as f32).ceil()
    }

    pub fn draw_fresh(&mut self, p: &mut Pen) {
        p.chip(t!("Klasörü aç", "Open folder"), BODY_W - 96.0, 1.0, 96.0, 26.0, Act::FreshFolder, false);
        let list = self.fresh.list.as_deref().unwrap_or_default();
        if list.is_empty() {
            p.glyph('\u{E896}', BODY_W / 2.0, 92.0, 30.0, MUTE, 0.7);
            let s = if self.fresh.list.is_some() { t!("İndirilenler klasörü boş", "The Downloads folder is empty") } else { t!("Aranıyor…", "Searching…") };
            p.center(s, BODY_W / 2.0, 130.0, 13.5, false, MUTE, 1.0, 400.0);
            return;
        }
        let (cw, ch, top) = (BODY_W / COLS as f32, 84.0, 36.0);
        let old = p.clip(0.0, top, BODY_W, BODY_H - top);
        let first = self.scroll.floor().max(0.0) as usize * COLS;
        for (i, f) in list.iter().enumerate().skip(first).take(3 * COLS) {
            let (x, y) = ((i % COLS) as f32 * cw, top + ((i / COLS) as f32 - self.scroll) * ch);
            p.rect(x + 3.0, y + 2.0, cw - 6.0, ch - 4.0, 13.0, WHITE, 0.06 + 0.11 * p.heat(Act::Fresh(i)));
            p.hot(x, y, cw, ch, Act::Fresh(i));
            self.file_icon(p, f, x + (cw - ICON_PX_CELL) / 2.0, y + 13.0, ICON_PX_CELL);
            p.center(file_name(f), x + cw / 2.0, y + 66.0, 11.0, false, INK, 0.9, cw - 14.0);
        }
        p.c.clip = old;
    }

    pub fn fresh_act(&mut self, a: Act) {
        let opening = |t: &str| Live { glyph: '\u{E8A5}', text: t.into(), note: t!("Açılıyor", "Opening").into(), ..Default::default() };
        match a {
            Act::FreshShow(on) => {
                self.fresh.show = on;
                self.phone.show = false;
                self.scroll = 0.0;
                self.scroll_to = 0.0;
                if on {
                    self.ask("inenler");
                }
            }
            Act::Fresh(i) => {
                if let Some(f) = self.fresh_pick(i).pop() {
                    self.launch("git", &f, opening(file_name(&f)));
                }
            }
            Act::FreshFolder => self.launch("git", "shell:Downloads", opening(t!("İndirilenler", "Downloads"))),
            _ => {}
        }
    }

    #[cfg(feature = "dev")]
    pub fn sample_fresh(&mut self) {
        self.fresh.show = true;
        self.fresh.list = Some(["Fatura Aralık.pdf", "oyun-yaması-1.4.2.zip", "kapak.png", "Şarkı listesi.xlsx", "video (1).mp4", "program-kurulum.exe", "ders notları.docx"].map(|f| format!("C:\\Belgeler\\{f}")).to_vec());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yarim_dosyalar_ayrilir() {
        for n in ["film.mkv.crdownload", "a.PART", "b.tmp"] {
            assert!(partial(n), "{n}");
        }
        assert!(!partial("partiler.zip"));
        let mut t = Told::default();
        assert!(t.first("a") && !t.first("a") && t.first("b"));
    }
}
