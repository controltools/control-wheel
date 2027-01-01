//! `--haber "başlık" ["alt yazı"]`: başka programlar ve betikler adada haber gösterebilsin.

use crate::helper::{reach, SAY};
use crate::ui::{Live, Ui, CLASS};
use windows::Win32::UI::WindowsAndMessaging::FindWindowW;

/// Bir arada bekleyebilen en çok haber; bozuk bir betik adayı oyalayamasın.
const MOST: usize = 5;

/// Çıkış kodu: 0 iletildi, 1 ada açık değil, 2 yazı yok.
pub fn run(args: &[String]) -> i32 {
    let part = |i: usize, most: usize| args.get(i).map(|s| clean(s, most)).unwrap_or_default();
    let title = part(0, 80);
    if title.is_empty() {
        return 2;
    }
    let Ok(island) = (unsafe { FindWindowW(CLASS, None) }) else { return 1 };
    !reach(island.0 as isize, SAY, format!("{title}\t{}", part(1, 120)).as_bytes()) as i32
}

impl Ui {
    pub fn say_came(&mut self, text: &str) {
        let (title, sub) = text.split_once('\t').unwrap_or((text, ""));
        let (text, sub) = (clean(title, 80), clean(sub, 120));
        if !text.is_empty() && self.waiting_news() < MOST {
            self.show_or_wait(Live { glyph: '\u{E8BD}', text, sub, ..Default::default() }, 6000);
        }
    }
}

/// Görünmeyen ya da yazının yönünü değiştirip başka bir şey okutabilen karakterler.
pub fn sly(c: char) -> bool {
    c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
}

/// Tek satıra indirir, gizli karakterleri atar ve kısaltır.
pub fn clean(s: &str, most: usize) -> String {
    let s: String = s.chars().take(most * 8).filter(|c| c.is_whitespace() || !sly(*c)).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() <= most { s } else { s.chars().take(most - 1).collect::<String>() + "…" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disaridan_gelen_haber_temizlenir() {
        assert_eq!(clean("  Derleme\tbitti\r\n\u{7}  3 sn ", 80), "Derleme bitti 3 sn");
        assert_eq!(clean("şşşşş", 3), "şş…");
        // Yazının yönünü çeviren gizli karakterler başka bir şey okutmasın.
        assert_eq!(clean("a\u{202e}b\u{2066}c", 80), "abc");
    }
}
