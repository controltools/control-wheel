//! Kalıcı veriler: taranmış program listesi (uygulamalar.bin) ve şerit düzeni (serit.txt).

use crate::draw::Rgb;
use crate::options::COLORS;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::time::SystemTime;

pub const MAGIC: &[u8; 4] = b"CWH1";

pub fn data_dir() -> PathBuf {
    let dir = std::env::var_os("CONTROL_WHEEL_DATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Control Wheel")))
        .unwrap_or_else(|| PathBuf::from("."));
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn index_path() -> PathBuf {
    data_dir().join("uygulamalar.bin")
}

pub struct App {
    pub name: String,
    /// Aramada kullanılan sadeleştirilmiş ad.
    pub key: String,
    pub id: String,
    pub target: String,
    pub score: u32,
}

#[derive(Default)]
pub struct Index {
    pub apps: Vec<App>,
    /// Kayıtlı simgelerin kenar uzunluğu (piksel).
    pub icon_px: usize,
    icons_at: u64,
    pub stamp: Option<SystemTime>,
}

impl Index {
    pub fn load() -> io::Result<Index> {
        let mut f = File::open(index_path())?;
        let stamp = f.metadata()?.modified().ok();
        let bad = || io::Error::new(io::ErrorKind::InvalidData, "bozuk dizin");
        let mut head = [0u8; 16];
        f.read_exact(&mut head)?;
        if &head[..4] != MAGIC {
            return Err(bad());
        }
        let u32at = |b: &[u8], i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize;
        let (count, icon_px, len) = (u32at(&head, 4), u32at(&head, 8), u32at(&head, 12));
        if count > 20_000 || icon_px > 512 || len > 16 << 20 {
            return Err(bad());
        }
        let mut body = vec![0u8; len];
        f.read_exact(&mut body)?;
        let mut at = 0usize;
        let mut apps = Vec::with_capacity(count);
        for _ in 0..count {
            let mut text = || -> io::Result<String> {
                let n = u16::from_le_bytes([*body.get(at).ok_or_else(bad)?, *body.get(at + 1).ok_or_else(bad)?]) as usize;
                let s = body.get(at + 2..at + 2 + n).ok_or_else(bad)?;
                at += 2 + n;
                Ok(String::from_utf8_lossy(s).into_owned())
            };
            let (name, id, target) = (text()?, text()?, text()?);
            if at + 4 > body.len() {
                return Err(bad());
            }
            let score = u32at(&body, at) as u32;
            at += 4;
            apps.push(App { key: fold(&name), name, id, target, score });
        }
        Ok(Index { apps, icon_px, icons_at: 16 + len as u64, stamp })
    }

    pub fn save(apps: &[App], icon_px: usize, icons: &[Vec<u8>]) -> io::Result<()> {
        let mut body = Vec::new();
        for a in apps {
            for s in [&a.name, &a.id, &a.target] {
                let b = &s.as_bytes()[..s.len().min(u16::MAX as usize)];
                body.extend_from_slice(&(b.len() as u16).to_le_bytes());
                body.extend_from_slice(b);
            }
            body.extend_from_slice(&a.score.to_le_bytes());
        }
        let mut out = Vec::with_capacity(16 + body.len() + icons.len() * icon_px * icon_px * 4);
        out.extend_from_slice(MAGIC);
        for n in [apps.len(), icon_px, body.len()] {
            out.extend_from_slice(&(n as u32).to_le_bytes());
        }
        out.extend_from_slice(&body);
        for i in icons {
            out.extend_from_slice(i);
        }
        let path = index_path();
        let tmp = path.with_extension("yeni");
        fs::write(&tmp, out)?;
        fs::rename(tmp, path)
    }

    pub fn read_icon(&self, file: &mut File, i: usize) -> Option<Vec<u8>> {
        let n = self.icon_px * self.icon_px * 4;
        file.seek(SeekFrom::Start(self.icons_at + (i * n) as u64)).ok()?;
        let mut b = vec![0u8; n];
        file.read_exact(&mut b).ok()?;
        Some(b)
    }

    pub fn find(&self, id: &str) -> Option<usize> {
        self.apps.iter().position(|a| a.id == id)
    }
}

