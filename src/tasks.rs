//! Görev yöneticisi sayfası: bilgisayarın yükü ve onu kullanan programlar.

use crate::lang::{dec, pct, pick, Two};
use crate::pen::*;
use crate::ui::{Ui, BODY_H, BODY_W};
use std::collections::VecDeque;

pub struct Row {
    exe: String,
    title: String,
    cpu: f32,
    mem: u64,
    gpu: f32,
    vital: bool,
    path: String,
}

#[derive(Default)]
pub struct Tasks {
    /// İşlemci, bellek (0..1), ekran kartı, disk ve internet geçmişi.
    past: [VecDeque<f32>; 5],
    text: [String; 5],
    note: [String; 5],
    rows: Vec<Row>,
    sort: usize,
    /// Kapatılmak istenen program ve kaçıncı basışta olduğu.
    ending: Option<(String, u8)>,
}

const PAST: usize = 48;
pub const TASK_ROWS: f32 = 4.0;
const NAMES: [Two; 5] = [("İşlemci", "CPU"), ("Bellek", "Memory"), ("Ekran kartı", "GPU"), ("Disk", "Disk"), ("İnternet", "Internet")];

fn speed(b: f32) -> String {
    let mb = b / (1 << 20) as f32;
    if mb >= 10.0 {
        tf!("{mb:.0} MB/sn", "{mb:.0} MB/s")
    } else if mb >= 0.1 {
        dec(tf!("{mb:.1} MB/sn", "{mb:.1} MB/s"))
    } else {
        tf!("{:.0} KB/sn", "{:.0} KB/s", b / 1024.0)
    }
}

pub fn mem_text(b: u64) -> String {
    let mb = b as f64 / (1 << 20) as f64;
    if mb >= 1000.0 { dec(format!("{:.1} GB", mb / 1024.0)) } else { format!("{mb:.0} MB") }
}

impl Tasks {
    pub fn count(&self) -> usize {
        self.rows.len()
    }

    fn arrange(&mut self) {
        match self.sort {
            0 => self.rows.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.mem.cmp(&a.mem))),
            1 => self.rows.sort_by_key(|r| std::cmp::Reverse(r.mem)),
            _ => self.rows.sort_by(|a, b| b.gpu.total_cmp(&a.gpu).then(b.mem.cmp(&a.mem))),
        }
    }
}

impl Ui {
    pub fn tasks_came(&mut self, text: &str) {
        let t = &mut self.tasks;
        let mut lines = text.lines();
        let v: Vec<f32> = lines.next().unwrap_or("").split('\t').filter_map(|n| n.parse().ok()).collect();
        let [cpu, used, total, gpu, disk, down, up] = v[..] else { return };
        for (p, x) in t.past.iter_mut().zip([cpu / 100.0, used / total.max(1.0), gpu / 100.0, disk, down + up]) {
            p.push_back(x);
            if p.len() > PAST {
                p.pop_front();
            }
        }
        t.text = [pct(format_args!("{cpu:.0}")), pct(format_args!("{:.0}", used / total.max(1.0) * 100.0)), pct(format_args!("{gpu:.0}")), speed(disk), speed(down)];
        t.note = [String::new(), mem_text(used as u64), String::new(), String::new(), format!("↑ {}", speed(up))];
        t.rows = lines
            .filter_map(|l| {
                let v: Vec<&str> = l.splitn(7, '\t').collect();
                let [exe, title, cpu, mem, gpu, vital, path] = v[..] else { return None };
                Some(Row { exe: exe.into(), title: title.into(), cpu: cpu.parse().ok()?, mem: mem.parse().ok()?, gpu: gpu.parse().ok()?, vital: vital == "1", path: path.into() })
            })
            .collect();
        t.arrange();
        if t.ending.as_ref().is_some_and(|e| !t.rows.iter().any(|r| r.exe == e.0)) {
            t.ending = None;
        }
        self.task_icons();
    }

    /// Yalnızca görünen satırların simgesi istenir.
    fn task_icons(&mut self) {
        let first = self.scroll_to.max(0.0) as usize;
        let need: Vec<String> = self.tasks.rows.iter().skip(first).take(6).map(|r| r.path.clone()).collect();
        self.want_icons(need);
    }

