//! `--cevir <pencere> <biçim> <dosyalar…>`: dosyaları başka biçime çeviren kısa ömürlü süreç.
//!
//! Yalnızca Windows'un kendi çeviricileri kullanılır; hiçbir şey internete gönderilmez. Asıl dosyaya
//! dokunulmaz: sonuç yanına yeni adla yazılır, var olan dosyanın üstüne yazılmaz.

use crate::helper::{send, CONVERT};
use crate::launch::wide;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;
use windows::core::{Result, GUID, HSTRING, PCWSTR, PWSTR};
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Foundation::AsyncStatus;
use windows::Graphics::Imaging::BitmapEncoder;
use windows::Media::MediaProperties::*;
use windows::Media::Transcoding::MediaTranscoder;
use windows::Storage::StorageFile;
use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::SHCreateMemStream;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Image,
    Audio,
    Video,
    Pdf,
}

pub fn kind(path: &str) -> Option<Kind> {
    let name = path.rsplit('\\').next()?;
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "jpg" | "jpeg" | "jfif" | "png" | "bmp" | "gif" | "tif" | "tiff" | "webp" | "heic" | "heif" | "avif" | "ico" | "jxr" | "jxl" | "dng" => Kind::Image,
        "mp3" | "m4a" | "wav" | "flac" | "wma" | "aac" | "ogg" | "opus" => Kind::Audio,
        "mp4" | "mkv" | "mov" | "avi" | "wmv" | "webm" | "m4v" | "3gp" | "mts" | "m2ts" => Kind::Video,
        "pdf" => Kind::Pdf,
        _ => return None,
    })
}

/// Bir türün çevrilebileceği biçimler: düğme yazısı ve komut adı.
pub fn formats(k: Kind) -> Vec<(&'static str, &'static str)> {
    match k {
        Kind::Image => vec![("JPG", "jpg"), ("PNG", "png"), ("PDF", "pdf"), ("BMP", "bmp"), ("TIFF", "tiff")],
        Kind::Audio => vec![("MP3", "mp3"), ("M4A", "m4a"), ("WAV", "wav"), ("FLAC", "flac")],
        Kind::Video => vec![("MP4", "mp4"), (t!("Küçük MP4", "Small MP4"), "kucuk"), ("MP3", "mp3")],
        Kind::Pdf => vec![("PNG", "png"), ("JPG", "jpg")],
    }
}

/// Kullanıcı durdurdu ya da ada kapandı.
static STOP: AtomicBool = AtomicBool::new(false);

struct Job<'a> {
    to: isize,
    tag: &'a str,
    n: usize,
    i: usize,
    last: String,
}

impl Job<'_> {
    fn tell(&mut self, part: f64) {
        let all = ((self.i as f64 + part.clamp(0.0, 1.0)) / self.n.max(1) as f64 * 100.0) as i32;
        let line = format!("suruyor\t{}\t{}\t{all}", self.i + 1, self.n);
        if line != self.last {
            send(self.to, CONVERT, line.as_bytes());
            self.last = line;
        }
    }
}

pub fn run(to: isize, tag: &str, files: &[String]) {
    std::thread::spawn(|| {
        let mut b = [0u8; 16];
        while std::io::stdin().read(&mut b).is_ok_and(|n| n > 0) {}
        STOP.store(true, Relaxed);
    });
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut job = Job { to, tag, n: files.len(), i: 0, last: String::new() };
    let (mut ok, mut last) = (0, String::new());
    job.tell(0.0);
    let first = files.first().and_then(|f| kind(f));
    if first == Some(Kind::Image) && tag == "pdf" {
        // Birkaç fotoğraf tek PDF'nin sayfaları olur.
        if let Ok((path, pages)) = images_to_pdf(&mut job, files) {
            ok = pages;
            last = path.display().to_string();
        }
    } else {
        for (i, f) in files.iter().enumerate() {
            if STOP.load(Relaxed) {
                break;
            }
            job.i = i;
            job.tell(0.0);
            let done = match first {
                Some(Kind::Image) => image(f, &job),
                Some(Kind::Pdf) => pdf_pages(f, &mut job),
                Some(_) => media(f, &mut job),
                None => Err(E_FAIL.into()),
            };
            if let Ok(p) = done {
                ok += 1;
                last = p.display().to_string();
            }
        }
    }
    if !STOP.load(Relaxed) {
        send(to, CONVERT, format!("bitti\t{ok}\t{}\t{last}", files.len()).as_bytes());
    }
}

