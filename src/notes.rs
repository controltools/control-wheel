//! Notlar sayfası: solda serbest yazı, sağda yapılacaklar.

use crate::edit::Edit;
use crate::pen::*;
use crate::store::{data_dir, replace};
use crate::time::*;
use crate::ui::{Ui, Write, BODY_H, BODY_W, T_SAVE};
use std::fs;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

pub struct Todo {
    pub done: bool,
    pub day: Option<i64>,
    pub text: String,
}

#[derive(Default)]
pub struct Notes {
    pub body: Edit,
    loaded: bool,
    dirty: bool,
    lines: Vec<(usize, usize)>,
    /// `lines` hangi yazı sürümü ve ölçek için hesaplandı.
    fresh: Option<u32>,
    top: usize,
    /// İmleç değişince görünen yere kaydırılsın.
    follow: bool,
    pub todo: Vec<Todo>,
    show_done: bool,
}

const NOTE_W: f32 = 312.0;
const TEXT_W: f32 = NOTE_W - 32.0;
const LINE_H: f32 = 18.0;
const NOTE_ROWS: usize = 10;
const MAX_NOTE: usize = 100_000;
pub const TODO_ROWS: f32 = 5.0;

fn note_path() -> std::path::PathBuf {
    data_dir().join("not.txt")
}

fn todo_path() -> std::path::PathBuf {
    data_dir().join("yapilacaklar.txt")
}

fn parse(text: &str) -> Vec<Todo> {
    text.lines()
        .filter_map(|l| {
            let v: Vec<&str> = l.splitn(3, '\t').collect();
            let [done, day, text] = v[..] else { return None };
            Some(Todo { done: done == "1", day: day.parse().ok(), text: text.into() })
        })
        .collect()
}

fn format(list: &[Todo]) -> String {
    list.iter().map(|t| format!("{}\t{}\t{}\r\n", t.done as u8, t.day.map_or("-".into(), |d| d.to_string()), t.text)).collect()
}

/// "kira öde cuma" yazınca cuma, işin günü olur.
fn todo_of(text: &str, now: i64) -> Todo {
    let h = hear(text, now);
    // Saat yazılmışsa anımsatıcıya benzer; yazı olduğu gibi kalır, yalnızca günü alınır.
    let text = if h.min.is_none() && !h.title.is_empty() { h.title } else { text.trim().to_string() };
    Todo { done: false, day: h.day, text: text.replace('\t', " ") }
}

impl Notes {
    pub fn load(&mut self) {
        if !self.loaded {
            self.loaded = true;
            self.body = Edit::new(fs::read_to_string(note_path()).unwrap_or_default().replace("\r\n", "\n"));
            self.todo = fs::read_to_string(todo_path()).map(|t| parse(&t)).unwrap_or_default();
            self.follow = true;
        }
    }

    pub fn save(&mut self) {
        if std::mem::take(&mut self.dirty) {
            replace(note_path(), &self.body.text.replace('\n', "\r\n"));
        }
    }

    fn save_todo(&self) {
        replace(todo_path(), &format(&self.todo));
    }

    pub fn release(&mut self) {
        self.save();
        *self = Notes::default();
    }

    fn wrap(&mut self) {
        if self.fresh != Some(self.body.rev) {
            self.fresh = Some(self.body.rev);
            self.lines = self.body.lines(12.5, TEXT_W);
        }
    }

    fn row(&self) -> usize {
        self.lines.iter().rposition(|l| l.0 <= self.body.at).unwrap_or(0)
    }

    /// İmleci satır atlatır; `dx` istenen yatay yerdir.
    fn go(&mut self, row: usize, dx: f32) {
        self.wrap();
        let Some(&(a, b)) = self.lines.get(row) else { return };
        let adv = crate::draw::widths(&self.body.text[a..b], 12.5, crate::draw::Face::Plain);
        let n = adv.iter().enumerate().take_while(|(i, w)| (**w + if *i > 0 { adv[i - 1] } else { 0.0 }) / 2.0 <= dx).count();
        self.body.at = a + self.body.text[a..b].char_indices().nth(n).map_or(b - a, |c| c.0);
        self.body.all = false;
        self.follow = true;
    }

    fn caret_x(&self) -> f32 {
        let a = self.lines.get(self.row()).map_or(0, |l| l.0);
        crate::draw::widths(&self.body.text[a..self.body.at.max(a)], 12.5, crate::draw::Face::Plain).last().copied().unwrap_or(0.0)
    }

    fn scroll(&mut self, d: i32) {
        self.top = (self.top as i32 + d).clamp(0, self.lines.len().saturating_sub(NOTE_ROWS) as i32) as usize;
    }

    /// Görünen işlerin sırası: önce günü yakın olanlar, sonra günsüzler, en sonda bitenler.
    fn order(&self) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.todo.len()).filter(|i| !self.todo[*i].done || self.show_done).collect();
        v.sort_by_key(|i| (self.todo[*i].done, self.todo[*i].day.unwrap_or(i64::MAX)));
        v
    }

    pub fn count(&self) -> usize {
        self.order().len()
    }
}

