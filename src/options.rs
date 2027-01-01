//! Adanın ayarları: renk, küçük adada görünenler, sekmeler ve genel davranış.

use crate::draw::Rgb;
use crate::lang::{pick, Two};
use crate::pages::file_name;
use crate::pen::*;
use crate::claude;
use crate::ui::{Ui, APP_QUIT, BODY_W, PAGES, T_FRONT};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

#[derive(Default)]
pub struct Options {
    section: usize,
    boot: bool,
    /// "Ekler" bölümünde olan bitenin açıklaması.
    note: String,
}

const SECTIONS: [Two; 6] = [("Görünüm", "Look"), ("Küçük ada", "Small island"), ("Sekmeler", "Tabs"), ("Oyun modu", "Game mode"), ("Genel", "General"), ("Ekler", "Extras")];
const HUSH: usize = 3;
const EXTRA: usize = 5;
/// Oyun modunda kısılan programların düzeyi.
const LEVELS: [(u32, Two); 4] = [(0, ("Sustur", "Mute")), (10, ("%10", "10%")), (20, ("%20", "20%")), (50, ("%50", "50%"))];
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
    Battery,
    Caps,
    Claude,
}

const LOOK: [(Opt, Two, Two); 3] = [
    (Opt::Date, ("Tarihi göster", "Show the date"), ("Küçük adada saatin yanında gün durur", "Next to the clock on the small island")),
    (Opt::Hover, ("Üstüne gelince aç", "Open on hover"), ("Kapalıysa ada yalnızca tıklayınca açılır", "If off, the island opens only on click")),
    (Opt::Thin, ("İnce çizgi ol", "Shrink to a thin line"), ("Önde büyütülmüş pencere varken incelir", "While a maximised window is in front")),
];
const SMALL: [(Opt, Two, Two); 8] = [
    (Opt::Music, ("Çalan şarkı", "Playing song"), ("Kapak resmi ve ses çubukları", "Cover art and sound bars")),
    (Opt::Words, ("Şarkı sözleri", "Lyrics"), ("Söylenen satır; internetten aranır", "The line being sung; looked up online")),
    (Opt::Levels, ("Ses ve aygıtlar", "Volume and devices"), ("Ses değişince, Bluetooth aygıtı bağlanınca", "Volume changes and Bluetooth connections")),
    (Opt::Toasts, ("Bildirimler", "Notifications"), ("Gelen bildirim kısa süre adada görünür", "Shown on the island for a moment")),
    (Opt::Eyes, ("Mikrofon ve kamera noktası", "Microphone and camera dot"), ("Bir program kullanırken yanar", "Lit while an app is using them")),
    (Opt::Fresh, ("İnen dosyalar", "Downloaded files"), ("İndirme bitince görünür, sürüklenebilir", "Shown when done, ready to drag")),
    (Opt::Games, ("Oyun özeti", "Game summary"), ("Oyundan çıkınca süre ve gelen bildirimler", "Play time and missed notifications")),
    (Opt::Battery, ("Dizüstü pili", "Laptop battery"), ("Fişe takınca, çıkarınca ve azalınca", "When plugged in, unplugged or low")),
];
const PLAY: [(Opt, Two, Two); 2] = [
    (Opt::Hush, ("Oyun modu", "Game mode"), ("Oyuna girince açılır, çıkınca geri alınır", "On when a game starts, undone when it ends")),
    (Opt::HushNight, ("Gece ışığını kapat", "Turn off night light"), ("Oyunda renkler sararmasın", "Keeps game colours from turning yellow")),
];
const REST: [(Opt, Two, Two); 6] = [
    (Opt::Clips, ("Kopyaladıklarımı hatırla", "Remember what I copy"), ("Yazı, resim ve dosyalar Pano'da durur", "Text, images and files stay in Clipboard")),
    (Opt::Paste, ("Seçince hemen yapıştır", "Paste right away"), ("Pano'dan seçilen öndeki programa yazılır", "Clipboard picks go into the front app")),
    (Opt::Lyrics, ("Müzik sayfasında sözler", "Lyrics on the Music page"), ("Şarkının adı lrclib.net'e sorulur", "The song name is sent to lrclib.net")),
    (Opt::Usage, ("Ekran süresini say", "Count screen time"), ("Kayıt yalnızca bu bilgisayarda durur", "Kept only on this computer")),
    (Opt::Boot, ("Windows ile başlat", "Start with Windows"), ("Bilgisayar açılınca ada da açılır", "The island opens with the computer")),
    (Opt::Update, ("Yeni sürümü haber ver", "Tell me about new versions"), ("Günde bir kez github.com'a bakılır", "Checks github.com once a day")),
];

