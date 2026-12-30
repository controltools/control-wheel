//! Adanın ayarları: renk, küçük adada görünenler, sekmeler ve genel davranış.

use crate::draw::Rgb;
use crate::pages::file_name;
use crate::pen::*;
use crate::ui::{Ui, APP_QUIT, BODY_W, PAGES, T_FRONT};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

#[derive(Default)]
pub struct Options {
    section: usize,
    boot: bool,
}

const SECTIONS: [&str; 5] = ["Görünüm", "Küçük ada", "Sekmeler", "Oyun modu", "Genel"];
const HUSH: usize = 3;
/// Oyun modunda kısılan programların düzeyi.
const LEVELS: [(u32, &str); 4] = [(0, "Sustur"), (10, "%10"), (20, "%20"), (50, "%50")];
/// Listede görünen en çok program.
const QUIET_MAX: usize = 8;

/// İlki varsayılan. Hepsi siyah üstünde okunur ve üstüne siyah yazı yazılabilir.
pub const COLORS: [Rgb; 8] = [(76, 200, 255), (94, 224, 208), (108, 217, 123), (255, 214, 64), (255, 138, 128), (255, 130, 190), (190, 150, 255), (232, 232, 238)];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Opt {
    Date,
    Hover,
    Thin,
    Music,
    Words,
    Levels,
    Toasts,
    Eyes,
    Fresh,
    Games,
    Hush,
    HushNight,
    Clips,
    Paste,
    Lyrics,
    Usage,
    Boot,
    Update,
}

const LOOK: [(Opt, &str, &str); 3] = [
    (Opt::Date, "Tarihi göster", "Küçük adada saatin yanında gün durur"),
    (Opt::Hover, "Üstüne gelince aç", "Kapalıysa ada yalnızca tıklayınca açılır"),
    (Opt::Thin, "İnce çizgi ol", "Önde büyütülmüş pencere varken incelir"),
];
const SMALL: [(Opt, &str, &str); 7] = [
    (Opt::Music, "Çalan şarkı", "Kapak resmi ve ses çubukları"),
    (Opt::Words, "Şarkı sözleri", "Söylenen satır; internetten aranır"),
    (Opt::Levels, "Ses ve aygıtlar", "Ses değişince, Bluetooth aygıtı bağlanınca"),
    (Opt::Toasts, "Bildirimler", "Gelen bildirim kısa süre adada görünür"),
    (Opt::Eyes, "Mikrofon ve kamera noktası", "Bir program kullanırken yanar"),
    (Opt::Fresh, "İnen dosyalar", "İndirme bitince görünür, sürüklenebilir"),
    (Opt::Games, "Oyun özeti", "Oyundan çıkınca süre ve gelen bildirimler"),
];
const PLAY: [(Opt, &str, &str); 2] = [
    (Opt::Hush, "Oyun modu", "Oyuna girince açılır, çıkınca geri alınır"),
    (Opt::HushNight, "Gece ışığını kapat", "Oyunda renkler sararmasın"),
];
const REST: [(Opt, &str, &str); 6] = [
    (Opt::Clips, "Kopyaladıklarımı hatırla", "Yazı, resim ve dosyalar Pano'da durur"),
    (Opt::Paste, "Seçince hemen yapıştır", "Pano'dan seçilen öndeki programa yazılır"),
    (Opt::Lyrics, "Müzik sayfasında sözler", "Şarkının adı lrclib.net'e sorulur"),
    (Opt::Usage, "Ekran süresini say", "Kayıt yalnızca bu bilgisayarda durur"),
    (Opt::Boot, "Windows ile başlat", "Bilgisayar açılınca ada da açılır"),
    (Opt::Update, "Yeni sürümü haber ver", "Günde bir kez github.com'a bakılır"),
];

impl Ui {
    pub fn enter_options(&mut self) {
        self.options.boot = crate::ui::boot_enabled();
    }