    pub fn draw_tasks(&mut self, p: &mut Pen) {
        let t = &self.tasks;
        let (cw, ch, gap) = ((BODY_W - 4.0 * 8.0) / 5.0, 66.0, 8.0);
        for i in 0..5 {
            let x = i as f32 * (cw + gap);
            p.card(x, 0.0, cw, ch, None);
            p.text(pick(NAMES[i]), x + 12.0, 14.0, 11.0, MUTE, cw - 20.0);
            p.bold(if t.text[i].is_empty() { "…" } else { &t.text[i] }, x + 12.0, 31.0, 15.0, INK, cw - 20.0);
            p.right(&t.note[i], x + cw - 10.0, 14.0, 10.0, MUTE, 66.0);
            // Yüzdeler 0-100 arasına, hızlar kendi en yükseğine göre çizilir.
            let top = if i < 3 { 1.0 } else { t.past[i].iter().fold(1048576.0f32, |a, b| a.max(*b)) };
            let (x0, y0, w, h) = (x + 12.0, 59.0, cw - 24.0, 15.0);
            p.rect(x0, y0 + 0.5, w, 1.0, 0.5, WHITE, 0.14);
            let n = t.past[i].len();
            let at = |k: usize| (x0 + w * (PAST - n + k) as f32 / (PAST - 1) as f32, y0 - h * (t.past[i][k] / top).clamp(0.0, 1.0));
            for k in 1..n {
                let ((ax, ay), (bx, by)) = (at(k - 1), at(k));
                p.line(ax, ay, bx, by, 1.6, accent(), 1.0);
            }
        }
        // Başlıklar sıralamayı değiştirir.
        let y = 82.0;
        p.text(t!("Program", "App"), 12.0, y, 11.5, MUTE, 200.0);
        let cols = [(430.0, t!("İşlemci", "CPU")), (510.0, t!("Bellek", "Memory")), (586.0, t!("Ekran kartı", "GPU"))];
        for (i, (x, name)) in cols.iter().enumerate() {
            let on = t.sort == i;
            let w = p.right(name, *x, y, 11.5, if on { INK } else { MUTE }, 80.0);
            if on || p.heat(Act::Sort(i)) > 0.0 {
                p.rect(x - w, y + 9.0, w, 1.5, 0.7, if on { accent() } else { WHITE }, if on { 1.0 } else { 0.4 * p.heat(Act::Sort(i)) });
            }
            p.hot(x - w - 8.0, y - 12.0, w + 16.0, 24.0, Act::Sort(i));
        }
        if t.rows.is_empty() {
            p.center(t!("Ölçülüyor…", "Measuring…"), BODY_W / 2.0, 146.0, 13.0, false, MUTE, 1.0, 300.0);
        }
        let (rh, top) = (27.0, 95.0);
        let old = p.clip(0.0, top, BODY_W, BODY_H - top);
        let first = self.scroll.floor().max(0.0) as usize;
        for (i, r) in t.rows.iter().enumerate().skip(first).take(TASK_ROWS as usize + 2) {
            let y = top + (i as f32 - self.scroll) * rh;
            let cy = y + rh / 2.0;
            let act = Act::End(i);
            let stage = t.ending.as_ref().filter(|e| e.0 == r.exe).map_or(0, |e| e.1);
            let heat = p.heat(Act::Row(i)).max(p.heat(act)).max((stage > 0) as u8 as f32);
            if heat > 0.0 {
                p.rect(0.0, y, BODY_W, rh, 9.0, WHITE, 0.09 * heat);
            }
            p.hot(0.0, y, BODY_W, rh, Act::Row(i));
            self.file_icon(p, &r.path, 12.0, cy - 9.0, 18.0);
            p.text(&r.title, 40.0, cy - 0.5, 12.5, INK, 320.0);
            let cells = [pct(dec(format!("{:.1}", r.cpu))), mem_text(r.mem), pct(format_args!("{:.0}", r.gpu))];
            for (c, (x, _)) in cells.iter().zip(cols) {
                p.right(c, x, cy - 0.5, 12.0, INK, 76.0);
            }
            if !r.vital && heat > 0.0 {
                let label = [t!("Kapat", "Close"), t!("Emin misin?", "Sure?"), t!("Zorla", "Force")][stage.min(2) as usize];
                let w = if stage == 1 { 74.0 } else { 50.0 };
                p.rect(BODY_W - w - 4.0, cy - 10.0, w, 20.0, 10.0, if stage > 0 { RED } else { WHITE }, if stage > 0 { 0.85 } else { 0.14 + 0.1 * p.heat(act) });
                p.center(label, BODY_W - w / 2.0 - 4.0, cy - 0.5, 11.0, stage > 0, if stage > 0 { BLACK } else { INK }, heat, w);
                p.hot(BODY_W - w - 8.0, y, w + 8.0, rh, act);
            }
        }
        p.c.clip = old;
    }

    pub fn tasks_act(&mut self, a: Act) {
        match a {
            Act::Sort(i) => {
                self.tasks.sort = i;
                self.tasks.arrange();
                self.tasks.ending = None;
                self.scroll_to = 0.0;
                self.task_icons();
            }
            Act::End(i) => {
                let Some(r) = self.tasks.rows.get(i).filter(|r| !r.vital) else { return };
                let exe = r.exe.clone();
                let stage = self.tasks.ending.take().filter(|e| e.0 == exe).map_or(0, |e| e.1);
                match stage {
                    1 => self.ask(&format!("kapat {exe}")),
                    2 => self.ask(&format!("zorla {exe}")),
                    _ => {}
                }
                self.tasks.ending = Some((exe, (stage + 1).min(2)));
            }
            _ => self.tasks.ending = None,
        }
    }

    #[cfg(feature = "dev")]
    pub fn sample_tasks(&mut self) {
        self.tasks.past.iter_mut().for_each(VecDeque::clear);
        for i in 0..PAST {
            let s = |a: f32, b: f32| a + b * ((i as f32 * 0.7).sin() * 0.5 + (i as f32 * 0.23).cos() * 0.5);
            for (p, v) in self.tasks.past.iter_mut().zip([s(0.25, 0.2), s(0.48, 0.02), s(0.6, 0.35), s(4e6, 4e6), s(2e6, 2e6)]) {
                p.push_back(v);
            }
        }
        let g = 1u64 << 30;
        let row = |e: &str, n: &str, c: f32, m: u64, u: u32| format!("{e}\t{n}\t{c:.1}\t{m}\t{u}\t{}\tC:\\{e}\n", (n == "Masaüstü Pencere Yöneticisi") as u8);
        let text = format!("23\t{}\t{}\t64\t8300000\t2400000\t180000\n", 15 * g, 32 * g)
            + &row("oyun.exe", "Örnek Oyun", 11.2, 5 * g, 61)
            + &row("tarayici.exe", "Tarayıcı", 3.4, 2 * g, 2)
            + &row("sohbet.exe", "Sohbet", 0.6, g / 2, 0)
            + &row("dwm.exe", "Masaüstü Pencere Yöneticisi", 0.4, g / 9, 3)
            + &row("muzik.exe", "Müzik", 0.2, g / 4, 0);
        self.tasks_came(&text);
    }
}
