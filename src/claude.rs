//! Claude Code'un izin istekleri adada yanıtlanır, işi bitince haber verilir.
//!
//! Claude Code, ayar dosyasına yazılan kancayla bu programı `--claude` diye çağırır. Kanca süreci
//! isteği adaya iletir ve yanıtı bekler. Ada yoksa ya da yanıt gelmezse hiçbir şey yazmadan
//! kapanır; o zaman karar her zamanki gibi terminalde verilir.

use crate::edit::Edit;
use crate::helper::{deliver_gone, reach, CLAUDE};
use crate::json::Json;
use crate::pages::file_name;
use crate::pen::*;
use crate::say::{clean, sly};
use crate::store::{data_dir, replace};
use crate::ui::{Live, Page, Tap, Ui, BODY_W, CLASS};
use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows::core::BOOL;
use windows::Win32::Foundation::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const FLAG: &str = "--claude";
const EVENTS: [&str; 2] = ["PermissionRequest", "Stop"];
/// Yanıt bu kadar beklenir (ms), sonra karar terminale kalır.
const WAIT_MS: u32 = 60_000;
/// Kanca bu süreden uzun sürerse Claude Code onu kapatır.
const HOOK_SECS: u32 = 90;
/// Adaya giden iletide alanları ayırır; yazıların içinde bulunamaz.
const SEP: &str = "\u{1}";
/// Adada gösterilen en uzun istek (karakter).
const BODY_MAX: usize = 8000;

/// Kancaya dönen yanıt; ada bunu iletinin değeri olarak yollar.
const REPLY: u32 = WM_APP + 1;
const YES: usize = 1;
const NO: usize = 2;
const SKIP: usize = 0;

/// Adaya gönderilen istek ya da haber.
#[derive(Debug, PartialEq)]
enum Call {
    /// İzin isteği: araç, açıklama, tam metin.
    Ask(String, String, String),
    /// Yalnızca terminalde yanıtlanabilen soru.
    Question(String),
    /// Bitti; son iletinin ilk satırı.
    Done(String),
}

/// Kancaya gelen JSON'dan çıkan iş.
fn call(o: &Json) -> Option<Call> {
    match o.text("hook_event_name") {
        "Stop" => {
            let last = o.text("last_assistant_message").lines().map(|l| l.trim_start_matches(['#', '-', '>', ' ']).replace(['*', '`'], "")).find(|l| !l.trim().is_empty());
            Some(Call::Done(clean(&last.unwrap_or_default(), 120)))
        }
        "PermissionRequest" => {
            let tool = o.text("tool_name");
            if matches!(tool, "AskUserQuestion" | "ExitPlanMode") {
                return Some(Call::Question(tool.into()));
            }
            let empty = Json::Map(Vec::new());
            let input = o.get("tool_input").unwrap_or(&empty);
            let marked = |sign: &str, s: &str| s.lines().map(|l| format!("{sign} {l}")).collect::<Vec<_>>();
            let (note, body) = if !input.text("command").is_empty() {
                (input.text("description"), input.text("command").to_string())
            } else if tool == "Edit" && input.get("new_string").is_some() {
                (input.text("file_path"), [marked("-", input.text("old_string")), marked("+", input.text("new_string"))].concat().join("\n"))
            } else if tool == "Write" {
                (input.text("file_path"), marked("+", input.text("content")).join("\n"))
            } else {
                ("", input.print())
            };
            Some(Call::Ask(clean(tool, 80), clean(note, 160), body))
        }
        _ => None,
    }
}

