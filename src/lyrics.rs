//! Şarkı sözleri: oynatıcının verdiği adı temizler, lrclib.net'te arar, en uygun kaydı seçer.
//!
//! Tarayıcılar "Sanatçı - Şarkı (Official Video)" gibi video adları ve videonun süresini verir. Olduğu gibi
//! aranırsa hiçbir şey çıkmaz; bu yüzden ad ayıklanır, süre de yalnızca en yakın kaydı seçmeye yarar.

use crate::net::{ask, encode};
use crate::store::fold;
use windows::core::HSTRING;
use windows::Data::Json::{JsonArray, JsonObject};

/// Süresi bu kadar yakınsa sözlerin zamanı tutar (sn).
const EXACT: f64 = 4.0;
/// Bundan uzaksa başka bir düzenlemedir, sözler hiç uymaz.
const NEAR: f64 = 60.0;

/// Aynı şarkı için en çok kaç kez sorulur. Canlı yayınların süresi durmadan değişir.
const ASKS: u8 = 3;

/// Hangi şarkının sözü sorulmuş. Süre şarkıdan biraz geç geldiği için değişince yeniden sorulur.
#[derive(Default)]
pub struct Asked {
    song: String,
    secs: i64,
    times: u8,
}

impl Asked {
    /// `song`: başlık, sanatçı. Sorulması gerekiyorsa sorunun kendisini verir.
    pub fn next(&mut self, song: &str, end_ms: i64) -> Option<String> {
        let secs = end_ms / 1000;
        if self.song != song {
            *self = Asked { song: song.into(), secs, times: 0 };
        } else if (secs - self.secs).abs() <= 2 || self.times >= ASKS {
            return None;
        }
        self.secs = secs;
        self.times += 1;
        Some(self.key())
    }

    fn key(&self) -> String {
        format!("{}\t{}", self.song, self.secs)
    }

    pub fn is_new(&self, song: &str) -> bool {
        self.song != song
    }

    pub fn clear(&mut self) {
        *self = Asked::default();
    }