/// Türkçe harfleri ve büyük/küçük farkını yok sayarak karşılaştırma anahtarı üretir.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            'İ' | 'I' | 'ı' | 'î' | 'Î' => out.push('i'),
            'ş' | 'Ş' => out.push('s'),
            'ğ' | 'Ğ' => out.push('g'),
            'ü' | 'Ü' | 'û' | 'Û' => out.push('u'),
            'ö' | 'Ö' => out.push('o'),
            'ç' | 'Ç' => out.push('c'),
            'â' | 'Â' => out.push('a'),
            _ => out.extend(c.to_lowercase()),
        }
    }
    out
}

/// Yarım kalan yazma eski dosyayı bozmasın diye önce yanına yazılır.
pub fn replace(path: PathBuf, text: &str) {
    let tmp = path.with_extension("yeni");
    if fs::write(&tmp, text).is_ok() {
        let _ = fs::rename(tmp, path);
    }
}

fn hex(c: Rgb) -> u32 {
    (c.0 as u32) << 16 | (c.1 as u32) << 8 | c.2 as u32
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct City {
    pub name: String,
    pub lat: String,
    pub lon: String,
}

/// Adanın kendi ayarları ve dosya rafı (`ada.txt`).
#[derive(PartialEq, Debug)]
pub struct Settings {
    pub city: Option<City>,
    /// Kopyalanan yazılar hatırlansın mı?
    pub clips: bool,
    /// Büyütülmüş pencerede ada ince çizgiye insin mi?
    pub thin: bool,
    /// Şarkı sözleri internetten aransın mı?
    pub lyrics: bool,
    /// Raftan sürüklenen dosya taşınsın mı (kapalıysa kopyalanır)?
    pub shelf_moves: bool,
    /// Programların önde kaldığı süre sayılsın mı?
    pub usage: bool,
    /// Çalan şarkı kapalı adada görünsün mü?
    pub music: bool,
    /// Ses ve bağlanan aygıtlar kapalı adada görünsün mü?
    pub levels: bool,
    /// Yeni bildirimler kapalı adada görünsün mü?
    pub toasts: bool,
    /// Söylenen söz satırı kapalı adada görünsün mü?
    pub words: bool,
    /// Mikrofonu ya da kamerayı kullanan program varken nokta yansın mı?
    pub eyes: bool,
    /// İnen dosya kapalı adada görünsün mü?
    pub fresh: bool,
    /// Oyundan çıkınca özet gösterilsin mi?
    pub games: bool,
    /// Oyun modu: oyundayken programlar kısılsın mı, gece ışığı kapansın mı?
    pub hush: bool,
    pub hush_night: bool,
    /// Kısılan programların düzeyi (yüzde) ve listesi: dosya adı, görünen ad.
    pub hush_to: u32,
    pub quiet: Vec<(String, String)>,
    /// Ekran kaydına bilgisayarın sesi ve mikrofon girsin mi?
    pub rec_sound: bool,
    pub rec_mic: bool,
    /// Tarih kapalı adada görünsün mü?
    pub date: bool,
    /// Ada, fare üstüne gelince açılsın mı?
    pub hover: bool,
    pub accent: Rgb,
    /// Üstte gösterilmeyen sekmelerin adları.
    pub tabs_off: Vec<String>,
    /// Panodan seçilen, öndeki programa hemen yapıştırılsın mı?
    pub paste: bool,
    /// Bu sıraya kadarki bildirimler adada gizlenmiş.
    pub toasts_after: i64,
    /// Her gün yeni duvar kağıdı ve en son konduğu gün.
    pub daily_wall: bool,
    pub wall_day: i64,
    /// Yeni sürüme bakılsın mı, en son bakılan gün, bulunan sürüm ve onun haber verildiği gün.
    pub update: bool,
    pub update_day: i64,
    pub update_new: String,
    pub update_told: i64,
    pub shelf: Vec<String>,
    /// Pil haberleri kapalı adada görünsün mü?
    pub battery: bool,
    /// Caps Lock'a basınca durumu görünsün mü?
    pub caps: bool,
    /// Claude Code'un izin istekleri adaya gelsin mi?
    pub claude: bool,
    /// Adayı açan kısayolun sırası; 0 ise kapalı.
    pub hotkey: usize,
    /// Adanın ekranı: boşsa ana ekran.
    pub screen: String,
    pub english: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { city: None, clips: true, thin: false, lyrics: false, shelf_moves: false, usage: true, music: true, levels: true, toasts: false, words: false, eyes: true, fresh: true, games: true, hush: false, hush_night: true, hush_to: 20, quiet: Vec::new(), rec_sound: true, rec_mic: false, date: false, hover: true, accent: COLORS[0], tabs_off: Vec::new(), paste: false, toasts_after: 0, daily_wall: false, wall_day: 0, update: true, update_day: 0, update_new: String::new(), update_told: 0, shelf: Vec::new(), battery: true, caps: true, claude: false, hotkey: 0, screen: String::new(), english: false }
    }
}

