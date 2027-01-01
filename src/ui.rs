//! Adanın penceresi: küçük hap, açılma hareketi, sayfa sekmeleri, girdiler ve tepsi menüsü.
//!
//! Dururken yalnızca dakikada bir saat yenilenir. Hareket yokken hiçbir çizim yapılmaz.

use crate::apps::Apps;
use crate::battery::Battery;
use crate::calendar::{Agenda, AGENDA_ROWS};
use crate::claude::{Claude, CLAUDE_ROWS};
use crate::clips::{Clips, CLIP_ROWS};
use crate::count::Count;
use crate::dnd;
use crate::draw::{Bitmap, Canvas, Rgb, Text};
use crate::edit::Edit;
use crate::fresh::Fresh;
use crate::helper::Helper;
use crate::kit::Kit;
use crate::lang::Two;
use crate::launch::{bring, front, process_path, unlock_foreground, wide};
use crate::notes::{Notes, TODO_ROWS};
use crate::notify::{Playing, TOAST_ROWS};
use crate::options::Options;
use crate::pages::*;
use crate::panel::{Panel, MIX_ROWS};
use crate::pen::*;
use crate::phone::Phone;
use crate::play::Play;
use crate::rec::Rec;
use crate::screen;
use crate::store::{Config, Index, Settings};
use crate::tasks::{Tasks, TASK_ROWS};
use crate::tools::{Tools, SHOT_ROWS};
use crate::usage::{Usage, USAGE_ROWS};
use crate::walls::{Walls, WALL_ROWS};
use crate::watch::NOW_PX;
use std::cell::RefCell;
use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{w, PCSTR, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const APP_OPEN: u32 = WM_APP + 10;
pub const APP_CLOSE: u32 = WM_APP + 11;
const APP_TRAY: u32 = WM_APP + 12;
const APP_SCANNED: u32 = WM_APP + 13;
pub const APP_INBOX: u32 = WM_APP + 14;
pub const APP_QUIT: u32 = WM_APP + 16;
/// Adanın üstüne dosya geldi (1) ya da gitti (0).
pub const APP_DRAG: u32 = WM_APP + 17;
pub const APP_DROP: u32 = WM_APP + 18;
/// Dosya sürükle: sıra numarası, -1 ise raftakilerin hepsi. İkinci değer 1 ise ekran görüntüsü, 2 pano,
/// 3 son inenler, 4 kapalı adadaki dosya.
const APP_DRAGOUT: u32 = WM_APP + 19;

const T_CLOCK: usize = 1;
const T_DWELL: usize = 2;
const T_LEAVE: usize = 3;
const T_BEAT: usize = 4;
const T_LIVE: usize = 5;
const T_DONE: usize = 6;
pub const T_CLIP: usize = 7;
const T_MODAL: usize = 8;
pub const T_FRONT: usize = 9;
pub const T_DUE: usize = 10;
pub const T_SAVE: usize = 11;
const T_WATCH: usize = 12;
pub const T_PASTE: usize = 13;
pub const T_FIND: usize = 14;
pub const T_OFF: usize = 15;
pub const T_HUSH: usize = 16;

/// Deneme sürümü, kurulu adayla karışmasın diye başka ad kullanır.
pub const CLASS: PCWSTR = if cfg!(feature = "dev") { w!("ControlWheel.Deneme") } else { w!("ControlWheel.Serit") };
const ONLY: PCWSTR = if cfg!(feature = "dev") { w!("ControlWheel.DenemeKopya") } else { w!("ControlWheel.TekKopya") };
const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_NAME: PCWSTR = w!("Control Wheel");

// %100 ölçekte piksel cinsinden ölçüler.
const PANEL_W: f32 = 680.0;
const PANEL_H: f32 = 268.0;
const GLOW: f32 = 28.0;
const REST_Y: f32 = 6.0;
const REST_W: f32 = 156.0;
const REST_H: f32 = 32.0;
/// Söz satırı gösterilirken küçük adanın eni.
const WORDS_W: f32 = 440.0;
const LIVE_W: f32 = 300.0;
/// Ada bu süre içinde yeniden açılırsa kaldığı sayfadan sürer.
const RESUME: Duration = Duration::from_secs(60);
/// Uyarılar bu kadar durur (ms).
const ALARM_MS: u32 = 15_000;
/// İki satırlı ve düğmeli bildirimlerin eni.
const LIVE_WIDE: f32 = 340.0;
const LIVE_BUTTON: f32 = 390.0;
const LIVE_BUTTONS: f32 = 470.0;
const LIVE_H: f32 = 46.0;
/// Sayfaların çizildiği alan, panelin sol üst köşesine göre.
const BODY: (f32, f32) = (14.0, 50.0);
pub const BODY_W: f32 = 652.0;
pub const BODY_H: f32 = 204.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Home,
    Music,
    Apps,
    Ai,
    Calendar,
    Notes,
    Shelf,
    Tools,
    Kit,
    Walls,
    Tasks,
    Usage,
    Clips,
    Toasts,
    Panel,
    /// Sekmesi yoktur; hızlı ayarlardan açılır.
    Settings,
    /// Sekmesi yoktur; Claude Code izin isteyince açılır.
    Claude,
}

/// Klavyeden gelenin nereye yazılacağı.
#[derive(Clone, Copy, PartialEq, Default)]
pub enum Write {
    #[default]
    Line,
    Note,
}

/// Adlar ayarlarda görünür; gizlenen sekmeler Türkçe adla kaydedilir.
pub const PAGES: [(Page, char, Two); 15] = [
    (Page::Home, '\u{E80F}', ("Ana sayfa", "Home")),
    (Page::Music, '\u{EC4F}', ("Müzik", "Music")),
    (Page::Apps, '\u{F0E2}', ("Uygulamalar", "Apps")),
    (Page::Ai, '\u{E99A}', ("Yapay zekâ", "AI")),
    (Page::Calendar, '\u{E787}', ("Takvim", "Calendar")),
    (Page::Notes, '\u{E70B}', ("Notlar", "Notes")),
    (Page::Shelf, '\u{E8B7}', ("Dosya rafı", "File shelf")),
    (Page::Tools, '\u{E8AB}', ("Dönüştür", "Convert")),
    (Page::Kit, '\u{E90F}', ("Araçlar", "Tools")),
    (Page::Walls, '\u{E91B}', ("Duvar kağıdı", "Wallpaper")),
    (Page::Tasks, '\u{E9D9}', ("Görevler", "Tasks")),
    (Page::Usage, '\u{E916}', ("Ekran süresi", "Screen time")),
    (Page::Clips, '\u{E77F}', ("Pano", "Clipboard")),
    (Page::Toasts, '\u{EA8F}', ("Bildirimler", "Notifications")),
    (Page::Panel, '\u{E713}', ("Hızlı ayarlar", "Quick settings")),
];

/// Hedefe yaylanarak giden değer.
#[derive(Default)]
struct Spring {
    x: f32,
    v: f32,
    to: f32,
}

impl Spring {
    fn at(x: f32) -> Spring {
        Spring { x, v: 0.0, to: x }
    }

    /// Hareket sürüyorsa `true` döner.
    fn step(&mut self, dt: f32, stiff: f32, damp: f32) -> bool {
        let h = dt / 6.0;
        for _ in 0..6 {
            self.v += ((self.to - self.x) * stiff - self.v * damp) * h;
            self.x += self.v * h;
        }
        if (self.to - self.x).abs() < 0.08 && self.v.abs() < 2.0 {
            *self = Spring::at(self.to);
            return false;
        }
        true
    }
}

struct Surface {
    dc: HDC,
    old: HGDIOBJ,
    bmp: Bitmap,
    w: usize,
    h: usize,
    /// 0 küçük hap, 1 bildirim, 2 açık ada.
    class: u8,
    /// Zemin yalnızca biçim değişince yeniden çizilir.
    base: Vec<u32>,
    shape: [i32; 4],
}

impl Surface {
    fn new(w: usize, h: usize, class: u8) -> Option<Surface> {
        unsafe {
            let bmp = Bitmap::new(w, h)?;
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, bmp.handle.into());
            Some(Surface { dc, old, bmp, w, h, class, base: vec![0; w * h], shape: [-1; 4] })
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteDC(self.dc);
        }
    }
}

/// Kapalı adadaki bildirime tıklayınca ne olacağı.
#[derive(Default, PartialEq, Debug)]
pub enum Tap {
    #[default]
    Close,
    Go(Page),
    /// İnen dosya: sürüklenir, tıklanınca son inenler açılır.
    File(String),
    /// Kaydedilen video: sürüklenir, tıklanınca izlenir.
    Play(String),
    /// Bildirimi gönderen program: kimliği ve adı.
    App(String, String),
    /// Öne getirilecek pencere.
    Front(isize),
}

/// Ada kapalıyken kısa süre görünen bildirim.
#[derive(Default)]
pub struct Live {
    /// Kare simge; kenarı boyundan anlaşılır.
    pub icon: Option<Vec<u8>>,
    pub round: bool,
    pub glyph: char,
    pub tint: Option<Rgb>,
    pub text: String,
    /// Doluysa altta ikinci satır.
    pub sub: String,
    pub note: String,
    pub alarm: bool,
    /// Ses gibi değerler için doluluk çubuğu.
    pub bar: Option<f32>,
    /// Sağdaki düğme: ertele ya da vazgeç.
    pub later: Option<Later>,
    /// Onun solundaki ikinci düğme.
    pub other: Option<Later>,
    pub tap: Tap,
}

pub struct Ui {
    pub hwnd: HWND,
    pub index: Index,
    pub cfg: Option<Config>,
    pub set: Settings,
    pub scanning: bool,

    pub open: bool,
    hover: bool,
    pub focused: bool,
    /// Önde tam ekran bir şey var; ada tamamen gizli.
    pub full: bool,
    /// Önde büyütülmüş pencere var.
    big: bool,
    dragging_in: bool,
    pub page: Page,
    slide: f32,
    slide_dir: f32,
    live: Option<Live>,
    /// Sırasını bekleyen uyarılar: oyun ya da yazı yazma bitince görünür.
    waiting: Vec<Live>,

    w: Spring,
    h: Spring,
    y: Spring,
    a_rest: f32,
    a_live: f32,
    a_body: f32,
    last: Instant,
    pub still: bool,

    pub scale: f32,
    /// Kare başına beklenen ekran yenilemesi.
    skip: u32,
    pub area: RECT,
    /// Adanın durduğu ekran.
    home: isize,
    surface: Option<Surface>,
    words: Vec<(String, u32, Text)>,
    hot: Vec<Hot>,
    heat: Vec<(Act, f32)>,
    over: Option<Act>,
    mouse: Option<(f32, f32)>,
    press: Option<(Act, f32, f32)>,
    /// Tutulan sürgü: hangisi, sol kenarı ve genişliği (piksel).
    grab: Option<(Act, f32, f32)>,
    prev: HWND,

    pub scroll: f32,
    pub scroll_to: f32,
    wheel: i32,

    pub apps: Apps,
    pub data: Data,
    pub agenda: Agenda,
    pub notes: Notes,
    pub tasks: Tasks,
    pub usage: Usage,
    pub toasts: Option<Vec<crate::notify::Row>>,
    pub tools: Tools,
    pub walls: Walls,
    pub clips: Clips,
    pub panel: Panel,
    pub options: Options,
    pub playing: Playing,
    pub kit: Kit,
    pub count: Count,
    pub fresh: Fresh,
    pub phone: Phone,
    pub rec: Rec,
    pub play: Play,
    pub update: crate::update::Step,
    pub battery: Battery,
    pub claude: Claude,
    /// Mikrofonu ve kamerayı kullananlar: kamera mı, program.
    pub eyes: Vec<(bool, String)>,
    /// Çalmakta olan uyarı sesi.
    pub bell: Option<Child>,
    /// Açık sayfanın tek satırlık yazı kutusu.
    pub line: Edit,
    pub write: Write,
    pub icons: HashMap<usize, Vec<u8>>,
    pub file: Option<std::fs::File>,
    helper: Option<Helper>,
    watcher: Option<Helper>,
    /// Nöbetçinin baktığı işler.
    watching: String,
    /// Saatlik işlerin en son yapıldığı saat.
    hour: i64,
    /// En son kapandığı an.
    closed: Option<Instant>,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
}

