//! Oyun özeti: oyun kapanınca ne kadar oynandığı ve bu arada gelen bildirimler.
//!
//! Süre, oyun tam ekranken işler. Oyunun içine bakılmaz; yalnızca sürecinin durup durmadığı sorulur.

use crate::helper::Helper;
use crate::launch::{front, path_of};
use crate::pen::ORANGE;
use crate::time::now;
use crate::ui::{Live, Page, Tap, Ui, T_HUSH};
use crate::usage::{awake, file_of, long};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Default)]
pub struct Play {
    pid: u32,
    path: String,
    name: String,
    secs: u64,
    since: Option<u64>,
    /// İlk tam ekran oluşun yerel zamanı.
    from: i64,
    /// Bildirim sayısı beklenen özet: ad ve süre.
    done: Option<(String, u64)>,
    /// Oyun modunu uygulayan süreç.
    hush: Option<Helper>,
}

/// Bundan kısa oturumlar için özet gösterilmez.
fn least() -> u64 {
    if cfg!(feature = "dev") && std::env::var_os("KISA").is_some() { 2 } else { 300 }
}

/// Tam ekran olabilen ama oyun olmayan programlar.
fn ordinary(exe: &str) -> bool {
    const LIST: [&str; 88] = [
        "chrome", "msedge", "firefox", "opera", "brave", "vivaldi", "zen", "arc", "waterfox", "librewolf", "iexplore", "browser", "vlc", "mpc-hc64", "mpc-hc", "mpc-be64", "mpv", "mpvnet",
        "potplayermini64", "potplayermini", "kmplayer64", "kmplayer", "gom", "wmplayer", "microsoft.media.player", "video.ui", "applicationframehost", "photos", "powerpnt", "obs64", "mstsc",
        "vmware", "virtualboxvm", "code", "claude", "discord", "spotify", "whatsapp", "whatsapp.root", "telegram", "explorer", "snippingtool", "control deck", "control downloader",
        "zoom", "teams", "ms-teams", "slack", "skype", "webexmta", "anydesk", "teamviewer", "rustdesk", "acrobat", "acrord32", "foxitpdfreader", "sumatrapdf", "winword", "excel", "onenote",
        "soffice.bin", "wps", "wpp", "netflix", "disneyplus", "primevideo", "exxen", "blutv", "tabii", "plex", "stremio", "stremio-shell-ng", "kodi", "jellyfinmediaplayer", "smplayer",
        "photoshop", "illustrator", "afterfx", "adobe premiere pro", "resolve", "capcut", "figma", "blender", "devenv", "idea64", "notepad", "notion", "ytmdesktop",
    ];
    let n = exe.to_lowercase();
    let n = n.trim_end_matches(".exe");
    n.is_empty() || LIST.contains(&n) || n.starts_with("control wheel") || n.starts_with("control-wheel")
}

impl Ui {
    /// Önde tam ekran bir program var.
    pub fn play_on(&mut self) {
        if !self.set.games && !self.set.hush {
            return;
        }
        let (w, mut pid) = (front(), 0);
        unsafe {
            GetWindowThreadProcessId(w, Some(&mut pid));
        }
        let path = path_of(pid);
        if ordinary(file_of(&path)) {
            return;
        }
        let g = &mut self.play;
        if g.pid != pid || g.path != path {
            let mut t = [0u16; 128];
            let n = unsafe { GetWindowTextW(w, &mut t) } as usize;
            let title = String::from_utf16_lossy(&t[..n]).trim().to_string();
            // Kendi listemizdeki ad, yoksa pencere başlığı, o da yoksa dosya adı.
            let known = self.index.apps.iter().find(|a| a.target.eq_ignore_ascii_case(&path)).map(|a| a.name.clone());
            let name = known.or(Some(title).filter(|t| !t.is_empty() && t.chars().count() <= 40)).unwrap_or_else(|| file_of(&path).trim_end_matches(".exe").into());
            *g = Play { pid, path, name, from: now(), hush: g.hush.take(), ..Default::default() };
        }
        g.since = Some(awake());
        self.hush_on();
    }

    fn hush_on(&mut self) {
        self.timer(T_HUSH, 0);
        let s = &self.set;
        if s.hush && self.play.hush.is_none() && (s.hush_night || !s.quiet.is_empty()) {
            let names = s.quiet.iter().map(|q| q.0.as_str()).collect::<Vec<_>>().join("|");
            self.play.hush = Helper::hush(self.hwnd, s.hush_to, s.hush_night, &names);
        }
    }

    /// Oyundan çıkıldı: sesler ve gece ışığı eski haline döner.
    pub fn hush_off(&mut self) {
        self.timer(T_HUSH, 0);
        self.play.hush = None;
    }

    /// Tam ekran bitti; oyun arkada sürüyor olabilir.
    pub fn play_off(&mut self) {
        if let Some(t) = self.play.since.take() {
            self.play.secs += awake().saturating_sub(t);
        }
        if self.play.hush.is_some() {
            // Oyundan kısa süre başka pencereye geçilince ses inip çıkmasın.
            self.timer(T_HUSH, if least() == 2 { 1000 } else { 10_000 });
        }
    }

    /// Oyun kapandıysa özeti hazırlar. Pencere değişince ve dakikada bir sorulur.
    pub fn play_check(&mut self) {
        let g = &mut self.play;
        if self.full || g.pid == 0 || g.since.is_some() || path_of(g.pid) == g.path {
            return;
        }
        let g = std::mem::take(g);
        self.timer(T_HUSH, 0);
        if !self.set.games || g.secs < least() {
            return;
        }
        self.play.done = Some((g.name, g.secs));
        // Bildirimler ayrı süreçte sayılır; soruyu yanıtlayıp kapanır.
        let asked = Helper::start(self.hwnd).is_some_and(|mut h| h.ask(&format!("sayi {}", g.from)));
        if !asked {
            self.play_done(0);
        }
    }

    pub fn play_done(&mut self, missed: usize) {
        let Some((name, secs)) = self.play.done.take() else { return };
        let s = crate::lang::plural(missed);
        let sub = if missed > 0 { tf!("{name} · {missed} bildirim geldi", "{name} · {missed} notification{s}") } else { name };
        let tap = if missed > 0 { Tap::Go(Page::Toasts) } else { Tap::Close };
        let live = Live { glyph: '\u{E7FC}', text: tf!("{} oynadın", "You played for {}", long(secs as u32)), sub, tap, tint: Some(ORANGE), ..Default::default() };
        self.show_or_wait(live, 9000);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn oyun_olmayanlar() {
        assert!(super::ordinary("Chrome.exe") && super::ordinary("Control Wheel.exe") && super::ordinary(""));
        assert!(!super::ordinary("VALORANT-Win64-Shipping.exe"));
    }
}