const MORE: [(Opt, Two, Two); 2] = [
    (Opt::Caps, ("Caps Lock göstergesi", "Caps Lock indicator"), ("Tuşa basınca açık mı kapalı mı görünür", "Shows on or off when you press the key")),
    (Opt::Claude, ("Claude Code", "Claude Code"), ("İzin isteklerini adadan yanıtla", "Answer its permission requests here")),
];

impl Ui {
    pub fn enter_options(&mut self) {
        self.options.boot = crate::ui::boot_enabled();
        self.options.note.clear();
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
            Opt::Battery => &mut s.battery,
            Opt::Caps => &mut s.caps,
            Opt::Claude => &mut s.claude,
        }
    }

    pub fn draw_options(&mut self, p: &mut Pen) {
        p.chip(t!("Geri", "Back"), 0.0, 0.0, 56.0, 26.0, Act::OptBack, false);
        let mut x = 72.0;
        for (i, s) in SECTIONS.iter().enumerate() {
            let s = pick(*s);
            let w = p.width(s, 12.0) + 22.0;
            p.chip(s, x, 0.0, w, 26.0, Act::OptSection(i), i == self.options.section);
            x += w + 5.0;
        }
        p.chip(t!("Çık", "Quit"), BODY_W - 52.0, 0.0, 52.0, 26.0, Act::Quit, false);
        let top = 36.0;
        match self.options.section {
            0 => {
                p.card(0.0, top, BODY_W, 50.0, None);
                p.bold(t!("Renk", "Colour"), 16.0, top + 24.5, 13.0, INK, 80.0);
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
            EXTRA => {
                let w = (BODY_W - 12.0) / 3.0;
                let cards = [(t!("Kısayol", "Shortcut"), self.hotkey_name().to_string(), Act::Hotkey), (t!("Ekran", "Display"), self.screen_name(), Act::Screen), (t!("Dil", "Language"), t!("Türkçe", "English").to_string(), Act::Lang)];
                for (i, (name, value, act)) in cards.iter().enumerate() {
                    let x = i as f32 * (w + 6.0);
                    p.card(x, top, w, 50.0, Some(*act));
                    p.bold(name, x + 16.0, top + 17.0, 13.0, INK, w - 50.0);
                    p.text(value, x + 16.0, top + 33.5, 11.5, accent(), w - 50.0);
                    p.glyph('\u{E76C}', x + w - 20.0, top + 25.0, 10.0, MUTE, 1.0);
                }
                self.draw_switches(p, &MORE, top + 56.0);
                let note = if self.options.note.is_empty() { t!("Claude Code açılınca onun ayar dosyasına iki kanca eklenir, kapatınca silinir", "Turning on Claude Code adds two hooks to its settings file, turning it off removes them") } else { &self.options.note };
                p.text(note, 4.0, top + 126.0, 12.0, if self.options.note.is_empty() { MUTE } else { ORANGE }, BODY_W - 8.0);
            }
            _ => {
                self.draw_switches(p, &REST, top);
                // Alt sıradaki düğmeler satırı eşit paylaşır.
                let hidden = self.cfg.as_ref().map_or(0, |c| c.hidden.len());
                let (update, new) = self.update_label();
                let mut row = vec![(update, Act::Update, new), (if self.scanning { t!("Taranıyor…", "Scanning…") } else { t!("Programları yenile", "Refresh apps") }.to_string(), Act::Rescan, false)];
                if hidden > 0 {
                    row.push((tf!("Gizlenenleri göster ({hidden})", "Show hidden ({hidden})"), Act::Unhide, false));
                }
                let n = row.len() as f32;
                let w = (BODY_W - 6.0 * (n - 1.0)) / n;
                for (i, (s, act, on)) in row.iter().enumerate() {
                    p.chip(s, i as f32 * (w + 6.0), top + 130.0, w, 34.0, *act, *on);
                }
            }
        }
    }

    fn draw_switches(&mut self, p: &mut Pen, list: &[(Opt, Two, Two)], top: f32) {
        // Altı ve daha çok seçenek sayfaya sığsın diye satırlar alçalır.
        let (w, h, gap) = if list.len() > 5 { ((BODY_W - 6.0) / 2.0, 39.0, 3.5) } else { ((BODY_W - 6.0) / 2.0, 50.0, 6.0) };
        for (i, (o, name, note)) in list.iter().enumerate() {
            let (x, y) = ((i % 2) as f32 * (w + 6.0), top + (i / 2) as f32 * (h + gap));
            let on = *self.opt(*o);
            p.card(x, y, w, h, Some(Act::Opt(*o)));
            p.bold(pick(*name), x + 16.0, y + h / 2.0 - 8.0, 13.0, INK, w - 80.0);
            p.text(pick(*note), x + 16.0, y + h / 2.0 + 8.5, 11.0, MUTE, w - 76.0);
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
        p.bold(t!("Kısılacak programlar", "Apps to turn down"), 16.0, y + 17.0, 13.0, INK, 200.0);
        let mut x = BODY_W - 10.0;
        for (n, s) in LEVELS.iter().rev() {
            let w = if *n == 0 { 64.0 } else { 46.0 };
            x -= w;
            p.chip(pick(*s), x, y + 6.0, w, 22.0, Act::QuietTo(*n), self.set.hush_to == *n);
            x -= 5.0;
        }
        p.right(t!("Kalan ses", "Volume left"), x - 4.0, y + 17.0, 11.5, MUTE, 60.0);
        let list = self.quiet_list();
        if list.is_empty() {
            p.center(t!("Ses çalan bir program aç, burada görünsün", "Open an app that plays sound and it appears here"), BODY_W / 2.0, y + 68.0, 12.5, false, MUTE, 1.0, 500.0);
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
            let on = !self.set.tabs_off.iter().any(|t| t == name.0);
            let act = Act::TabShow(i);
            p.card(x, y, w, h, Some(act));
            let c = if on { INK } else { MUTE };
            p.glyph(*g, x + 24.0, y + h / 2.0, 15.0, c, if on { 1.0 } else { 0.6 });
            p.text(pick(*name), x + 44.0, y + h / 2.0 - 0.5, 12.5, c, w - 72.0);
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
                let name = PAGES[i].2 .0;
                let n = self.set.tabs_off.len();
                self.set.tabs_off.retain(|t| t != name);
                if self.set.tabs_off.len() == n {
                    self.set.tabs_off.push(name.into());
                }
            }
            Act::Hotkey => {
                let taken = self.next_hotkey();
                self.options.note = if taken > 0 { t!("Başka programların kullandığı kısayollar atlandı", "Shortcuts used by other apps were skipped").into() } else { String::new() };
            }
            Act::Screen => {
                self.next_screen();
                self.place();
            }
            Act::Lang => self.next_lang(),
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

    /// Yazılar hemen değişir; yardımcı süreçler yeni dille baştan başlar.
    fn next_lang(&mut self) {
        self.set.english = !self.set.english;
        crate::lang::set(self.set.english);
        self.renew_helpers();
    }

    fn toggle(&mut self, o: Opt) {
        // Ekran süresinin sayacı da birlikte sıfırlanır; işi kendi sayfası yapar.
        if o == Opt::Usage {
            return self.usage_act(Act::UsageOn);
        }
        let on = !*self.opt(o);
        if o == Opt::Claude {
            self.options.note.clear();
            if let Err(why) = claude::install(on) {
                self.options.note = why.into();
                return;
            }
        }
        *self.opt(o) = on;
        match o {
            Opt::Music | Opt::Words | Opt::Levels | Opt::Toasts | Opt::Eyes | Opt::Fresh | Opt::Caps => {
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
            Opt::Claude if !on => self.claude_off(),
            _ => {}
        }
    }

    #[cfg(feature = "dev")]
    pub fn sample_options(&mut self, section: usize) {
        self.options = Options { section, boot: true, ..Default::default() };
        self.set.quiet = vec![("m.exe".into(), "Müzik".into()), ("kapali.exe".into(), "Kapalı program".into())];
        self.set.hush = true;
        self.set.tabs_off = if section == 2 { vec![PAGES[3].2 .0.into(), PAGES[8].2 .0.into()] } else { Vec::new() };
    }
}