/// Yardımcı süreçten ve iş parçacıklarından gelen iletiler.
static INBOX: Mutex<Vec<(usize, Vec<u8>)>> = Mutex::new(Vec::new());
/// Menü ya da sürükleme sürerken Windows kendi döngüsünü çalıştırır.
static MODAL: AtomicBool = AtomicBool::new(false);
/// Kabuğun pencere olaylarını bildirdiği ileti.
static SHELL_HOOK: AtomicU32 = AtomicU32::new(0);
static TASKBAR: AtomicU32 = AtomicU32::new(0);
/// Geliştirme: kaç kare çizildiğini dışarıdan ölçmek için.
#[cfg(feature = "dev")]
static TICKS: AtomicU32 = AtomicU32::new(0);
#[cfg(feature = "dev")]
const DEV_TICKS: u32 = WM_APP + 99;
/// Geliştirme: gerçek fareye ve klavyeye dokunmadan, ileti göndererek denemek için.
#[cfg(feature = "dev")]
static HOLD: AtomicBool = AtomicBool::new(false);

pub fn with<R>(f: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    UI.with(|u| u.try_borrow_mut().ok().and_then(|mut u| u.as_mut().map(f)))
}

/// Başka iş parçacığından adaya veri bırakır.
pub fn deliver(hwnd: isize, kind: usize, data: Vec<u8>) {
    if let Ok(mut b) = INBOX.lock() {
        b.push((kind, data));
    }
    unsafe {
        let _ = PostMessageW(Some(HWND(hwnd as _)), APP_INBOX, WPARAM(0), LPARAM(0));
    }
}

fn ease(v: &mut f32, to: f32, k: f32, eps: f32, busy: &mut bool) {
    *v += (to - *v) * k;
    if (to - *v).abs() < eps {
        *v = to;
    } else {
        *busy = true;
    }
}

fn fade(v: &mut f32, on: bool, dt: f32, busy: &mut bool) {
    let to = on as u8 as f32;
    *v = if on { (*v + dt / 0.13).min(1.0) } else { (*v - dt / 0.07).max(0.0) };
    *busy |= *v != to;
}

pub fn clock_text() -> String {
    let t = unsafe { GetLocalTime() };
    format!("{:02}:{:02}", t.wHour, t.wMinute)
}

impl Ui {
    fn new(hwnd: HWND) -> Ui {
        Ui {
            hwnd,
            index: Index::load().unwrap_or_default(),
            cfg: Config::load(),
            set: Settings::load(),
            scanning: false,
            open: false,
            hover: false,
            focused: false,
            full: false,
            big: false,
            dragging_in: false,
            page: Page::Home,
            slide: 1.0,
            slide_dir: 1.0,
            live: None,
            waiting: Vec::new(),
            w: Spring::at(REST_W),
            h: Spring::at(REST_H),
            y: Spring::at(REST_Y),
            a_rest: 1.0,
            a_live: 0.0,
            a_body: 0.0,
            last: Instant::now(),
            still: false,
            scale: 1.0,
            skip: 1,
            area: RECT::default(),
            home: 0,
            surface: None,
            words: Vec::new(),
            hot: Vec::new(),
            heat: Vec::new(),
            over: None,
            mouse: None,
            press: None,
            grab: None,
            prev: HWND::default(),
            scroll: 0.0,
            scroll_to: 0.0,
            wheel: 0,
            apps: Apps::default(),
            data: Data::default(),
            agenda: Agenda::load(crate::time::now()),
            notes: Notes::default(),
            tasks: Tasks::default(),
            usage: Usage::load(crate::time::today()),
            toasts: None,
            tools: Tools::default(),
            walls: Walls::default(),
            clips: Clips::load(),
            panel: Panel::default(),
            options: Options::default(),
            playing: Playing::default(),
            kit: Kit::default(),
            count: Count::default(),
            fresh: Fresh::default(),
            phone: Phone::default(),
            rec: Rec::default(),
            play: Play::default(),
            update: Default::default(),
            battery: Battery::default(),
            claude: Claude::default(),
            eyes: Vec::new(),
            bell: None,
            line: Edit::default(),
            write: Write::Line,
            icons: HashMap::new(),
            file: None,
            helper: None,
            watcher: None,
            watching: String::new(),
            hour: 0,
            closed: None,
        }
    }

    pub fn save_settings(&self) {
        self.set.save();
    }

    /// Yardımcı sürece komut yazar; süreç yoksa başlatır.
    pub fn ask(&mut self, line: &str) {
        for _ in 0..2 {
            if self.helper.is_none() {
                self.helper = Helper::start(self.hwnd);
            }
            if self.helper.as_mut().is_some_and(|h| h.ask(line)) {
                return;
            }
            self.helper = None;
        }
    }

    pub fn timer(&self, id: usize, ms: u32) {
        unsafe {
            if ms == 0 {
                let _ = KillTimer(Some(self.hwnd), id);
            } else {
                SetTimer(Some(self.hwnd), id, ms, None);
            }
        }
    }

    // ---- hareket ----

    fn moving(&self) -> bool {
        self.surface.is_some() && !self.still && !self.full
    }

    fn resting(&self) -> bool {
        !self.open && self.live.is_none()
    }

    fn thin(&self) -> bool {
        self.set.thin && self.big && self.resting()
    }

    /// Küçük adanın, içindekilere göre eni.
    fn rest_w(&self) -> f32 {
        if !self.playing.line.is_empty() {
            return WORDS_W;
        }
        self.plain_w() + self.signs_w()
    }

    /// Sağ uçtaki kapanma işareti, mikrofon ve kamera noktalarının yeri.
    fn signs_w(&self) -> f32 {
        let dot = |cam: bool| if self.eyes.iter().any(|e| e.0 == cam) { 11.0 } else { 0.0 };
        dot(false) + dot(true) + if self.kit.waiting() { 18.0 } else { 0.0 } + if self.phone.on() { 18.0 } else { 0.0 } + if self.claude.waiting() { 18.0 } else { 0.0 } + self.rec_w()
    }

    /// Kayıt noktası ve süresinin yeri.
    fn rec_w(&self) -> f32 {
        if self.rec.on() { 26.0 + self.rec.time().len() as f32 * 7.0 } else { 0.0 }
    }

    fn plain_w(&self) -> f32 {
        let more = |on: bool, w: f32| if on { w } else { 0.0 };
        REST_W + more(self.data.timer.is_some(), 30.0) + more(self.playing.on, 30.0) + more(self.set.date, 68.0)
    }

    fn live_w(&self) -> f32 {
        match &self.live {
            Some(l) if l.other.is_some() => LIVE_BUTTONS,
            Some(l) if l.later.is_some() => LIVE_BUTTON,
            Some(l) if !l.sub.is_empty() => LIVE_WIDE,
            _ => LIVE_W,
        }
    }

    fn aim(&mut self) {
        let (mut w, mut h, mut y) = (self.rest_w(), REST_H, REST_Y);
        if self.open {
            (w, h) = (PANEL_W, PANEL_H);
        } else if self.live.is_some() {
            (w, h) = (self.live_w(), LIVE_H);
        } else if self.thin() {
            (w, h, y) = if self.hover { (150.0, 12.0, 3.0) } else { (110.0, 5.0, 2.0) };
        } else if self.hover {
            (w, h) = (w + 14.0, h + 4.0);
        }
        (self.w.to, self.h.to, self.y.to) = (w, h, y);
    }

    /// Yüzey, gösterilen biçime göre büyür; küçülme ancak hareket bitince yapılır.
    fn fit(&mut self, busy: bool) {
        let need = if self.open || self.a_body > 0.0 || self.h.x > LIVE_H + 8.0 {
            2
        } else if self.live.is_some() || self.a_live > 0.0 || self.w.x > REST_W + 188.0 || self.h.x > REST_H + 5.0 {
            1
        } else {
            0
        };
        let now = self.surface.as_ref().map(|s| s.class);
        if now == Some(need) || (busy && now.is_some_and(|c| c > need)) {
            return;
        }
        let (w, h) = match need {
            0 => (REST_W + 200.0, REST_Y + REST_H + 7.0),
            1 => (LIVE_BUTTONS + 40.0, REST_Y + LIVE_H + 12.0),
            _ => (PANEL_W + 2.0 * GLOW, REST_Y + PANEL_H + GLOW + 6.0),
        };
        self.surface = None;
        self.surface = Surface::new((w * self.scale).ceil() as usize, (h * self.scale).ceil() as usize, need);
        if need == 0 || (need == 1 && self.live.is_none()) {
            self.release();
        }
    }

    /// Ada kapanınca sayfalara ait her şey bellekten atılır.
    fn release(&mut self) {
        self.words = Vec::new();
        self.hot = Vec::new();
        self.heat = Vec::new();
        self.icons = HashMap::new();
        self.file = None;
        self.apps.release();
        self.data.release();
        self.notes.release();
        self.tasks = Tasks::default();
        self.toasts = None;
        self.tools.release();
        self.walls.release();
        self.panel = Panel::default();
        self.kit.release();
        self.count = Count::default();
        self.fresh = Fresh::default();
        self.phone.release();
        self.helper = None;
    }

