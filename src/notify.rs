//! Bildirimler sayfası ve kapalı adada görünen haberler: çalan şarkı, ses, aygıtlar.

use crate::draw::Rgb;
use crate::helper;
use crate::lang::pct;
use crate::pages::ago;
use crate::pen::*;
use crate::time::now;
use crate::ui::{Live, Tap, Ui, BODY_H, BODY_W};
use crate::watch::NOW_PX;

pub struct Row {
    order: i64,
    at: i64,
    id: String,
    app: String,
    title: String,
    body: String,
}

/// Çalan şarkının görünüşü; yalnızca kapalı adada gösterilir.
#[derive(Default)]
pub struct Playing {
    pub on: bool,
    pub art: Vec<u8>,
    pub color: Rgb,
    /// Söylenen söz; boşsa ada dar durur.
    pub line: String,
}

pub const TOAST_ROWS: f32 = 4.0;

fn parse(text: &str) -> Vec<Row> {
    text.lines()
        .filter_map(|l| {
            let v: Vec<&str> = l.splitn(6, '\t').collect();
            let [order, at, id, app, title, body] = v[..] else { return None };
            Some(Row { order: order.parse().ok()?, at: at.parse().ok()?, id: id.into(), app: app.into(), title: title.into(), body: body.into() })
        })
        .collect()
}

fn icon_key(id: &str) -> String {
    format!("shell:AppsFolder\\{id}")
}

/// Kapağın canlı renklerinin ortalaması, siyah üstünde okunacak parlaklıkta. Renksizse beyaz.
fn color_of(art: &[u8]) -> Rgb {
    let (mut sum, mut all) = ([0.0f32; 3], 0.0f32);
    for p in art.chunks_exact(4) {
        let c = [p[2] as f32, p[1] as f32, p[0] as f32];
        let (hi, lo) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
        let k = (hi - lo) * hi;
        for i in 0..3 {
            sum[i] += c[i] * k;
        }
        all += k;
    }
    if art.is_empty() || all / (art.len() as f32 / 4.0) < 600.0 {
        return (235, 235, 240);
    }
    let c = sum.map(|s| s / all);
    let up = 240.0 / c[0].max(c[1]).max(c[2]).max(1.0);
    let v = c.map(|x| (x * up + 30.0).min(255.0) as u8);
    (v[0], v[1], v[2])
}

/// Yeni bildirimin kapalı adadaki hali; tıklanınca gönderen program açılır.
fn toast_live(r: Row) -> Live {
    let text = if r.body.is_empty() { r.title } else { format!("{}: {}", r.title, r.body) };
    let tap = if r.id.is_empty() || r.id.contains("SystemToast") { Tap::Close } else { Tap::App(r.id, r.app.clone()) };
    Live { glyph: '\u{EA8F}', text, note: r.app, tap, ..Default::default() }
}

impl Ui {
    pub fn enter_toasts(&mut self) {
        self.ask("bildirimler");
    }

