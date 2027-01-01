//! Hızlı ayarlar ve ses karıştırıcısı.

use crate::lang::{pct, pick, Two};
use crate::pen::*;
use crate::ui::{Live, Ui, BODY_H, BODY_W};

struct Out {
    id: String,
    name: String,
    on: bool,
}

struct App {
    path: String,
    name: String,
    level: f32,
    mute: bool,
}

#[derive(Default)]
pub struct Panel {
    /// Gece ışığı, koyu tema, mikrofon kapalı mı, etkin nokta. Bilinmeyen -2, olmayan -1.
    switches: Option<[i32; 4]>,
    pub mixing: bool,
    outs: Vec<Out>,
    apps: Vec<App>,
}

pub const MIX_ROWS: f32 = 5.0;

/// Karedeki sırasına göre: simge, ad, ne yapar.
const TILES: [(char, Two, Tile); 12] = [
    ('\u{E701}', ("Wi-Fi", "Wi-Fi"), Tile::Wifi),
    ('\u{E702}', ("Bluetooth", "Bluetooth"), Tile::Bluetooth),
    ('\u{E708}', ("Gece ışığı", "Night light"), Tile::Switch(0)),
    ('\u{E793}', ("Koyu tema", "Dark mode"), Tile::Switch(1)),
    ('\u{E720}', ("Mikrofon", "Microphone"), Tile::Switch(2)),
    ('\u{E709}', ("Uçak modu", "Airplane"), Tile::Open("ms-settings:network-airplanemode")),
    ('\u{EC8A}', ("Etkin nokta", "Hotspot"), Tile::Switch(3)),
    ('\u{F7ED}', ("Ekran alıntısı", "Snip"), Tile::Open("ms-screenclip:")),
    ('\u{EBC6}', ("Yansıt", "Project"), Tile::Open("DisplaySwitch.exe")),
    ('\u{ED1F}', ("Canlı altyazı", "Captions"), Tile::Open("LiveCaptions.exe")),
    ('\u{E776}', ("Erişilebilirlik", "Accessibility"), Tile::Open("ms-settings:easeofaccess")),
    ('\u{E72E}', ("Kilitle", "Lock"), Tile::Lock),
];

#[derive(Clone, Copy)]
enum Tile {
    Wifi,
    Bluetooth,
    Switch(usize),
    Open(&'static str),
    Lock,
}

const NAMES: [&str; 4] = ["gece", "koyu", "mik", "nokta"];

impl Ui {
    pub fn enter_panel(&mut self) {
        self.panel.mixing = false;
        for q in ["sesoku", "parlak", "radyo", "anahtar"] {
            self.ask(q);
        }
    }

    pub fn switches_came(&mut self, text: &str) {
        let v: Vec<i32> = text.split('\t').filter_map(|n| n.parse().ok()).collect();
        self.panel.switches = v.try_into().ok();
    }

    pub fn mix_came(&mut self, text: &str) {
        // Sürgü tutulurken gelen eski düzey, tutulanı geri zıplatmasın.
        if self.holding() {
            return;
        }
        let (mut outs, mut apps) = (Vec::new(), Vec::new());
        for l in text.lines() {
            let v: Vec<&str> = l.split('\t').collect();
            match v[..] {
                ["cikis", id, name, on] => outs.push(Out { id: id.into(), name: name.into(), on: on == "1" }),
                ["prog", path, name, level, mute, _] => apps.push(App { path: path.into(), name: name.into(), level: level.parse().unwrap_or(0.0), mute: mute == "1" }),
                _ => {}
            }
        }
        self.panel.outs = outs;
        self.panel.apps = apps;
        self.want_icons(self.panel.apps.iter().map(|a| a.path.clone()).collect());
    }

    /// Ses çalan programlar: yol ve ad.
    pub fn mix_apps(&self) -> impl Iterator<Item = (&str, &str)> {
        self.panel.apps.iter().map(|a| (a.path.as_str(), a.name.as_str()))
    }

    pub fn mix_count(&self) -> f32 {
        if self.panel.mixing { self.panel.apps.len() as f32 } else { 0.0 }
    }

