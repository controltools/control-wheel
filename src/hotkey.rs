//! Adayı her yerden açan kısayol. Başta kapalıdır; ayarlardan seçilir.

use crate::ui::Ui;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// Ayardaki sıra bir fazlasıdır; 0 kapalı demektir.
const KEYS: [(HOT_KEY_MODIFIERS, &str, &str); 3] = [
    (HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_SHIFT.0), "Ctrl + Shift + Boşluk", "Ctrl + Shift + Space"),
    (HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_ALT.0), "Ctrl + Alt + Boşluk", "Ctrl + Alt + Space"),
    (HOT_KEY_MODIFIERS(MOD_WIN.0 | MOD_ALT.0), "Win + Alt + Boşluk", "Win + Alt + Space"),
];
const ID: i32 = 1;

impl Ui {
    pub fn hotkey_name(&self) -> &'static str {
        self.set.hotkey.checked_sub(1).and_then(|i| KEYS.get(i)).map_or(t!("Kapalı", "Off"), |k| t!(k.1, k.2))
    }

    /// Ayardaki kısayolu Windows'a bildirir. Başka program almışsa `false`.
    pub fn set_hotkey(&self) -> bool {
        unsafe {
            let _ = UnregisterHotKey(Some(self.hwnd), ID);
            match self.set.hotkey.checked_sub(1).and_then(|i| KEYS.get(i)) {
                Some(k) => RegisterHotKey(Some(self.hwnd), ID, k.0 | MOD_NOREPEAT, VK_SPACE.0 as u32).is_ok(),
                None => true,
            }
        }
    }

    /// Sıradaki boş kısayola geçer. Dolu bulunup atlananların sayısını döndürür.
    pub fn next_hotkey(&mut self) -> usize {
        let mut taken = 0;
        loop {
            self.set.hotkey = (self.set.hotkey + 1) % (KEYS.len() + 1);
            if self.set_hotkey() {
                return taken;
            }
            taken += 1;
        }
    }
}