    fn tick(&mut self) {
        #[cfg(feature = "dev")]
        TICKS.fetch_add(1, Relaxed);
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().clamp(0.0005, 0.034);
        self.last = now;
        let mut anim = 1i32;
        unsafe {
            let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut anim as *mut i32 as *mut _), Default::default());
        }
        let calm = anim == 0;
        self.aim();
        let (stiff, damp) = if self.resting() { (400.0, 38.0) } else { (300.0, 26.5) };
        let mut busy = false;
        for s in [&mut self.w, &mut self.h, &mut self.y] {
            if calm {
                *s = Spring::at(s.to);
            } else {
                busy |= s.step(dt, stiff, damp);
            }
        }
        let k = if calm { 1.0 } else { 1.0 - (-dt * 22.0).exp() };
        let ft = if calm { 1.0 } else { dt };
        let (rest, thin) = (self.resting(), self.thin());
        let (w, h) = (self.w.x, self.h.x);
        fade(&mut self.a_rest, rest && !thin && w < self.w.to + 100.0, ft, &mut busy);
        fade(&mut self.a_live, self.live.is_some() && !self.open && h < 90.0, ft, &mut busy);
        fade(&mut self.a_body, self.open && h > 120.0, ft, &mut busy);
        if self.open {
            ease(&mut self.slide, 1.0, k, 0.004, &mut busy);
            ease(&mut self.scroll, self.scroll_to, k, 0.003, &mut busy);
        }
        let over = self.over;
        if let Some(o) = over {
            if !self.heat.iter().any(|h| h.0 == o) {
                self.heat.push((o, 0.0));
            }
        }
        for (a, v) in &mut self.heat {
            ease(v, (over == Some(*a)) as u8 as f32, k, 0.01, &mut busy);
        }
        self.heat.retain(|h| h.1 > 0.0 || over == Some(h.0));
        self.still = !busy;
        self.fit(busy);
        self.paint();
        self.present();
        if self.open {
            self.rehover();
        }
        if !busy {
            self.beat();
        }
    }

    /// Saniyelik yenileme yalnızca gerçekten değişen bir şey varken açık kalır.
    pub fn beat(&mut self) {
        let song = self.open && self.page == Page::Music && self.data.media.as_ref().is_some_and(|m| m.playing);
        let ms = if self.full {
            0
        } else if song && !self.data.lyrics.is_empty() {
            200
        } else if song || self.rec.on() || self.data.timer.is_some() || self.kit.warned || (self.kit.waiting() && self.open && self.page == Page::Kit) || self.phone_waits() {
            1000
        } else {
            0
        };
        if ms != self.data.beat {
            self.data.beat = ms;
            self.timer(T_BEAT, ms);
        }
    }

    // ---- çizim ----

    fn paint(&mut self) {
        let Some(mut sf) = self.surface.take() else { return };
        let k = self.scale;
        let (w, h) = (sf.w, sf.h);
        let (pw, ph) = ((self.w.x * k).round().max(2.0), (self.h.x * k).round().max(2.0));
        let (px, py) = (((w as f32 - pw) / 2.0).round(), (self.y.x * k).round());
        let r = (34.0 * k).min(ph / 2.0);

        let shape = [pw as i32, ph as i32, py as i32, sf.class as i32];
        if sf.shape != shape {
            sf.shape = shape;
            sf.base.fill(0);
            let mut c = Canvas::new(w, h, &mut sf.base);
            let t = ((self.h.x - LIVE_H) / 90.0).clamp(0.0, 1.0);
            let glow = 1.0 + (GLOW * k - 1.0) * t;
            c.panel(px, py, pw, ph, r, glow, BLACK, 1.0, WHITE, 0.13, 0.4 * t);
            // Haptan ekranın üst kenarına kadar olan boşluk da fareyi yakalasın.
            for row in 0..(py.max(0.0) as usize).min(h) {
                for p in &mut sf.base[row * w + px.max(0.0) as usize..row * w + ((px + pw) as usize).min(w)] {
                    *p = (*p).max(0x0100_0000);
                }
            }
        }
        sf.bmp.pixels_mut().copy_from_slice(&sf.base);

        if self.words.len() > 140 {
            self.words.clear();
        }
        let mut words = std::mem::take(&mut self.words);
        let heat = std::mem::take(&mut self.heat);
        let mut hot = std::mem::take(&mut self.hot);
        hot.clear();
        let mut c = Canvas::new(w, h, sf.bmp.pixels_mut());
        c.clip = [px + 1.0, py + 1.0, px + pw - 1.0, py + ph - 1.0];
        let mid = w as f32 / 2.0;
        let mut p = Pen { c, k, ox: mid, oy: py, words: &mut words, hot: &mut hot, heat: &heat };
        if self.a_rest > 0.0 {
            p.c.fade = self.a_rest;
            self.draw_rest(&mut p, ph / k);
        }
        if self.thin() && !self.eyes.is_empty() {
            // İnce çizgide de mikrofonun açık olduğu görülsün.
            p.c.fade = 1.0 - self.a_rest;
            let cam = self.eyes.iter().any(|e| e.0);
            p.rect(pw / k / 2.0 - 18.0, ph / k / 2.0 - 1.5, 10.0, 3.0, 1.5, if cam { GREEN } else { ORANGE }, 1.0);
        }
        if self.a_live > 0.0 {
            p.c.fade = self.a_live;
            self.draw_live(&mut p, ph / k);
        }
        if self.a_body > 0.0 {
            p.ox = mid - PANEL_W / 2.0 * k;
            p.c.fade = self.a_body;
            self.draw_tabs(&mut p);
            p.c.fade = self.a_body * self.slide;
            p.ox += (BODY.0 + (1.0 - self.slide) * 26.0 * self.slide_dir) * k;
            p.oy += BODY.1 * k;
            match self.page {
                Page::Home => self.draw_home(&mut p),
                Page::Music => self.draw_music(&mut p),
                Page::Apps => self.draw_apps(&mut p),
                Page::Ai => self.draw_ai(&mut p),
                Page::Calendar => self.draw_calendar(&mut p),
                Page::Notes => self.draw_notes(&mut p),
                Page::Shelf => self.draw_shelf(&mut p),
                Page::Tasks => self.draw_tasks(&mut p),
                Page::Usage => self.draw_usage(&mut p),
                Page::Clips => self.draw_clips(&mut p),
                Page::Toasts => self.draw_toasts(&mut p),
                Page::Tools => self.draw_tools(&mut p),
                Page::Kit => self.draw_kit(&mut p),
                Page::Walls => self.draw_walls(&mut p),
                Page::Panel => self.draw_panel(&mut p),
                Page::Settings => self.draw_options(&mut p),
                Page::Claude => self.draw_claude(&mut p),
            }
        }
        self.words = words;
        self.heat = heat;
        self.hot = hot;
        self.surface = Some(sf);
    }

    fn draw_rest(&self, p: &mut Pen, h: f32) {
        let half = if self.resting() { self.w.to } else { self.rest_w() } / 2.0;
        let mut left = 16.0 - half;
        // Sağ uçtan içeri: kamera, mikrofon, kapanma işareti. Kalanlar onların soluna kayar.
        let mut edge = half - 14.0;
        for (cam, c) in [(true, GREEN), (false, ORANGE)] {
            if self.eyes.iter().any(|e| e.0 == cam) {
                p.rect(edge - 6.0, h / 2.0 - 3.0, 6.0, 6.0, 3.0, c, 1.0);
                edge -= 11.0;
            }
        }
        if self.kit.waiting() {
            p.glyph('\u{E7E8}', edge - 6.0, h / 2.0, 12.0, ORANGE, 1.0);
            edge -= 18.0;
        }
        if self.phone.on() {
            p.glyph('\u{E8EA}', edge - 6.0, h / 2.0, 12.0, accent(), 1.0);
            edge -= 18.0;
        }
        if self.claude.waiting() {
            p.glyph('\u{E99A}', edge - 6.0, h / 2.0, 12.0, ORANGE, 1.0);
            edge -= 18.0;
        }
        if self.rec.on() {
            let w = p.right(&self.rec.time(), edge, h / 2.0 - 0.5, 12.5, INK, 80.0);
            p.rect(edge - w - 14.0, h / 2.0 - 4.0, 8.0, 8.0, 4.0, RED, 1.0);
            edge -= self.rec_w();
        }
        let right = edge + 14.0;
        if self.playing.on {
            let y = h / 2.0 - 11.0;
            if self.playing.art.is_empty() {
                p.rect(9.0 - half, y, 22.0, 22.0, 7.0, WHITE, 0.14);
                p.glyph('\u{EC4F}', 20.0 - half, h / 2.0, 11.0, INK, 1.0);
            } else {
                p.image(&self.playing.art, NOW_PX, 9.0 - half, y, 22.0, 1.0, 7.0);
            }
            left += 24.0;
        }
        left += p.bold(&self.data.clock, left, h / 2.0 - 0.5, 13.5, INK, 80.0) + 12.0;
        if !self.playing.line.is_empty() {
            let end = if self.data.timer.is_some() { 66.0 } else { 16.0 };
            p.text(&self.playing.line, left, h / 2.0 - 0.5, 12.0, INK, right - end - left);
            if let Some(s) = self.data.timer_left() {
                p.right(&s, right - 14.0, h / 2.0 - 0.5, 13.5, ORANGE, 80.0);
            }
            return;
        }
        if self.set.date {
            p.text(&date_text(true), left - 2.0, h / 2.0 - 0.5, 12.0, MUTE, 80.0);
        }
        match self.data.timer_left() {
            Some(s) => {
                p.right(&s, right - 14.0, h / 2.0 - 0.5, 13.5, ORANGE, 80.0);
            }
            None if self.playing.on => {
                // Hareketsiz ses çubukları; oynatmak boş yere sürekli çizim isterdi.
                for (i, t) in [7.0, 13.0, 9.0, 15.0, 6.0].iter().enumerate() {
                    p.rect(right - 38.0 + i as f32 * 4.6, h / 2.0 - t / 2.0, 2.6, *t, 1.3, self.playing.color, 1.0);
                }
            }
            None => {
                for (i, j) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    p.rect(right - 29.0 + i as f32 * 8.0, h / 2.0 - 7.0 + j as f32 * 8.0, 5.6, 5.6, 1.8, MUTE, 1.0);
                }
            }
        }
    }

    fn draw_live(&self, p: &mut Pen, h: f32) {
        let Some(l) = &self.live else { return };
        let width = self.live_w();
        let (left, cy) = (-width / 2.0, h / 2.0);
        match &l.icon {
            Some(d) => p.image(d, (d.len() as f32 / 4.0).sqrt() as usize, left + 11.0, cy - 14.0, 28.0, 1.0, if l.round { 14.0 } else { 0.0 }),
            None => p.glyph(l.glyph, left + 25.0, cy, 18.0, l.tint.unwrap_or(if l.alarm { ORANGE } else { accent() }), 1.0),
        }
        let mut end = 18.0;
        let (note, c) = match l.later {
            Some(Later::Off) => (self.kit.left(), ORANGE),
            Some(Later::Film) => (self.rec.time(), INK),
            _ => (l.note.clone(), MUTE),
        };
        for (what, act) in [(&l.later, Act::Later), (&l.other, Act::Other)] {
            let Some(what) = what else { continue };
            let button = what.name();
            let w = if button.chars().count() > 8 { 98.0 } else { 78.0 };
            let x = if act == Act::Later { 9.0 } else { end - 5.0 };
            p.chip(button, -left - w - x, cy - 14.0, w, 28.0, act, act == Act::Later);
            end = w + x + 11.0;
        }
        let note = p.right(&note, -left - end, cy - 0.5, 12.5, c, 100.0);
        match l.bar {
            Some(f) => {
                let w = width - 118.0;
                p.rect(left + 48.0, cy - 3.0, w, 6.0, 3.0, WHITE, 0.2);
                p.rect(left + 48.0, cy - 3.0, (w * f).max(6.0), 6.0, 3.0, accent(), if f > 0.0 { 1.0 } else { 0.0 });
            }
            None if !l.sub.is_empty() => {
                p.bold(&l.text, left + 48.0, cy - 8.5, 13.0, INK, width - 62.0 - end.max(note));
                p.text(&l.sub, left + 48.0, cy + 8.5, 11.0, MUTE, width - 66.0);
            }
            None => {
                p.bold(&l.text, left + 48.0, cy - 0.5, 14.0, INK, width - 60.0 - end - note);
            }
        }
    }

    fn tabs(&self) -> Vec<(Page, char, Two)> {
        PAGES.iter().filter(|p| !self.set.tabs_off.iter().any(|t| t == p.2 .0)).copied().collect()
    }

    /// Ayarlar, hızlı ayarlar sekmesinin altındadır.
    fn tab_page(&self) -> Page {
        if self.page == Page::Settings { Page::Panel } else { self.page }
    }

    fn next_tab(&mut self, d: i32) {
        let (tabs, now) = (self.tabs(), self.tab_page());
        let at = tabs.iter().position(|p| p.0 == now).unwrap_or(0) as i32;
        self.go(tabs[(at + d).clamp(0, tabs.len() as i32 - 1) as usize].0);
    }

    fn draw_tabs(&self, p: &mut Pen) {
        p.bold(&self.data.clock, 22.0, 25.0, 13.5, INK, 80.0);
        let tabs = self.tabs();
        // Mikrofon ya da kamera açıksa tarihin yerinde kullanan program yazar.
        if let Some((_, name)) = self.eyes.first() {
            let more = self.eyes.iter().filter(|e| e.1 != *name).count();
            let name = if more > 0 { format!("{name} +{more}") } else { name.clone() };
            let mut x = PANEL_W - 26.0 - p.right(&name, PANEL_W - 20.0, 25.0, 12.0, INK, 72.0);
            for (cam, c) in [(true, GREEN), (false, ORANGE)] {
                if self.eyes.iter().any(|e| e.0 == cam) {
                    p.rect(x - 6.0, 22.5, 6.0, 6.0, 3.0, c, 1.0);
                    x -= 9.0;
                }
            }
        } else {
            p.right(&date_text(tabs.len() > 12), PANEL_W - 22.0, 25.0, 12.5, MUTE, 170.0);
        }
        let step = 30.0;
        let x0 = PANEL_W / 2.0 - step * (tabs.len() - 1) as f32 / 2.0;
        for (i, (page, g, _)) in tabs.iter().enumerate() {
            let (cx, on) = (x0 + i as f32 * step, *page == self.tab_page());
            let heat = p.heat(Act::Tab(i));
            if heat > 0.0 {
                p.rect(cx - 14.0, 10.0, 28.0, 28.0, 9.0, WHITE, 0.12 * heat);
            }
            p.glyph(*g, cx, 24.0, 15.0, if on { INK } else { MUTE }, 1.0);
            if on {
                p.rect(cx - 2.0, 37.5, 4.0, 4.0, 2.0, accent(), 1.0);
            }
            p.hot(cx - step / 2.0, 0.0, step, 44.0, Act::Tab(i));
        }
    }

    fn present(&self) {
        let Some(sf) = &self.surface else { return };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let size = SIZE { cx: sf.w as i32, cy: sf.h as i32 };
        let pos = self.origin();
        unsafe {
            let _ = UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&pos),
                Some(&size),
                Some(sf.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }

    fn origin(&self) -> POINT {
        let w = self.surface.as_ref().map_or(0, |s| s.w as i32);
        POINT { x: (self.area.left + self.area.right - w) / 2, y: self.area.top }
    }

    // ---- açma, kapama, sayfa ----

    /// Adanın duracağı ekran, alanı ve ölçeği.
    fn measure(&self) -> (isize, RECT, f32) {
        let Some(s) = screen::home(&self.set.screen) else { return (self.home, self.area, self.scale) };
        let (mut dx, mut dy) = (96, 96);
        unsafe {
            let _ = GetDpiForMonitor(HMONITOR(s.id as _), MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        }
        let [left, top, right, bottom] = s.area;
        (s.id, RECT { left, top, right, bottom }, dx as f32 / 96.0)
    }

    /// Ada fareyi izliyorsa farenin geçtiği ekrana taşınır. Açıkken ve haber gösterirken yerinde durur.
    pub fn follow(&mut self) {
        if self.full || !self.resting() || self.set.screen != screen::MOUSE {
            return;
        }
        if screen::home(screen::MOUSE).is_some_and(|s| s.id != self.home) {
            self.place();
            // Gidilen ekranda oyun olabilir.
            self.front_changed();
        }
    }

    /// Ekranı ve ölçeğini okur; çözünürlük ya da ekran seçimi değişince yeniden çağrılır.
    pub fn place(&mut self) {
        (self.home, self.area, self.scale) = self.measure();
        unsafe {
            let dc = GetDC(None);
            self.skip = (GetDeviceCaps(Some(dc), VREFRESH) as u32 / 100).clamp(1, 4);
            ReleaseDC(None, dc);
        }
        self.words.clear();
        self.surface = None;
        self.fit(false);
        self.wake();
    }

    pub fn wake(&mut self) {
        self.still = false;
    }

    /// Adayı duruma en uygun sayfada açar.
    fn open_here(&mut self, focus: bool) {
        self.follow();
        let page = if self.claude.waiting() {
            Page::Claude
        } else if self.open {
            self.page
        } else if cfg!(feature = "dev") && std::env::var_os("DENEME_ANA").is_some() {
            Page::Home
        } else {
            let shown = |page: Page| page == Page::Settings || self.tabs().iter().any(|t| t.0 == page);
            landing(self.page, self.closed.map(|c| c.elapsed()), self.playing.on, shown)
        };
        self.open(page, focus);
    }

    /// Kısayol: açıksa kapatır, değilse yazmaya hazır açar.
    fn hotkey(&mut self) {
        if self.open && self.focused { self.close() } else { self.open_here(true) }
    }

    pub fn open(&mut self, page: Page, focus: bool) {
        if self.full {
            return;
        }
        self.timer(T_DWELL, 0);
        self.timer(T_LEAVE, 0);
        if !self.open {
            self.live = None;
            self.fresh_page();
            self.open = true;
            self.hover = false;
            self.prev = unsafe { GetForegroundWindow() };
            self.page = page;
            self.slide = 0.0;
            self.slide_dir = 0.0;
            self.last = Instant::now();
            self.enter();
        } else if self.page != page {
            self.go(page);
        }
        if focus {
            self.focus();
        }
        self.wake();
    }

    /// Yazı kutusu her sayfada boş başlar, not kaydedilir.
    fn fresh_page(&mut self) {
        self.stop_adding();
        self.write = Write::Line;
        self.notes.save();
    }

    pub fn close(&mut self) {
        if self.open {
            self.shut();
            self.next_waiting();
        }
    }

    fn shut(&mut self) {
        if !self.open {
            return;
        }
        self.fresh_page();
        self.open = false;
        self.closed = Some(Instant::now());
        self.hover = false;
        self.over = None;
        self.press = None;
        self.grab = None;
        self.mouse = None;
        self.dragging_in = false;
        self.apps.leave();
        self.data.edit = None;
        self.last = Instant::now();
        self.wake();
        self.timer(T_LEAVE, 0);
        // Sonuç bekleyen işler sürer, süreç bitince kendiliğinden kapanır.
        self.helper = None;
        unsafe {
            if self.focused && !self.prev.is_invalid() && GetForegroundWindow() == self.hwnd {
                let _ = SetForegroundWindow(self.prev);
            }
        }
        self.focused = false;
    }

    /// Klavyeyi adaya alır. Yalnızca kullanıcı adaya tıklayınca çağrılır.
    pub fn focus(&mut self) {
        #[cfg(feature = "dev")]
        if HOLD.load(Relaxed) {
            return;
        }
        if self.focused {
            return;
        }
        self.focused = true;
        unsafe {
            unlock_foreground();
            let _ = SetForegroundWindow(self.hwnd);
            let _ = SetFocus(Some(self.hwnd));
        }
    }

    pub fn go(&mut self, page: Page) {
        let at = |p: Page| PAGES.iter().position(|x| x.0 == p).unwrap_or(PAGES.len());
        if page == self.page {
            return;
        }
        self.slide_dir = if at(page) > at(self.page) { 1.0 } else { -1.0 };
        self.slide = 0.0;
        self.apps.leave();
        self.fresh_page();
        self.data.edit = None;
        if self.page == Page::Tasks {
            self.ask("gorev 0");
        }
        self.page = page;
        self.enter();
        self.wake();
    }

    /// Açılan sayfanın verisini ister.
    fn enter(&mut self) {
        self.scroll = 0.0;
        self.scroll_to = 0.0;
        match self.page {
            Page::Home => self.enter_home(),
            Page::Music => {
                self.ask("medya");
                self.ask("sesoku");
            }
            Page::Apps => {
                self.refresh_index();
                if self.index_age() > Duration::from_secs(600) {
                    self.scan();
                }
                self.rebuild();
            }
            Page::Calendar => self.enter_calendar(),
            Page::Notes => self.notes.load(),
            Page::Tasks => self.ask("gorev 1"),
            Page::Usage => self.enter_usage(),
            Page::Toasts => self.enter_toasts(),
            Page::Tools => self.enter_tools(),
            Page::Walls => self.enter_walls(),
            Page::Shelf if self.fresh.show => self.ask("inenler"),
            Page::Shelf => {
                if self.phone.show {
                    self.enter_phone();
                }
                self.shelf_icons();
            }
            Page::Kit => self.enter_kit(),
            Page::Panel => self.enter_panel(),
            Page::Settings => self.enter_options(),
            Page::Clips => self.clips_show(),
            Page::Claude => self.claude_seen(),
            _ => {}
        }
        self.beat();
    }

    /// Kaçırılmaması gereken uyarı. Şu an gösterilemiyorsa sıraya girer.
    pub fn alarm(&mut self, live: Live) {
        self.follow();
        if self.full || self.alarmed() || self.typing() {
            self.waiting.push(live);
        } else {
            self.show_live(live, ALARM_MS);
        }
    }

    /// Acelesi olmayan ama kaçmaması gereken haber.
    pub fn show_or_wait(&mut self, live: Live, ms: u32) {
        self.follow();
        if self.full || self.open || self.alarmed() {
            self.waiting.push(live);
        } else {
            self.show_live(live, ms);
        }
    }

    /// Ne olursa olsun hemen gösterilir; bakılmamış uyarı sıraya döner.
    pub fn interrupt(&mut self, live: Live, ms: u32) {
        self.shut();
        self.keep_alarm();
        self.show_live(live, ms);
    }

    /// Yerine başka bir şey gelecek olan uyarıyı sıraya geri koyar.
    pub fn keep_alarm(&mut self) {
        if let Some(l) = self.live.take().filter(|l| l.alarm && l.later != Some(Later::Off)) {
            self.waiting.insert(0, l);
        }
    }

    /// Sırada bekleyen, uyarı olmayan haberler.
    pub fn waiting_news(&self) -> usize {
        self.waiting.iter().filter(|l| !l.alarm).count()
    }

    /// Kapanma uyarısını kaldırır.
    pub fn drop_warning(&mut self) {
        if self.live.as_ref().is_some_and(|l| l.later == Some(Later::Off)) {
            self.live = None;
            self.timer(T_LIVE, 0);
        }
    }

    pub fn live_mut(&mut self) -> Option<&mut Live> {
        self.live.as_mut()
    }

    pub fn showing_file(&self) -> bool {
        !self.live_file().is_empty()
    }

    pub fn alarmed(&self) -> bool {
        self.live.as_ref().is_some_and(|l| l.alarm)
    }

    /// Kapalı adaya haber veren süreci ayarlara göre başlatır ya da durdurur.
    pub fn rewatch(&mut self) {
        self.timer(T_WATCH, 0);
        let jobs = [(self.set.music, "muzik"), (self.set.music && self.set.words, "sozler"), (self.set.levels, "ses"), (self.set.toasts, "bildirim"), (self.set.eyes, "goz"), (self.set.fresh, "inen"), (self.set.caps, "caps")];
        let want = if self.full { String::new() } else { jobs.iter().filter(|j| j.0).map(|j| j.1).collect::<Vec<_>>().join(",") };
        if want == self.watching {
            return;
        }
        self.watcher = None;
        self.playing = Playing::default();
        self.eyes = Vec::new();
        if !want.is_empty() {
            self.watcher = Helper::watcher(self.hwnd, &want);
        }
        self.watching = want;
        self.wake();
    }

    /// Yardımcı süreçleri kapatır; gerektikçe yeniden başlarlar.
    pub fn renew_helpers(&mut self) {
        self.helper = None;
        self.watcher = None;
        self.watching.clear();
        self.rewatch();
    }

    pub fn next_waiting(&mut self) {
        if self.kit.warned && !self.open && self.live.is_none() {
            self.show_warning();
        } else if !self.full && !self.open && !self.waiting.is_empty() {
            let live = self.waiting.remove(0);
            self.show_live(live, ALARM_MS);
        }
    }

    pub fn show_live(&mut self, live: Live, ms: u32) {
        self.shut();
        if self.full {
            return;
        }
        self.live = Some(live);
        self.timer(T_LIVE, ms);
        self.wake();
    }

    /// Adayı kapatıp kısa ömürlü süreçle bir şey açar.
    pub fn launch(&mut self, mode: &str, id: &str, live: Live) {
        self.spawn(mode, id);
        self.show_live(live, 1500);
    }

    /// Ekran alıntısında ada görüntüye girmesin diye bildirimsiz ve beklemeden küçülür.
    pub fn launch_quietly(&mut self, mode: &str, id: &str) {
        self.spawn(mode, id);
        self.vanish();
    }

    /// Ekrandan yazı ya da renk seçtirir; sonuç `snipped` ile gelir.
    pub fn pick(&mut self, what: &str) {
        let me = (self.hwnd.0 as isize).to_string();
        self.start_aside(&["--sec", what, &me]);
        self.vanish();
    }

    fn vanish(&mut self) {
        self.shut();
        self.aim();
        for s in [&mut self.w, &mut self.h, &mut self.y] {
            *s = Spring::at(s.to);
        }
        (self.a_rest, self.a_body) = (1.0, 0.0);
    }

    fn spawn(&mut self, mode: &str, id: &str) {
        self.start_aside(&["--launch", mode, id]);
    }

    fn start_aside(&mut self, args: &[&str]) {
        let Ok(exe) = std::env::current_exe() else { return };
        if let Ok(child) = Command::new(exe).args(args).spawn() {
            unsafe {
                let _ = AllowSetForegroundWindow(child.id());
            }
        }
        // Açılan program öne geçecek; eski pencereye dönülmesin.
        self.focused = false;
    }

    // ---- program listesi ----

    pub fn index_age(&self) -> Duration {
        self.index.stamp.and_then(|s| s.elapsed().ok()).unwrap_or(Duration::MAX)
    }

    pub fn refresh_index(&mut self) {
        let on_disk = std::fs::metadata(crate::store::index_path()).and_then(|m| m.modified()).ok();
        if on_disk.is_some() && on_disk != self.index.stamp {
            if let Ok(i) = Index::load() {
                self.index = i;
                self.icons.clear();
                self.file = None;
            }
        }
        if self.cfg.is_none() && !self.index.apps.is_empty() {
            self.save();
        }
    }

    pub fn scan(&mut self) {
        if self.scanning {
            return;
        }
        let Ok(exe) = std::env::current_exe() else { return };
        const BELOW_NORMAL: u32 = 0x4000;
        if let Ok(mut child) = Command::new(exe).arg("--scan").creation_flags(BELOW_NORMAL).spawn() {
            self.scanning = true;
            let hwnd = self.hwnd.0 as isize;
            let _ = std::thread::Builder::new().stack_size(64 << 10).spawn(move || {
                let _ = child.wait();
                unsafe {
                    let _ = PostMessageW(Some(HWND(hwnd as _)), APP_SCANNED, WPARAM(0), LPARAM(0));
                }
            });
        }
    }

    // ---- fare ----

    fn hit(&self, x: f32, y: f32) -> Option<Act> {
        self.hot.iter().rev().find(|h| x >= h.rect[0] && x < h.rect[2] && y >= h.rect[1] && y < h.rect[3]).map(|h| h.act)
    }

    /// İçerik imlecin altında kayınca vurgulanan yer de tazelenir.
    fn rehover(&mut self) {
        let Some((x, y)) = self.mouse else { return };
        let over = self.hit(x, y);
        if over != self.over {
            self.over = over;
            self.wake();
            if let (Some(Act::Tile(i)), Page::Apps) = (over, self.page) {
                self.apps.sel = i;
            }
        }
    }

    /// Klavyeyle seçilen öğeyi vurgular; fare kıpırdayınca söz yine farenindir.
    pub fn pin(&mut self, a: Act) {
        self.mouse = None;
        self.over = Some(a);
    }

    fn inside(&self, x: f32, y: f32) -> bool {
        let Some(sf) = &self.surface else { return false };
        let (hw, m) = (self.w.to * self.scale / 2.0, 6.0 * self.scale);
        (x - sf.w as f32 / 2.0).abs() < hw + m && y >= -1.0 && y < (self.y.to + self.h.to) * self.scale + m
    }

    fn on_move(&mut self, x: i32, y: i32) {
        let (x, y) = (x as f32, y as f32);
        if self.mouse.is_none() {
            let mut t = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut t);
            }
        }
        self.mouse = Some((x, y));
        if self.grab.is_some() {
            self.slide_to(x, false);
            return;
        }
        if !self.open {
            if self.live.is_some() {
                self.rehover();
                self.drag_out(x, y);
            } else if !self.hover {
                self.hover = true;
                self.last = Instant::now();
                self.wake();
                if self.set.hover {
                    self.timer(T_DWELL, 150);
                }
            }
            return;
        }
        self.timer(T_LEAVE, if self.inside(x, y) { 0 } else { 320 });
        self.drag_out(x, y);
        self.rehover();
    }

    /// Basılı tutulan dosya biraz oynatılınca sürükleme başlar.
    fn drag_out(&mut self, x: f32, y: f32) {
        let Some((act, px, py)) = self.press else { return };
        let (i, kind) = match act {
            Act::ShelfAll => (-1, 0),
            Act::Shelf(i) => (i as isize, 0),
            Act::Shot(i) => (i as isize, 1),
            Act::Clip(i) => (i as isize, 2),
            Act::Fresh(i) => (i as isize, 3),
            Act::Got => (0, 4),
            _ => return,
        };
        if (px - x).abs() + (py - y).abs() > 6.0 * self.scale {
            self.press = None;
            unsafe {
                let _ = PostMessageW(Some(self.hwnd), APP_DRAGOUT, WPARAM(i as usize), LPARAM(kind));
            }
        }
    }

    /// Kapalı adada görünen dosya.
    fn live_file(&self) -> Vec<String> {
        match self.live.as_ref().map(|l| &l.tap) {
            Some(Tap::File(f) | Tap::Play(f)) => vec![f.clone()],
            _ => Vec::new(),
        }
    }

    fn on_leave(&mut self) {
        #[cfg(feature = "dev")]
        if HOLD.load(Relaxed) {
            return;
        }
        self.mouse = None;
        self.hover = false;
        self.over = None;
        self.timer(T_DWELL, 0);
        if self.open {
            self.timer(T_LEAVE, 320);
        }
        self.wake();
    }

    pub fn typing(&self) -> bool {
        let written = self.data.edit.as_ref().is_some_and(|e| !e.is_empty()) || !self.line.text.is_empty();
        self.open && self.focused && (written || self.write == Write::Note || self.apps.typing())
    }

    fn on_down(&mut self, x: i32, y: i32) {
        let (x, y) = (x as f32, y as f32);
        if !self.open {
            self.press = (!self.live_file().is_empty()).then_some((Act::Got, x, y));
            return;
        }
        let Some(act) = self.hit(x, y) else { return };
        self.press = Some((act, x, y));
        if matches!(act, Act::Seek | Act::Volume | Act::Bright | Act::AppVol(_)) {
            if let Some(h) = self.hot.iter().find(|h| h.act == act) {
                self.grab = Some((act, h.rect[0], h.rect[2] - h.rect[0]));
                unsafe {
                    SetCapture(self.hwnd);
                }
                self.slide_to(x, false);
            }
        }
    }

    fn on_up(&mut self, x: i32, y: i32) {
        let (x, y) = (x as f32, y as f32);
        if self.grab.is_some() {
            self.slide_to(x, true);
            self.grab = None;
            unsafe {
                let _ = ReleaseCapture();
            }
            return;
        }
        if !self.open {
            self.tapped(self.hit(x, y));
            return;
        }
        let press = self.press.take();
        if let (Some(a), Some((b, ..))) = (self.hit(x, y), press) {
            if a == b {
                self.wake();
                self.act(a);
            }
        }
    }

    /// Kapalı adaya tıklandı.
    fn tapped(&mut self, on: Option<Act>) {
        self.press = None;
        let Some(mut l) = self.live.take() else {
            return if self.rec.on() { self.rec_show(2500) } else { self.open_here(false) };
        };
        self.wake();
        let what = match on {
            Some(Act::Later) => l.later.take(),
            Some(Act::Other) => l.other.take(),
            _ => None,
        };
        if let Some(what) = what {
            self.hush();
            return self.postpone(what);
        }
        if self.kit.warned {
            // Kapanma uyarısı yanlışlıkla kaybolmasın; yalnızca düğmesi iptal eder.
            return self.next_waiting();
        }
        self.hush();
        match l.tap {
            Tap::Close => self.next_waiting(),
            Tap::Go(page) => self.open(page, false),
            Tap::App(id, name) => self.open_app(&id, name),
            Tap::Front(w) => {
                unsafe { bring(HWND(w as _)) };
                self.next_waiting();
            }
            Tap::Play(f) => self.launch("git", &f, Live { glyph: '\u{E714}', text: t!("Video açılıyor", "Opening the video").into(), ..Default::default() }),
            Tap::File(_) => {
                self.phone.show = false;
                self.fresh.show = true;
                self.open(Page::Shelf, false);
            }
        }
    }

    pub fn holding(&self) -> bool {
        self.grab.is_some()
    }

    fn slide_to(&mut self, x: f32, done: bool) {
        if let Some((act, left, w)) = self.grab {
            self.slider_moved(act, ((x - left) / w).clamp(0.0, 1.0), done);
            self.wake();
        }
    }

    fn on_wheel(&mut self, delta: i32) {
        if !self.open {
            return;
        }
        self.wheel += delta;
        let n = self.wheel / 120;
        self.wheel -= n * 120;
        if n == 0 {
            return;
        }
        self.wake();
        if self.mouse.is_some_and(|m| m.1 < (REST_Y + 44.0) * self.scale) {
            self.next_tab(-n);
            return;
        }
        if self.page == Page::Notes && self.over == Some(Act::Note) {
            return self.note_wheel(-n);
        }
        let max = match self.page {
            Page::Calendar => self.agenda.count() as f32 - AGENDA_ROWS,
            Page::Notes => self.notes.count() as f32 - TODO_ROWS,
            Page::Tasks => self.tasks.count() as f32 - TASK_ROWS,
            Page::Usage => self.usage.count() as f32 - USAGE_ROWS,
            Page::Apps => self.apps.rows() - 2.0,
            Page::Shelf if self.fresh.show => self.fresh_rows() - 2.0,
            Page::Shelf if self.phone.show => 0.0,
            Page::Shelf => (self.set.shelf.len() as f32 / COLS as f32).ceil() - 2.0,
            Page::Clips => self.clips.count() - CLIP_ROWS,
            Page::Panel => self.mix_count() - MIX_ROWS,
            Page::Toasts => self.toast_count() as f32 - TOAST_ROWS,
            Page::Tools => self.shot_rows() - SHOT_ROWS,
            Page::Walls => self.walls.count() - WALL_ROWS,
            Page::Claude => self.claude.rows() - CLAUDE_ROWS,
            _ => 0.0,
        };
        self.scroll_to = (self.scroll_to - n as f32).clamp(0.0, max.max(0.0));
        match self.page {
            Page::Usage => self.usage_icons(),
            Page::Toasts => self.toast_icons(),
            Page::Tools => self.shot_thumbs(),
            Page::Walls => self.wall_thumbs(),
            Page::Clips => self.clip_pictures(),
            _ => {}
        }
    }

    // ---- eylemler ----

    fn act(&mut self, a: Act) {
        match a {
            Act::Tab(i) => {
                let page = self.tabs()[i].0;
                self.go(page);
                // Sekmeye tıklayan hemen yazıp arayabilsin.
                if self.page == Page::Apps {
                    self.focus();
                }
            }
            Act::Gear => self.go(Page::Settings),
            Act::Field => self.focus(),
            Act::Line => {
                self.write = Write::Line;
                self.line.all = false;
                self.focus();
            }
            Act::Note => {
                if let (Some(h), Some((x, y))) = (self.hot.iter().find(|h| h.act == a), self.mouse) {
                    let (x, y) = ((x - h.rect[0]) / self.scale, (y - h.rect[1]) / self.scale);
                    self.note_click(x, y);
                }
            }
            Act::Upcoming => self.go(Page::Calendar),
            Act::Clear => self.clear_query(),
            Act::Tile(i) => {
                self.apps.sel = i;
                self.activate();
            }
            _ => self.page_act(a),
        }
        self.beat();
    }

    fn key(&mut self, vk: VIRTUAL_KEY) {
        self.wake();
        if self.data.edit.is_some() {
            match vk {
                VK_RETURN => self.city_entered(),
                VK_ESCAPE => self.data.edit = None,
                VK_BACK => {
                    self.data.edit.as_mut().map(String::pop);
                }
                _ => {}
            }
        } else if self.page == Page::Apps {
            self.apps_key(vk);
        } else if vk == VK_ESCAPE && self.count.adding {
            self.stop_adding();
        } else if self.has_line() && self.line_key(vk) {
        } else if vk == VK_ESCAPE {
            self.close();
        } else if matches!(vk, VK_LEFT | VK_RIGHT) {
            self.next_tab(if vk == VK_LEFT { -1 } else { 1 });
        }
    }

    /// Açık sayfada yazı yazılabilen bir yer var mı?
    fn has_line(&self) -> bool {
        matches!(self.page, Page::Calendar | Page::Notes | Page::Clips) || (self.page == Page::Home && self.count.adding)
    }

    /// Yazı kutusunun tuşları; kutuyu ilgilendirmeyen tuşta `false`.
    fn line_key(&mut self, vk: VIRTUAL_KEY) -> bool {
        let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
        // AltGr, Ctrl + Alt olarak gelir.
        let ctrl = down(VK_CONTROL) && !down(VK_MENU);
        let note = self.write == Write::Note;
        if ctrl && matches!(vk, VK_C | VK_X) {
            let e = if note { &mut self.notes.body } else { &mut self.line };
            if e.all {
                dnd::write_clipboard(self.hwnd, &e.text);
                if vk == VK_X {
                    e.clear();
                    if note {
                        self.note_text("");
                    }
                }
            }
            return true;
        }
        if ctrl && vk == VK_V {
            let s = dnd::clipboard_text(self.hwnd).unwrap_or_default();
            if note {
                self.note_text(&s.replace("\r\n", "\n"));
            } else {
                self.line.insert(&s.split(['\r', '\n', '\t']).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" "), 1000);
                self.line_typed();
            }
            return true;
        }
        if vk == VK_ESCAPE {
            let had = !note && !self.line.text.is_empty();
            if had {
                self.line.clear();
                self.line_typed();
            }
            return had;
        }
        if note {
            self.note_key(vk, ctrl);
            return true;
        }
        if vk == VK_RETURN {
            match self.page {
                Page::Calendar => self.calendar_entered(),
                Page::Notes => self.todo_entered(),
                Page::Home => self.count_entered(),
                _ => {}
            }
            return true;
        }
        // Boş kutuda sağ ve sol ok sayfa değiştirir.
        if self.line.text.is_empty() {
            return false;
        }
        match self.line.key(vk, ctrl) {
            Some(true) => self.line_typed(),
            Some(false) => {}
            None => return false,
        }
        true
    }

    /// Kutudaki yazı değişti.
    fn line_typed(&mut self) {
        if self.page == Page::Clips {
            self.scroll_to = 0.0;
            self.clips_show();
        }
    }

    fn chr(&mut self, c: char) {
        if c.is_control() {
            return;
        }
        self.wake();
        if let Some(e) = &mut self.data.edit {
            if e.chars().count() < 40 {
                e.push(c);
            }
        } else if self.page == Page::Apps {
            self.apps_chr(c);
        } else if self.has_line() {
            let mut b = [0; 4];
            let s = c.encode_utf8(&mut b);
            if self.write == Write::Note {
                self.note_text(s);
            } else if !(c == ' ' && self.line.text.is_empty()) {
                self.line.insert(s, 1000);
                self.line_typed();
            }
        }
    }

    // ---- saat ve süre ----

    fn tock(&mut self) {
        self.follow();
        self.data.clock = clock_text();
        self.check_due();
        self.count_usage();
        self.hourly();
        self.check_off();
        self.play_check();
        let t = unsafe { GetLocalTime() };
        self.timer(T_CLOCK, 60_050 - (t.wSecond as u32 * 1000 + t.wMilliseconds as u32).min(60_000));
        self.wake();
    }

    /// Saatte bir bakılan işler: bağlı takvim, günlük duvar kağıdı ve yeni sürüm. Oyundayken yapılmaz.
    fn hourly(&mut self) {
        let hour = crate::time::now() / 3600;
        if self.full || hour == self.hour {
            return;
        }
        // İlk açılışta bilgisayar yeni başlamış olabilir; bir sonraki dakikaya kalır.
        let first = std::mem::replace(&mut self.hour, hour) == 0;
        if first {
            self.hour = -1;
            return;
        }
        self.daily_wall();
        self.daily_update();
        if crate::ics::linked() {
            if let Ok(exe) = std::env::current_exe() {
                let _ = Command::new(exe).args(["--takvim", &(self.hwnd.0 as isize).to_string()]).spawn();
            }
        }
    }

    pub fn start_timer(&mut self, len: Option<Duration>) {
        self.data.timer = len.map(|l| Instant::now() + l);
        self.timer(T_DONE, len.map_or(0, |l| l.as_millis() as u32));
        self.beat();
        self.wake();
    }

    fn timer_done(&mut self) {
        self.start_timer(None);
        self.ring();
        self.alarm(Live { glyph: '\u{E823}', text: t!("Süre doldu", "Time is up").into(), note: clock_text(), alarm: true, later: Some(Later::Timer), ..Default::default() });
    }

    // ---- öndeki pencere ----

    pub fn front_changed(&mut self) {
        self.follow();
        let (full, big) = unsafe { front_state(self.hwnd, self.home) }.unwrap_or((self.full, self.big));
        // Kapanma uyarısı filmin ya da oyunun üstünde de görünür.
        let full = full && !self.kit.warned;
        self.play_check();
        if big != self.big {
            self.big = big;
            self.last = Instant::now();
            self.wake();
        }
        if full == self.full {
            return;
        }
        if full {
            self.shut();
            // Gösterilmekte olan uyarı da oyundan sonraya kalır.
            if let Some(l) = self.live.take().filter(|l| l.alarm) {
                self.waiting.insert(0, l);
            }
            self.full = true;
            self.claude_off();
            self.play_on();
            self.timer(T_CLOCK, 0);
            self.timer(T_DWELL, 0);
            for (s, v) in [(&mut self.w, REST_W), (&mut self.h, REST_H), (&mut self.y, REST_Y)] {
                *s = Spring::at(v);
            }
            (self.a_rest, self.a_live, self.a_body) = (1.0, 0.0, 0.0);
            self.surface = None;
            self.release();
            self.beat();
            self.rewatch();
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        } else {
            self.full = false;
            self.play_off();
            self.play_check();
            // Oyun çözünürlüğü değiştirmiş olabilir; ekran yeniden ölçülür.
            self.place();
            self.tock();
            self.show();
            self.timer(T_WATCH, 1000);
            self.clip_late();
            self.next_waiting();
        }
    }

    fn show(&mut self) {
        self.last = Instant::now();
        self.tick();
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
        self.wake();
    }

    // ---- tepsi ----

    fn tray(&mut self, add: bool) {
        unsafe {
            let mut d = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: 1,
                uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
                uCallbackMessage: APP_TRAY,
                ..Default::default()
            };
            if !add {
                let _ = Shell_NotifyIconW(NIM_DELETE, &d);
                return;
            }
            let inst = GetModuleHandleW(None).unwrap_or_default();
            let px = GetSystemMetrics(SM_CXSMICON);
            if let Ok(i) = LoadImageW(Some(inst.into()), PCWSTR(1 as _), IMAGE_ICON, px, px, LR_SHARED) {
                d.hIcon = HICON(i.0);
            }
            for (d, c) in d.szTip.iter_mut().zip("Control Wheel".encode_utf16()) {
                *d = c;
            }
            let _ = Shell_NotifyIconW(NIM_ADD, &d);
        }
    }
}