    pub fn draw_panel(&mut self, p: &mut Pen) {
        if self.panel.mixing {
            return self.draw_mixer(p);
        }
        let w = 292.0;
        p.card(0.0, 0.0, w, 66.0, None);
        let (v, mute) = self.data.volume.unwrap_or((0.0, false));
        p.glyph(if mute { '\u{E74F}' } else { '\u{E767}' }, 24.0, 21.0, 14.0, INK, 0.75 + 0.25 * p.heat(Act::Mute));
        p.hot(8.0, 6.0, 32.0, 30.0, Act::Mute);
        p.bold(t!("Ses", "Volume"), 44.0, 20.5, 13.0, INK, 120.0);
        if self.data.volume.is_some() {
            p.right(&if mute { t!("Kapalı", "Off").into() } else { pct(format_args!("{v:.0}")) }, w - 100.0, 20.5, 12.0, MUTE, 80.0);
            p.slider(18.0, 46.0, w - 36.0, if mute { 0.0 } else { v / 100.0 }, Act::Volume);
        }
        p.chip(t!("Karıştırıcı", "Mixer"), w - 90.0, 8.0, 80.0, 24.0, Act::Mixer, false);
        p.card(0.0, 74.0, w, 66.0, None);
        p.glyph('\u{E706}', 24.0, 95.0, 14.0, INK, 0.75);
        p.bold(t!("Parlaklık", "Brightness"), 44.0, 94.5, 13.0, INK, 120.0);
        match self.data.bright {
            Some(b) if b >= 0.0 => {
                p.right(&pct(format_args!("{b:.0}")), w - 16.0, 94.5, 12.0, MUTE, 80.0);
                p.slider(18.0, 120.0, w - 36.0, b / 100.0, Act::Bright);
            }
            b => {
                p.text(if b.is_some() { t!("Bu monitör uzaktan ayarlanamıyor", "This monitor cannot be adjusted remotely") } else { t!("Monitöre soruluyor…", "Asking the monitor…") }, 18.0, 120.0, 12.0, MUTE, w - 36.0);
            }
        }
        p.card(0.0, 148.0, w, 56.0, Some(Act::Gear));
        p.glyph('\u{E713}', 24.0, 176.0, 15.0, INK, 0.75);
        p.bold(t!("Ada ayarları", "Island settings"), 44.0, 167.5, 13.0, INK, 200.0);
        p.text(t!("Renk, sekmeler, müzik, bildirim, başlangıç", "Colour, tabs, music, notifications, startup"), 44.0, 185.0, 11.5, MUTE, 240.0);

        let (wifi, bt) = self.data.radio.unwrap_or((-2, -2));
        let sw = self.panel.switches.unwrap_or([-2; 4]);
        let (tw, th, gap) = ((BODY_W - w - 10.0 - 18.0) / 4.0, 64.0, 6.0);
        for (i, (g, name, kind)) in TILES.iter().enumerate() {
            let state = match kind {
                Tile::Wifi => Some(wifi),
                Tile::Bluetooth => Some(bt),
                Tile::Switch(s) => Some(sw[*s]),
                _ => None,
            };
            let mic = matches!(kind, Tile::Switch(2));
            // Mikrofon açıkken değil, kapatılmışken vurgulanır: dikkat çekmesi gereken odur.
            let on = state == Some(1);
            let note = match state {
                Some(1) if mic => t!("Kapalı", "Off"),
                Some(0) if mic => t!("Açık", "On"),
                Some(1) => t!("Açık", "On"),
                Some(0) => t!("Kapalı", "Off"),
                Some(-1) => t!("Yok", "None"),
                Some(_) => "…",
                None => "",
            };
            let act = Act::Quick(i);
            let (x, y) = (w + 10.0 + (i % 4) as f32 * (tw + gap), (i / 4) as f32 * (th + gap));
            let heat = p.heat(act);
            if on {
                p.rect(x, y, tw, th, 14.0, if mic { ORANGE } else { accent() }, 0.88 + 0.12 * heat);
            } else {
                p.rect(x, y, tw, th, 14.0, WHITE, 0.075 + 0.085 * heat);
            }
            let (c, soft) = if on { (BLACK, BLACK) } else { (INK, MUTE) };
            let dim = if state == Some(-1) { 0.45 } else { 1.0 };
            let up = if note.is_empty() { 4.0 } else { 0.0 };
            p.glyph(if mic && on { '\u{EC54}' } else { *g }, x + tw / 2.0, y + 19.0 + up, 17.0, c, dim);
            p.center(pick(*name), x + tw / 2.0, y + 39.0 + up, 10.5, true, c, dim, tw - 4.0);
            p.center(note, x + tw / 2.0, y + 53.0, 10.0, false, soft, dim, tw - 6.0);
            p.hot(x, y, tw, th, act);
        }
    }