impl Ui {
    fn note_changed(&mut self) {
        self.notes.dirty = true;
        self.notes.follow = true;
        self.timer(T_SAVE, 1500);
    }

    pub fn note_text(&mut self, s: &str) {
        self.notes.body.insert(s, MAX_NOTE);
        self.note_changed();
    }

    pub fn note_key(&mut self, vk: VIRTUAL_KEY, ctrl: bool) {
        let n = &mut self.notes;
        n.wrap();
        let (row, last) = (n.row(), n.lines.len().saturating_sub(1));
        match vk {
            VK_RETURN => return self.note_text("\n"),
            VK_UP if row > 0 => n.go(row - 1, n.caret_x()),
            VK_DOWN if row < last => n.go(row + 1, n.caret_x()),
            VK_HOME => n.go(if ctrl { 0 } else { row }, 0.0),
            VK_END => n.go(if ctrl { last } else { row }, 1e6),
            VK_PRIOR => n.go(row.saturating_sub(NOTE_ROWS), n.caret_x()),
            VK_NEXT => n.go((row + NOTE_ROWS).min(last), n.caret_x()),
            _ => match n.body.key(vk, ctrl) {
                Some(true) => self.note_changed(),
                Some(false) => n.follow = true,
                None => {}
            },
        }
    }

    pub fn note_wheel(&mut self, d: i32) {
        self.notes.scroll(d * 2);
    }

    /// Yazının içine tıklanınca imleç oraya gider. `x`, `y` sayfanın ölçüleriyle.
    pub fn note_click(&mut self, x: f32, y: f32) {
        self.write = Write::Note;
        self.focus();
        let row = self.notes.top + ((y - 12.0) / LINE_H).max(0.0) as usize;
        self.notes.wrap();
        self.notes.go(row.min(self.notes.lines.len().saturating_sub(1)), x - 16.0);
    }

    pub fn todo_entered(&mut self) {
        let text = self.line.text.trim().to_string();
        if !text.is_empty() {
            self.notes.todo.push(todo_of(&text, now()));
            self.notes.save_todo();
            self.line.clear();
        }
    }

    pub fn draw_notes(&mut self, p: &mut Pen) {
        self.notes.wrap();
        let on = self.focused && self.write == Write::Note;
        // Not
        p.rect(0.0, 0.0, NOTE_W, BODY_H, 14.0, WHITE, 0.075 + 0.02 * on as u8 as f32);
        p.hot(0.0, 0.0, NOTE_W, BODY_H, Act::Note);
        if self.notes.follow {
            self.notes.follow = false;
            let row = self.notes.row();
            self.notes.top = self.notes.top.clamp((row + 1).saturating_sub(NOTE_ROWS), row);
        }
        let n = &self.notes;
        if n.body.text.is_empty() {
            p.text(t!("Aklındakini yaz", "Write what is on your mind"), 16.0, 12.0 + LINE_H / 2.0, 12.5, MUTE, TEXT_W);
        }
        let old = p.clip(0.0, 8.0, NOTE_W, BODY_H - 16.0);
        for (i, (a, b)) in n.lines.iter().enumerate().skip(n.top).take(NOTE_ROWS) {
            let cy = 12.0 + (i - n.top) as f32 * LINE_H + LINE_H / 2.0;
            let s = &n.body.text[*a..*b];
            if n.body.all && !s.is_empty() {
                let w = p.width(s, 12.5);
                p.rect(15.0, cy - 8.0, w + 2.0, 17.0, 2.0, accent(), 0.35);
            }
            p.text(s.trim_end(), 16.0, cy, 12.5, INK, TEXT_W + 20.0);
        }
        if on {
            let row = n.row();
            if row >= n.top && row < n.top + NOTE_ROWS {
                let (x, cy) = (16.0 + n.caret_x(), 12.0 + (row - n.top) as f32 * LINE_H + LINE_H / 2.0);
                p.line(x, cy - 7.0, x, cy + 7.0, 1.3, INK, 0.85);
            }
        }
        p.c.clip = old;
        if n.lines.len() > NOTE_ROWS {
            let (track, all) = (BODY_H - 24.0, n.lines.len() as f32);
            let h = (track * NOTE_ROWS as f32 / all).max(16.0);
            p.rect(NOTE_W - 8.0, 12.0 + (track - h) * n.top as f32 / (all - NOTE_ROWS as f32), 3.0, h, 1.5, WHITE, 0.28);
        }

        // Yapılacaklar
        let (x, w, today) = (NOTE_W + 12.0, BODY_W - NOTE_W - 12.0, today());
        p.field(&self.line, t!("Yapılacak ekle: kira öde cuma", "Add a task: pay rent friday"), x, 0.0, w, 32.0, Act::Line, self.focused && self.write == Write::Line);
        let order = n.order();
        let finished = n.todo.iter().filter(|t| t.done).count();
        if order.is_empty() {
            p.center(if finished > 0 { t!("Hepsi bitti", "All done") } else { t!("Yapılacak bir şey yok", "Nothing to do") }, x + w / 2.0, 104.0, 13.0, false, MUTE, 1.0, w);
        }
        let (rh, top) = (27.0, 40.0);
        let bottom = if finished > 0 { 26.0 } else { 0.0 };
        let old = p.clip(x, top, w, BODY_H - top - bottom);
        let first = self.scroll.floor().max(0.0) as usize;
        for (k, i) in order.iter().enumerate().skip(first).take(TODO_ROWS as usize + 3) {
            let (t, y) = (&n.todo[*i], top + (k as f32 - self.scroll) * rh);
            let heat = p.heat(Act::Todo(*i)).max(p.heat(Act::TodoDrop(*i)));
            if heat > 0.0 {
                p.rect(x, y, w, rh, 9.0, WHITE, 0.09 * heat);
            }
            p.hot(x, y, w, rh, Act::Todo(*i));
            let cy = y + rh / 2.0;
            if t.done {
                p.rect(x + 7.0, cy - 8.0, 16.0, 16.0, 8.0, accent(), 0.9);
                p.glyph('\u{E73E}', x + 15.0, cy, 9.0, BLACK, 1.0);
            } else {
                p.rect(x + 7.0, cy - 8.0, 16.0, 16.0, 8.0, WHITE, 0.45);
                p.rect(x + 8.5, cy - 6.5, 13.0, 13.0, 6.5, BLACK, 0.92);
            }
            let late = !t.done && t.day.is_some_and(|d| d < today);
            let day = t.day.map(|d| day_name(d, today)).unwrap_or_default();
            let dw = p.right(&day, x + w - 28.0, cy - 0.5, 11.0, if late { RED } else { MUTE }, 90.0);
            p.text(&t.text, x + 32.0, cy - 0.5, 12.5, if t.done { MUTE } else { INK }, w - 68.0 - dw);
            p.glyph('\u{E711}', x + w - 14.0, cy, 9.0, INK, heat);
            p.hot(x + w - 26.0, y, 26.0, rh, Act::TodoDrop(*i));
        }
        p.c.clip = old;
        if finished > 0 {
            let s = if n.show_done { t!("Bitenleri gizle", "Hide done").into() } else { tf!("Bitenler ({finished})", "Done ({finished})") };
            p.chip(&s, x, BODY_H - 23.0, 104.0, 23.0, Act::DoneShow, false);
            p.chip(t!("Bitenleri sil", "Delete done"), x + 110.0, BODY_H - 23.0, 92.0, 23.0, Act::DoneClear, false);
        }
    }

