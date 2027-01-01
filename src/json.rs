//! Küçük JSON okuyucu ve yazıcı.
//!
//! Alanların sırasını ve sayıların yazılışını korur; başkasının ayar dosyası bozulmadan değiştirilebilir.

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    /// Sayı, `true`, `false` ya da `null`; dosyada yazıldığı gibi.
    Raw(String),
    Str(String),
    List(Vec<Json>),
    Map(Vec<(String, Json)>),
}

impl Json {
    /// Yazının tamamı geçerli JSON değilse `None`.
    pub fn parse(text: &str) -> Option<Json> {
        let mut r = Reader { b: text.as_bytes(), at: 0 };
        let v = r.value(0)?;
        r.space();
        (r.at == r.b.len()).then_some(v)
    }

    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Map(m) => m.iter().find(|f| f.0 == key).map(|f| &f.1),
            _ => None,
        }
    }

    /// Yazı olan alan; yoksa ya da başka türdeyse boş.
    pub fn text(&self, key: &str) -> &str {
        match self.get(key) {
            Some(Json::Str(s)) => s,
            _ => "",
        }
    }

    /// İki boşluk girintili yazı.
    pub fn print(&self) -> String {
        let mut o = String::new();
        self.put(&mut o, 0);
        o
    }

    fn put(&self, o: &mut String, deep: usize) {
        let line = |o: &mut String, i: usize, deep: usize| {
            *o += if i > 0 { ",\n" } else { "\n" };
            *o += &"  ".repeat(deep);
        };
        match self {
            Json::Raw(s) => *o += s,
            Json::Str(s) => *o += &quote(s),
            Json::List(l) if l.is_empty() => *o += "[]",
            Json::Map(m) if m.is_empty() => *o += "{}",
            Json::List(l) => {
                o.push('[');
                for (i, v) in l.iter().enumerate() {
                    line(o, i, deep + 1);
                    v.put(o, deep + 1);
                }
                line(o, 0, deep);
                o.push(']');
            }
            Json::Map(m) => {
                o.push('{');
                for (i, (k, v)) in m.iter().enumerate() {
                    line(o, i, deep + 1);
                    *o += &quote(k);
                    *o += ": ";
                    v.put(o, deep + 1);
                }
                line(o, 0, deep);
                o.push('}');
            }
        }
    }
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn space(&mut self) {
        while matches!(self.b.get(self.at), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    /// Boşlukları atlar; sıradaki karakter `c` ise geçer.
    fn eat(&mut self, c: u8) -> bool {
        self.space();
        let hit = self.b.get(self.at) == Some(&c);
        self.at += hit as usize;
        hit
    }

    fn value(&mut self, deep: usize) -> Option<Json> {
        // Bozuk ya da kötü niyetli dosya yığını taşırmasın.
        if deep > 100 {
            return None;
        }
        self.space();
        match self.b.get(self.at)? {
            b'"' => self.string().map(Json::Str),
            b'[' => {
                self.at += 1;
                let mut l = Vec::new();
                if self.eat(b']') {
                    return Some(Json::List(l));
                }
                loop {
                    l.push(self.value(deep + 1)?);
                    if self.eat(b']') {
                        return Some(Json::List(l));
                    }
                    self.eat(b',').then_some(())?;
                }
            }
            b'{' => {
                self.at += 1;
                let mut m = Vec::new();
                if self.eat(b'}') {
                    return Some(Json::Map(m));
                }
                loop {
                    self.space();
                    let k = self.string()?;
                    self.eat(b':').then_some(())?;
                    m.push((k, self.value(deep + 1)?));
                    if self.eat(b'}') {
                        return Some(Json::Map(m));
                    }
                    self.eat(b',').then_some(())?;
                }
            }
            _ => {
                let from = self.at;
                while self.b.get(self.at).is_some_and(|c| c.is_ascii_alphanumeric() || b"+-.".contains(c)) {
                    self.at += 1;
                }
                let s = std::str::from_utf8(&self.b[from..self.at]).ok()?;
                (matches!(s, "true" | "false" | "null") || number(s)).then(|| Json::Raw(s.into()))
            }
        }
    }

    fn string(&mut self) -> Option<String> {
        (self.b.get(self.at) == Some(&b'"')).then_some(())?;
        self.at += 1;
        let mut o = Vec::new();
        loop {
            let c = *self.b.get(self.at)?;
            self.at += 1;
            match c {
                b'"' => return String::from_utf8(o).ok(),
                0..=0x1F => return None,
                b'\\' => {
                    let e = *self.b.get(self.at)?;
                    self.at += 1;
                    let c = match e {
                        b'"' | b'\\' | b'/' => e as char,
                        b'n' => '\n',
                        b't' => '\t',
                        b'r' => '\r',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'u' => self.unicode()?,
                        _ => return None,
                    };
                    o.extend(c.encode_utf8(&mut [0; 4]).as_bytes());
                }
                _ => o.push(c),
            }
        }
    }

    /// `\u` sonrası; iki parçalı karakterlerin ikinci yarısını da okur.
    fn unicode(&mut self) -> Option<char> {
        let hi = self.hex()?;
        if !(0xD800..0xDC00).contains(&hi) {
            return char::from_u32(hi);
        }
        (self.b.get(self.at..self.at + 2)? == b"\\u").then_some(())?;
        self.at += 2;
        let lo = self.hex().filter(|l| (0xDC00..0xE000).contains(l))?;
        char::from_u32(0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00))
    }

    fn hex(&mut self) -> Option<u32> {
        let s = self.b.get(self.at..self.at + 4).filter(|s| s.iter().all(u8::is_ascii_hexdigit))?;
        self.at += 4;
        u32::from_str_radix(std::str::from_utf8(s).ok()?, 16).ok()
    }
}