    fn draw_mixer(&self, p: &mut Pen) {
        let (w, m) = (252.0, &self.panel);
        p.card(0.0, 0.0, w, BODY_H, None);
        p.chip(t!("Geri", "Back"), 10.0, 9.0, 56.0, 24.0, Act::MixBack, false);
        p.bold(t!("Ses çıkışı", "Output"), 78.0, 20.5, 13.0, INK, 160.0);
        for (i, o) in m.outs.iter().take(6).enumerate() {
            let y = 42.0 + i as f32 * 26.5;
            let heat = p.heat(Act::Output(i));
            if o.on || heat > 0.0 {
                p.rect(8.0, y, w - 16.0, 25.0, 9.0, WHITE, if o.on { 0.12 } else { 0.08 * heat });
            }
            p.text(&o.name, 34.0, y + 12.0, 12.0, if o.on { INK } else { MUTE }, w - 50.0);
            if o.on {
                p.glyph('\u{E73E}', 21.0, y + 12.5, 10.5, accent(), 1.0);
            }
            p.hot(8.0, y, w - 16.0, 26.0, Act::Output(i));
        }
        let (x0, w) = (w + 10.0, BODY_W - w - 10.0);
        p.card(x0, 0.0, w, BODY_H, None);
        p.bold(t!("Programlar", "Apps"), x0 + 16.0, 20.5, 13.0, INK, 160.0);
        if m.apps.is_empty() {
            p.center(t!("Ses çalan program yok", "No app is playing sound"), x0 + w / 2.0, 110.0, 12.5, false, MUTE, 1.0, w - 20.0);
        }
        let (top, rh) = (38.0, 32.5);
        let old = p.clip(x0, top, w, BODY_H - top - 2.0);
        let first = self.scroll.floor().max(0.0) as usize;
        for (i, a) in m.apps.iter().enumerate().skip(first).take(MIX_ROWS as usize + 1) {
            let cy = top + (i as f32 - self.scroll) * rh + rh / 2.0;
            if a.path.is_empty() {
                p.glyph('\u{E770}', x0 + 26.0, cy, 15.0, MUTE, 1.0);
            } else {
                self.file_icon(p, &a.path, x0 + 16.0, cy - 10.0, 20.0);
            }
            p.text(&a.name, x0 + 46.0, cy - 0.5, 12.0, INK, 118.0);
            p.glyph(if a.mute { '\u{E74F}' } else { '\u{E767}' }, x0 + 182.0, cy, 13.0, INK, 0.65 + 0.35 * p.heat(Act::AppMute(i)));
            p.hot(x0 + 168.0, cy - 14.0, 28.0, 28.0, Act::AppMute(i));
            p.slider(x0 + 204.0, cy, w - 262.0, if a.mute { 0.0 } else { a.level / 100.0 }, Act::AppVol(i));
            p.right(&if a.mute { t!("Kapalı", "Off").into() } else { pct(format_args!("{:.0}", a.level)) }, x0 + w - 12.0, cy - 0.5, 11.0, MUTE, 42.0);
        }
        p.c.clip = old;
    }

    /// Sürgüyle değişen program sesi; `due` ise yardımcıya da söylenir.
    pub fn app_volume(&mut self, i: usize, f: f32, due: bool) {
        if let Some(a) = self.panel.apps.get_mut(i) {
            a.level = (f * 100.0).round();
            a.mute = false;
            let line = format!("pses {} {}", a.level, a.path);
            if due {
                self.ask(&line);
            }
        }
    }

    pub fn panel_act(&mut self, a: Act) {
        match a {
            Act::Quick(i) => {
                let (g, name, kind) = TILES[i];
                match kind {
                    Tile::Wifi | Tile::Bluetooth => {
                        let (wifi, bt) = self.data.radio.unwrap_or((-1, -1));
                        let (name, now) = if matches!(kind, Tile::Wifi) { ("wifi", wifi) } else { ("bt", bt) };
                        if now >= 0 {
                            self.ask(&format!("radyo {name} {}", 1 - now));
                        }
                    }
                    Tile::Switch(s) => {
                        let Some(v) = self.panel.switches.as_mut().map(|v| &mut v[s]).filter(|v| **v >= 0) else { return };
                        *v = 1 - *v;
                        let line = format!("{} {v}", NAMES[s]);
                        self.ask(&line);
                    }
                    Tile::Open("ms-screenclip:") => self.launch_quietly("git", "ms-screenclip:"),
                    Tile::Open(uri) => self.launch("git", uri, Live { glyph: g, text: pick(name).into(), note: t!("Açılıyor", "Opening").into(), ..Default::default() }),
                    Tile::Lock => unsafe {
                        self.close();
                        let _ = windows::Win32::System::Shutdown::LockWorkStation();
                    },
                }
            }
            Act::Mixer => {
                self.panel.mixing = true;
                (self.scroll, self.scroll_to) = (0.0, 0.0);
                self.ask("karisim");
            }
            Act::MixBack => {
                self.panel.mixing = false;
                (self.scroll, self.scroll_to) = (0.0, 0.0);
            }
            Act::Output(i) => {
                let Some(id) = self.panel.outs.get(i).filter(|o| !o.on).map(|o| o.id.clone()) else { return };
                self.panel.outs.iter_mut().enumerate().for_each(|(k, o)| o.on = k == i);
                self.ask(&format!("cikis {id}"));
            }
            Act::AppMute(i) => {
                if let Some(a) = self.panel.apps.get_mut(i) {
                    a.mute ^= true;
                    let line = format!("psus {} {}", a.mute as u8, a.path);
                    self.ask(&line);
                }
            }
            _ => {}
        }
    }

    #[cfg(feature = "dev")]
    pub fn sample_panel(&mut self) {
        self.switches_came("1\t1\t1\t-1");
        self.mix_came(
            "cikis\ta\tHoparlör (Örnek Ses Aygıtı)\t0\ncikis\tb\tKulaklık (Örnek Kulaklık)\t1\ncikis\tc\tMonitör (HDMI)\t0\n\
             prog\tC:\\m.exe\tMüzik\t80\t0\t1\nprog\tC:\\t.exe\tTarayıcı\t100\t0\t1\nprog\tC:\\s.exe\tSohbet uygulaması\t45\t1\t0\nprog\t\tSistem sesleri\t60\t0\t0\n",
        );
    }
}
