//! Küçük QR kod üretici: bayt kipi, 1-15. sürümler, L ve M düzeltme düzeyi (ISO/IEC 18004).

pub struct Qr {
    pub size: usize,
    dark: Vec<bool>,
}

/// Blok başına düzeltme baytı ve blok sayısı; sıra: L, M.
const ECC: [[usize; 15]; 2] = [[7, 10, 15, 20, 26, 18, 20, 24, 30, 18, 20, 24, 26, 30, 22], [10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24]];
const BLOCKS: [[usize; 15]; 2] = [[1, 1, 1, 1, 1, 2, 2, 2, 2, 4, 4, 4, 4, 4, 6], [1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10]];

/// Veri ve düzeltmeye kalan bayt sayısı.
fn room(v: usize) -> usize {
    let mut n = (16 * v + 128) * v + 64;
    if v >= 2 {
        let a = v / 7 + 2;
        n -= (25 * a - 10) * a - 55;
        if v >= 7 {
            n -= 36;
        }
    }
    n / 8
}

fn data_len(v: usize, m: usize) -> usize {
    room(v) - ECC[m][v - 1] * BLOCKS[m][v - 1]
}

fn mul(x: u8, y: u8) -> u8 {
    let mut z = 0u32;
    for i in (0..8).rev() {
        z = (z << 1) ^ ((z >> 7) * 0x11D);
        z ^= ((y as u32 >> i) & 1) * x as u32;
    }
    z as u8
}

/// Reed-Solomon düzeltme baytları.
fn fix(data: &[u8], n: usize) -> Vec<u8> {
    let mut gen = vec![0u8; n];
    gen[n - 1] = 1;
    let mut root = 1u8;
    for _ in 0..n {
        for j in 0..n {
            gen[j] = mul(gen[j], root) ^ gen.get(j + 1).copied().unwrap_or(0);
        }
        root = mul(root, 2);
    }
    let mut out = vec![0u8; n];
    for b in data {
        let f = b ^ out.remove(0);
        out.push(0);
        out.iter_mut().zip(&gen).for_each(|(o, g)| *o ^= mul(*g, f));
    }
    out
}

struct Grid {
    n: usize,
    dark: Vec<bool>,
    /// Veri konamayan yerler.
    kept: Vec<bool>,
}

impl Grid {
    fn set(&mut self, x: usize, y: usize, on: bool) {
        self.dark[y * self.n + x] = on;
        self.kept[y * self.n + x] = true;
    }

    fn at(&self, x: usize, y: usize) -> bool {
        self.dark[y * self.n + x]
    }

    /// Kenarı `r` olan iç içe kare; köşe ve hizalama işaretleri.
    fn mark(&mut self, cx: i32, cy: i32, r: i32) {
        for dy in -r..=r {
            for dx in -r..=r {
                let (x, y) = (cx + dx, cy + dy);
                if (0..self.n as i32).contains(&x) && (0..self.n as i32).contains(&y) {
                    let d = dx.abs().max(dy.abs());
                    self.set(x as usize, y as usize, d != 2 - (r == 2) as i32 && d != 4);
                }
            }
        }
    }

    fn frame(v: usize) -> Grid {
        let n = v * 4 + 17;
        let mut g = Grid { n, dark: vec![false; n * n], kept: vec![false; n * n] };
        for i in 0..n {
            g.set(6, i, i % 2 == 0);
            g.set(i, 6, i % 2 == 0);
        }
        let e = n as i32 - 4;
        for (x, y) in [(3, 3), (e, 3), (3, e)] {
            g.mark(x, y, 4);
        }
        if v >= 2 {
            let a = v / 7 + 2;
            let step = (v * 4 + a * 2 + 1) / (a * 2 - 2) * 2;
            let pos: Vec<usize> = (0..a).map(|i| if i == 0 { 6 } else { n - 7 - (a - 1 - i) * step }).collect();
            for (i, y) in pos.iter().enumerate() {
                for (j, x) in pos.iter().enumerate() {
                    if !((i == 0 && (j == 0 || j == a - 1)) || (i == a - 1 && j == 0)) {
                        g.mark(*x as i32, *y as i32, 2);
                    }
                }
            }
        }
        if v >= 7 {
            let mut r = v as u32;
            for _ in 0..12 {
                r = (r << 1) ^ ((r >> 11) * 0x1F25);
            }
            let bits = (v as u32) << 12 | r;
            for i in 0..18 {
                let (a, b, on) = (n - 11 + i % 3, i / 3, bits >> i & 1 == 1);
                g.set(a, b, on);
                g.set(b, a, on);
            }
        }
        g.format(0, 0);
        g
    }