/// Öndeki pencere ekranı tamamen kaplıyor mu, büyütülmüş mü? Kabuk pencerelerinde `None`:
/// son durum geçerli kalır.
unsafe fn front_state(own: HWND, home: isize) -> Option<(bool, bool)> {
    let w = front();
    if w.is_invalid() || w == own {
        // Denemede sahte oyun kapanınca tam ekran da biter.
        return (cfg!(feature = "dev") && std::env::var_os("DENEME_ONDE").is_some()).then_some((false, false));
    }
    let mut r = RECT::default();
    let _ = GetWindowRect(w, &mut r);
    let mon = MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST);
    if mon.0 as isize != home {
        return Some((false, false));
    }
    let mut m = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(mon, &mut m);
    let s = m.rcMonitor;
    let big = IsZoomed(w).as_bool();
    if r.left > s.left || r.top > s.top || r.right < s.right || r.bottom < s.bottom {
        return Some((false, big));
    }
    let style = GetWindowLongPtrW(w, GWL_STYLE) as u32;
    if style & WS_CAPTION.0 == WS_CAPTION.0 && style & WS_MAXIMIZE.0 != 0 {
        return Some((false, true));
    }
    let mut class = [0u16; 64];
    let n = GetClassNameW(w, &mut class) as usize;
    if matches!(String::from_utf16_lossy(&class[..n]).as_str(), "Progman" | "WorkerW") {
        return Some((false, false));
    }
    let exe = process_path(w).to_lowercase();
    // Başlat menüsü ve görev görünümü gibi geçici tam ekran kabuk pencereleri.
    const SHELL: [&str; 7] = ["control wheel.exe", "control-wheel.exe", "explorer.exe", "searchhost.exe", "startmenuexperiencehost.exe", "shellexperiencehost.exe", "shellhost.exe"];
    if SHELL.contains(&exe.rsplit('\\').next().unwrap_or("")) {
        return None;
    }
    Some((true, big))
}