/// Claude Code'un ayarına kancaları ekler ya da çıkarır; geri kalan her şey yerinde kalır.
fn wire(mut set: Json, exe: &str, on: bool) -> Json {
    let Json::Map(top) = &mut set else { return set };
    // Önce kendi kancalarımız çıkar; onlardan boşalan bölümler de kalkar.
    if let Some(at) = top.iter().position(|f| f.0 == "hooks") {
        let Json::Map(events) = &mut top[at].1 else { return set };
        let full = !events.is_empty();
        events.retain_mut(|(_, groups)| {
            let Json::List(groups) = groups else { return true };
            let full = !groups.is_empty();
            groups.retain_mut(|g| {
                let Json::Map(g) = g else { return true };
                let Some((_, Json::List(list))) = g.iter_mut().find(|f| f.0 == "hooks") else { return true };
                let n = list.len();
                list.retain(|h| !ours(h));
                list.len() == n || !list.is_empty()
            });
            !full || !groups.is_empty()
        });
        if full && events.is_empty() {
            top.remove(at);
        }
    }
    if !on {
        return set;
    }
    let at = top.iter().position(|f| f.0 == "hooks").unwrap_or_else(|| {
        top.push(("hooks".into(), Json::Map(Vec::new())));
        top.len() - 1
    });
    if let Json::Map(events) = &mut top[at].1 {
        for name in EVENTS {
            let i = events.iter().position(|e| e.0 == name).unwrap_or_else(|| {
                events.push((name.into(), Json::List(Vec::new())));
                events.len() - 1
            });
            if let Json::List(groups) = &mut events[i].1 {
                let text = |s: &str| Json::Str(s.into());
                let hook = [("type", text("command")), ("command", text(exe)), ("args", Json::List(vec![text(FLAG)])), ("timeout", Json::Raw(HOOK_SECS.to_string()))];
                let hook = Json::Map(hook.map(|(k, v)| (k.to_string(), v)).into());
                groups.push(Json::Map(vec![("hooks".into(), Json::List(vec![hook]))]));
            }
        }
    }
    set
}

/// Bizim eklediğimiz kanca mı? Program taşınmış olabileceği için yoluna bakılmaz.
fn ours(h: &Json) -> bool {
    matches!(h.get("args"), Some(Json::List(a)) if a[..] == [Json::Str(FLAG.into())])
}

/// Gizli karakterleri görünür kılar ve uzun metni keser. Kesildiyse ikinci değer `true`.
fn plain(body: &str) -> (String, bool) {
    let show = |c: char| if c != '\n' && sly(c) { '\u{fffd}' } else { c };
    (body.replace('\r', "").replace('\t', "    ").chars().take(BODY_MAX).map(show).collect(), body.chars().count() > BODY_MAX)
}

// ---- kanca süreci ----

pub fn hook() {
    let mut text = String::new();
    let _ = std::io::stdin().take(8 << 20).read_to_string(&mut text);
    let Some(o) = Json::parse(&text) else { return };
    let (Some(call), Ok(island)) = (call(&o), unsafe { FindWindowW(CLASS, None) }) else { return };
    let (session, project) = (clean(o.text("session_id"), 80), clean(file_name(o.text("cwd")), 40));
    let tell = |v: &[&str]| reach(island.0 as isize, CLAUDE, v.join(SEP).as_bytes());
    match call {
        Call::Ask(tool, note, body) => unsafe {
            // Yanıt bu iş parçacığına gelecek; kuyruk istekten önce hazır olmalı.
            let mut m = MSG::default();
            let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
            let (body, cut) = plain(&body);
            let (thread, pid) = (GetCurrentThreadId().to_string(), std::process::id().to_string());
            if !tell(&["izin", &thread, &pid, &session, &project, &tool, &note, if cut { "1" } else { "0" }, &body]) {
                return;
            }
            SetTimer(None, 0, WAIT_MS, None);
            while GetMessageW(&mut m, None, 0, 0).0 > 0 {
                let decision = match (m.message, m.wParam.0) {
                    (REPLY, YES) => "{\"behavior\":\"allow\"}",
                    (REPLY, NO) => "{\"behavior\":\"deny\",\"message\":\"The user denied this request from Control Wheel.\"}",
                    (REPLY | WM_TIMER, _) => return,
                    _ => continue,
                };
                let _ = write!(std::io::stdout(), "{{\"hookSpecificOutput\":{{\"hookEventName\":\"PermissionRequest\",\"decision\":{decision}}}}}");
                return;
            }
        },
        Call::Question(tool) => {
            if let Some(w) = away() {
                tell(&["soru", &session, &project, &tool, &w.to_string()]);
            }
        }
        Call::Done(last) => {
            if let Some(w) = away() {
                tell(&["bitti", &session, &project, &last, &w.to_string()]);
            }
        }
    }
}