    fn format(&mut self, m: usize, mask: u32) {
        let data = [1u32, 0][m] << 3 | mask;
        let mut r = data;
        for _ in 0..10 {
            r = (r << 1) ^ ((r >> 9) * 0x537);
        }
        let bits = (data << 10 | r) ^ 0x5412;
        let (n, on) = (self.n, |i: usize| bits >> i & 1 == 1);
        for i in 0..6 {
            self.set(8, i, on(i));
            self.set(5 - i, 8, on(i + 9));
        }
        self.set(8, 7, on(6));
        self.set(8, 8, on(7));
        self.set(7, 8, on(8));
        for i in 0..8 {
            self.set(n - 1 - i, 8, on(i));
        }
        for i in 8..15 {
            self.set(8, n - 15 + i, on(i));
        }
        self.set(8, n - 8, true);
    }

    fn fill(&mut self, all: &[u8]) {
        let (n, mut i) = (self.n, 0);
        let mut right = n as i32 - 1;
        while right >= 1 {
            if right == 6 {
                right = 5;
            }
            let up = (right + 1) & 2 == 0;
            for k in 0..n {
                for j in 0..2 {
                    let (x, y) = ((right - j) as usize, if up { n - 1 - k } else { k });
                    if !self.kept[y * n + x] && i < all.len() * 8 {
                        self.dark[y * n + x] = all[i >> 3] >> (7 - (i & 7)) & 1 == 1;
                        i += 1;
                    }
                }
            }
            right -= 2;
        }
    }

    fn mask(&mut self, mask: u32) {
        for y in 0..self.n {
            for x in 0..self.n {
                let flip = match mask {
                    0 => (x + y) % 2 == 0,
                    1 => y % 2 == 0,
                    2 => x % 3 == 0,
                    3 => (x + y) % 3 == 0,
                    4 => (x / 3 + y / 2) % 2 == 0,
                    5 => x * y % 2 + x * y % 3 == 0,
                    6 => (x * y % 2 + x * y % 3) % 2 == 0,
                    _ => ((x + y) % 2 + x * y % 3) % 2 == 0,
                };
                self.dark[y * self.n + x] ^= flip && !self.kept[y * self.n + x];
            }
        }
    }

    /// Okumayı zorlaştıran desenlerin cezası; en düşük cezalı maske seçilir.
    fn cost(&self) -> usize {
        let (n, mut sum) = (self.n, 0);
        const EYE: [bool; 7] = [true, false, true, true, true, false, true];
        for turn in [false, true] {
            for a in 0..n {
                let row: Vec<bool> = (0..n).map(|b| if turn { self.at(a, b) } else { self.at(b, a) }).collect();
                let mut run = 1;
                for b in 1..=n {
                    if b < n && row[b] == row[b - 1] {
                        run += 1;
                    } else {
                        sum += if run >= 5 { run - 2 } else { 0 };
                        run = 1;
                    }
                }
                for b in 0..=n - 7 {
                    if row[b..b + 7] == EYE {
                        let calm = |r: std::ops::Range<i32>| r.into_iter().all(|i| i < 0 || i >= n as i32 || !row[i as usize]);
                        let b = b as i32;
                        sum += 40 * (calm(b - 4..b) || calm(b + 7..b + 11)) as usize;
                    }
                }
            }
        }
        for y in 0..n - 1 {
            for x in 0..n - 1 {
                let c = self.at(x, y);
                sum += 3 * (c == self.at(x + 1, y) && c == self.at(x, y + 1) && c == self.at(x + 1, y + 1)) as usize;
            }
        }
        let dark = self.dark.iter().filter(|d| **d).count();
        sum + (dark * 20).abs_diff(n * n * 10) / (n * n) * 10
    }
}