    /// Nöbetçiden gelen haberler. İşlenmeyen türde `false`.
    pub fn news(&mut self, kind: usize, raw: &[u8]) -> bool {
        let text = || String::from_utf8_lossy(raw).into_owned();
        match kind {
            helper::NOWART => {
                self.playing.color = color_of(raw);
                self.playing.art = if raw.len() == NOW_PX * NOW_PX * 4 { raw.to_vec() } else { Vec::new() };
            }
            helper::NOW => {
                let t = text();
                match t.split_once('\t') {
                    Some((_, on)) => {
                        self.playing.on = on == "1";
                        if !self.playing.on {
                            self.playing.line.clear();
                        }
                    }
                    None => self.playing = Playing::default(),
                }
            }
            helper::EYES => {
                self.eyes = text().lines().filter_map(|l| l.split_once('\t')).map(|(k, n)| (k == "kamera", n.to_string())).collect();
            }
            helper::WORDS => self.playing.line = text(),
            helper::LEVEL => {
                let v: Vec<i32> = text().split('\t').filter_map(|n| n.parse().ok()).collect();
                let [mic, level, mute] = v[..] else { return true };
                let live = if mic == 1 {
                    let g = if mute == 1 { '\u{EC54}' } else { '\u{E720}' };
                    Live { glyph: g, text: if mute == 1 { t!("Mikrofon kapalı", "Microphone off") } else { t!("Mikrofon açık", "Microphone on") }.into(), ..Default::default() }
                } else {
                    let off = mute == 1 || level == 0;
                    let g = if off { '\u{E74F}' } else if level < 34 { '\u{E993}' } else if level < 67 { '\u{E994}' } else { '\u{E995}' };
                    let note = if mute == 1 { t!("Kapalı", "Off").into() } else { pct(level) };
                    Live { glyph: g, note, bar: Some(if mute == 1 { 0.0 } else { level as f32 / 100.0 }), ..Default::default() }
                };
                self.brief(live, 1500);
            }
            helper::BLUE => {
                let t = text();
                let v: Vec<&str> = t.split('\t').collect();
                if let [name, on, battery] = v[..] {
                    let note = if on != "1" { t!("Ayrıldı", "Disconnected").into() } else if battery.is_empty() { t!("Bağlandı", "Connected").into() } else { tf!("%{battery} pil", "{battery}% battery") };
                    self.brief(Live { glyph: '\u{E702}', text: name.into(), note, ..Default::default() }, 3000);
                }
            }
            helper::CAPS => {
                let text = if raw == b"1" { t!("Caps Lock açık", "Caps Lock on") } else { t!("Caps Lock kapalı", "Caps Lock off") };
                self.brief(Live { glyph: '\u{E8D2}', text: text.into(), ..Default::default() }, 1500);
            }
            helper::TOAST => {
                for r in parse(&text()) {
                    // Tarayıcının "indirme bitti" bildirimi, sürüklenebilen dosyanın yerini almasın.
                    if self.showing_file() {
                        continue;
                    }
                    self.brief(toast_live(r), 4500);
                }
            }
            _ => return false,
        }
        true
    }

    /// Kaçırılsa da olur haber: ada açıkken, oyundayken ya da uyarı varken gösterilmez.
    pub fn brief(&mut self, live: Live, ms: u32) {
        self.follow();
        if !self.full && !self.open && !self.alarmed() {
            self.show_live(live, ms);
        }
    }

    pub fn toasts_came(&mut self, text: &str) {
        let hidden = self.set.toasts_after;
        self.toasts = Some(parse(text).into_iter().filter(|r| r.order > hidden).collect());
        self.toast_icons();
    }

    pub fn toast_icons(&mut self) {
        let first = self.scroll_to.max(0.0) as usize;
        let need = self.toasts.iter().flatten().skip(first).take(6).map(|r| icon_key(&r.id)).collect();
        self.want_icons(need);
    }

    pub fn draw_toasts(&mut self, p: &mut Pen) {
        p.bold(t!("Bildirimler", "Notifications"), 4.0, 14.0, 13.5, INK, 200.0);
        p.chip(t!("Windows'ta aç", "Open in Windows"), BODY_W - 194.0, 1.0, 112.0, 26.0, Act::ToastCenter, false);
        p.chip(t!("Temizle", "Clear"), BODY_W - 76.0, 1.0, 76.0, 26.0, Act::ToastClear, false);
        let Some(rows) = self.toasts.as_ref().filter(|r| !r.is_empty()) else {
            p.glyph('\u{EA8F}', BODY_W / 2.0, 86.0, 30.0, MUTE, 0.6);
            let s = if self.toasts.is_some() { t!("Yeni bildirim yok", "No new notifications") } else { t!("Bildirimler okunuyor…", "Reading notifications…") };
            p.center(s, BODY_W / 2.0, 124.0, 14.0, false, MUTE, 1.0, 400.0);
            return;
        };
        let (rh, top, now) = (42.0, 35.0, now());
        let old = p.clip(0.0, top, BODY_W, BODY_H - top);
        let first = self.scroll.floor().max(0.0) as usize;
        for (i, r) in rows.iter().enumerate().skip(first).take(TOAST_ROWS as usize + 2) {
            let y = top + (i as f32 - self.scroll) * rh;
            p.rect(0.0, y + 1.5, BODY_W, rh - 3.0, 11.0, WHITE, 0.06 + 0.08 * p.heat(Act::Toast(i)));
            p.hot(0.0, y, BODY_W, rh, Act::Toast(i));
            self.file_icon(p, &icon_key(&r.id), 11.0, y + 9.0, 24.0);
            let tw = p.right(&format!("{}  {}", r.app, ago(now - r.at)), BODY_W - 14.0, y + 14.0, 11.0, MUTE, 220.0);
            p.bold(&r.title, 46.0, y + 14.0, 12.5, INK, BODY_W - 74.0 - tw);
            p.text(&r.body, 46.0, y + 29.5, 11.5, MUTE, BODY_W - 62.0);
        }
        p.c.clip = old;
    }