    pub fn notes_act(&mut self, a: Act) {
        let n = &mut self.notes;
        match a {
            Act::Todo(i) if i < n.todo.len() => n.todo[i].done ^= true,
            Act::TodoDrop(i) if i < n.todo.len() => {
                n.todo.remove(i);
            }
            Act::DoneShow => {
                n.show_done ^= true;
                self.scroll_to = 0.0;
                return;
            }
            Act::DoneClear => {
                n.todo.retain(|t| !t.done);
                n.show_done = false;
                self.scroll_to = 0.0;
            }
            _ => return,
        }
        self.notes.save_todo();
    }

    #[cfg(feature = "dev")]
    pub fn sample_notes(&mut self) {
        let t = today();
        self.notes = Notes { loaded: true, ..Default::default() };
        self.notes.body = Edit::new("Alışveriş\n- süt, ekmek, 6 yumurta\n- kahve filtresi\n\nTelefonun garantisi mart ayında bitiyor, faturayı buzdolabının yanındaki dolapta sakladım.".into());
        for (done, day, s) in [(false, Some(t - 1), "Faturayı öde"), (false, Some(t), "Kargoyu al"), (false, None, "Balkonu topla"), (true, None, "Yedek al")] {
            self.notes.todo.push(Todo { done, day, text: s.into() });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yapilacaklar_gunu_yazidan_alir_ve_saklanir() {
        let now = days(2026, 12, 29) * DAY + 3600;
        let t = todo_of("kira öde cuma", now);
        assert_eq!((t.text.as_str(), t.day), ("kira öde", Some(days(2027, 1, 1))));
        assert_eq!(todo_of("2 ekmek 1 süt", now).text, "2 ekmek 1 süt");
        assert_eq!(todo_of("yarın", now).text, "yarın");
        let list = [t, Todo { done: true, day: None, text: "süt al".into() }];
        assert_eq!(format(&parse(&format(&list))), format(&list));
    }

    #[test]
    fn siralama_once_yakin_gun() {
        let mut n = Notes { todo: vec![], ..Default::default() };
        for (done, day) in [(true, Some(1)), (false, None), (false, Some(9)), (false, Some(3))] {
            n.todo.push(Todo { done, day, text: String::new() });
        }
        assert_eq!(n.order(), [3, 2, 1]);
        n.show_done = true;
        assert_eq!(n.order(), [3, 2, 1, 0]);
    }
}