/// Claude'un çalıştığı pencere önde değilse o pencere (bulunamazsa 0); öndeyse `None`, çünkü kullanıcı zaten bakıyordur.
fn away() -> Option<isize> {
    unsafe {
        let mut all: Vec<(u32, u32, String)> = Vec::new();
        if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut more = Process32FirstW(snap, &mut e).is_ok();
            while more {
                let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
                all.push((e.th32ProcessID, e.th32ParentProcessID, String::from_utf16_lossy(&e.szExeFile[..n]).to_lowercase()));
                more = Process32NextW(snap, &mut e).is_ok();
            }
            let _ = CloseHandle(snap);
        }
        let mut s = Search { pids: line_of(&all, std::process::id()), best: None };
        let mut front = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut front));
        if s.pids.contains(&front) {
            return None;
        }
        let _ = EnumWindows(Some(look), LPARAM(&mut s as *mut Search as isize));
        Some(s.best.map_or(0, |b| b.1))
    }
}

/// Sürecin kendisi ve onu başlatanlar. Kabuğa gelince durulur; masaüstü terminal sayılmaz.
fn line_of(all: &[(u32, u32, String)], from: u32) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    let mut at = from;
    while let Some(p) = all.iter().find(|p| p.0 == at).filter(|p| p.2 != "explorer.exe" && !out.contains(&p.0)) {
        out.push(at);
        at = p.1;
    }
    out
}

struct Search {
    pids: Vec<u32>,
    /// Kancaya en yakın sürecin penceresi.
    best: Option<(usize, isize)>,
}

unsafe extern "system" fn look(w: HWND, l: LPARAM) -> BOOL {
    let s = &mut *(l.0 as *mut Search);
    let mut pid = 0;
    GetWindowThreadProcessId(w, Some(&mut pid));
    if let Some(i) = s.pids.iter().position(|p| *p == pid) {
        if IsWindowVisible(w).as_bool() && GetWindowTextLengthW(w) > 0 && s.best.is_none_or(|b| i < b.0) {
            s.best = Some((i, w.0 as isize));
        }
    }
    true.into()
}

// ---- ayar dosyası ----

fn settings() -> Option<PathBuf> {
    let own = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty()).map(PathBuf::from);
    let dir = own.or_else(|| Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(".claude")))?;
    dir.is_dir().then(|| dir.join("settings.json"))
}

/// Ayar dosyasındaki yazı ve anlamı; dosya yoksa boş ayar. Bozuk dosyaya hiç dokunulmaz.
fn read(file: &PathBuf) -> Option<(String, Json)> {
    let text = match fs::read_to_string(file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some((String::new(), Json::Map(Vec::new()))),
        Err(_) => return None,
    };
    let set = if text.trim().is_empty() { Json::Map(Vec::new()) } else { Json::parse(text.trim_start_matches('\u{feff}'))? };
    matches!(set, Json::Map(_)).then_some((text, set))
}

fn write(file: &PathBuf, old: &str, new: &Json) -> bool {
    if !old.is_empty() {
        replace(data_dir().join("claude-ayar-yedek.json"), old);
    }
    let text = new.print() + "\n";
    // Dosya başka bir yere bağlıysa bağ değil, asıl dosya değişir.
    replace(fs::canonicalize(file).unwrap_or_else(|_| file.clone()), &text);
    fs::read_to_string(file).is_ok_and(|t| t == text)
}