impl Settings {
    pub fn path() -> PathBuf {
        data_dir().join("ada.txt")
    }

    pub fn load() -> Settings {
        // Dil yalnızca ilk açılışta Windows'tan alınır; güncelleyenlerin adası kendiliğinden değişmez.
        fs::read_to_string(Self::path()).map_or_else(|_| Settings { english: crate::lang::windows_en(), ..Default::default() }, |t| Self::parse(&t))
    }

    fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let Some((tag, val)) = line.split_once('\t') else { continue };
            match tag {
                "sehir" => {
                    let v: Vec<&str> = val.split('\t').collect();
                    if let [name, lat, lon] = v[..] {
                        s.city = Some(City { name: name.into(), lat: lat.into(), lon: lon.into() });
                    }
                }
                "pano" => s.clips = val == "1",
                "incelt" => s.thin = val == "1",
                "sozler" => s.lyrics = val == "1",
                "raf-tasi" => s.shelf_moves = val == "1",
                "ekran-suresi" => s.usage = val == "1",
                "kapali-muzik" => s.music = val == "1",
                "kapali-ses" => s.levels = val == "1",
                "kapali-bildirim" => s.toasts = val == "1",
                "kapali-soz" => s.words = val == "1",
                "kapali-goz" => s.eyes = val == "1",
                "kapali-inen" => s.fresh = val == "1",
                "oyun-ozeti" => s.games = val == "1",
                "oyun-modu" => s.hush = val == "1",
                "oyun-gece" => s.hush_night = val == "1",
                "oyun-duzey" => s.hush_to = val.parse().unwrap_or(20).min(100),
                "oyun-kis" => s.quiet.extend(val.split_once('\t').map(|(e, n)| (e.to_string(), n.to_string()))),
                "kayit-ses" => s.rec_sound = val == "1",
                "kayit-mikrofon" => s.rec_mic = val == "1",
                "kapali-tarih" => s.date = val == "1",
                "uzerine-gelince" => s.hover = val == "1",
                "renk" => {
                    // Yalnızca listedeki renkler; bozuk değer adayı okunmaz yapmasın.
                    let n = u32::from_str_radix(val, 16).unwrap_or(0);
                    s.accent = *COLORS.iter().find(|c| hex(**c) == n).unwrap_or(&COLORS[0]);
                }
                "gizli-sekme" => s.tabs_off.push(val.into()),
                "hemen-yapistir" => s.paste = val == "1",
                "bildirim-gizli" => s.toasts_after = val.parse().unwrap_or(0),
                "gunluk-duvar" => s.daily_wall = val == "1",
                "duvar-gunu" => s.wall_day = val.parse().unwrap_or(0),
                "guncelleme" => s.update = val == "1",
                "guncelleme-gunu" => s.update_day = val.parse().unwrap_or(0),
                "yeni-surum" => {
                    if let Some((v, day)) = val.split_once('\t') {
                        (s.update_new, s.update_told) = (v.into(), day.parse().unwrap_or(0));
                    }
                }
                "raf" => s.shelf.push(val.into()),
                "kapali-pil" => s.battery = val == "1",
                "kapali-caps" => s.caps = val == "1",
                "claude" => s.claude = val == "1",
                "kisayol" => s.hotkey = val.parse().unwrap_or(0),
                "ekran" => s.screen = val.into(),
                "dil" => s.english = val == "en",
                _ => {}
            }
        }
        s
    }

    fn format(&self) -> String {
        let mut o = String::new();
        if let Some(c) = &self.city {
            o += &format!("sehir\t{}\t{}\t{}\r\n", c.name, c.lat, c.lon);
        }
        for (tag, on) in [("pano", self.clips), ("incelt", self.thin), ("sozler", self.lyrics), ("raf-tasi", self.shelf_moves), ("ekran-suresi", self.usage), ("kapali-muzik", self.music), ("kapali-ses", self.levels), ("kapali-bildirim", self.toasts), ("gunluk-duvar", self.daily_wall), ("hemen-yapistir", self.paste), ("kapali-soz", self.words), ("kapali-goz", self.eyes), ("kapali-inen", self.fresh), ("oyun-ozeti", self.games), ("oyun-modu", self.hush), ("oyun-gece", self.hush_night), ("kayit-ses", self.rec_sound), ("kayit-mikrofon", self.rec_mic), ("kapali-tarih", self.date), ("uzerine-gelince", self.hover), ("guncelleme", self.update), ("kapali-pil", self.battery), ("kapali-caps", self.caps), ("claude", self.claude)] {
            o += &format!("{tag}\t{}\r\n", on as u8);
        }
        o += &format!("renk\t{:06x}\r\n", hex(self.accent));
        for t in &self.tabs_off {
            o += &format!("gizli-sekme\t{t}\r\n");
        }
        o += &format!("bildirim-gizli\t{}\r\nduvar-gunu\t{}\r\n", self.toasts_after, self.wall_day);
        o += &format!("oyun-duzey\t{}\r\nguncelleme-gunu\t{}\r\n", self.hush_to, self.update_day);
        o += &format!("kisayol\t{}\r\nekran\t{}\r\ndil\t{}\r\n", self.hotkey, self.screen, if self.english { "en" } else { "tr" });
        if !self.update_new.is_empty() {
            o += &format!("yeni-surum\t{}\t{}\r\n", self.update_new, self.update_told);
        }
        for (exe, name) in &self.quiet {
            o += &format!("oyun-kis\t{exe}\t{name}\r\n");
        }
        for f in &self.shelf {
            o += &format!("raf\t{f}\r\n");
        }
        o
    }

    pub fn save(&self) {
        replace(Self::path(), &self.format());
    }
}