    fn opt(&mut self, o: Opt) -> &mut bool {
        let s = &mut self.set;
        match o {
            Opt::Date => &mut s.date,
            Opt::Hover => &mut s.hover,
            Opt::Thin => &mut s.thin,
            Opt::Music => &mut s.music,
            Opt::Words => &mut s.words,
            Opt::Levels => &mut s.levels,
            Opt::Toasts => &mut s.toasts,
            Opt::Eyes => &mut s.eyes,
            Opt::Fresh => &mut s.fresh,
            Opt::Games => &mut s.games,
            Opt::Hush => &mut s.hush,
            Opt::HushNight => &mut s.hush_night,
            Opt::Clips => &mut s.clips,
            Opt::Paste => &mut s.paste,
            Opt::Lyrics => &mut s.lyrics,
            Opt::Usage => &mut s.usage,
            Opt::Boot => &mut self.options.boot,
            Opt::Update => &mut s.update,
        }
    }

    pub fn draw_options(&mut self, p: &mut Pen) {
        p.chip("Geri", 0.0, 0.0, 56.0, 26.0, Act::OptBack, false);
        let mut x = 72.0;
        for (i, s) in SECTIONS.iter().enumerate() {
            let w = p.width(s, 12.0) + 30.0;
            p.chip(s, x, 0.0, w, 26.0, Act::OptSection(i), i == self.options.section);
            x += w + 6.0;
        }
        p.chip("Programdan çık", BODY_W - 118.0, 0.0, 118.0, 26.0, Act::Quit, false);
        let top = 36.0;
        match self.options.section {
            0 => {
                p.card(0.0, top, BODY_W, 50.0, None);
                p.bold("Renk", 16.0, top + 24.5, 13.0, INK, 80.0);
                for (i, c) in COLORS.iter().enumerate() {
                    let (cx, cy, on) = (90.0 + i as f32 * 42.0, top + 25.0, *c == accent());
                    let r = 11.0 + 1.5 * p.heat(Act::Color(i));
                    if on {
                        p.rect(cx - 15.5, cy - 15.5, 31.0, 31.0, 15.5, WHITE, 1.0);
                        p.rect(cx - 13.5, cy - 13.5, 27.0, 27.0, 13.5, (19, 19, 19), 1.0);
                    }
                    p.rect(cx - r, cy - r, 2.0 * r, 2.0 * r, r, *c, 1.0);
                    p.hot(cx - 20.0, top + 5.0, 40.0, 40.0, Act::Color(i));
                }
                self.draw_switches(p, &LOOK, top + 56.0);
            }
            1 => self.draw_switches(p, &SMALL, top),
            2 => self.draw_tab_picker(p, top),
            HUSH => {
                self.draw_switches(p, &PLAY, top);
                self.draw_quiet(p, top + 56.0);
            }
            _ => {
                self.draw_switches(p, &REST, top);
                // Alt sıradaki düğmeler satırı eşit paylaşır.
                let hidden = self.cfg.as_ref().map_or(0, |c| c.hidden.len());
                let (update, new) = self.update_label();
                let mut row = vec![(update, Act::Update, new), (if self.scanning { "Taranıyor…" } else { "Programları yenile" }.to_string(), Act::Rescan, false)];
                if hidden > 0 {
                    row.push((format!("Gizlenenleri göster ({hidden})"), Act::Unhide, false));
                }
                let n = row.len() as f32;
                let w = (BODY_W - 6.0 * (n - 1.0)) / n;
                for (i, (s, act, on)) in row.iter().enumerate() {
                    p.chip(s, i as f32 * (w + 6.0), top + 130.0, w, 34.0, *act, *on);
                }
            }
        }
    }