fn number(s: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    let s = s.strip_prefix('-').unwrap_or(s);
    let (s, exp) = s.split_once(['e', 'E']).map_or((s, None), |(a, b)| (a, Some(b)));
    let (whole, part) = s.split_once('.').map_or((s, None), |(a, b)| (a, Some(b)));
    digits(whole) && (whole == "0" || !whole.starts_with('0')) && part.is_none_or(digits) && exp.is_none_or(|e| digits(e.strip_prefix(['+', '-']).unwrap_or(e)))
}

/// Tırnaklı JSON yazısı.
pub fn quote(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => o.extend(['\\', c]),
            '\n' => o += "\\n",
            '\t' => o += "\\t",
            '\r' => o += "\\r",
            c if c.is_control() => o += &format!("\\u{:04x}", c as u32),
            c => o.push(c),
        }
    }
    o + "\""
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn okunan_dosya_ayni_yazilir() {
        let s = "{\n  \"z\": 1.50,\n  \"a\": [\n    true,\n    null,\n    \"ş\\\"\\\\\\n\"\n  ],\n  \"bos\": {},\n  \"liste\": []\n}";
        assert_eq!(Json::parse(s).map(|j| j.print()).as_deref(), Some(s));
    }

    #[test]
    fn alanlar_okunur() {
        let j = Json::parse(" {\"a\":{\"b\":\"\\u015f\\ud83d\\ude00\\/\"},\"n\":-2e3} ").unwrap();
        assert_eq!(j.get("a").unwrap().text("b"), "ş😀/");
        assert_eq!((j.text("n"), j.text("yok")), ("", ""));
        assert_eq!(quote("a\"\\\n\u{1}ş"), "\"a\\\"\\\\\\n\\u0001ş\"");
    }

    #[test]
    fn bozuk_json_okunmaz() {
        for s in ["", "{", "{\"a\":1,}", "[1 2]", "{\"a\" 1}", "\"a", "\"\\x\"", "{} x", "nul", "01x", "// yorum\n{}", "\"\\ud83d\"", "'a'"] {
            assert_eq!(Json::parse(s), None, "{s}");
        }
        assert_eq!(Json::parse(&"[".repeat(5000)), None);
    }
}