// ---- menüler ----

pub enum Item {
    Cmd(usize, String),
    Sub(String, Vec<Item>),
    Line,
}

const M_OPEN: usize = 1;
const M_SET: usize = 2;
const M_QUIT: usize = 3;

unsafe fn fill(m: HMENU, items: &[Item]) {
    for i in items {
        let _ = match i {
            Item::Line => AppendMenuW(m, MF_SEPARATOR, 0, None),
            Item::Cmd(id, s) => AppendMenuW(m, MF_STRING, *id, PCWSTR(wide(&s.replace('&', "&&")).as_ptr())),
            Item::Sub(s, inner) => {
                let Ok(sub) = CreatePopupMenu() else { continue };
                fill(sub, inner);
                AppendMenuW(m, MF_POPUP, sub.0 as usize, PCWSTR(wide(s).as_ptr()))
            }
        };
    }
}

/// Windows'un kendi ileti döngüsüne giren işler bununla sarılır; ada bu sırada zamanlayıcıyla çizilir.
unsafe fn modal<R>(hwnd: HWND, f: impl FnOnce() -> R) -> R {
    MODAL.store(true, Relaxed);
    SetTimer(Some(hwnd), T_MODAL, 15, None);
    let r = f();
    let _ = KillTimer(Some(hwnd), T_MODAL);
    MODAL.store(false, Relaxed);
    r
}