/// Kancaları kurar ya da kaldırır; olmazsa nedenini döndürür.
pub fn install(on: bool) -> Result<(), &'static str> {
    let Some(file) = settings() else { return if on { Err(t!("Claude Code bulunamadı", "Claude Code was not found")) } else { Ok(()) } };
    let Some((old, set)) = read(&file) else { return Err(t!("Claude ayar dosyası okunamadı", "Claude's settings file could not be read")) };
    let exe = std::env::current_exe().map(|e| e.display().to_string()).unwrap_or_default();
    let new = wire(set.clone(), &exe, on);
    if new == set || write(&file, &old, &new) { Ok(()) } else { Err(t!("Claude ayar dosyası yazılamadı", "Claude's settings file could not be written")) }
}

/// Açılışta: program taşınmışsa kancadaki yolu düzeltir. Kullanıcı kancayı elle silmişse `false`.
pub fn keep() -> bool {
    let Some((_, set)) = settings().and_then(|f| read(&f)) else { return true };
    let there = wire(set.clone(), "", false) != set;
    if there {
        let _ = install(true);
    }
    there
}

// ---- ada ----

/// Yanıt bekleyen istek.
struct Ask {
    thread: u32,
    pid: u32,
    session: String,
    project: String,
    tool: String,
    note: String,
    /// Metnin tamamı adaya sığmadı.
    cut: bool,
    body: Edit,
    lines: Vec<(usize, usize)>,
}

#[derive(Default)]
pub struct Claude {
    asks: Vec<Ask>,
    /// Ekrandaki istek ne zaman belirdi?
    since: Option<Instant>,
}

impl Claude {
    pub fn waiting(&self) -> bool {
        !self.asks.is_empty()
    }

    pub fn rows(&self) -> f32 {
        self.asks.first().map_or(0.0, |a| a.lines.len() as f32)
    }
}

/// Görünen satır sayısı.
pub const CLAUDE_ROWS: f32 = 6.0;
const LINE_H: f32 = 17.0;
const TEXT_W: f32 = BODY_W - 44.0;
/// İstek tam tıklanırken belirirse yanlışlıkla onaylanmasın.
const GUARD: Duration = Duration::from_millis(700);

fn heading(tool: &str) -> String {
    match tool {
        "Bash" | "PowerShell" => t!("Claude komut çalıştırmak istiyor", "Claude wants to run a command").into(),
        "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => t!("Claude dosya değiştirmek istiyor", "Claude wants to change a file").into(),
        "WebFetch" | "WebSearch" => t!("Claude internete bakmak istiyor", "Claude wants to look on the web").into(),
        _ => tf!("Claude bir araç kullanmak istiyor: {tool}", "Claude wants to use a tool: {tool}"),
    }
}

/// Haberdeki pencere numarası; tıklanınca o pencere öne gelir.
fn front_tap(window: &str) -> Tap {
    window.parse().ok().filter(|w| *w != 0).map_or(Tap::Close, Tap::Front)
}

impl Ui {
    pub fn claude_came(&mut self, text: &str) {
        let v: Vec<&str> = text.split(SEP).collect();
        match v[..] {
            ["izin", thread, pid, session, project, tool, note, cut, body] => {
                let (Ok(thread), Ok(pid)) = (thread.parse(), pid.parse()) else { return };
                let ask = Ask { thread, pid, session: session.into(), project: project.into(), tool: tool.into(), note: note.into(), cut: cut == "1", body: Edit::new(plain(body).0), lines: Vec::new() };
                if !self.set.claude || self.full {
                    reply(&ask, SKIP);
                    return;
                }
                self.follow();
                deliver_gone(self.hwnd, pid);
                self.claude.asks.push(ask);
                if self.claude.asks.len() == 1 {
                    self.claude_show();
                }
            }
            // Kanca süreci bitti: yanıtlandı, süresi doldu ya da terminalde karar verildi.
            ["gitti", pid] => self.claude_drop(|a| a.pid.to_string() == pid),
            ["soru", _, project, tool, window] if self.set.claude => {
                let text = if tool == "ExitPlanMode" { t!("Claude planına onay bekliyor", "Claude is waiting for plan approval") } else { t!("Claude sana bir şey soruyor", "Claude has a question for you") };
                self.show_or_wait(Live { glyph: '\u{E99A}', text: text.into(), sub: project.into(), tap: front_tap(window), ..Default::default() }, 9000);
            }
            ["bitti", session, project, last, window] if self.set.claude => {
                self.claude_drop(|a| a.session == session);
                let sub = if last.is_empty() { project.to_string() } else { format!("{project} · {last}") };
                self.show_or_wait(Live { glyph: '\u{E99A}', text: t!("Claude işini bitirdi", "Claude has finished").into(), sub, tap: front_tap(window), ..Default::default() }, 7000);
            }
            _ => {}
        }
    }