pub enum Entry {
    App(String),
    /// `all`: tıklanınca içindekilerin hepsi açılır; bu klasördeki program yerinde de görünmeyi sürdürür.
    Folder { name: String, ids: Vec<String>, all: bool },
}

pub struct Config {
    pub entries: Vec<Entry>,
    pub hidden: Vec<String>,
}

impl Config {
    fn path() -> PathBuf {
        data_dir().join("serit.txt")
    }

    /// Dosya yoksa `None` döner; ilk açılışta düzen programlardan kurulur.
    pub fn load() -> Option<Config> {
        let text = fs::read_to_string(Self::path()).ok()?;
        let mut c = Config { entries: Vec::new(), hidden: Vec::new() };
        for line in text.lines() {
            let Some((tag, val)) = line.split_once('\t') else { continue };
            match tag {
                "favori" => c.entries.push(Entry::App(val.into())),
                "klasor" | "toplu" => c.entries.push(Entry::Folder { name: val.into(), ids: Vec::new(), all: tag == "toplu" }),
                "icinde" => {
                    if let Some(Entry::Folder { ids, .. }) = c.entries.last_mut() {
                        ids.push(val.into());
                    }
                }
                "gizli" => c.hidden.push(val.into()),
                _ => {}
            }
        }
        Some(c)
    }

    pub fn seed(index: &Index) -> Config {
        let mut c = Config { entries: Vec::new(), hidden: Vec::new() };
        let games: Vec<String> = index.apps.iter().filter(|a| is_game(&a.id)).map(|a| a.id.clone()).collect();
        if games.len() > 1 {
            c.entries.push(Entry::Folder { name: t!("Oyunlar", "Games").into(), ids: games, all: false });
        }
        c
    }

    pub fn save(&self) {
        let mut s = String::new();
        let mut put = |tag: &str, val: &str| {
            s.push_str(tag);
            s.push('\t');
            s.extend(val.chars().filter(|c| !c.is_control()));
            s.push_str("\r\n");
        };
        for e in &self.entries {
            match e {
                Entry::App(id) => put("favori", id),
                Entry::Folder { name, ids, all } => {
                    put(if *all { "toplu" } else { "klasor" }, name);
                    ids.iter().for_each(|id| put("icinde", id));
                }
            }
        }
        self.hidden.iter().for_each(|id| put("gizli", id));
        replace(Self::path(), &s);
    }

    pub fn is_hidden(&self, id: &str) -> bool {
        self.hidden.iter().any(|h| h == id)
    }

    pub fn is_favorite(&self, id: &str) -> bool {
        self.entries.iter().any(|e| matches!(e, Entry::App(i) if i == id))
    }

    /// Programı favorilerden çıkarır. `folder` izlenen klasörün sırasıdır; kayarsa yenisi döner.
    pub fn unfavorite(&mut self, id: &str, folder: usize) -> usize {
        match self.entries.iter().position(|e| matches!(e, Entry::App(i) if i == id)) {
            Some(at) => {
                self.entries.remove(at);
                folder - usize::from(at < folder)
            }
            None => folder,
        }
    }