/// `UI` ödünç alınmışken çağrılmamalı.
unsafe fn popup(hwnd: HWND, items: &[Item]) -> usize {
    if items.is_empty() {
        return 0;
    }
    let Ok(m) = CreatePopupMenu() else { return 0 };
    fill(m, items);
    let mut p = POINT::default();
    let _ = GetCursorPos(&mut p);
    let r = modal(hwnd, || TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, None, hwnd, None));
    let _ = DestroyMenu(m);
    // Menü kapanınca imleç adanın dışındaysa ada kendiliğinden kapansın.
    SetTimer(Some(hwnd), T_LEAVE, 600, None);
    r.0 as usize
}

unsafe fn main_menu(hwnd: HWND) {
    let _ = SetForegroundWindow(hwnd);
    let items = [Item::Cmd(M_OPEN, t!("Adayı aç", "Open island").into()), Item::Cmd(M_SET, t!("Ada ayarları", "Island settings").into()), Item::Line, Item::Cmd(M_QUIT, t!("Çıkış", "Quit").into())];
    match popup(hwnd, &items) {
        M_OPEN => {
            with(|u| u.open_here(true));
        }
        M_SET => {
            with(|u| u.open(Page::Settings, true));
        }
        M_QUIT => {
            let _ = DestroyWindow(hwnd);
        }
        _ => {}
    }
}

unsafe fn tile_menu(hwnd: HWND) {
    if let Some(items) = with(|u| u.menu_items()) {
        let cmd = popup(hwnd, &items);
        if cmd != 0 {
            with(|u| {
                u.wake();
                u.command(cmd);
            });
        }
    }
}

pub fn boot_enabled() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME, RRF_RT_REG_SZ, None, None, None).is_ok() }
}

pub fn set_boot(on: bool) {
    // Deneme sürümü kendini başlangıca yazmasın.
    if cfg!(feature = "dev") {
        return;
    }
    unsafe {
        if on {
            let Ok(exe) = std::env::current_exe() else { return };
            let v = wide(&format!("\"{}\"", exe.display()));
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME, REG_SZ.0, Some(v.as_ptr() as *const _), (v.len() * 2) as u32);
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME);
        }
    }
}

/// Sağ tık menüleri Windows'un koyu temasına uysun (belgelenmemiş ama yaygın kullanılan çağrı).
unsafe fn dark_menus() {
    if let Ok(ux) = LoadLibraryW(w!("uxtheme.dll")) {
        if let Some(f) = GetProcAddress(ux, PCSTR(135 as _)) {
            let f: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            f(1);
        }
    }
}