    /// Sıradaki isteği gösterir. Kullanıcı adaya yazı yazıyorsa bölünmez, işareti kapalı adada durur.
    fn claude_show(&mut self) {
        self.claude_seen();
        self.scroll = 0.0;
        self.scroll_to = 0.0;
        // Kapanma uyarısı da üstü örtülmeden beklenir.
        if !self.typing() && !self.kit.warned {
            self.keep_alarm();
            self.open(Page::Claude, false);
        }
        self.wake();
    }

    /// İstek ekrana geldi; yanlış tıklama süresi baştan başlar.
    pub fn claude_seen(&mut self) {
        self.claude.since = Some(Instant::now());
    }

    fn claude_drop(&mut self, gone: impl Fn(&Ask) -> bool) {
        let first = self.claude.asks.first().map(|a| a.pid);
        self.claude.asks.retain(|a| !gone(a));
        if self.claude.asks.first().map(|a| a.pid) == first {
            return;
        }
        if self.page != Page::Claude || !self.open {
            return self.wake();
        }
        if self.claude.waiting() { self.claude_show() } else { self.close() }
    }

    /// Bekleyenleri terminale bırakır.
    pub fn claude_off(&mut self) {
        for a in self.claude.asks.drain(..) {
            reply(&a, SKIP);
        }
    }

    pub fn claude_act(&mut self, a: Act) {
        if self.claude.since.is_some_and(|s| s.elapsed() < GUARD) || !self.claude.waiting() {
            return;
        }
        let ask = self.claude.asks.remove(0);
        let sent = reply(&ask, if a == Act::ClaudeYes { YES } else if a == Act::ClaudeNo { NO } else { SKIP });
        if self.claude.waiting() {
            return self.claude_show();
        }
        self.close();
        if !sent {
            let sub = t!("Claude'u terminalden yanıtla", "Answer Claude in the terminal");
            self.show_live(Live { glyph: '\u{E99A}', tint: Some(ORANGE), text: t!("Yanıt iletilemedi", "The answer was not delivered").into(), sub: sub.into(), ..Default::default() }, 4000);
        }
    }