    /// Yanıt en son sorunun yanıtı mı? Öyleyse sonucu ve satırları verir.
    pub fn answer(&self, text: &str) -> Option<(State, Vec<(i64, String)>)> {
        let (head, rest) = text.split_once('\n')?;
        let (key, state) = head.rsplit_once('\t')?;
        if self.song.is_empty() || key != self.key() {
            return None;
        }
        let state = match state {
            "tam" => State::Exact,
            "yakin" => State::Near,
            "hata" => State::Failed,
            _ => State::Missing,
        };
        Some((state, rest.lines().filter_map(|l| l.split_once('\t')).filter_map(|(t, s)| Some((t.parse().ok()?, s.into()))).collect()))
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum State {
    #[default]
    Waiting,
    Exact,
    /// Süresi farklı bir kayıttan; sözlerin zamanı kayabilir.
    Near,
    Missing,
    /// Siteye ulaşılamadı.
    Failed,
}

/// `--sozler <arg>`: sözleri çıktıya yazar. Nöbetçi internet kitaplıklarını kendisi yüklemesin diye ayrı süreçtir.
pub fn print(arg: &str) {
    use std::io::Write;
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    let _ = std::io::stdout().write_all(look(arg).as_bytes());
}

/// `arg`: başlık, sanatçı, süre (sn). Yanıtın ilk satırı soru ve sonuç, sonrakiler "ms\tsöz".
pub fn look(arg: &str) -> String {
    let v: Vec<&str> = arg.split('\t').collect();
    let [title, artist, secs] = v[..] else { return String::new() };
    let (state, lines) = match find(title, artist, secs.parse().unwrap_or(0.0)) {
        Ok(Some((true, s))) => ("tam", parse(&s)),
        Ok(Some((false, s))) => ("yakin", parse(&s)),
        Ok(None) => ("yok", Vec::new()),
        Err(()) => ("hata", Vec::new()),
    };
    let mut out = format!("{arg}\t{state}\n");
    for (ms, line) in lines {
        out += &format!("{ms}\t{line}\n");
    }
    out
}

struct Rec {
    song: String,
    singer: String,
    secs: f64,
    text: String,
}

/// Bulunan sözler ve sürenin tutup tutmadığı.
fn find(title: &str, artist: &str, secs: f64) -> Result<Option<(bool, String)>, ()> {
    let names = guess(title, artist);
    let Some((song, singer)) = names.first() else { return Ok(None) };
    let url = |q: &str| format!("https://lrclib.net/api/search?q={}", encode(q));
    let mut all = records(&url(format!("{singer} {song}").trim()))?;
    if let Some(r) = pick(&all, &names, secs).filter(|r| r.0) {
        return Ok(Some(r));
    }
    // Arama en çok yirmi kayıt verir; doğru süreli olan dışarıda kalmış olabilir.
    if secs > 0.0 {
        let q = format!("track_name={}&artist_name={}&duration={secs:.0}", encode(song), encode(singer));
        if let Ok(t) = ask(&format!("https://lrclib.net/api/get?{q}")) {
            all.extend(JsonObject::Parse(&HSTRING::from(t)).ok().and_then(|o| record(&o)));
        }
    }
    if let Some(r) = pick(&all, &names, secs) {
        return Ok(Some(r));
    }
    // Sanatçı yerine kanal adı yazıyor olabilir.
    if !singer.is_empty() {
        return Ok(pick(&records(&url(song))?, &names, secs));
    }
    Ok(None)
}

fn records(url: &str) -> Result<Vec<Rec>, ()> {
    let text = ask(url).map_err(|_| ())?;
    let list = JsonArray::Parse(&HSTRING::from(text)).map_err(|_| ())?;
    Ok((0..list.Size().unwrap_or(0)).filter_map(|i| record(&list.GetObjectAt(i).ok()?)).collect())
}

/// Zamanı yazılmamış sözler işe yaramaz, alınmaz.
fn record(o: &JsonObject) -> Option<Rec> {
    let s = |k: &str| o.GetNamedString(&HSTRING::from(k)).ok().map(|s| s.to_string_lossy()).filter(|s| !s.is_empty());
    Some(Rec { song: s("trackName")?, singer: s("artistName").unwrap_or_default(), secs: o.GetNamedNumber(&HSTRING::from("duration")).unwrap_or(0.0), text: s("syncedLyrics")? })
}

/// Adı uyanlardan süresi en yakın olanı.
fn pick(all: &[Rec], names: &[(String, String)], secs: f64) -> Option<(bool, String)> {
    let mut best: Option<(u8, f64, &Rec)> = None;
    for r in all {
        let off = if secs > 0.0 { (r.secs - secs).abs() } else { 0.0 };
        let Some(score) = names.iter().filter_map(|n| score(r, n, off)).max() else { continue };
        if off > NEAR {
            continue;
        }
        let better = best.as_ref().is_none_or(|b| {
            let (new, old) = (off <= EXACT, b.1 <= EXACT);
            if new != old { new } else if new { score > b.0 || (score == b.0 && off < b.1) } else { off < b.1 }
        });
        if better {
            best = Some((score, off, r));
        }
    }
    best.map(|(_, off, r)| (secs > 0.0 && off <= EXACT, r.text.clone()))
}

fn score(r: &Rec, (song, singer): &(String, String), off: f64) -> Option<u8> {
    let (song, singer) = (plain(song), plain(singer));
    if song.is_empty() {
        return None;
    }
    let (rs, ra) = (plain(&strip(&r.song)), plain(&r.singer));
    let same = rs == song;
    let sung = !singer.is_empty() && (ra.contains(&singer) || rs.contains(&singer) || (ra.len() > 3 && singer.contains(&ra)));
    match (same, sung) {
        (true, true) => Some(3),
        // "Müslüm Gürses - Affet" diye kaydedilmiş.
        (false, true) if rs.contains(&singer) && rs.contains(&song) && rs.len() <= song.len() + singer.len() + 2 => Some(2),
        // Sanatçı bilinmiyor; yalnızca ad ve süre birlikte tutuyorsa aynı şarkıdır.
        (true, false) if off > 0.0 && off <= 3.0 && song.len() > 5 => Some(1),
        _ => None,
    }
}

/// Karşılaştırma anahtarı: büyük küçük harf, aksan, boşluk ve noktalama fark etmez.
fn plain(s: &str) -> String {
    fold(s)
        .chars()
        .filter(|c| c.is_alphanumeric())
        .map(|c| match c {
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'á' | 'à' | 'ä' | 'ã' | 'å' => 'a',
            'ó' | 'ò' | 'ô' | 'õ' => 'o',
            'ú' | 'ù' => 'u',
            'í' | 'ì' | 'ï' => 'i',
            'ñ' => 'n',
            _ => c,
        })
        .collect()
}

/// Olası (şarkı, sanatçı) çiftleri, en olası başta.
fn guess(title: &str, artist: &str) -> Vec<(String, String)> {
    let singer = first(&channel(artist));
    let text = strip(title);
    let mut parts: Vec<String> = Vec::new();
    for (i, p) in split(&text).into_iter().enumerate() {
        let p = cut(&p);
        if !p.is_empty() && (i == 0 || !extra(&p)) {
            parts.push(p);
        }
    }
    let same = |a: &str, b: &str| {
        let (a, b) = (plain(a), plain(b));
        !a.is_empty() && !b.is_empty() && (a.contains(&b) || b.contains(&a))
    };
    let mut out = match &parts[..] {
        [] => return Vec::new(),
        [one] => vec![(one.clone(), singer.clone())],
        [a, b, ..] => {
            let (ab, ba) = ((b.clone(), first(a)), (a.clone(), first(b)));
            if same(b, &singer) && !same(a, &singer) { vec![ba, ab] } else { vec![ab, ba] }
        }
    };
    if parts.len() > 1 && !singer.is_empty() {
        out.extend([(parts[1].clone(), singer.clone()), (parts[0].clone(), singer)]);
    }
    out.retain(|n| !plain(&n.0).is_empty() && plain(&n.0) != plain(&n.1));
    out
}

/// Parantez içlerini ve tırnakları atar. Geriye bir şey kalmıyorsa dokunmaz.
fn strip(s: &str) -> String {
    let (mut out, mut deep) = (String::new(), 0);
    for c in s.chars() {
        match c {
            '(' | '[' | '{' | '【' => deep += 1,
            ')' | ']' | '}' | '】' => {
                deep = (deep - 1).max(0);
                out.push(' ');
            }
            '"' | '“' | '”' | '«' | '»' => {}
            _ if deep == 0 => out.push(c),
            _ => {}
        }
    }
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if plain(&out).is_empty() { s.trim().into() } else { out }
}

fn split(s: &str) -> Vec<String> {
    let mut s = s.to_string();
    for sep in [" – ", " — ", " | ", " ｜ ", " • ", " // "] {
        s = s.replace(sep, " - ");
    }
    s.split(" - ").map(|p| p.trim().to_string()).collect()
}

/// "Kuzu Kuzu Official Video" gibi parantezsiz ekleri ve "ft. Biri" kısmını atar.
fn cut(s: &str) -> String {
    const STOP: [&str; 16] = ["official", "lyrics", "lyric", "klip", "klibi", "sozleri", "remastered", "remaster", "visualizer", "4k", "hd", "hq", "ft", "feat", "featuring", "karaoke"];
    let words: Vec<&str> = s.split_whitespace().collect();
    let low: Vec<String> = words.iter().map(|w| fold(w).trim_matches(|c: char| !c.is_alphanumeric()).to_string()).collect();
    let mut end = (1..low.len()).find(|i| STOP.contains(&low[*i].as_str())).unwrap_or(words.len());
    // "Şarkı Sözleri" ve "Video Klip" iki kelimedir.
    if end > 1 && end < low.len() && matches!((low[end - 1].as_str(), low[end].as_str()), ("sarki", "sozleri") | ("video", "klip" | "klibi")) {
        end -= 1;
    }
    words[..end].join(" ").trim_matches(|c: char| c == '-' || c == '|' || c.is_whitespace()).into()
}

/// "Remastered 2011", "Live at Wembley", "Radio Edit" gibi şarkının adı olmayan bölüm.
fn extra(s: &str) -> bool {
    let s = fold(s);
    let whole = ["live", "canli", "akustik", "acoustic", "official", "lyrics", "lyric", "remaster", "remastered", "4k", "hd", "hq", "video", "audio", "topic"];
    let head = ["live at ", "live from ", "live in ", "live on ", "official ", "lyric ", "lyrics ", "remaster", "sarki sozleri"];
    let tail = [" remaster", " remastered", " version", " edit", " mix", " remix"];
    whole.contains(&s.as_str()) || head.iter().any(|h| s.starts_with(h)) || tail.iter().any(|t| s.ends_with(t))
}

/// YouTube kanal adından sanatçı: "Barış Manço - Topic", "AdeleVEVO", "Queen Official".
fn channel(s: &str) -> String {
    let mut s = s.trim();
    for tail in [" - Topic", " - Konu", "VEVO", "Vevo", " Official", " Resmi Kanalı"] {
        s = s.strip_suffix(tail).unwrap_or(s).trim();
    }
    s.into()
}

/// Birden çok sanatçı yazıyorsa ilki.
fn first(s: &str) -> String {
    let end = [",", " & ", " x ", " X ", " ft", " feat", ";"].iter().filter_map(|m| s.find(m)).filter(|i| *i > 0).min().unwrap_or(s.len());
    s[..end].trim().into()
}

/// "[01:23.45] söz" satırlarını ms ve söze ayırır.
fn parse(s: &str) -> Vec<(i64, String)> {
    let mut out: Vec<(i64, String)> = s
        .lines()
        .filter_map(|l| {
            let (time, text) = l.trim().strip_prefix('[')?.split_once(']')?;
            let (m, s) = time.split_once(':')?;
            let ms = m.parse::<i64>().ok()? * 60_000 + (s.parse::<f64>().ok()? * 1000.0).round() as i64;
            Some((ms, text.trim().replace('\t', " ")))
        })
        .collect();
    out.sort_by_key(|l| l.0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soz_satirlari_ayristirilir() {
        let l = parse("[ar:Biri]\n[00:12.50] İlk satır\n[01:02.05]\n[00:03.00]Başta");
        assert_eq!(l, vec![(3000, "Başta".into()), (12500, "İlk satır".into()), (62050, String::new())]);
    }

    #[test]
    fn video_adindan_sarki_cikar() {
        for (title, artist, song, singer) in [
            ("Sertab Erener & Şanışer - Vur Yüreğim (Live)", "Sertab Erener", "Vur Yüreğim", "Sertab Erener"),
            ("The Weeknd - Blinding Lights (Official Video)", "TheWeekndVEVO", "Blinding Lights", "The Weeknd"),
            ("Blinding Lights", "The Weeknd", "Blinding Lights", "The Weeknd"),
            ("Gülpembe", "Barış Manço - Topic", "Gülpembe", "Barış Manço"),
            ("Queen – Bohemian Rhapsody (Official Video Remastered)", "Queen Official", "Bohemian Rhapsody", "Queen"),
            ("Bohemian Rhapsody - Remastered 2011", "Queen", "Bohemian Rhapsody", "Queen"),
            ("Hadise - Düm Tek Tek (Official Video) | 4K", "Hadise", "Düm Tek Tek", "Hadise"),
            ("Duman | Senden Daha Güzel", "Duman", "Senden Daha Güzel", "Duman"),
            ("Kuzu Kuzu - Tarkan", "Tarkan", "Kuzu Kuzu", "Tarkan"),
            ("Tarkan - Kuzu Kuzu Official Video", "Tarkan", "Kuzu Kuzu", "Tarkan"),
            ("Yalın - Zalim Şarkı Sözleri", "Müzik Dünyası", "Zalim", "Yalın"),
            ("Oasis - Live Forever", "OasisVEVO", "Live Forever", "Oasis"),
            ("Mor ve Ötesi - Bir Derdim Var", "mor ve ötesi", "Bir Derdim Var", "Mor ve Ötesi"),
            ("Eminem - Love The Way You Lie ft. Rihanna", "EminemVEVO", "Love The Way You Lie", "Eminem"),
        ] {
            assert_eq!(guess(title, artist).first(), Some(&(song.to_string(), singer.to_string())), "{title}");
        }
        assert!(guess("", "Biri").is_empty());
    }

    #[test]
    fn en_uygun_kayit_secilir() {
        let r = |song: &str, singer: &str, secs: f64, text: &str| Rec { song: song.into(), singer: singer.into(), secs, text: text.into() };
        let names = guess("Müslüm Gürses - Affet (Official Video)", "Kanal");
        let all = [r("Affet", "Sezen Aksu", 281.0, "başkası"), r("Affet", "Müslüm Gürses", 300.0, "uzak"), r("Müslüm Gürses - Affet", "biri", 279.0, "birleşik"), r("Affet Beni", "Müslüm Gürses", 280.0, "başka şarkı")];
        assert_eq!(pick(&all, &names, 280.0), Some((true, "birleşik".into())));
        assert_eq!(pick(&all[..2], &names, 290.0), Some((false, "uzak".into())));
        assert_eq!(pick(&all[..2], &names, 0.0), Some((false, "uzak".into())));
        assert_eq!(pick(&all[..2], &names, 500.0), None);
        assert_eq!(pick(&all[..1], &names, 290.0), None);
    }

    #[test]
    fn sure_gec_gelince_yeniden_sorulur() {
        let mut a = Asked::default();
        assert_eq!(a.next("Ad\tBiri", 185_000).as_deref(), Some("Ad\tBiri\t185"));
        assert_eq!(a.next("Ad\tBiri", 185_900), None);
        assert_eq!(a.next("Ad\tBiri", 260_000).as_deref(), Some("Ad\tBiri\t260"));
        assert!(a.answer("Ad\tBiri\t185\tyok\n").is_none());
        assert_eq!(a.answer("Ad\tBiri\t260\ttam\n1000\tSöz\n"), Some((State::Exact, vec![(1000, "Söz".into())])));
        assert!(a.next("Ad\tBiri", 300_000).is_some() && a.next("Ad\tBiri", 350_000).is_none());
    }
}