// ---- pencere ----

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
    let (x, y) = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
    match msg {
        APP_OPEN => {
            with(|u| u.open_here(true));
        }
        APP_CLOSE => {
            if !MODAL.load(Relaxed) {
                with(|u| u.close());
            }
        }
        APP_SCANNED => {
            with(|u| {
                u.scanning = false;
                u.refresh_index();
                if u.open && u.page == Page::Apps {
                    u.rebuild();
                }
                u.wake();
            });
        }
        APP_TRAY => match l.0 as u32 & 0xFFFF {
            WM_LBUTTONUP => {
                with(|u| u.open_here(true));
            }
            WM_RBUTTONUP => main_menu(h),
            _ => {}
        },
        APP_QUIT => {
            let _ = DestroyWindow(h);
        }
        // Pencere değişti (4), ya da bir pencere tam ekran oldu (53) / olmaktan çıktı (54).
        _ if msg != 0 && msg == SHELL_HOOK.load(Relaxed) => {
            if matches!(wp.0 & 0x7FFF, 4 | 53 | 54) {
                with(|u| {
                    if wp.0 & 0x7FFF == 4 {
                        u.count_usage();
                    }
                    u.front_changed();
                });
                // Oyunlar öne geldikten biraz sonra tam ekrana geçebilir; bir kez daha bakılır.
                SetTimer(Some(h), T_FRONT, 1500, None);
            }
        }
        WM_COPYDATA => {
            let c = &*(l.0 as *const COPYDATASTRUCT);
            if !c.lpData.is_null() && c.cbData < 4 << 20 {
                let data = std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize).to_vec();
                deliver(h.0 as isize, c.dwData, data);
            } else if c.cbData == 0 {
                deliver(h.0 as isize, c.dwData, Vec::new());
            }
            return LRESULT(1);
        }
        APP_INBOX => {
            let all = INBOX.lock().map(|mut b| std::mem::take(&mut *b)).unwrap_or_default();
            if !all.is_empty() {
                with(|u| {
                    all.into_iter().for_each(|(k, d)| u.receive(k, d));
                    u.wake();
                    u.beat();
                });
            }
        }
        APP_DRAG => {
            with(|u| {
                u.dragging_in = wp.0 == 1;
                if u.dragging_in {
                    u.fresh.show = false;
                    let page = if u.tools.wants_drop() { Page::Tools } else { Page::Shelf };
                    u.open(page, false);
                } else {
                    u.timer(T_LEAVE, 450);
                }
            });
        }
        APP_DROP => {
            with(|u| {
                u.dragging_in = false;
                match u.page {
                    Page::Tools => u.tools_take(dnd::taken()),
                    _ => u.add_files(dnd::taken()),
                }
                u.timer(T_LEAVE, 1500);
                u.wake();
            });
        }
        APP_DRAGOUT => {
            if let Some((files, moves)) = with(|u| match l.0 {
                1 => (u.shot_pick(wp.0), false),
                2 => (u.clip_pick(wp.0), false),
                3 => (u.fresh_pick(wp.0), false),
                4 => (u.live_file(), false),
                _ => (u.shelf_pick(wp.0 as isize), u.set.shelf_moves),
            })
            .filter(|f| !f.0.is_empty())
            {
                modal(h, || dnd::drag_out(h, &files, moves));
                with(|u| {
                    if l.0 == 4 {
                        u.live = None;
                        u.wake();
                    }
                    u.shelf_dragged(&files);
                    u.timer(T_LEAVE, 200);
                });
            }
        }
        WM_TIMER => match wp.0 {
            T_CLOCK => {
                with(|u| u.tock());
            }
            T_DWELL => {
                with(|u| {
                    u.timer(T_DWELL, 0);
                    if u.hover && u.rec.on() {
                        // Kayıt sürerken ada ekranı kapatmaz, bitirme düğmesini gösterir.
                        u.rec_show(1500);
                    } else if u.hover {
                        u.open_here(false);
                    }
                });
            }
            T_LEAVE => {
                #[cfg(feature = "dev")]
                if HOLD.load(Relaxed) {
                    return LRESULT(0);
                }
                with(|u| {
                    u.timer(T_LEAVE, 0);
                    let mut p = POINT::default();
                    let _ = GetCursorPos(&mut p);
                    let o = u.origin();
                    let away = !u.inside((p.x - o.x) as f32, (p.y - o.y) as f32);
                    if away && !u.typing() && !u.dragging_in && u.grab.is_none() && !MODAL.load(Relaxed) {
                        u.close();
                    }
                });
            }
            T_BEAT => {
                with(|u| u.wake());
            }
            T_LIVE => {
                with(|u| {
                    // Düğmeye uzanılmışken ya da dosya tutulmuşken kaybolmasın.
                    let held = u.live.as_ref().is_some_and(|l| matches!(u.over, Some(Act::Later | Act::Other)) || (l.later == Some(Later::Film) && u.mouse.is_some())) || u.press.is_some();
                    if held {
                        return u.timer(T_LIVE, 2000);
                    }
                    u.timer(T_LIVE, 0);
                    u.live = None;
                    u.wake();
                    u.next_waiting();
                });
            }
            T_DONE => {
                with(|u| u.timer_done());
            }
            T_WATCH => {
                with(|u| u.rewatch());
            }
            T_OFF => {
                with(|u| u.check_off());
            }
            T_HUSH => {
                with(|u| u.hush_off());
            }
            T_DUE => {
                with(|u| u.check_due());
            }
            T_SAVE => {
                with(|u| {
                    u.timer(T_SAVE, 0);
                    u.notes.save();
                });
            }
            T_PASTE => {
                with(|u| u.paste());
            }
            T_FIND => {
                with(|u| u.find_files());
            }
            T_CLIP => {
                with(|u| u.clip_changed(h));
            }
            T_FRONT => {
                with(|u| {
                    u.front_changed();
                    // Büyütme olayı bildirilmediği için ince çizgi seçeneği açıkken ara sıra bakılır.
                    u.timer(T_FRONT, if u.set.thin && !u.full { 1500 } else { 0 });
                });
            }
            T_MODAL => {
                with(|u| u.moving().then(|| u.tick()));
            }
            _ => {}
        },
        WM_CLIPBOARDUPDATE => {
            with(|u| {
                u.clips.tries = 6;
                u.clip_changed(h);
            });
        }
        #[cfg(feature = "dev")]
        DEV_TICKS => {
            // 2: ne gösterildiğini dosyaya yazar.
            if wp.0 == 2 {
                with(|u| {
                    let l = u.live.as_ref().map_or("-".into(), |l| format!("{}|{}|{}|{:?}|simge {}", l.text, l.sub, l.note, l.later, l.icon.as_ref().map_or(0, Vec::len)));
                    let page = PAGES.iter().find(|p| p.0 == u.page).map_or("Ayarlar", |p| p.2 .0);
                    let s = format!("acik {} sayfa {page} tam {} bekleyen {}\nhaber {l}\ngoz {:?}\narac {}\nek {} | {} | {} | {}\nsoz {}\ndugme {}", u.open, u.full, u.waiting.len(), u.eyes, u.kit.state(), u.count.state(), u.phone.state(), u.rec.state(), u.apps_state(), u.lyrics_state(), u.update_label().0);
                    let _ = std::fs::write(crate::store::data_dir().join("durum.txt"), s);
                });
                return LRESULT(0);
            }
            // 3: seçili programa sağ tık menüsünden bir iş yaptırır.
            if wp.0 == 3 {
                with(|u| {
                    u.apps.sel = (l.0 >> 16) as usize;
                    u.command((l.0 & 0xFFFF) as usize);
                });
                return LRESULT(0);
            }
            HOLD.store(wp.0 == 1, Relaxed);
            return LRESULT(TICKS.load(Relaxed) as isize);
        }
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_ACTIVATE => {
            // Bu ileti eşzamanlı gelir; ödünç çakışmasın diye iş sıraya konur.
            if wp.0 & 0xFFFF == 0 {
                with(|u| u.focused = false);
                SetTimer(Some(h), T_LEAVE, 60, None);
            }
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = VIRTUAL_KEY(wp.0 as u16);
            if msg == WM_SYSKEYDOWN && vk == VK_F4 {
                with(|u| u.close());
            } else if vk == VK_APPS {
                if with(|u| u.open && u.page == Page::Apps) == Some(true) {
                    tile_menu(h);
                }
            } else {
                with(|u| u.open.then(|| u.key(vk)));
            }
        }
        WM_CHAR => {
            if let Some(c) = char::from_u32(wp.0 as u32) {
                with(|u| u.open.then(|| u.chr(c)));
            }
        }
        WM_SYSCHAR | WM_SYSKEYUP => {}
        WM_SYSCOMMAND if wp.0 as u32 & 0xFFF0 == SC_KEYMENU => {}
        WM_MOUSEMOVE => {
            with(|u| u.on_move(x, y));
        }
        WM_MOUSELEAVE => {
            with(|u| u.on_leave());
        }
        WM_LBUTTONDOWN => {
            with(|u| u.on_down(x, y));
        }
        WM_LBUTTONUP => {
            with(|u| u.on_up(x, y));
        }
        WM_MOUSEWHEEL => {
            with(|u| u.on_wheel((wp.0 >> 16) as i16 as i32));
        }
        WM_RBUTTONUP => {
            let what = with(|u| match u.hit(x as f32, y as f32) {
                Some(Act::Tile(i)) if u.open => {
                    u.apps.sel = i;
                    u.wake();
                    u.tick();
                    1
                }
                _ => 2,
            });
            match what {
                Some(1) => tile_menu(h),
                Some(_) => main_menu(h),
                None => {}
            }
        }
        WM_SETCURSOR => {
            let text = with(|u| u.open && matches!(u.over, Some(Act::Field | Act::Line | Act::Note)) || (u.data.edit.is_some() && u.over == Some(Act::City)));
            SetCursor(LoadCursorW(None, if text == Some(true) { IDC_IBEAM } else { IDC_ARROW }).ok());
            return LRESULT(1);
        }
        WM_HOTKEY => {
            with(|u| u.hotkey());
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            with(|u| {
                // Ada başka ölçekli bir ekrana geçince de gelir; o zaman zaten ölçülmüştür.
                if msg == WM_DPICHANGED && u.measure() == (u.home, u.area, u.scale) {
                    return;
                }
                u.close();
                if !u.full {
                    u.place();
                }
            });
        }
        WM_POWERBROADCAST if matches!(wp.0 as u32, PBT_POWERSETTINGCHANGE | PBT_APMPOWERSTATUSCHANGE) => {
            with(|u| u.battery_changed());
            return LRESULT(1);
        }
        // Saat elle değişti ya da bilgisayar uykudan uyandı.
        WM_TIMECHANGE | WM_POWERBROADCAST => {
            with(|u| if !u.full { u.tock() });
            return LRESULT(1);
        }
        WM_ENDSESSION => {
            with(|u| {
                u.notes.save();
                u.usage.save();
                if wp.0 != 0 {
                    u.rec_finish();
                }
            });
        }
        WM_DESTROY => {
            dnd::unregister(h);
            let _ = DeregisterShellHookWindow(h);
            with(|u| {
                u.tray(false);
                u.notes.save();
                u.count_usage();
                u.usage.save();
                u.clips.quit();
                u.helper = None;
                u.watcher = None;
                u.hush_off();
                u.phone_off();
                u.claude_off();
                u.rec_finish();
                u.hush();
            });
            PostQuitMessage(0);
        }
        _ if msg != 0 && msg == TASKBAR.load(Relaxed) => {
            with(|u| u.tray(true));
        }
        _ => return DefWindowProcW(h, msg, wp, l),
    }
    LRESULT(0)
}

/// Ada hangi sayfada açılsın: az önce kapandıysa kaldığı yerde, şarkı çalıyorsa müzikte, yoksa ana sayfada.
fn landing(last: Page, ago: Option<Duration>, song: bool, shown: impl Fn(Page) -> bool) -> Page {
    if last != Page::Home && shown(last) && ago.is_some_and(|a| a < RESUME) {
        last
    } else if song && shown(Page::Music) {
        Page::Music
    } else {
        Page::Home
    }
}