    pub fn draw_claude(&mut self, p: &mut Pen) {
        let n = self.claude.asks.len();
        let Some(a) = self.claude.asks.first_mut() else {
            p.center(t!("Bekleyen istek yok", "Nothing is waiting"), BODY_W / 2.0, 100.0, 14.0, false, MUTE, 1.0, 400.0);
            return;
        };
        if a.lines.is_empty() {
            a.lines = a.body.lines(12.5, TEXT_W);
        }
        p.glyph('\u{E99A}', 14.0, 13.0, 16.0, accent(), 1.0);
        let at = if n > 1 { format!("{} · 1/{n}", a.project) } else { a.project.clone() };
        let w = p.right(&at, BODY_W - 4.0, 13.0, 12.0, MUTE, 200.0);
        p.bold(&heading(&a.tool), 32.0, 13.0, 14.0, INK, BODY_W - 56.0 - w);
        // Açıklamayı Claude yazar, asıl iş alttaki metindir.
        let top = if a.note.is_empty() { 30.0 } else { 46.0 };
        p.text(&a.note, 32.0, 33.5, 12.0, MUTE, BODY_W - 40.0);
        let h = 160.0 - top;
        p.rect(0.0, top, BODY_W, h, 14.0, WHITE, 0.075);
        let old = p.clip(0.0, top + 4.0, BODY_W, h - 8.0);
        let first = self.scroll.floor().max(0.0) as usize;
        for (i, (from, to)) in a.lines.iter().enumerate().skip(first).take(CLAUDE_ROWS as usize + 3) {
            let s = &a.body.text[*from..*to];
            let c = if a.tool != "Edit" { INK } else if s.starts_with('+') { GREEN } else if s.starts_with('-') { RED } else { INK };
            p.text(s.trim_end(), 16.0, top + 14.0 + (i as f32 - self.scroll) * LINE_H, 12.5, c, TEXT_W + 16.0);
        }
        p.c.clip = old;
        let all = a.lines.len() as f32;
        if all > CLAUDE_ROWS {
            let (track, room) = (h - 16.0, all - CLAUDE_ROWS);
            let bar = (track * CLAUDE_ROWS / all).max(16.0);
            p.rect(BODY_W - 9.0, top + 8.0 + (track - bar) * (self.scroll / room).clamp(0.0, 1.0), 3.0, bar, 1.5, WHITE, 0.35);
        }
        p.chip(t!("Terminalde yanıtla", "Answer in terminal"), 0.0, 168.0, 150.0, 34.0, Act::ClaudeSkip, false);
        // Tamamı gösterilemeyen istek adadan onaylanamaz.
        let more = if a.cut { t!("Çok uzun, tamamı terminalde", "Too long, see the terminal") } else if all > CLAUDE_ROWS && self.scroll_to < all - CLAUDE_ROWS - 0.5 { t!("Devamı var, aşağı kaydır", "There is more, scroll down") } else { "" };
        p.text(more, 164.0, 184.5, 12.0, ORANGE, 214.0);
        p.chip(t!("Reddet", "Deny"), BODY_W - if a.cut { 120.0 } else { 266.0 }, 168.0, 120.0, 34.0, Act::ClaudeNo, false);
        if !a.cut {
            p.chip(t!("İzin ver", "Allow"), BODY_W - 140.0, 168.0, 140.0, 34.0, Act::ClaudeYes, true);
        }
    }

    #[cfg(feature = "dev")]
    pub fn sample_claude(&mut self, step: u32) {
        let (tool, note, body) = match step {
            0 => ("Bash", "Derleme çıktısını siler", "rm -rf target/debug && cargo build --release"),
            _ => ("Edit", "C:\\Projeler\\ada\\src\\main.rs", "- fn main() {\n-     run();\n+ fn main() {\n+     let args = args();\n+     run(&args);\n+     // uzun\n+     // uzun\n+     // uzun\n+     // uzun"),
        };
        let ask = |pid| Ask { thread: 0, pid, session: String::new(), project: "control-wheel".into(), tool: tool.into(), note: note.into(), cut: false, body: Edit::new(body.into()), lines: Vec::new() };
        self.claude.asks = if step < 2 { (0..=step).map(ask).collect() } else { Vec::new() };
        self.page = Page::Claude;
    }
}

