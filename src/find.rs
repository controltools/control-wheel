//! Aramanın program dışındaki sonuçları: Windows ayar sayfaları, hesap makinesi ve dosyalar.

use crate::helper::{send, FOUND};
use crate::store::fold;
use windows::core::{w, Result, BSTR, GUID, HSTRING, PCWSTR};
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VARIANT;

/// Ad, başka türlü nasıl aranır, adres.
pub const PAGES: [(&str, &str, &str); 46] = [
    ("Windows Ayarları", "denetim masasi settings", "ms-settings:"),
    ("Ekran ayarları", "cozunurluk monitor olcek display", "ms-settings:display"),
    ("Gece ışığı", "mavi isik night light", "ms-settings:nightlight"),
    ("Ses ayarları", "hoparlor mikrofon sound cikis", "ms-settings:sound"),
    ("Ses karıştırıcısı", "uygulama sesi mixer", "ms-settings:apps-volume"),
    ("Bildirim ayarları", "rahatsiz etme notification", "ms-settings:notifications"),
    ("Güç ve uyku", "enerji pil uyku power", "ms-settings:powersleep"),
    ("Depolama", "disk alani temizle storage", "ms-settings:storagesense"),
    ("Çoklu görev", "alt tab pencere yaslama", "ms-settings:multitasking"),
    ("Pano ayarları", "clipboard", "ms-settings:clipboard"),
    ("Uzak masaüstü", "rdp remote", "ms-settings:remotedesktop"),
    ("Bilgisayar hakkında", "sistem ozellikleri ram islemci about", "ms-settings:about"),
    ("Bluetooth ve cihazlar", "kulaklik eslestir", "ms-settings:bluetooth"),
    ("Yazıcılar ve tarayıcılar", "printer", "ms-settings:printers"),
    ("Fare ayarları", "imlec hizi mouse", "ms-settings:mousetouchpad"),
    ("Yazma ayarları", "klavye otomatik duzeltme", "ms-settings:typing"),
    ("Kamera ayarları", "webcam", "ms-settings:camera"),
    ("Ağ ve internet", "ethernet baglanti network", "ms-settings:network-status"),
    ("Wi-Fi ayarları", "wifi kablosuz", "ms-settings:network-wifi"),
    ("VPN", "", "ms-settings:network-vpn"),
    ("Mobil etkin nokta", "hotspot internet paylas", "ms-settings:network-mobilehotspot"),
    ("Uçak modu", "airplane", "ms-settings:network-airplanemode"),
    ("Veri kullanımı", "", "ms-settings:datausage"),
    ("Arka plan", "duvar kagidi masaustu resmi", "ms-settings:personalization-background"),
    ("Renkler", "koyu acik mod tema vurgu", "ms-settings:colors"),
    ("Temalar", "masaustu simgeleri", "ms-settings:themes"),
    ("Kilit ekranı", "ekran koruyucu", "ms-settings:lockscreen"),
    ("Başlat ayarları", "baslat menusu", "ms-settings:personalization-start"),
    ("Görev çubuğu ayarları", "taskbar", "ms-settings:taskbar"),
    ("Yazı tipleri", "font", "ms-settings:fonts"),
    ("Yüklü uygulamalar", "program kaldir ekle sil uninstall", "ms-settings:appsfeatures"),
    ("Varsayılan uygulamalar", "tarayici birlikte ac default", "ms-settings:defaultapps"),
    ("Başlangıç uygulamaları", "otomatik acilan startup", "ms-settings:startupapps"),
    ("Hesap bilgilerin", "profil resmi", "ms-settings:yourinfo"),
    ("Oturum açma seçenekleri", "parola pin parmak izi yuz", "ms-settings:signinoptions"),
    ("Tarih ve saat", "saat dilimi", "ms-settings:dateandtime"),
    ("Dil ve bölge", "klavye dili", "ms-settings:regionlanguage"),
    ("Oyun modu", "game", "ms-settings:gaming-gamemode"),
    ("Erişilebilirlik", "", "ms-settings:easeofaccess"),
    ("Metin boyutu", "buyuk yazi", "ms-settings:easeofaccess-display"),
    ("Büyüteç", "yakinlastir", "ms-settings:easeofaccess-magnifier"),
    ("Gizlilik ve güvenlik", "izinler", "ms-settings:privacy"),
    ("Konum ayarları", "gps", "ms-settings:privacy-location"),
    ("Windows Update", "guncelleme guncelle", "ms-settings:windowsupdate"),
    ("Kurtarma", "bilgisayari sifirla", "ms-settings:recovery"),
    ("Sorun giderme", "tamir onar", "ms-settings:troubleshoot"),
];