pub fn run() {
    unsafe {
        let _only = CreateMutexW(None, false, ONLY);
        // Aynı anda koşan denemeler birbirini kapatmasın.
        let many = cfg!(feature = "dev") && std::env::var_os("DENEME_COK").is_some();
        if GetLastError() == ERROR_ALREADY_EXISTS && !many {
            if let Ok(h) = FindWindowW(CLASS, None) {
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                let _ = PostMessageW(Some(h), APP_OPEN, WPARAM(0), LPARAM(0));
            }
            return;
        }
        dark_menus();
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: inst.into(),
            lpszClassName: CLASS,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&class);
        TASKBAR.store(RegisterWindowMessageW(w!("TaskbarCreated")), Relaxed);
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            CLASS,
            w!("Control Wheel"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(inst.into()),
            None,
        ) else {
            return;
        };
        let mut ui = Ui::new(hwnd);
        crate::pen::set_accent(ui.set.accent);
        crate::lang::set(ui.set.english);
        ui.refresh_index();
        ui.tray(true);
        ui.place();
        ui.tock();
        ui.show();
        if ui.index_age() > Duration::from_secs(24 * 3600) {
            ui.scan();
        }
        if !crate::store::Settings::path().exists() {
            // İlk açılış: nasıl kullanılacağı bir kez söylenir.
            ui.save_settings();
            ui.show_live(Live { glyph: '\u{E8B0}', text: t!("Control Wheel hazır", "Control Wheel is ready").into(), sub: t!("Fareyle üstüne gel, ada açılsın", "Move the mouse over it to open").into(), tap: Tap::Go(Page::Home), ..Default::default() }, 12_000);
        }
        match std::env::args().nth(1).as_deref() {
            Some("--yenilendi") => ui.after_update(true),
            Some("--geri") => ui.after_update(false),
            _ => {}
        }
        ui.set_hotkey();
        if ui.set.claude && !crate::claude::keep() {
            ui.set.claude = false;
            ui.save_settings();
        }
        if crate::hush::left_over() {
            // Oyun sürerken bilgisayar birden kapanmış; sesler geri yüklenir.
            let _ = Helper::hush(hwnd, 100, false, "");
        }
        UI.with(|u| *u.borrow_mut() = Some(ui));
        dnd::register(hwnd);
        crate::battery::listen(hwnd);
        with(|u| u.battery_changed());
        let _ = AddClipboardFormatListener(hwnd);
        SHELL_HOOK.store(RegisterWindowMessageW(w!("SHELLHOOK")), Relaxed);
        let _ = RegisterShellHookWindow(hwnd);
        SetTimer(Some(hwnd), T_FRONT, 300, None);
        SetTimer(Some(hwnd), T_WATCH, 1500, None);

        let mut m = MSG::default();
        loop {
            // Hareket varken ekran yenilemesiyle aynı hızda çiz, yoksa ileti gelene dek uyu.
            if with(|u| u.moving()) == Some(true) {
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    if m.message == WM_QUIT {
                        return;
                    }
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
                let skip = with(|u| {
                    u.moving().then(|| u.tick());
                    u.skip
                });
                // 240 Hz ekranda saniyede 120 kare yeter, gerisi boşa işlemci harcar.
                for _ in 0..skip.unwrap_or(1) {
                    let _ = DwmFlush();
                }
            } else {
                if GetMessageW(&mut m, None, 0, 0).0 <= 0 {
                    return;
                }
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
                // Uykudan sonraki ilk karede zaman farkı sıfırdan başlasın.
                with(|u| u.last = Instant::now());
            }
        }
    }
}

/// Geliştirme yardımcısı: sayfaları örnek verilerle BMP olarak yazar.
#[cfg(feature = "dev")]
pub fn render_samples(dir: &str) {
    use std::io::Write;
    let mut u = Ui::new(HWND::default());
    u.refresh_index();
    u.area = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
    u.data.clock = clock_text();
    // SAYFA değişkeni verilirse yalnızca adı uyanlar çizilir.
    let only = std::env::var("SAYFA").unwrap_or_default();
    let settle = |u: &mut Ui, name: &str, frames: usize| {
        if !only.is_empty() && !only.split(',').any(|o| name.starts_with(o)) {
            return;
        }
        u.wake();
        for _ in 0..frames {
            std::thread::sleep(Duration::from_millis(4));
            u.tick();
        }
        let t = Instant::now();
        for _ in 0..50 {
            u.surface.as_mut().unwrap().shape = [-1; 4];
            u.paint();
        }
        let ms = t.elapsed().as_secs_f32() * 20.0;
        let sf = u.surface.as_ref().unwrap();
        let mut out = b"BM".to_vec();
        out.extend(((54 + sf.w * sf.h * 4) as u32).to_le_bytes());
        out.extend([0, 0, 0, 0, 54, 0, 0, 0, 40, 0, 0, 0]);
        out.extend((sf.w as i32).to_le_bytes());
        out.extend((-(sf.h as i32)).to_le_bytes());
        out.extend([1, 0, 32, 0]);
        out.extend([0; 24]);
        for p in sf.bmp.pixels() {
            let inv = 255 - (p >> 24);
            let mix = |sh: u32, b: u32| ((p >> sh) & 255) + b * inv / 255;
            out.extend([mix(0, 140) as u8, mix(8, 105) as u8, mix(16, 90) as u8, 255]);
        }
        let _ = std::fs::write(format!("{dir}/{name}.bmp"), out);
        if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(format!("{dir}/sure.txt")) {
            let _ = writeln!(f, "{name}: {ms:.2} ms/kare, {}x{}", sf.w, sf.h);
        }
    };
    u.fit(false);
    settle(&mut u, "0-hap", 60);
    u.sample_data();
    u.open = true;
    settle(&mut u, "1-acilirken", 9);
    settle(&mut u, "2-ana", 200);
    for step in [1, 2] {
        u.sample_count(step);
        settle(&mut u, &format!("2-ana-{step}"), 40);
    }
    u.sample_count(0);
    u.sample_data();
    for (i, (page, ..)) in PAGES.iter().enumerate().skip(1) {
        u.page = *page;
        u.scroll = 0.0;
        u.over = None;
        if *page == Page::Apps {
            u.rebuild();
        }
        settle(&mut u, &format!("s{:02}", i + 1), 80);
    }
    u.page = Page::Tools;
    for step in [2, 1, 0] {
        u.sample_tools_more(step);
        settle(&mut u, &format!("t{step}"), 40);
    }
    u.page = Page::Kit;
    for step in [1, 2, 0] {
        u.sample_kit(step);
        settle(&mut u, &format!("k{step}"), 40);
    }
    u.sample_rec(true);
    settle(&mut u, "k6", 40);
    u.sample_rec(false);
    u.page = Page::Shelf;
    for step in [1, 0, 2] {
        u.sample_phone(step);
        settle(&mut u, &format!("k3-{step}"), 40);
    }
    u.phone_off();
    u.sample_fresh();
    settle(&mut u, "k3", 40);
    u.eyes = vec![(false, "Discord".into()), (true, "Kamera".into())];
    settle(&mut u, "k4", 40);
    u.eyes.clear();
    u.page = Page::Apps;
    "co".chars().for_each(|c| u.apps_chr(c));
    settle(&mut u, "9-arama", 80);
    u.apps.leave();
    "ses".chars().for_each(|c| u.apps_chr(c));
    settle(&mut u, "9-ayar", 80);
    u.apps.leave();
    "125*8+%18".chars().for_each(|c| u.apps_chr(c));
    settle(&mut u, "9-hesap", 80);
    u.page = Page::Panel;
    u.panel.mixing = true;
    settle(&mut u, "t9", 40);
    u.page = Page::Settings;
    for i in 0..6 {
        u.sample_options(i);
        settle(&mut u, &format!("o{i}"), 40);
    }
    u.sample_update(true);
    u.sample_options(4);
    settle(&mut u, "o8", 40);
    u.sample_update(false);
    u.sample_lyrics(true);
    u.page = Page::Music;
    settle(&mut u, "o6", 40);
    u.sample_lyrics(false);
    settle(&mut u, "o7", 40);
    u.sample_options(0);
    for step in [0, 1] {
        u.sample_claude(step);
        settle(&mut u, &format!("p{step}"), 40);
    }
    u.page = Page::Apps;
    u.open = false;
    u.playing.on = false;
    settle(&mut u, "p3", 200);
    u.playing.on = true;
    u.sample_claude(2);
    u.apps.leave();
    u.live = Some(Live { glyph: '\u{E823}', text: "Süre doldu".into(), note: "18:24".into(), alarm: true, later: Some(Later::Timer), ..Default::default() });
    settle(&mut u, "a-bildirim", 200);
    u.live = Some(Live { glyph: '\u{EA8F}', text: "Diş hekimini ara ve randevu saatini sor".into(), note: "18:24".into(), alarm: true, later: Some(Later::Remind(String::new())), ..Default::default() });
    settle(&mut u, "d1", 200);
    u.sample_kit(1);
    u.live = Some(Live { glyph: '\u{EA8F}', text: "Tasarım toplantısı".into(), note: "18:30".into(), alarm: true, later: Some(Later::Join(String::new())), other: Some(Later::Remind(String::new())), ..Default::default() });
    settle(&mut u, "d13", 200);
    u.live = Some(Live { glyph: '\u{E7E8}', text: "Bilgisayar kapanacak".into(), alarm: true, later: Some(Later::Off), ..Default::default() });
    settle(&mut u, "d2", 200);
    u.live = Some(Live { glyph: '\u{E896}', text: "Yeni sürüm hazır".into(), note: "9.9.9".into(), later: Some(Later::Update), ..Default::default() });
    settle(&mut u, "d12", 200);
    u.live = Some(Live { glyph: '\u{E896}', text: "Fatura Aralık 2026 son hali.pdf".into(), sub: "İndi · tutup istediğin yere sürükle".into(), ..Default::default() });
    settle(&mut u, "d3", 200);
    u.live = Some(Live { glyph: '\u{E7FC}', text: "1 sa 20 dk oynadın".into(), sub: "Örnek Oyun · 3 bildirim geldi".into(), tint: Some(ORANGE), ..Default::default() });
    settle(&mut u, "d4", 200);
    u.live = Some(Live { icon: Some([255u8, 200, 76, 255].repeat(16)), round: true, text: "#4CC8FF".into(), note: "Kopyalandı".into(), ..Default::default() });
    settle(&mut u, "d5", 200);
    u.sample_rec(true);
    u.live = Some(Live { glyph: '\u{E7C8}', tint: Some(RED), text: "Kaydediliyor".into(), later: Some(Later::Film), ..Default::default() });
    settle(&mut u, "d11", 200);
    u.live = None;
    settle(&mut u, "d10", 200);
    u.sample_rec(false);
    u.live = None;
    u.playing.on = false;
    settle(&mut u, "d6", 200);
    u.sample_kit(0);
    u.eyes = vec![(false, "Discord".into())];
    settle(&mut u, "d7", 200);
    u.eyes.push((true, "Discord".into()));
    u.playing.on = true;
    u.data.timer = Some(Instant::now() + Duration::from_secs(299));
    settle(&mut u, "d8", 200);
    u.data.timer = None;
    (u.set.thin, u.big) = (true, true);
    settle(&mut u, "d9", 200);
    (u.set.thin, u.big) = (false, false);
    u.eyes.clear();
    u.data.timer = Some(Instant::now() + Duration::from_secs(299));
    settle(&mut u, "b-sureli-hap", 200);
    u.data.timer = None;
    settle(&mut u, "b-muzik-hap", 200);
    u.set.date = true;
    settle(&mut u, "b-tarih-muzik", 200);
    u.data.timer = Some(Instant::now() + Duration::from_secs(299));
    settle(&mut u, "b-tarih-sure", 200);
    u.data.timer = None;
    u.playing.line = "Işıklar yanıyor aşağıda, deniz uyuyor".into();
    settle(&mut u, "b-soz", 200);
    u.playing.line.clear();
    u.set.date = false;
    u.live = Some(Live { glyph: '\u{E994}', note: "%62".into(), bar: Some(0.62), ..Default::default() });
    settle(&mut u, "b-ses", 200);
    u.live = None;
    u.scale = 1.5;
    u.surface = None;
    u.words.clear();
    u.page = Page::Home;
    u.sample_data();
    u.open = true;
    settle(&mut u, "c-ana-150", 200);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duruma_uygun_sayfada_acilir() {
        let (now, late) = (Some(Duration::from_secs(5)), Some(Duration::from_secs(61)));
        let all = |_: Page| true;
        assert_eq!(landing(Page::Home, None, false, all), Page::Home);
        assert_eq!(landing(Page::Home, None, true, all), Page::Music);
        assert_eq!(landing(Page::Notes, now, true, all), Page::Notes);
        assert_eq!(landing(Page::Notes, late, true, all), Page::Music);
        assert_eq!(landing(Page::Notes, late, false, all), Page::Home);
        assert_eq!(landing(Page::Home, now, true, all), Page::Music);
        // Gizlenen sekme hiç açılmaz.
        assert_eq!(landing(Page::Music, now, true, |p| p != Page::Music), Page::Home);
    }
}
