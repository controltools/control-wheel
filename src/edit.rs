//! Küçük yazı alanı: imleç, yapıştırma, sözcük silme ve satırlara bölme.

use crate::draw::widths;
use crate::draw::Face;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Default)]
pub struct Edit {
    pub text: String,
    /// İmlecin bayt yeri.
    pub at: usize,
    /// Tüm yazı seçili (Ctrl + A).
    pub all: bool,
    /// Yazı her değiştiğinde artar.
    pub rev: u32,
}

impl Edit {
    pub fn new(text: String) -> Edit {
        Edit { at: text.len(), text, all: false, rev: 0 }
    }

    pub fn clear(&mut self) {
        *self = Edit { rev: self.rev + 1, ..Edit::default() };
    }

    pub fn insert(&mut self, s: &str, max: usize) {
        if self.all {
            self.clear();
        }
        if self.text.len() + s.len() <= max {
            self.text.insert_str(self.at, s);
            self.at += s.len();
            self.rev += 1;
        }
    }

    fn prev(&self, i: usize) -> usize {
        self.text[..i].char_indices().last().map_or(0, |c| c.0)
    }

    fn next(&self, i: usize) -> usize {
        self.text[i..].chars().next().map_or(i, |c| i + c.len_utf8())
    }

    fn word(&self) -> usize {
        let t = self.text[..self.at].trim_end();
        t.rfind(char::is_whitespace).map_or(0, |i| self.next(i))
    }

    /// Yazıyı ya da imleci değiştiren tuşlar. Yazı değiştiyse `Some(true)`.
    pub fn key(&mut self, vk: VIRTUAL_KEY, ctrl: bool) -> Option<bool> {
        let old = self.text.len();
        match vk {
            VK_BACK | VK_DELETE if self.all => self.clear(),
            VK_BACK => {
                let from = if ctrl { self.word() } else { self.prev(self.at) };
                self.text.replace_range(from..self.at, "");
                self.at = from;
            }
            VK_DELETE => {
                let to = self.next(self.at);
                self.text.replace_range(self.at..to, "");
            }
            VK_LEFT => self.at = if ctrl { self.word() } else { self.prev(self.at) },
            VK_RIGHT => self.at = self.next(self.at),
            VK_A if ctrl => {
                self.all = !self.text.is_empty();
                return Some(false);
            }
            _ => return None,
        }
        self.all = false;
        self.rev += 1;
        Some(self.text.len() != old)
    }

    /// Satırların bayt aralıkları; uzun satırlar sözcük aralarından bölünür.
    pub fn lines(&self, px: f32, w: f32) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        let mut base = 0;
        for para in self.text.split('\n') {
            let adv = widths(para, px, Face::Plain);
            let (mut from, mut space, mut left) = (0, None, 0.0);
            for (n, (i, c)) in para.char_indices().enumerate() {
                if adv[n] - left > w && i > from {
                    let cut: usize = space.filter(|s| *s > from).unwrap_or(i);
                    out.push((base + from, base + cut));
                    from = cut;
                    left = if cut == 0 { 0.0 } else { adv[para[..cut].chars().count() - 1] };
                    space = None;
                }
                if c == ' ' {
                    space = Some(i + 1);
                }
            }
            out.push((base + from, base + para.len()));
            base += para.len() + 1;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yazma_ve_silme() {
        let mut e = Edit::default();
        e.insert("süt ve ekmek", 100);
        assert_eq!(e.key(VK_BACK, true), Some(true));
        assert_eq!(e.text, "süt ve ");
        for _ in 0..5 {
            e.key(VK_LEFT, false);
        }
        e.key(VK_BACK, false);
        // Beş sola gidince imleç "ü" harfinden sonradır.
        assert_eq!((e.text.as_str(), e.at), ("st ve ", 1));
        e.key(VK_A, true);
        e.insert("x", 100);
        assert_eq!(e.text, "x");
        e.insert("yy", 2);
        assert_eq!(e.text, "x");
    }

    #[test]
    fn satirlara_bolunur_ve_harf_kaybolmaz() {
        let e = Edit::new("uzunca bir satır burada bölünmeli\n\nson".into());
        let l = e.lines(13.0, 90.0);
        assert!(l.len() > 4);
        let joined: String = l.iter().map(|(a, b)| &e.text[*a..*b]).collect();
        assert_eq!(joined, e.text.replace('\n', ""));
    }
}