impl Qr {
    pub fn dark(&self, x: usize, y: usize) -> bool {
        self.dark[y * self.size + x]
    }

    /// Yazı 15. sürüme sığmıyorsa `None`.
    pub fn new(text: &str) -> Option<Qr> {
        Self::make(text, None)
    }

    fn make(text: &str, only: Option<u32>) -> Option<Qr> {
        let raw = text.as_bytes();
        let head = |v: usize| 4 + if v < 10 { 8 } else { 16 };
        let fits = |v: usize, m: usize| head(v) + raw.len() * 8 <= data_len(v, m) * 8;
        let v = (1..=15).find(|v| fits(*v, 0))?;
        // Aynı boyuta sığıyorsa daha dayanıklı düzey.
        let m = fits(v, 1) as usize;

        let mut bits: Vec<bool> = Vec::new();
        let mut put = |val: usize, n: usize| bits.extend((0..n).rev().map(|i| val >> i & 1 == 1));
        put(4, 4);
        put(raw.len(), head(v) - 4);
        raw.iter().for_each(|b| put(*b as usize, 8));
        let cap = data_len(v, m) * 8;
        bits.resize((bits.len() + 4).min(cap).div_ceil(8) * 8, false);
        let mut data: Vec<u8> = bits.chunks(8).map(|c| c.iter().fold(0, |a, b| a << 1 | *b as u8)).collect();
        let mut pad = [0xEC, 0x11].into_iter().cycle();
        data.resize_with(cap / 8, || pad.next().unwrap_or(0));

        // Bloklara bölünüp baytları sırayla karıştırılır.
        let (count, ecc) = (BLOCKS[m][v - 1], ECC[m][v - 1]);
        let (short, long) = (data.len() / count, data.len() % count);
        let (mut parts, mut at) = (Vec::new(), 0);
        for i in 0..count {
            let n = short + (i >= count - long) as usize;
            parts.push((&data[at..at + n], fix(&data[at..at + n], ecc)));
            at += n;
        }
        let mut all = Vec::with_capacity(room(v));
        for i in 0..=short {
            all.extend(parts.iter().filter_map(|p| p.0.get(i)));
        }
        for i in 0..ecc {
            all.extend(parts.iter().map(|p| p.1[i]));
        }

        let mut g = Grid::frame(v);
        g.fill(&all);
        let mut best = (usize::MAX, 0);
        for k in 0..8 {
            g.mask(k);
            g.format(m, k);
            best = best.min((g.cost(), k));
            g.mask(k);
        }
        let k = only.unwrap_or(best.1);
        g.mask(k);
        g.format(m, k);
        Some(Qr { size: g.n, dark: g.dark })
    }

    /// Geliştirme: sekiz maskeyle üretilenler, başka bir üreticiyle karşılaştırmak için.
    #[cfg(feature = "dev")]
    pub fn print(text: &str) {
        for k in 0..8 {
            let Some(q) = Self::make(text, Some(k)) else { return println!("sigmadi") };
            println!("{}", q.dark.iter().map(|d| if *d { '1' } else { '0' }).collect::<String>());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duzeltme_baytlari() {
        // Standarttaki örnek: 1-M, "01234567".
        let data = [0x10, 0x20, 0x0C, 0x56, 0x61, 0x80, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11];
        assert_eq!(fix(&data, 10), [0xA5, 0x24, 0xD4, 0xC1, 0xED, 0x36, 0xC7, 0x87, 0x2C, 0x55]);
    }

    #[test]
    fn boyut_yaziyla_buyur() {
        assert_eq!(Qr::new("https://a.co").map(|q| q.size), Some(21));
        assert_eq!(Qr::new(&"x".repeat(520)).map(|q| q.size), Some(77));
        assert!(Qr::new(&"x".repeat(521)).is_none());
    }
}