    fn draw_switches(&mut self, p: &mut Pen, list: &[(Opt, &str, &str)], top: f32) {
        // Altı ve daha çok seçenek sayfaya sığsın diye satırlar alçalır.
        let (w, h, gap) = if list.len() > 5 { ((BODY_W - 6.0) / 2.0, 39.0, 3.5) } else { ((BODY_W - 6.0) / 2.0, 50.0, 6.0) };
        for (i, (o, name, note)) in list.iter().enumerate() {
            let (x, y) = ((i % 2) as f32 * (w + 6.0), top + (i / 2) as f32 * (h + gap));
            let on = *self.opt(*o);
            p.card(x, y, w, h, Some(Act::Opt(*o)));
            p.bold(name, x + 16.0, y + h / 2.0 - 8.0, 13.0, INK, w - 80.0);
            p.text(note, x + 16.0, y + h / 2.0 + 8.5, 11.0, MUTE, w - 76.0);
            let (sx, sy) = (x + w - 52.0, y + h / 2.0 - 10.0);
            p.rect(sx, sy, 36.0, 20.0, 10.0, if on { accent() } else { WHITE }, if on { 1.0 } else { 0.2 });
            p.rect(if on { sx + 18.0 } else { sx + 2.0 }, sy + 2.0, 16.0, 16.0, 8.0, WHITE, 1.0);
        }
    }

    /// Kısılabilecek programlar: önce seçilmişler, sonra şu an ses çalanlar. Dosya adı, görünen ad, yol.
    fn quiet_list(&self) -> Vec<(String, String, String)> {
        let mut out: Vec<(String, String, String)> = self.set.quiet.iter().map(|(e, n)| (e.clone(), n.clone(), String::new())).collect();
        for (path, name) in self.mix_apps() {
            let exe = if path.is_empty() { crate::hush::SYSTEM.to_string() } else { file_name(path).to_lowercase() };
            match out.iter_mut().find(|o| o.0 == exe) {
                Some(o) => o.2 = path.into(),
                None => out.push((exe, name.into(), path.into())),
            }
        }
        out.truncate(QUIET_MAX.max(self.set.quiet.len()));
        out
    }

    fn draw_quiet(&mut self, p: &mut Pen, y: f32) {
        p.card(0.0, y, BODY_W, 112.0, None);
        p.bold("Kısılacak programlar", 16.0, y + 17.0, 13.0, INK, 200.0);
        let mut x = BODY_W - 10.0;
        for (n, s) in LEVELS.iter().rev() {
            let w = if *n == 0 { 64.0 } else { 46.0 };
            x -= w;
            p.chip(s, x, y + 6.0, w, 22.0, Act::QuietTo(*n), self.set.hush_to == *n);
            x -= 5.0;
        }
        p.right("Kalan ses", x - 4.0, y + 17.0, 11.5, MUTE, 60.0);
        let list = self.quiet_list();
        if list.is_empty() {
            p.center("Ses çalan bir program aç, burada görünsün", BODY_W / 2.0, y + 68.0, 12.5, false, MUTE, 1.0, 500.0);
            return;
        }
        let (w, h) = ((BODY_W - 20.0 - 18.0) / 4.0, 34.0);
        for (i, (exe, name, path)) in list.iter().enumerate().take(QUIET_MAX) {
            let (x, y) = (10.0 + (i % 4) as f32 * (w + 6.0), y + 33.0 + (i / 4) as f32 * (h + 5.0));
            let on = self.set.quiet.iter().any(|q| q.0 == *exe);
            let act = Act::Quiet(i);
            p.rect(x, y, w, h, 11.0, if on { accent() } else { WHITE }, if on { 0.24 + 0.08 * p.heat(act) } else { 0.07 + 0.08 * p.heat(act) });
            p.hot(x, y, w, h, act);
            if path.is_empty() {
                p.glyph(if exe == crate::hush::SYSTEM { '\u{E770}' } else { '\u{E767}' }, x + 18.0, y + h / 2.0, 14.0, MUTE, 1.0);
            } else {
                self.file_icon(p, path, x + 8.0, y + 7.0, 20.0);
            }
            p.text(name, x + 35.0, y + h / 2.0 - 0.5, 12.0, INK, w - if on { 58.0 } else { 42.0 });
            if on {
                p.glyph('\u{E73E}', x + w - 14.0, y + h / 2.0, 10.0, accent(), 1.0);
            }
        }
    }