// ---- dosya adları ----

/// `klasör\ad.uzantı`; varsa `ad (2).uzantı`. Boş dosyayı hemen oluşturur ki ad kapılmasın.
fn fresh(dir: &Path, stem: &str, ext: &str) -> Result<PathBuf> {
    for i in 1..1000 {
        let name = if i == 1 { format!("{stem}.{ext}") } else { format!("{stem} ({i}).{ext}") };
        let path = dir.join(name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    Err(E_FAIL.into())
}

/// Sonucu yazar; yarım kalırsa yalnızca kendi açtığı dosyayı siler.
fn into_file(dir: &Path, stem: &str, ext: &str, write: impl FnOnce(&Path) -> Result<()>) -> Result<PathBuf> {
    let path = fresh(dir, stem, ext)?;
    let r = write(&path).and_then(|_| if STOP.load(Relaxed) { Err(E_ABORT.into()) } else { Ok(()) });
    match r {
        Ok(()) => Ok(path),
        Err(e) => {
            let _ = fs::remove_file(&path);
            Err(e)
        }
    }
}

fn parts(file: &str) -> (PathBuf, String) {
    let p = Path::new(file);
    (p.parent().unwrap_or(Path::new(".")).into(), p.file_stem().unwrap_or_default().to_string_lossy().into_owned())
}

// ---- resimler ----

fn wic() -> Result<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

struct Picture {
    source: IWICBitmapSource,
    color: Vec<Option<IWICColorContext>>,
    alpha: bool,
    w: u32,
    h: u32,
}

unsafe fn open(wic: &IWICImagingFactory, file: &str) -> Result<Picture> {
    let w = wide(file);
    picture(wic, &wic.CreateDecoderFromFilename(PCWSTR(w.as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?)
}

unsafe fn picture(wic: &IWICImagingFactory, dec: &IWICBitmapDecoder) -> Result<Picture> {
    let frame = dec.GetFrame(0)?;
    let alpha = wic
        .CreateComponentInfo(&frame.GetPixelFormat()?)
        .and_then(|i| windows::core::Interface::cast::<IWICPixelFormatInfo2>(&i))
        .and_then(|i| i.SupportsTransparency())
        .is_ok_and(|b| b.as_bool());
    // Telefon fotoğrafları çoğunlukla yan durur ve yönü ayrıca yazar.
    let turn = frame.GetMetadataQueryReader().ok().and_then(|m| {
        ["/app1/ifd/{ushort=274}", "/ifd/{ushort=274}"].iter().find_map(|q| {
            let mut v = PROPVARIANT::default();
            m.GetMetadataByName(&HSTRING::from(*q), &mut v).ok()?;
            u32::try_from(&v).ok()
        })
    });
    let mut color: Vec<Option<IWICColorContext>> = Vec::new();
    let mut n = 0;
    if frame.GetColorContexts(&mut [], &mut n).is_ok() && n > 0 {
        let list: Vec<_> = (0..n).map(|_| wic.CreateColorContext().ok()).collect();
        color = list;
        if color.iter().any(Option::is_none) || frame.GetColorContexts(&mut color, &mut n).is_err() {
            color.clear();
        }
    }
    let mut source: IWICBitmapSource = windows::core::Interface::cast(&frame)?;
    let how = match turn {
        Some(2) => WICBitmapTransformFlipHorizontal,
        Some(3) => WICBitmapTransformRotate180,
        Some(4) => WICBitmapTransformFlipVertical,
        Some(5) => WICBitmapTransformOptions(WICBitmapTransformRotate270.0 | WICBitmapTransformFlipHorizontal.0),
        Some(6) => WICBitmapTransformRotate90,
        Some(7) => WICBitmapTransformOptions(WICBitmapTransformRotate90.0 | WICBitmapTransformFlipHorizontal.0),
        Some(8) => WICBitmapTransformRotate270,
        _ => WICBitmapTransformRotate0,
    };
    if how != WICBitmapTransformRotate0 {
        let whole = wic.CreateBitmapFromSource(&source, WICBitmapCacheOnLoad)?;
        let r = wic.CreateBitmapFlipRotator()?;
        r.Initialize(&whole, how)?;
        source = windows::core::Interface::cast(&r)?;
    }
    let (mut w, mut h) = (0, 0);
    source.GetSize(&mut w, &mut h)?;
    Ok(Picture { source, color, alpha, w, h })
}

/// Resmi satır satır yazar; büyük fotoğraf belleğe bütün olarak alınmaz.
unsafe fn encode(wic: &IWICImagingFactory, p: &Picture, out: &IStream, tag: &str) -> Result<()> {
    let format = match tag {
        "png" => &GUID_ContainerFormatPng,
        "bmp" => &GUID_ContainerFormatBmp,
        "tiff" => &GUID_ContainerFormatTiff,
        _ => &GUID_ContainerFormatJpeg,
    };
    let enc = wic.CreateEncoder(format, std::ptr::null())?;
    enc.Initialize(out, WICBitmapEncoderNoCache)?;
    let (mut frame, mut bag) = (None, None);
    enc.CreateNewFrame(&mut frame, &mut bag)?;
    let (Some(frame), Some(bag)) = (frame, bag) else { return Err(E_FAIL.into()) };
    if tag == "jpg" {
        let mut name = wide("ImageQuality");
        let opt = PROPBAG2 { pstrName: PWSTR(name.as_mut_ptr()), ..Default::default() };
        let _ = bag.Write(1, &opt, &VARIANT::from(0.92f32));
    }
    frame.Initialize(&bag)?;
    frame.SetSize(p.w, p.h)?;
    if !p.color.is_empty() {
        let _ = frame.SetColorContexts(&p.color);
    }
    // Saydamlık yalnızca onu taşıyabilen biçimlerde kalır, ötekilerde beyaz zemine oturur.
    let keep = p.alpha && matches!(tag, "png" | "tiff");
    let want = if keep { GUID_WICPixelFormat32bppBGRA } else { GUID_WICPixelFormat24bppBGR };
    let mut got = want;
    frame.SetPixelFormat(&mut got)?;
    if got != want {
        return Err(E_FAIL.into());
    }
    let from: GUID = if keep {
        GUID_WICPixelFormat32bppBGRA
    } else if p.alpha {
        GUID_WICPixelFormat32bppPBGRA
    } else {
        GUID_WICPixelFormat24bppBGR
    };
    let conv = wic.CreateFormatConverter()?;
    conv.Initialize(&p.source, &from, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
    let (step_in, step_out) = (if p.alpha { p.w * 4 } else { p.w * 3 }, if keep { p.w * 4 } else { (p.w * 3 + 3) & !3 });
    let step_in = (step_in + 3) & !3;
    let rows = 64u32;
    let mut a = vec![0u8; (step_in * rows) as usize];
    let mut b = vec![0u8; (step_out * rows) as usize];
    let mut y = 0;
    while y < p.h {
        if STOP.load(Relaxed) {
            return Err(E_ABORT.into());
        }
        let n = rows.min(p.h - y);
        conv.CopyPixels(&WICRect { X: 0, Y: y as i32, Width: p.w as i32, Height: n as i32 }, step_in, &mut a[..(step_in * n) as usize])?;
        if p.alpha && !keep {
            for r in 0..n as usize {
                let (src, dst) = (&a[r * step_in as usize..], &mut b[r * step_out as usize..]);
                for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(3)).take(p.w as usize) {
                    let white = 255 - s[3];
                    for i in 0..3 {
                        d[i] = s[i].saturating_add(white);
                    }
                }
            }
            frame.WritePixels(n, step_out, &b[..(step_out * n) as usize])?;
        } else {
            frame.WritePixels(n, step_in, &a[..(step_in * n) as usize])?;
        }
        y += n;
    }
    frame.Commit()?;
    enc.Commit()
}

fn image(file: &str, job: &Job) -> Result<PathBuf> {
    let (dir, stem) = parts(file);
    unsafe {
        let wic = wic()?;
        let pic = open(&wic, file)?;
        into_file(&dir, &stem, job.tag, |to| {
            let s = crate::clips::stream_to(&to.display().to_string())?;
            encode(&wic, &pic, &s, job.tag)?;
            s.Commit(STGC_DEFAULT)
        })
    }
}

/// Resim baytlarını PNG olarak kaydeder; en ve boyu döndürür.
pub unsafe fn save_png(raw: &[u8], path: &str) -> Result<(u32, u32)> {
    let wic = wic()?;
    let mem = SHCreateMemStream(Some(raw)).ok_or_else(windows::core::Error::from_thread)?;
    let pic = picture(&wic, &wic.CreateDecoderFromStream(&mem, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?)?;
    if raw.starts_with(b"\x89PNG") {
        fs::write(path, raw)?;
    } else {
        let s = crate::clips::stream_to(path)?;
        encode(&wic, &pic, &s, "png")?;
        s.Commit(STGC_DEFAULT)?;
    }
    Ok((pic.w, pic.h))
}

unsafe fn read_all(s: &IStream) -> Result<Vec<u8>> {
    let mut end = 0;
    s.Seek(0, STREAM_SEEK_END, Some(&mut end))?;
    s.Seek(0, STREAM_SEEK_SET, None)?;
    let mut out = vec![0u8; end as usize];
    let mut at = 0;
    while at < out.len() {
        let mut got = 0;
        s.Read(out[at..].as_mut_ptr() as *mut _, (out.len() - at) as u32, Some(&mut got)).ok()?;
        if got == 0 {
            return Err(E_FAIL.into());
        }
        at += got as usize;
    }
    Ok(out)
}

/// Sayfaları JPEG resim olan en sade PDF. Sayfanın uzun kenarı A4'ünki kadardır.
struct Pdf<W: Write> {
    out: W,
    len: usize,
    /// 3. nesneden sonrakilerin başlangıçları.
    at: Vec<usize>,
}

impl<W: Write> Pdf<W> {
    fn new(out: W) -> std::io::Result<Self> {
        let mut p = Pdf { out, len: 0, at: Vec::new() };
        p.put(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n")?;
        Ok(p)
    }

    fn put(&mut self, b: &[u8]) -> std::io::Result<()> {
        self.len += b.len();
        self.out.write_all(b)
    }

    fn object(&mut self, body: &[u8]) -> std::io::Result<()> {
        self.at.push(self.len);
        let n = self.at.len() + 2;
        self.put(format!("{n} 0 obj\n").as_bytes())?;
        self.put(body)?;
        self.put(b"\nendobj\n")
    }

    fn page(&mut self, jpeg: &[u8], w: u32, h: u32) -> std::io::Result<()> {
        let k = 842.0 / w.max(h) as f32;
        let (pw, ph) = (w as f32 * k, h as f32 * k);
        let n = self.at.len() + 3;
        self.object(
            format!(
                "<</Type/Page/Parent 2 0 R/MediaBox[0 0 {pw:.2} {ph:.2}]/Resources<</XObject<</I {} 0 R>>>>/Contents {} 0 R>>",
                n + 2,
                n + 1
            )
            .as_bytes(),
        )?;
        let draw = format!("q {pw:.2} 0 0 {ph:.2} 0 0 cm /I Do Q");
        self.object(format!("<</Length {}>>\nstream\n{draw}\nendstream", draw.len()).as_bytes())?;
        let mut img = format!(
            "<</Type/XObject/Subtype/Image/Width {w}/Height {h}/ColorSpace/DeviceRGB/BitsPerComponent 8/Filter/DCTDecode/Length {}>>\nstream\n",
            jpeg.len()
        )
        .into_bytes();
        img.extend_from_slice(jpeg);
        img.extend_from_slice(b"\nendstream");
        self.object(&img)
    }

    fn finish(mut self) -> std::io::Result<()> {
        let pages = self.at.len() / 3;
        let kids: String = (0..pages).map(|i| format!("{} 0 R ", 3 + i * 3)).collect();
        let mut head = Vec::new();
        for body in ["1 0 obj\n<</Type/Catalog/Pages 2 0 R>>\nendobj\n".to_string(), format!("2 0 obj\n<</Type/Pages/Kids[{kids}]/Count {pages}>>\nendobj\n")] {
            head.push(self.len);
            self.put(body.as_bytes())?;
        }
        let start = self.len;
        let all: String = head.iter().chain(&self.at).map(|o| format!("{o:010} 00000 n \n")).collect();
        let n = self.at.len() + 3;
        self.put(format!("xref\n0 {n}\n0000000000 65535 f \n{all}trailer\n<</Size {n}/Root 1 0 R>>\nstartxref\n{start}\n%%EOF\n").as_bytes())?;
        self.out.flush()
    }
}

fn images_to_pdf(job: &mut Job, files: &[String]) -> Result<(PathBuf, usize)> {
    let (dir, stem) = parts(&files[0]);
    let mut pages = 0;
    let path = into_file(&dir, &stem, "pdf", |to| {
        let mut pdf = Pdf::new(std::io::BufWriter::new(fs::File::create(to)?))?;
        for (i, f) in files.iter().enumerate() {
            job.i = i;
            job.tell(0.0);
            let one = || unsafe {
                let wic = wic()?;
                let pic = open(&wic, f)?;
                let mem = SHCreateMemStream(None).ok_or_else(windows::core::Error::from_thread)?;
                encode(&wic, &pic, &mem, "jpg")?;
                Ok::<_, windows::core::Error>((read_all(&mem)?, pic.w, pic.h))
            };
            if let Ok((jpeg, w, h)) = one() {
                pdf.page(&jpeg, w, h)?;
                pages += 1;
            }
            if STOP.load(Relaxed) {
                return Err(E_ABORT.into());
            }
        }
        if pages == 0 {
            return Err(E_FAIL.into());
        }
        pdf.finish()?;
        Ok(())
    })?;
    Ok((path, pages))
}

// ---- PDF sayfaları ----

fn pdf_pages(file: &str, job: &mut Job) -> Result<PathBuf> {
    let (mut dir, stem) = parts(file);
    let doc = PdfDocument::LoadFromFileAsync(&StorageFile::GetFileFromPathAsync(&HSTRING::from(file))?.join()?)?.join()?;
    let n = doc.PageCount()?;
    if n > 1 {
        // Çok sayfalı belge kendi klasörüne açılır.
        let made = (1..1000)
            .map(|i| dir.join(if i == 1 { tf!("{stem} sayfaları", "{stem} pages") } else { tf!("{stem} sayfaları ({i})", "{stem} pages ({i})") }))
            .find(|d| fs::create_dir(d).is_ok());
        dir = made.ok_or(windows::core::Error::from(E_FAIL))?;
    }
    let mut last = Err(E_FAIL.into());
    for i in 0..n {
        if STOP.load(Relaxed) {
            return Err(E_ABORT.into());
        }
        job.tell(i as f64 / n as f64);
        let page = doc.GetPage(i)?;
        let opt = PdfPageRenderOptions::new()?;
        opt.SetDestinationWidth(((page.Size()?.Width * 2.0) as u32).clamp(600, 5000))?;
        if job.tag == "jpg" {
            opt.SetBitmapEncoderId(BitmapEncoder::JpegEncoderId()?)?;
        }
        let mem = InMemoryRandomAccessStream::new()?;
        page.RenderWithOptionsToStreamAsync(&mem, &opt)?.join()?;
        let size = mem.Size()? as u32;
        let reader = DataReader::CreateDataReader(&mem.GetInputStreamAt(0)?)?;
        reader.LoadAsync(size)?.join()?;
        let mut raw = vec![0u8; size as usize];
        reader.ReadBytes(&mut raw)?;
        let name = if n > 1 { format!("{stem} {:0w$}", i + 1, w = n.to_string().len()) } else { stem.clone() };
        last = into_file(&dir, &name, job.tag, |to| Ok(fs::write(to, &raw)?));
    }
    last
}

// ---- ses ve video ----

fn profile(tag: &str, source: &StorageFile) -> Result<MediaEncodingProfile> {
    use AudioEncodingQuality as Q;
    match tag {
        "mp3" => return MediaEncodingProfile::CreateMp3(Q::High),
        "m4a" => return MediaEncodingProfile::CreateM4a(Q::High),
        "wav" => return MediaEncodingProfile::CreateWav(Q::High),
        "flac" => return MediaEncodingProfile::CreateFlac(Q::High),
        _ => {}
    }
    let out = MediaEncodingProfile::CreateMp4(VideoEncodingQuality::HD1080p)?;
    let from = MediaEncodingProfile::CreateFromFileAsync(source)?.join()?.Video()?;
    let (w, h) = (from.Width()?.max(2), from.Height()?.max(2));
    let rate = from.FrameRate()?;
    let fps = (rate.Numerator()? as f64 / rate.Denominator()?.max(1) as f64).clamp(1.0, 240.0);
    let small = tag == "kucuk";
    // Küçük sürümde kısa kenar en çok 720, saniyede en çok 30 kare.
    let k = if small { (720.0 / w.min(h) as f64).min(1.0) } else { 1.0 };
    let even = |v: u32| ((v as f64 * k / 2.0).round() as u32 * 2).max(2);
    let (nw, nh, nf) = (even(w), even(h), if small { fps.min(30.0) } else { fps });
    let mut bits = nw as f64 * nh as f64 * nf * if small { 0.07 } else { 0.13 };
    if from.Bitrate()? > 0 && small {
        bits = bits.min(from.Bitrate()? as f64);
    }
    let v = out.Video()?;
    v.SetWidth(nw)?;
    v.SetHeight(nh)?;
    v.SetBitrate(bits.clamp(300_000.0, 60_000_000.0) as u32)?;
    if nf < fps {
        v.FrameRate()?.SetNumerator(30)?;
        v.FrameRate()?.SetDenominator(1)?;
    } else if rate.Numerator()? > 0 {
        v.FrameRate()?.SetNumerator(rate.Numerator()?)?;
        v.FrameRate()?.SetDenominator(rate.Denominator()?.max(1))?;
    }
    Ok(out)
}

fn media(file: &str, job: &mut Job) -> Result<PathBuf> {
    let (dir, stem) = parts(file);
    let source = StorageFile::GetFileFromPathAsync(&HSTRING::from(file))?.join()?;
    let profile = profile(job.tag, &source)?;
    let ext = if job.tag == "kucuk" { "mp4" } else { job.tag };
    let name = if job.tag == "kucuk" { tf!("{stem} küçük", "{stem} small") } else { stem };
    into_file(&dir, &name, ext, |to| {
        let dest = StorageFile::GetFileFromPathAsync(&HSTRING::from(to.as_os_str()))?.join()?;
        let ready = MediaTranscoder::new()?.PrepareFileTranscodeAsync(&source, &dest, &profile)?.join()?;
        if !ready.CanTranscode()? {
            return Err(E_FAIL.into());
        }
        let op = ready.TranscodeAsync()?;
        let part = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let seen = part.clone();
        op.SetProgress(&windows::Foundation::AsyncActionProgressHandler::new(move |_, p| {
            seen.store((p * 10.0) as u32, Relaxed);
            Ok(())
        }))?;
        loop {
            match op.Status()? {
                AsyncStatus::Started => {}
                AsyncStatus::Completed => return op.GetResults(),
                _ => return Err(E_FAIL.into()),
            }
            if STOP.load(Relaxed) {
                op.Cancel()?;
                // Dosya bırakılsın ki silinebilsin.
                std::thread::sleep(Duration::from_millis(400));
                return Err(E_ABORT.into());
            }
            job.tell(part.load(Relaxed) as f64 / 1000.0);
            std::thread::sleep(Duration::from_millis(120));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dosya_turleri() {
        assert_eq!(kind("C:\\a\\Tatil.JPG"), Some(Kind::Image));
        assert_eq!(kind("C:\\a.b\\belge"), None);
        assert_eq!(kind("C:\\a\\film.mkv"), Some(Kind::Video));
        assert_eq!(kind("C:\\a\\rapor.docx"), None);
    }

    #[test]
    fn var_olan_dosyanin_ustune_yazilmaz() {
        let d = std::env::temp_dir().join(format!("cw-cevir-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("a.png"), "eski").unwrap();
        let p = into_file(&d, "a", "png", |to| Ok(fs::write(to, "yeni")?)).unwrap();
        assert_eq!(p, d.join("a (2).png"));
        assert_eq!(fs::read_to_string(d.join("a.png")).unwrap(), "eski");
        // Yarım kalan sonuç silinir.
        assert!(into_file(&d, "b", "png", |_| Err(E_FAIL.into())).is_err());
        assert!(!d.join("b.png").exists());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn pdf_dizini_dogru_yerleri_gosterir() {
        let mut raw = Vec::new();
        let mut p = Pdf::new(&mut raw).unwrap();
        p.page(b"JPEG1", 400, 200).unwrap();
        p.page(b"JPEG22", 100, 200).unwrap();
        p.finish().unwrap();
        let s = String::from_utf8_lossy(&raw).into_owned();
        assert!(s.contains("/Kids[3 0 R 6 0 R ]/Count 2"));
        let find = |b: &[u8]| raw.windows(b.len()).position(|w| w == b).unwrap();
        let table: Vec<usize> = s.split("65535 f \n").nth(1).unwrap().lines().take(8).map(|l| l[..10].parse().unwrap()).collect();
        for (i, at) in table.iter().enumerate() {
            assert_eq!(*at, find(format!("{} 0 obj\n", i + 1).as_bytes()), "nesne {}", i + 1);
        }
    }
}