    pub fn toasts_act(&mut self, a: Act) {
        match a {
            Act::Toast(i) => {
                let Some((id, app)) = self.toasts.as_ref().and_then(|t| t.get(i)).map(|r| (r.id.clone(), r.app.clone())) else { return };
                self.open_app(&id, app);
            }
            Act::ToastClear => {
                // Windows'un kendi listesine dokunulmaz, yalnızca adada gizlenir.
                if let Some(top) = self.toasts.iter().flatten().map(|r| r.order).max() {
                    self.set.toasts_after = top;
                    self.save_settings();
                    self.toasts = Some(Vec::new());
                    self.scroll_to = 0.0;
                }
            }
            Act::ToastCenter => self.launch_quietly("git", "ms-actioncenter:"),
            _ => {}
        }
    }

    /// Bildirimi gönderen programı açar ya da açıksa öne getirir.
    pub fn open_app(&mut self, id: &str, app: String) {
        self.launch("ac", id, Live { glyph: '\u{EA8F}', text: app, note: t!("Açılıyor", "Opening").into(), ..Default::default() });
    }

    pub fn toast_count(&self) -> usize {
        self.toasts.as_ref().map_or(0, Vec::len)
    }

    #[cfg(feature = "dev")]
    pub fn sample_toasts(&mut self) {
        let t = now();
        let row = |o: i64, s: i64, app: &str, title: &str, body: &str| format!("{o}\t{}\t{app}\t{app}\t{title}\t{body}\n", t - s);
        self.toasts_came(
            &(row(9, 40, "Sohbet", "Deniz", "Akşam oyuna geliyor musun?")
                + &row(8, 1500, "Posta", "Kargonuz yola çıktı", "Teslimat yarın 10:00 ile 14:00 arasında")
                + &row(7, 9000, "Tarayıcı", "İndirme tamamlandı", "")
                + &row(6, 90000, "Windows", "Güncelleme hazır", "Uygun olduğunda yeniden başlat")),
        );
        self.playing = Playing { on: true, ..Default::default() };
        let art: Vec<u8> = (0..NOW_PX * NOW_PX).flat_map(|i| [200 - (i / NOW_PX) as u8, 90, 60 + (i % NOW_PX) as u8, 255]).collect();
        self.playing.color = color_of(&art);
        self.playing.art = art;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bildirime_tiklayinca_programi_acar() {
        let tap = |line: &str| toast_live(parse(line).remove(0)).tap;
        assert_eq!(tap("5\t100\tSohbet_x!App\tSohbet\tDeniz\tGeliyor musun?\n"), Tap::App("Sohbet_x!App".into(), "Sohbet".into()));
        // Windows'un kendi uyarılarının açılacak bir programı yoktur.
        assert_eq!(tap("6\t100\tWindows.SystemToast.SecurityAndMaintenance\tWindows\tGüncelleme\t\n"), Tap::Close);
    }

    #[test]
    fn kapagin_rengi() {
        let solid = |b, g, r| [b, g, r, 255u8].repeat(16);
        let (r, g, b) = color_of(&solid(20, 20, 120));
        assert!(r > 230 && g < 120 && b < 120);
        assert_eq!(color_of(&solid(90, 90, 90)), (235, 235, 240));
        assert_eq!(color_of(&[]), (235, 235, 240));
    }
}