/// Kancaya yanıtı bırakır; kanca bitmişse ya da yönetici olarak çalışıyorsa `false`.
fn reply(a: &Ask, how: usize) -> bool {
    unsafe { PostThreadMessageW(a.thread, REPLY, WPARAM(how), LPARAM(0)) }.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = "C:\\Programlar\\Control-Wheel.exe";

    fn j(s: &str) -> Json {
        Json::parse(s).unwrap()
    }

    #[test]
    fn izin_istegi_okunur() {
        let ask = |tool: &str, input: &str| call(&j(&format!("{{\"hook_event_name\":\"PermissionRequest\",\"tool_name\":\"{tool}\",\"tool_input\":{input}}}")));
        assert_eq!(ask("Bash", "{\"command\":\"rm -rf x\\nls\",\"description\":\"Siler\"}"), Some(Call::Ask("Bash".into(), "Siler".into(), "rm -rf x\nls".into())));
        assert_eq!(ask("Edit", "{\"file_path\":\"C:\\\\a.rs\",\"old_string\":\"bir\",\"new_string\":\"iki\\nüç\"}"), Some(Call::Ask("Edit".into(), "C:\\a.rs".into(), "- bir\n+ iki\n+ üç".into())));
        assert_eq!(ask("Write", "{\"file_path\":\"a.txt\",\"content\":\"x\"}"), Some(Call::Ask("Write".into(), "a.txt".into(), "+ x".into())));
        assert_eq!(ask("mcp__posta__gonder", "{\"kime\":\"a\"}"), Some(Call::Ask("mcp__posta__gonder".into(), String::new(), "{\n  \"kime\": \"a\"\n}".into())));
        // Seçenekli soru ve plan onayı düğmeyle geçiştirilemez.
        assert_eq!(ask("AskUserQuestion", "{\"questions\":[]}"), Some(Call::Question("AskUserQuestion".into())));
        assert_eq!(ask("ExitPlanMode", "{\"plan\":\"x\"}"), Some(Call::Question("ExitPlanMode".into())));
    }

    #[test]
    fn bitince_son_iletinin_ilk_satiri_gelir() {
        assert_eq!(call(&j("{\"hook_event_name\":\"Stop\",\"last_assistant_message\":\"\\n## Bitti, testler **geçti**\\nAyrıntı\"}")), Some(Call::Done("Bitti, testler geçti".into())));
        assert_eq!(call(&j("{\"hook_event_name\":\"Stop\"}")), Some(Call::Done(String::new())));
        assert_eq!(call(&j("{\"hook_event_name\":\"PreToolUse\"}")), None);
    }

    #[test]
    fn gizli_karakterler_onayda_gorunur() {
        assert_eq!(plain("a\tb\r\nc\u{202e}d"), ("a    b\nc\u{fffd}d".into(), false));
        let (s, cut) = plain(&"x".repeat(BODY_MAX + 1));
        assert!(s.len() == BODY_MAX && cut);
    }

    #[test]
    fn terminalin_surecleri_bulunur() {
        let p = |a: u32, b: u32, n: &str| (a, b, n.to_string());
        let all = [p(1, 0, "explorer.exe"), p(2, 1, "terminal.exe"), p(3, 2, "pwsh.exe"), p(4, 3, "claude.exe"), p(5, 4, "control-wheel.exe"), p(8, 9, "a.exe"), p(9, 8, "b.exe")];
        assert_eq!(line_of(&all, 5), [5, 4, 3, 2]);
        // Numarası yeniden kullanılmış süreçler sonsuz döngü kurmasın.
        assert_eq!(line_of(&all, 8), [8, 9]);
    }

    #[test]
    fn kancalar_eklenir_ve_iz_birakmadan_cikar() {
        let own = "{\"model\":\"x\",\"hooks\":{\"Stop\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"ses.exe\"}]}]},\"env\":{\"A\":\"1\"}}";
        let on = wire(j(own), EXE, true);
        let hooks = on.get("hooks").unwrap();
        let count = |k: &str| matches!(hooks.get(k), Some(Json::List(l)) if l.len() == if k == "Stop" { 2 } else { 1 });
        assert!(count("Stop") && count("PermissionRequest"), "{}", on.print());
        assert!(on.print().contains("\"command\": \"C:\\\\Programlar\\\\Control-Wheel.exe\"") && on.print().contains("\"--claude\""));
        // İkinci kez eklemek çoğaltmaz, program taşınınca eski yol kalmaz.
        assert_eq!(wire(on.clone(), EXE, true), on);
        assert!(!wire(on.clone(), "D:\\Yeni\\Control-Wheel.exe", true).print().contains("Programlar"));
        assert_eq!(wire(on, EXE, false), j(own));
        // Hiç kancası olmayan dosyada boş bölüm bırakılmaz.
        assert_eq!(wire(wire(j("{\"a\":1}"), EXE, true), EXE, false), j("{\"a\":1}"));
    }
}