/// `q` sadeleştirilmiş arama. Her sözcük, addaki ya da eş anlamlılardaki bir sözcüğün başı olmalı.
pub fn pages(q: &str) -> Vec<usize> {
    if q.chars().count() < 2 {
        return Vec::new();
    }
    let hit = |i: usize| {
        let all = format!("{} {}", fold(PAGES[i].0), PAGES[i].1);
        q.split_whitespace().all(|p| all.split_whitespace().any(|w| w.starts_with(p)))
    };
    let mut out: Vec<usize> = (0..PAGES.len()).filter(|i| hit(*i)).collect();
    // Adı doğrudan böyle başlayan önce gelir.
    out.sort_by_key(|i| !fold(PAGES[*i].0).starts_with(q));
    out.truncate(6);
    out
}

// ---- hesap ----

struct Calc<'a> {
    s: &'a [char],
    at: usize,
    ops: u32,
}

impl Calc<'_> {
    fn peek(&mut self) -> Option<char> {
        while self.s.get(self.at) == Some(&' ') {
            self.at += 1;
        }
        self.s.get(self.at).copied()
    }

    fn eat(&mut self, any: &[char]) -> Option<char> {
        let c = self.peek().filter(|c| any.contains(c))?;
        self.at += 1;
        Some(c)
    }

    fn sum(&mut self) -> Option<f64> {
        let mut a = self.product()?;
        while let Some(c) = self.eat(&['+', '-', '−']) {
            self.ops += 1;
            let from = self.at;
            let b = self.product()?;
            // "200 + %10" ya da "200 + 10%": yüzde, soldaki sayının yüzdesidir.
            let share = self.s[from..self.at].contains(&'%') && !self.s[from..self.at].iter().any(|c| "*x×/÷".contains(*c));
            let b = if share { a * b } else { b };
            a = if c == '+' { a + b } else { a - b };
        }
        Some(a)
    }

    fn product(&mut self) -> Option<f64> {
        let mut a = self.power()?;
        while let Some(c) = self.eat(&['*', 'x', 'X', '×', '/', '÷', ':']) {
            self.ops += 1;
            let b = self.power()?;
            a = if matches!(c, '/' | '÷' | ':') { a / b } else { a * b };
        }
        Some(a)
    }

    fn power(&mut self) -> Option<f64> {
        if self.eat(&['-', '−']).is_some() {
            return Some(-self.power()?);
        }
        let a = self.atom()?;
        if self.eat(&['^']).is_some() {
            self.ops += 1;
            return Some(a.powf(self.power()?));
        }
        Some(a)
    }

    fn atom(&mut self) -> Option<f64> {
        if self.eat(&['%']).is_some() {
            self.ops += 1;
            return Some(self.atom()? / 100.0);
        }
        let v = if self.eat(&['(']).is_some() {
            let v = self.sum()?;
            self.eat(&[')'])?;
            v
        } else if self.eat(&['√']).is_some() {
            self.ops += 1;
            self.atom()?.sqrt()
        } else {
            self.peek()?;
            let from = self.at;
            while self.s.get(self.at).is_some_and(|c| c.is_ascii_digit() || matches!(c, '.' | ',')) {
                self.at += 1;
            }
            number(&self.s[from..self.at].iter().collect::<String>())?
        };
        if self.eat(&['%']).is_some() {
            self.ops += 1;
            return Some(v / 100.0);
        }
        Some(v)
    }
}

/// "1.234,5", "3,14", "3.14" ve "1.250.000" okunur.
fn number(s: &str) -> Option<f64> {
    let (dots, commas) = (s.matches('.').count(), s.matches(',').count());
    let last = s.rfind(['.', ',']);
    let thousands = |c: char| s.split(c).skip(1).all(|p| p.len() == 3);
    let plain = match (dots, commas) {
        (0, 0) => s.to_string(),
        (_, 1) if dots == 0 || last == s.rfind(',') => s.replace('.', "").replace(',', "."),
        (1, _) if commas > 0 => s.replace(',', ""),
        (d, 0) if d > 1 && thousands('.') => s.replace('.', ""),
        (1, 0) => s.to_string(),
        _ => return None,
    };
    plain.parse().ok()
}

/// Yazılan bir işlemse sonucu, Türkçe yazımıyla.
pub fn calc(s: &str) -> Option<String> {
    let s: Vec<char> = s.trim().trim_end_matches('=').chars().take(80).collect();
    let mut c = Calc { s: &s, at: 0, ops: 0 };
    let v = c.sum()?;
    if c.peek().is_some() || c.ops == 0 || !v.is_finite() {
        return None;
    }
    if v.abs() >= 1e15 || (v != 0.0 && v.abs() < 1e-9) {
        return Some(format!("{v:e}").replace('.', ","));
    }
    let r = format!("{:.8}", v);
    let (whole, frac) = r.split_once('.').unwrap_or((&r, ""));
    let (sign, digits) = whole.strip_prefix('-').map_or(("", whole), |d| ("-", d));
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(d);
    }
    let frac = frac.trim_end_matches('0');
    let out = if frac.is_empty() { out } else { format!("{out},{frac}") };
    Some(if out == "0" { out } else { format!("{sign}{out}") })
}

// ---- dosyalar (yardımcı süreç) ----

