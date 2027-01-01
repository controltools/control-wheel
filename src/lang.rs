//! Arayüzün dili. Her yazının Türkçesi ve İngilizcesi kodda yan yana durur: `t!("Aç", "Open")`.
//!
//! Dili ada seçer; başlattığı süreçler ortam değişkeninden öğrenir.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use windows::Win32::Globalization::GetUserDefaultUILanguage;

/// Yazının geçerli dildeki hali.
macro_rules! t {
    ($tr:expr, $en:expr $(,)?) => {
        if crate::lang::en() { $en } else { $tr }
    };
}

/// Değişkenli yazının geçerli dildeki hali: `tf!("{} gün", "{} days", n)`.
macro_rules! tf {
    ($tr:literal, $en:literal $(, $($a:tt)*)?) => {
        if crate::lang::en() { format!($en $(, $($a)*)?) } else { format!($tr $(, $($a)*)?) }
    };
}

static EN: AtomicBool = AtomicBool::new(false);
const VAR: &str = "CONTROL_WHEEL_DIL";

/// İki dilli yazı; sabit listelerde kullanılır.
pub type Two = (&'static str, &'static str);

#[cfg(test)]
thread_local! {
    /// Denemeler aynı anda koştuğu için dil iş parçacığına özeldir.
    static TEST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Arayüz İngilizce mi?
pub fn en() -> bool {
    #[cfg(test)]
    return TEST.get();
    #[cfg(not(test))]
    EN.load(Relaxed)
}

pub fn set(on: bool) {
    EN.store(on, Relaxed);
    std::env::set_var(VAR, if on { "en" } else { "tr" });
}

/// Alt süreçler dili adadan alır.
pub fn inherit() {
    EN.store(std::env::var(VAR).is_ok_and(|v| v == "en"), Relaxed);
}

/// Windows'un dili Türkçe değil mi? Yalnızca ilk açılışta sorulur.
pub fn windows_en() -> bool {
    const TURKISH: u16 = 0x1F;
    unsafe { GetUserDefaultUILanguage() & 0x3FF != TURKISH }
}

/// Ondalık ayırıcısı: Türkçede virgül, İngilizcede nokta.
pub fn dec(s: String) -> String {
    if en() { s } else { s.replace('.', ",") }
}

/// İngilizcede birden çok olan adın sonundaki "s".
pub fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// Yüzde: Türkçede işaret başta, İngilizcede sondadır.
pub fn pct(n: impl std::fmt::Display) -> String {
    tf!("%{n}", "{n}%")
}

/// İki dilli yazının geçerli olanı.
pub fn pick(s: Two) -> &'static str {
    if en() { s.1 } else { s.0 }
}

/// Denemenin bir bölümünü İngilizce arayüzle koşar.
#[cfg(test)]
pub fn in_english<R>(f: impl FnOnce() -> R) -> R {
    TEST.set(true);
    let r = f();
    TEST.set(false);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yazi_gecerli_dilde_cikar() {
        let n = 3;
        assert_eq!((t!("Aç", "Open"), tf!("{n} gün", "{n} days"), pick(("Kapat", "Close"))), ("Aç", "3 gün".to_string(), "Kapat"));
        in_english(|| assert_eq!((t!("Aç", "Open"), tf!("{n} gün", "{n} days"), pick(("Kapat", "Close"))), ("Open", "3 days".to_string(), "Close")));
    }

    #[test]
    fn sayilar_dile_gore_yazilir() {
        assert_eq!((dec("1.5 GB".into()), pct(62)), ("1,5 GB".into(), "%62".into()));
        in_english(|| assert_eq!((dec("1.5 GB".into()), pct(62), plural(1), plural(2)), ("1.5 GB".into(), "62%".into(), "", "s")));
    }
}