    /// Programı tüm klasörlerden çıkarır; boş kalan klasör durur. Toplu açma listelerine dokunulmaz.
    pub fn unfile(&mut self, id: &str) {
        for e in &mut self.entries {
            if let Entry::Folder { ids, all: false, .. } = e {
                ids.retain(|i| i != id);
            }
        }
    }

    /// Programı `to` sırasındaki klasöre taşır, klasörün adını döndürür.
    pub fn file_into(&mut self, id: &str, to: usize) -> Option<String> {
        self.unfile(id);
        match self.entries.get_mut(to) {
            Some(Entry::Folder { name, ids, .. }) => {
                ids.push(id.into());
                Some(name.clone())
            }
            _ => None,
        }
    }
}

pub fn is_game(id: &str) -> bool {
    id.starts_with("steam://rungameid/") || id.starts_with("googleplaygames://launch")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turkce_arama_anahtari() {
        assert_eq!(fold("Dosya Gezgini"), "dosya gezgini");
        assert_eq!(fold("ÇALIŞTIR İşlem ığüşöç"), "calistir islem igusoc");
    }

    #[test]
    fn ada_ayarlari_yazilip_okununca_ayni_kalir() {
        let s = Settings {
            city: Some(City { name: "Lizbon".into(), lat: "38.7".into(), lon: "-9.1".into() }),
            clips: false,
            thin: true,
            lyrics: true,
            shelf_moves: true,
            usage: false,
            music: false,
            levels: false,
            toasts: true,
            paste: true,
            words: true,
            eyes: false,
            fresh: false,
            games: false,
            hush: true,
            hush_night: false,
            rec_sound: false,
            rec_mic: true,
            hush_to: 0,
            quiet: vec![("muzik.exe".into(), "Müzik Çalar".into()), ("*sistem".into(), "Sistem sesleri".into())],
            date: true,
            hover: false,
            accent: COLORS[3],
            tabs_off: vec!["Müzik".into(), "Ekran süresi".into()],
            toasts_after: 42,
            daily_wall: true,
            update: false,
            update_day: 20_818,
            update_new: "1.5.0".into(),
            update_told: 20_817,
            wall_day: 20816,
            shelf: vec!["C:\\Belgeler\\Şiir ödevi.docx".into()],
            battery: false,
            caps: false,
            claude: true,
            hotkey: 2,
            screen: "\\\\.\\DISPLAY2".into(),
            english: true,
        };
        assert_eq!(Settings::parse(&s.format()), s);
        assert_eq!(Settings::parse(""), Settings::default());
    }

    fn ornek() -> Config {
        Config {
            entries: vec![
                Entry::App("a".into()),
                Entry::Folder { name: "K".into(), ids: vec!["a".into(), "b".into()], all: false },
                Entry::Folder { name: "L".into(), ids: vec![], all: false },
            ],
            hidden: vec![],
        }
    }

    fn icindekiler(c: &Config, i: usize) -> Vec<String> {
        match &c.entries[i] {
            Entry::Folder { ids, .. } => ids.clone(),
            _ => panic!("klasör değil"),
        }
    }

    #[test]
    fn favoriden_cikarmak_klasore_dokunmaz() {
        let mut c = ornek();
        assert!(c.is_favorite("a"));
        assert_eq!(c.unfavorite("a", 1), 0);
        assert!(!c.is_favorite("a"));
        assert_eq!(icindekiler(&c, 0), ["a", "b"]);
        assert_eq!(c.unfavorite("yok", 1), 1);
    }

    #[test]
    fn klasore_tasima_dogru_klasore_gider() {
        let mut c = ornek();
        assert_eq!(c.file_into("a", 2).as_deref(), Some("L"));
        c.unfavorite("a", 0);
        assert_eq!(icindekiler(&c, 0), ["b"]);
        assert_eq!(icindekiler(&c, 1), ["a"]);
    }

    #[test]
    fn toplu_acma_listesi_tasimadan_etkilenmez() {
        let mut c = ornek();
        c.entries.push(Entry::Folder { name: "Oyun".into(), ids: vec!["a".into()], all: true });
        c.file_into("a", 2);
        assert_eq!((icindekiler(&c, 1), icindekiler(&c, 3)), (vec!["b".to_string()], vec!["a".to_string()]));
    }
}