unsafe fn call(o: &IDispatch, name: &str, args: &[VARIANT]) -> Result<VARIANT> {
    let n = HSTRING::from(name);
    let mut id = 0;
    o.GetIDsOfNames(&GUID::zeroed(), &PCWSTR(n.as_ptr()), 1, 0, &mut id)?;
    let mut a: Vec<VARIANT> = args.iter().rev().cloned().collect();
    let p = DISPPARAMS { rgvarg: a.as_mut_ptr(), cArgs: a.len() as u32, ..Default::default() };
    let mut out = VARIANT::default();
    o.Invoke(id, &GUID::zeroed(), 0, DISPATCH_METHOD | DISPATCH_PROPERTYGET, &p, Some(&mut out), None, None)?;
    Ok(out)
}

/// Aranan sözcükler; soruya yazılanın başka hiçbir parçası girmez.
fn question(q: &str) -> Option<String> {
    let words: Vec<String> = q.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).take(8).map(|w| format!("\"{w}*\"")).collect();
    if words.is_empty() {
        return None;
    }
    // ItemPathDisplay Türkçe Windows'ta "Kullanıcılar" gibi görünen adlar verir; asıl yol ItemUrl'dedir.
    Some(format!(
        "SELECT TOP 60 System.ItemUrl FROM SystemIndex WHERE SCOPE='file:' AND CONTAINS(System.FileName,'{}') ORDER BY System.DateModified DESC",
        words.join(" AND ")
    ))
}

fn path_of(url: &str) -> Option<String> {
    let p = url.strip_prefix("file:")?.trim_start_matches('/').replace('/', "\\");
    (p.as_bytes().get(1) == Some(&b':')).then_some(p)
}

/// Kimsenin elle aramadığı klasörler.
fn dull(path: &str) -> bool {
    const SKIP: [&str; 8] = ["node_modules", "appdata", "__pycache__", "site-packages", "$recycle.bin", "winsxs", "programdata", "target"];
    path.to_lowercase().split('\\').any(|p| p.starts_with('.') || SKIP.contains(&p))
}

/// Windows'un kendi dizininden dosya adı arar. Yanıtın ilk satırı aranan, sonrakiler yollar.
pub fn files(to: isize, q: &str) {
    let go = || -> Result<String> {
        unsafe {
            let sql = question(q).unwrap_or_default();
            let c: IDispatch = CoCreateInstance(&CLSIDFromProgID(w!("ADODB.Connection"))?, None, CLSCTX_ALL)?;
            call(&c, "Open", &["Provider=Search.CollatorDSO;Extended Properties='Application=Windows';".into()])?;
            let rows = IDispatch::try_from(&call(&c, "Execute", &[sql.as_str().into()])?)?;
            let all = String::from_utf16_lossy(&BSTR::try_from(&call(&rows, "GetString", &[])?)?);
            let _ = call(&c, "Close", &[]);
            Ok(all.split('\r').filter_map(|u| path_of(u.trim())).filter(|p| !dull(p)).take(14).map(|p| p + "\n").collect())
        }
    };
    send(to, FOUND, format!("{q}\n{}", go().unwrap_or_default()).as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hesap() {
        for (q, a) in [
            ("2+2", "4"),
            ("12 x 12", "144"),
            ("10/4", "2,5"),
            ("200 + %10", "220"),
            ("200 - 10%", "180"),
            ("250 * %18", "45"),
            ("1.250.000 / 2", "625.000"),
            ("3,5*2", "7"),
            ("2^10", "1.024"),
            ("-(3-5)*2", "4"),
            ("0,1+0,2", "0,3"),
            ("2-2", "0"),
        ] {
            assert_eq!(calc(q).as_deref(), Some(a), "{q}");
        }
        for q in ["", "42", "discord", "7-zip", "3 +", "1/0", "c++", "(2+3"] {
            assert_eq!(calc(q), None, "{q}");
        }
    }

    #[test]
    fn ayar_sayfalari() {
        let first = |q: &str| pages(&fold(q)).first().map(|i| PAGES[*i].0);
        assert_eq!(first("uçak"), Some("Uçak modu"));
        assert_eq!(first("çözünürlük"), Some("Ekran ayarları"));
        assert_eq!(first("güncelle"), Some("Windows Update"));
        assert_eq!(first("u"), None);
        assert!(PAGES.iter().all(|p| fold(p.1) == p.1));
    }

    #[test]
    fn arama_sorusuna_tirnak_giremez() {
        let q = question("a' OR \"b\"; DROP").unwrap();
        assert!(q.contains("CONTAINS(System.FileName,'\"a*\" AND \"OR*\" AND \"b*\" AND \"DROP*\"')"));
        assert_eq!(question("'\";"), None);
        assert_eq!(path_of("file:C:/a b/#1.txt").as_deref(), Some("C:\\a b\\#1.txt"));
        assert!(dull("C:\\x\\node_modules\\y.js") && !dull("C:\\Users\\a\\Rapor.docx"));
    }
}