    fn draw_tab_picker(&mut self, p: &mut Pen, top: f32) {
        let (w, h) = ((BODY_W - 18.0) / 4.0, 38.0);
        // Ana sayfa ve hızlı ayarlar hep durur; ayarlara oradan girilir.
        for (i, (_, g, name)) in PAGES.iter().enumerate().take(PAGES.len() - 1).skip(1) {
            let n = i - 1;
            let (x, y) = ((n % 4) as f32 * (w + 6.0), top + (n / 4) as f32 * (h + 5.0));
            let on = !self.set.tabs_off.iter().any(|t| t == name);
            let act = Act::TabShow(i);
            p.card(x, y, w, h, Some(act));
            let c = if on { INK } else { MUTE };
            p.glyph(*g, x + 24.0, y + h / 2.0, 15.0, c, if on { 1.0 } else { 0.6 });
            p.text(name, x + 44.0, y + h / 2.0 - 0.5, 12.5, c, w - 72.0);
            if on {
                p.glyph('\u{E73E}', x + w - 18.0, y + h / 2.0, 11.0, accent(), 1.0);
            }
        }
    }

    pub fn options_act(&mut self, a: Act) {
        match a {
            Act::OptBack => return self.go(crate::ui::Page::Panel),
            Act::OptSection(i) => {
                self.options.section = i;
                if i == HUSH {
                    self.ask("karisim");
                }
                return;
            }
            Act::QuietTo(n) => self.set.hush_to = n,
            Act::Quiet(i) => {
                let Some((exe, name, _)) = self.quiet_list().into_iter().nth(i) else { return };
                let n = self.set.quiet.len();
                self.set.quiet.retain(|q| q.0 != exe);
                if self.set.quiet.len() == n && n < QUIET_MAX {
                    self.set.quiet.push((exe, name));
                    // Program seçen, oyun modunu da istiyordur.
                    self.set.hush = true;
                }
            }
            Act::Color(i) => {
                self.set.accent = COLORS[i];
                set_accent(COLORS[i]);
            }
            Act::TabShow(i) => {
                let name = PAGES[i].2;
                let n = self.set.tabs_off.len();
                self.set.tabs_off.retain(|t| t != name);
                if self.set.tabs_off.len() == n {
                    self.set.tabs_off.push(name.into());
                }
            }
            Act::Rescan => self.scan(),
            Act::Update => return self.update_act(),
            Act::Unhide => {
                self.cfg().hidden.clear();
                self.save();
            }
            Act::Quit => unsafe {
                let _ = PostMessageW(Some(self.hwnd), APP_QUIT, WPARAM(0), LPARAM(0));
            },
            Act::Opt(o) => self.toggle(o),
            _ => {}
        }
        self.save_settings();
    }

    fn toggle(&mut self, o: Opt) {
        // Ekran süresinin sayacı da birlikte sıfırlanır; işi kendi sayfası yapar.
        if o == Opt::Usage {
            return self.usage_act(Act::UsageOn);
        }
        let on = !*self.opt(o);
        *self.opt(o) = on;
        match o {
            Opt::Music | Opt::Words | Opt::Levels | Opt::Toasts | Opt::Eyes | Opt::Fresh => {
                // Sözler, çalan şarkı olmadan bilinemez.
                if o == Opt::Words && on {
                    self.set.music = true;
                }
                if o == Opt::Music && !on {
                    self.set.words = false;
                }
                self.rewatch();
            }
            Opt::Thin => self.timer(T_FRONT, 100),
            Opt::Clips if !on => self.clips.forget(),
            Opt::Lyrics => self.set_lyrics(on),
            Opt::Boot => crate::ui::set_boot(on),
            _ => {}
        }
    }

    #[cfg(feature = "dev")]
    pub fn sample_options(&mut self, section: usize) {
        self.options = Options { section, boot: true };
        self.set.quiet = vec![("m.exe".into(), "Müzik".into()), ("kapali.exe".into(), "Kapalı program".into())];
        self.set.hush = true;
        self.set.tabs_off = if section == 2 { vec![PAGES[3].2.into(), PAGES[8].2.into()] } else { Vec::new() };
    }
}
