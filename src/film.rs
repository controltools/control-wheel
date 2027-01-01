//! `--kayit <pencere> <x> <y> <g> <y> <ses,mikrofon>`: ekranın bir bölümünü videoya kaydeden süreç.
//!
//! Yalnızca kayıt sürerken vardır. Görüntü ekran kartında kırpılıp yine ekran kartında sıkıştırılır,
//! ana belleğe hiç inmez. Ada girdiyi kapatınca video tamamlanır ve süreç biter.

use crate::helper::{send, RECORD};
use crate::launch::wide;
use crate::watch::{notes, Sig};
use std::collections::VecDeque;
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::Duration;
use windows::core::{w, Interface, Result, PCWSTR};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::*;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, LoadLibraryW};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::Power::*;
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::Shell::FOLDERID_Videos;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Medya zamanı saniyede bu kadar birimdir.
const SEC: i64 = 10_000_000;
const RATE: i64 = 48_000;
/// Diskte bu kadar yer kalınca kayıt durur.
const ROOM: u64 = 500 << 20;

/// Sanal ekrandaki bir alan: x, y, genişlik, yükseklik.
pub type Area = (i32, i32, i32, i32);

/// Şimdi, 100 nanosaniye olarak. Görüntü ve ses kartının verdiği zamanlarla aynı saattir.
fn clock() -> i64 {
    let (mut t, mut f) = (0, 0);
    unsafe {
        let _ = QueryPerformanceCounter(&mut t);
        let _ = QueryPerformanceFrequency(&mut f);
    }
    (t as i128 * SEC as i128 / f.max(1) as i128) as i64
}

// ---- boyutlar ----

/// Videonun boyutu: sıkıştırıcıların kabul ettiği sınırlar içinde ve çift sayı.
fn fit(w: i32, h: i32) -> (u32, u32) {
    let k = (3840.0 / w as f64).min(2160.0 / h as f64).min(1.0);
    let even = |n: i32| ((n as f64 * k).round() as u32).max(2) & !1;
    (even(w), even(h))
}

/// Çok küçük alanı büyütür, taşanı ekranın içine alır. Sınırlar ekranın sol üst köşesine göredir.
fn crop(x: i32, y: i32, w: i32, h: i32, sw: i32, sh: i32) -> RECT {
    let one = |at: i32, len: i32, least: i32, most: i32| {
        let len = len.max(least).min(most) & !1;
        let at = at.clamp(0, most - len);
        (at, at + len)
    };
    let ((l, r), (t, b)) = (one(x, w, 160, sw), one(y, h, 128, sh));
    RECT { left: l, top: t, right: r, bottom: b }
}

/// `w`×`h` görüntünün, oranı bozulmadan `ow`×`oh` içine yerleşeceği yer.
fn place(w: i32, h: i32, ow: i32, oh: i32) -> RECT {
    let k = (ow as f64 / w as f64).min(oh as f64 / h as f64);
    let (nw, nh) = (((w as f64 * k).round() as i32).min(ow), ((h as f64 * k).round() as i32).min(oh));
    let (x, y) = ((ow - nw) / 2, (oh - nh) / 2);
    RECT { left: x, top: y, right: x + nw, bottom: y + nh }
}

/// Saniyedeki bit. Ekran görüntüsü için keskin, dosyası paylaşılabilir boyda.
fn bits(w: u32, h: u32, fps: u32) -> u32 {
    (w as f64 * h as f64 * fps as f64 * if fps > 30 { 0.07 } else { 0.1 }).clamp(2e6, 40e6) as u32
}

// ---- ses ----

/// Kaynakların toplandığı şerit. `from`: ilk örneğin kayıttaki yeri.
#[derive(Default)]
struct Mix {
    from: i64,
    line: VecDeque<[f32; 2]>,
}

impl Mix {
    /// Sesi `at` konumuna ekler; çoktan yazılmış bölüm atılır.
    fn add(&mut self, at: i64, data: &[[f32; 2]]) {
        let skip = (self.from - at).clamp(0, data.len() as i64);
        let start = (at + skip - self.from) as usize;
        let data = &data[skip as usize..];
        if self.line.len() < start + data.len() && !data.is_empty() {
            self.line.resize(start + data.len(), [0.0; 2]);
        }
        for (o, d) in self.line.iter_mut().skip(start).zip(data) {
            o[0] += d[0];
            o[1] += d[1];
        }
    }

    /// `to` konumuna kadar olanı 16 bitlik ses olarak verir; ses olmayan yer sessizliktir.
    fn take(&mut self, to: i64) -> Vec<i16> {
        let n = (to - self.from).max(0) as usize;
        self.from += n as i64;
        let out = |v: f32| (v.clamp(-1.0, 1.0) * 32767.0) as i16;
        (0..n).map(|_| self.line.pop_front().unwrap_or_default()).flat_map(|s| [out(s[0]), out(s[1])]).collect()
    }
}

/// Bir sonraki parçanın yeri. Küçük oynamalar yok sayılır ki ses çıtırdamasın; büyük boşlukta saate uyulur.
fn follow(next: Option<i64>, clock: i64) -> i64 {
    match next {
        Some(n) if (n - clock).abs() < RATE / 20 => n,
        _ => clock,
    }
}

struct Ear {
    client: IAudioClient,
    from: IAudioCaptureClient,
    next: Option<i64>,
}

impl Ear {
    unsafe fn open(dev: &IMMDevice, speaker: bool) -> Result<Ear> {
        let client: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
        let f = WAVEFORMATEX { wFormatTag: 3, nChannels: 2, nSamplesPerSec: RATE as u32, wBitsPerSample: 32, nBlockAlign: 8, nAvgBytesPerSec: RATE as u32 * 8, cbSize: 0 };
        let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY | if speaker { AUDCLNT_STREAMFLAGS_LOOPBACK } else { 0 };
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, SEC, 0, &f, None)?;
        let from = client.GetService()?;
        client.Start()?;
        Ok(Ear { client, from, next: None })
    }

    /// Biriken sesi şeride ekler. Aygıt çekildiyse hata döner.
    unsafe fn pump(&mut self, start: i64, mix: &mut Mix) -> Result<()> {
        while self.from.GetNextPacketSize()? > 0 {
            let (mut p, mut n, mut flags, mut at) = (std::ptr::null_mut(), 0, 0, 0u64);
            self.from.GetBuffer(&mut p, &mut n, &mut flags, None, Some(&mut at))?;
            let now = clock();
            let mut at = at as i64;
            if flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 != 0 || (now - at).abs() > 2 * SEC {
                at = now - n as i64 * SEC / RATE;
            }
            let pos = follow(self.next, (at - start) * RATE / SEC);
            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 == 0 && !p.is_null() {
                mix.add(pos, std::slice::from_raw_parts(p as *const [f32; 2], n as usize));
            }
            self.next = Some(pos + n as i64);
            self.from.ReleaseBuffer(n)?;
        }
        Ok(())
    }
}

impl Drop for Ear {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}

struct Sound {
    devices: IMMDeviceEnumerator,
    _notes: IMMNotificationClient,
    news: Receiver<Sig>,
    speaker: bool,
    mic: bool,
    ears: Vec<Ear>,
    mix: Mix,
    /// Aygıt bulunamadıysa yeniden denenecek an.
    again: i64,
}

impl Sound {
    unsafe fn new(speaker: bool, mic: bool) -> Result<Sound> {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let (tx, news) = channel();
        let n = notes(&tx);
        let _ = devices.RegisterEndpointNotificationCallback(&n);
        let mut s = Sound { devices, _notes: n, news, speaker, mic, ears: Vec::new(), mix: Mix::default(), again: 0 };
        s.open();
        Ok(s)
    }

    /// Görüşme için ayrı bir çıkış seçilmişse o da dinlenir; yoksa karşı tarafın sesi kayda girmezdi.
    unsafe fn open(&mut self) {
        self.ears.clear();
        self.again = 0;
        let mut seen = Vec::new();
        for (flow, role) in [(eRender, eConsole), (eRender, eCommunications), (eCapture, eConsole)] {
            if !(if flow == eRender { self.speaker } else { self.mic }) {
                continue;
            }
            let Ok(d) = self.devices.GetDefaultAudioEndpoint(flow, role) else { continue };
            let id = d.GetId().map(|p| {
                let s = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as *const _));
                s
            });
            let Ok(id) = id else { continue };
            if seen.contains(&id) {
                continue;
            }
            seen.push(id);
            match Ear::open(&d, flow == eRender) {
                Ok(e) => self.ears.push(e),
                Err(_) => self.again = clock() + 2 * SEC,
            }
        }
        if self.ears.is_empty() {
            self.again = clock() + 2 * SEC;
        }
    }

    unsafe fn pump(&mut self, start: i64) {
        let (mut new, mix) = (self.news.try_iter().count() > 0, &mut self.mix);
        for e in &mut self.ears {
            new |= e.pump(start, mix).is_err();
        }
        if new || (self.again > 0 && clock() > self.again) {
            self.open();
        }
    }
}

// ---- video dosyası ----

struct Film {
    out: IMFSinkWriter,
    video: u32,
    audio: Option<u32>,
    pool: IMFVideoSampleAllocatorEx,
    fps: u32,
}

/// Ekran kartı videoyu kendisi sıkıştırabiliyor mu?
unsafe fn hardware() -> bool {
    let want = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: MFVideoFormat_H264 };
    let (mut list, mut n) = (std::ptr::null_mut(), 0);
    if MFTEnumEx(MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER, None, Some(&want), &mut list, &mut n).is_err() || list.is_null() {
        return false;
    }
    for i in 0..n as usize {
        drop(list.add(i).read());
    }
    CoTaskMemFree(Some(list as *const _));
    n > 0
}

unsafe fn attributes() -> Result<IMFAttributes> {
    let mut a = None;
    MFCreateAttributes(&mut a, 8)?;
    a.ok_or_else(|| E_FAIL.into())
}

fn pair(a: u32, b: u32) -> u64 {
    (a as u64) << 32 | b as u64
}

unsafe fn picture(kind: &windows::core::GUID, (w, h): (u32, u32), fps: u32) -> Result<IMFMediaType> {
    let t = MFCreateMediaType()?;
    t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
    t.SetGUID(&MF_MT_SUBTYPE, kind)?;
    t.SetUINT64(&MF_MT_FRAME_SIZE, pair(w, h))?;
    t.SetUINT64(&MF_MT_FRAME_RATE, pair(fps, 1))?;
    t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
    t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
    t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
    t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
    t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
    t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
    Ok(t)
}

unsafe fn voice(kind: &windows::core::GUID, bytes: u32) -> Result<IMFMediaType> {
    let t = MFCreateMediaType()?;
    t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
    t.SetGUID(&MF_MT_SUBTYPE, kind)?;
    t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE as u32)?;
    t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
    t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
    t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes)?;
    if *kind == MFAudioFormat_PCM {
        t.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
        t.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
    }
    Ok(t)
}

impl Film {
    unsafe fn new(path: &str, dev: &ID3D11Device, size: (u32, u32), sound: bool, hard: bool, vary: bool) -> Result<Film> {
        let fps = if hard { 60 } else { 30 };
        let (mut token, mut man) = (0, None);
        MFCreateDXGIDeviceManager(&mut token, &mut man)?;
        let man = man.ok_or(E_FAIL)?;
        man.ResetDevice(dev, token)?;
        let a = attributes()?;
        a.SetUnknown(&MF_SINK_WRITER_D3D_MANAGER, &man)?;
        a.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, hard as u32)?;
        // Yetişemeyen sıkıştırıcı ekranı bekletmesin; kare atlanır.
        a.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
        a.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
        let out = MFCreateSinkWriterFromURL(PCWSTR(wide(path).as_ptr()), None, &a)?;

        let t = picture(&MFVideoFormat_H264, size, fps)?;
        t.SetUINT32(&MF_MT_AVG_BITRATE, bits(size.0, size.1, fps))?;
        t.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
        t.SetUINT32(&MF_MT_MAX_KEYFRAME_SPACING, fps * 2)?;
        let video = out.AddStream(&t)?;
        let input = picture(&MFVideoFormat_NV12, size, fps)?;
        let more = if vary {
            // Durgun ekranda dosya boş yere büyümesin.
            let m = attributes()?;
            m.SetUINT32(&CODECAPI_AVEncCommonRateControlMode, eAVEncCommonRateControlMode_UnconstrainedVBR.0 as u32)?;
            m.SetUINT32(&CODECAPI_AVEncCommonMeanBitRate, bits(size.0, size.1, fps))?;
            // Kareler sırayla yazılsın; ses ile görüntü arası açılmaz.
            m.SetUINT32(&CODECAPI_AVEncMPVDefaultBPictureCount, 0)?;
            if !hard {
                // Yazılımla sıkıştırırken bellek yarıya iner, işlemcinin tamamı tutulmaz.
                m.SetUINT32(&CODECAPI_AVEncNumWorkerThreads, 4)?;
                m.SetUINT32(&CODECAPI_AVLowLatencyMode, 1)?;
            }
            Some(m)
        } else {
            None
        };
        out.SetInputMediaType(video, &input, more.as_ref())?;
        let audio = if sound {
            let i = out.AddStream(&voice(&MFAudioFormat_AAC, 24_000)?)?;
            out.SetInputMediaType(i, &voice(&MFAudioFormat_PCM, RATE as u32 * 4)?, None)?;
            Some(i)
        } else {
            None
        };

        let mut p = std::ptr::null_mut();
        MFCreateVideoSampleAllocatorEx(&IMFVideoSampleAllocatorEx::IID, &mut p)?;
        let pool = IMFVideoSampleAllocatorEx::from_raw(p);
        pool.SetDirectXManager(&man)?;
        let a = attributes()?;
        a.SetUINT32(&MF_SA_D3D11_BINDFLAGS, D3D11_BIND_RENDER_TARGET.0 as u32)?;
        pool.InitializeSampleAllocatorEx(4, 12, &a, &input)?;
        out.BeginWriting()?;
        Ok(Film { out, video, audio, pool, fps })
    }

    unsafe fn sound(&self, at: i64, data: &[i16]) -> Result<()> {
        let (Some(i), false) = (self.audio, data.is_empty()) else { return Ok(()) };
        let n = data.len() as u32 * 2;
        let b = MFCreateMemoryBuffer(n)?;
        let mut p = std::ptr::null_mut();
        b.Lock(&mut p, None, None)?;
        std::ptr::copy_nonoverlapping(data.as_ptr() as *const u8, p, n as usize);
        b.Unlock()?;
        b.SetCurrentLength(n)?;
        let s = MFCreateSample()?;
        s.AddBuffer(&b)?;
        // Yuvarlama birikmesin diye süre, iki ucun farkıdır.
        let t = |i: i64| i * SEC / RATE;
        s.SetSampleTime(t(at))?;
        s.SetSampleDuration(t(at + data.len() as i64 / 2) - t(at))?;
        self.out.WriteSample(i, &s)
    }
}

// ---- görüntü ----

/// Yakalanan ekranı kırpıp videonun boyutuna ve renk düzenine çeviren ekran kartı işi.
struct Stage {
    dev: ID3D11VideoDevice,
    ctx: ID3D11VideoContext,
    list: ID3D11VideoProcessorEnumerator,
    job: ID3D11VideoProcessor,
}

impl Stage {
    unsafe fn new(dev: &ID3D11Device, ctx: &ID3D11DeviceContext, input: (i32, i32), from: RECT, size: (u32, u32), fps: u32) -> Result<Stage> {
        let (dev, ctx): (ID3D11VideoDevice, ID3D11VideoContext) = (dev.cast()?, ctx.cast()?);
        let rate = DXGI_RATIONAL { Numerator: fps, Denominator: 1 };
        let d = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: input.0 as u32,
            InputHeight: input.1 as u32,
            OutputFrameRate: rate,
            OutputWidth: size.0,
            OutputHeight: size.1,
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
        };
        let list = dev.CreateVideoProcessorEnumerator(&d)?;
        let job = dev.CreateVideoProcessor(&list, 0)?;
        ctx.VideoProcessorSetStreamFrameFormat(&job, 0, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
        // Sürücünün "görüntü iyileştirme"si renkleri değiştirmesin.
        ctx.VideoProcessorSetStreamAutoProcessingMode(&job, 0, false);
        ctx.VideoProcessorSetStreamSourceRect(&job, 0, true, Some(&from));
        ctx.VideoProcessorSetStreamDestRect(&job, 0, true, Some(&place(from.right - from.left, from.bottom - from.top, size.0 as i32, size.1 as i32)));
        // Giriş tam aralıklı RGB; çıkış BT.709 ve 16-235.
        ctx.VideoProcessorSetStreamColorSpace(&job, 0, &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 0 });
        ctx.VideoProcessorSetOutputColorSpace(&job, &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 1 << 2 | 1 << 4 });
        Ok(Stage { dev, ctx, list, job })
    }

    /// Ekranı boş bir video karesine çizer. Boş kare yoksa `None`.
    unsafe fn draw(&self, from: &ID3D11Texture2D, film: &Film) -> Result<Option<IMFSample>> {
        let Ok(s) = film.pool.AllocateSample() else { return Ok(None) };
        let buf = s.GetBufferByIndex(0)?;
        let dx: IMFDXGIBuffer = buf.cast()?;
        let mut p = std::ptr::null_mut();
        dx.GetResource(&ID3D11Texture2D::IID, &mut p)?;
        let to = ID3D11Texture2D::from_raw(p);
        let mut d = D3D11_TEXTURE2D_DESC::default();
        to.GetDesc(&mut d);
        let mut od = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC { ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D, ..Default::default() };
        if d.ArraySize > 1 {
            od.ViewDimension = D3D11_VPOV_DIMENSION_TEXTURE2DARRAY;
            od.Anonymous.Texture2DArray = D3D11_TEX2D_ARRAY_VPOV { MipSlice: 0, FirstArraySlice: dx.GetSubresourceIndex()?, ArraySize: 1 };
        }
        let (mut iv, mut ov) = (None, None);
        self.dev.CreateVideoProcessorOutputView(&to, &self.list, &od, Some(&mut ov))?;
        let id = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC { FourCC: 0, ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D, ..Default::default() };
        self.dev.CreateVideoProcessorInputView(from, &self.list, &id, Some(&mut iv))?;
        let mut st = [D3D11_VIDEO_PROCESSOR_STREAM { Enable: true.into(), pInputSurface: std::mem::ManuallyDrop::new(iv), ..Default::default() }];
        let done = self.ctx.VideoProcessorBlt(&self.job, ov.as_ref(), 0, &st);
        std::mem::ManuallyDrop::drop(&mut st[0].pInputSurface);
        done?;
        let two: IMF2DBuffer = buf.cast()?;
        buf.SetCurrentLength(two.GetContiguousLength()?)?;
        Ok(Some(s))
    }
}

/// Ekranın görüntülerini veren kaynak.
struct Lens {
    dev: IDirect3DDevice,
    pool: Direct3D11CaptureFramePool,
    run: GraphicsCaptureSession,
    size: SizeInt32,
    last: Option<Direct3D11CaptureFrame>,
}

impl Lens {
    unsafe fn new(d3d: &ID3D11Device, mon: HMONITOR, closed: Arc<AtomicBool>) -> Result<Lens> {
        let dev: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&d3d.cast::<IDXGIDevice>()?)?.cast()?;
        let make: IGraphicsCaptureItemInterop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = make.CreateForMonitor(mon)?;
        let size = item.Size()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&dev, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, size)?;
        let run = pool.CreateCaptureSession(&item)?;
        // Ekranın çevresindeki sarı çerçeve; eski Windows 10 kapatmaya izin vermez.
        let _ = GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless).and_then(|a| a.join());
        let _ = run.SetIsBorderRequired(false);
        // 240 Hz ekranda oyunun bütün kareleri kopyalanmasın.
        let _ = run.SetMinUpdateInterval(windows::Foundation::TimeSpan { duration: SEC / 70 });
        let _ = item.Closed(&TypedEventHandler::new(move |_, _| {
            closed.store(true, Relaxed);
            Ok(())
        }));
        run.StartCapture()?;
        Ok(Lens { dev, pool, run, size, last: None })
    }

    /// Yeni kare geldiyse `true`. Ekranın çözünürlüğü değiştiyse ikinci değer `true` olur.
    fn look(&mut self) -> Result<(bool, bool)> {
        let (mut new, mut other) = (false, false);
        while let Ok(f) = self.pool.TryGetNextFrame() {
            let s = f.ContentSize()?;
            if s != self.size && s.Width > 0 && s.Height > 0 {
                self.last = None;
                drop(f);
                self.pool.Recreate(&self.dev, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, s)?;
                self.size = s;
                (new, other) = (false, true);
                break;
            }
            // Eski kare bırakılır ki yerine yenisi gelebilsin.
            self.last = Some(f);
            new = true;
        }
        Ok((new, other))
    }

    unsafe fn texture(&self) -> Option<ID3D11Texture2D> {
        self.last.as_ref()?.Surface().ok()?.cast::<IDirect3DDxgiInterfaceAccess>().ok()?.GetInterface().ok()
    }
}

impl Drop for Lens {
    fn drop(&mut self) {
        let _ = self.run.Close();
        let _ = self.pool.Close();
    }
}

unsafe extern "system" fn plain(h: HWND, msg: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
    DefWindowProcW(h, msg, wp, l)
}

/// Seçilen alanın dışında duran ince kırmızı çerçeve. Kayda girmez.
unsafe fn frame(x: i32, y: i32, r: RECT) -> Vec<HWND> {
    let inst = GetModuleHandleW(None).unwrap_or_default();
    let class = WNDCLASSW { lpfnWndProc: Some(plain), hInstance: inst.into(), lpszClassName: w!("ControlWheel.Kayit"), hbrBackground: CreateSolidBrush(COLORREF(0x3A45FF)), ..Default::default() };
    RegisterClassW(&class);
    let (l, t, r, b, n) = (x + r.left, y + r.top, x + r.right, y + r.bottom, 2);
    let style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED;
    [(l - n, t - n, r - l + 2 * n, n), (l - n, b, r - l + 2 * n, n), (l - n, t, n, b - t), (r, t, n, b - t)]
        .into_iter()
        .filter_map(|(x, y, w, h)| {
            let win = CreateWindowExW(style, w!("ControlWheel.Kayit"), None, WS_POPUP, x, y, w, h, None, None, Some(inst.into()), None).ok()?;
            let _ = SetLayeredWindowAttributes(win, COLORREF(0), 255, LWA_ALPHA);
            let _ = ShowWindow(win, SW_SHOWNOACTIVATE);
            Some(win)
        })
        .collect()
}

/// Videolar klasöründe yeni dosyanın yeri.
fn target() -> Option<PathBuf> {
    if cfg!(feature = "dev") {
        return std::env::var_os("DENEME_KAYIT").map(PathBuf::from);
    }
    let dir = crate::fresh::known(&FOLDERID_Videos)?;
    std::fs::create_dir_all(&dir).ok()?;
    let t = crate::time::now();
    let ((y, m, d), s) = (crate::time::civil(t.div_euclid(86_400)), t.rem_euclid(86_400));
    let name = tf!("Ekran kaydı {y}-{m:02}-{d:02} {:02}.{:02}.{:02}", "Screen recording {y}-{m:02}-{d:02} {:02}.{:02}.{:02}", s / 3600, s / 60 % 60, s % 60);
    (1..).map(|i| dir.join(if i == 1 { format!("{name}.mp4") } else { format!("{name} ({i}).mp4") })).find(|p| !p.exists())
}

unsafe fn room(p: &std::path::Path) -> u64 {
    let mut free = u64::MAX;
    let dir = p.parent().map(|d| d.display().to_string()).unwrap_or_default();
    let _ = GetDiskFreeSpaceExW(PCWSTR(wide(&dir).as_ptr()), Some(&mut free), None, None);
    free
}

pub fn run(to: isize, area: Area, what: &str) {
    let tell = |s: &str| send(to, RECORD, s.as_bytes());
    let stop = Arc::new(AtomicBool::new(false));
    let s = stop.clone();
    std::thread::spawn(move || {
        let _ = std::io::stdin().read(&mut [0u8; 16]);
        s.store(true, Relaxed);
    });
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        // Windows'un "N" sürümlerinde video bileşenleri ayrıca kurulur.
        if ["d3d11.dll", "mfplat.dll", "mfreadwrite.dll"].iter().any(|d| LoadLibraryW(PCWSTR(wide(d).as_ptr())).is_err()) {
            return tell(t!("hata\tBu Windows'ta video bileşenleri yok", "hata\tThis Windows has no video components"));
        }
        if !GraphicsCaptureSession::IsSupported().unwrap_or(false) {
            return tell(t!("hata\tBu Windows sürümü ekran kaydını desteklemiyor", "hata\tThis Windows version cannot record the screen"));
        }
        let Some(path) = target() else { return tell(t!("hata\tVideolar klasörü bulunamadı", "hata\tThe Videos folder was not found")) };
        if room(&path) < ROOM {
            return tell(t!("hata\tDiskte yer kalmadı", "hata\tThe disk is full"));
        }
        SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED);
        let done = record(&path, area, what, &stop, &|| tell("basladi"));
        SetThreadExecutionState(ES_CONTINUOUS);
        #[cfg(feature = "dev")]
        if let Err(e) = &done {
            println!("{e}");
        }
        match done {
            Ok(full) => tell(&format!("{}\t{}", if full { "doldu" } else { "bitti" }, path.display())),
            Err(_) => {
                // Hiç kare yazılamadıysa boş dosya kalmasın.
                if std::fs::metadata(&path).is_ok_and(|m| m.len() < 4096) {
                    let _ = std::fs::remove_file(&path);
                }
                tell(t!("hata\tEkran kartı kayda izin vermedi", "hata\tThe graphics card refused to record"));
            }
        }
    }
}

/// Kaydı baştan sona yürütür. Disk dolduğu için bittiyse `true`.
unsafe fn record(path: &std::path::Path, (x, y, w, h): Area, what: &str, stop: &Arc<AtomicBool>, begun: &dyn Fn()) -> Result<bool> {
    let mon = MonitorFromRect(&RECT { left: x, top: y, right: x + w, bottom: y + h }, MONITOR_DEFAULTTONEAREST);
    let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    GetMonitorInfoW(mon, &mut mi).ok()?;
    let m = mi.rcMonitor;
    let (sw, sh) = (m.right - m.left, m.bottom - m.top);
    let whole = w >= sw && h >= sh;

    let (mut dev, mut ctx) = (None, None);
    let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
    D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))?;
    let (dev, ctx) = (dev.ok_or(E_FAIL)?, ctx.ok_or(E_FAIL)?);
    let _ = dev.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
    MFStartup(MF_VERSION, MFSTARTUP_LITE)?;

    let mut lens = Lens::new(&dev, mon, stop.clone())?;
    let part = |s: SizeInt32| if whole { RECT { left: 0, top: 0, right: s.Width, bottom: s.Height } } else { crop(x - m.left, y - m.top, w, h, s.Width, s.Height) };
    let mut from = part(lens.size);
    let size = fit(from.right - from.left, from.bottom - from.top);
    let (speaker, mic) = (what.contains("ses"), what.contains("mikrofon"));
    let name = path.display().to_string();
    let hard = hardware() && !(cfg!(feature = "dev") && std::env::var_os("DENEME_YAZILIM").is_some());
    let mut film = Err(E_FAIL.into());
    // Bazı sıkıştırıcılar her ayarı kabul etmez; en iyisinden sadeye doğru denenir.
    for (h, vary) in [(true, true), (true, false), (false, true), (false, false)] {
        if film.is_err() && (hard || !h) {
            film = Film::new(&name, &dev, size, speaker || mic, h, vary);
            #[cfg(feature = "dev")]
            println!("sikistirici: ekran karti {h}, degisken {vary}, {:?}", film.as_ref().err());
        }
    }
    let film = film?;
    let mut stage = Stage::new(&dev, &ctx, (lens.size.Width, lens.size.Height), from, size, film.fps)?;

    let begin = clock();
    while !lens.look()?.0 {
        if clock() - begin > 5 * SEC || stop.load(Relaxed) {
            return Err(E_FAIL.into());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let mut sound = if speaker || mic { Sound::new(speaker, mic).ok() } else { None };
    let border = if whole { Vec::new() } else { frame(m.left, m.top, from) };
    begun();
    let start = clock();

    let step = SEC / film.fps as i64;
    let (mut last, mut fresh, mut full, mut check) = (-1i64, true, false, 0i64);
    #[cfg(feature = "dev")]
    let (charts, mut tally) = (
        if std::env::var_os("DENEME_RENK").is_some() { (0..8).map(|n| chart(&dev, lens.size, n)).collect::<Result<Vec<_>>>()? } else { Vec::new() },
        [0i64; 6],
    );
    let mut fail = None;
    let mut msg = MSG::default();
    loop {
        let now = clock() - start;
        let n = now / step;
        let over = stop.load(Relaxed) || full;
        match lens.look() {
            Ok((new, other)) => {
                fresh |= new;
                if other {
                    from = part(lens.size);
                    stage = Stage::new(&dev, &ctx, (lens.size.Width, lens.size.Height), from, size, film.fps)?;
                }
            }
            Err(e) => fail = Some(e),
        }
        #[cfg(feature = "dev")]
        {
            fresh |= !charts.is_empty();
            tally[0] += 1;
            tally[1] += fresh as i64;
            tally[3] = tally[3].max(clock() - start - now);
        }
        // Ekran kıpırdamıyorsa aynı kare yarım saniyede bir yinelenir.
        if n > last && (fresh || over || n - last >= film.fps as i64 / 2) {
            #[allow(unused_mut)]
            let mut t = lens.texture();
            #[cfg(feature = "dev")]
            if !charts.is_empty() {
                t = Some(charts[n as usize % charts.len()].clone());
            }
            if let Some(t) = t {
                match stage.draw(&t, &film) {
                    Ok(Some(s)) => {
                        s.SetSampleTime(n * step)?;
                        s.SetSampleDuration(step)?;
                        fail = film.out.WriteSample(film.video, &s).err();
                        (last, fresh) = (n, false);
                    }
                    Ok(None) => {
                        #[cfg(feature = "dev")]
                        (tally[2] += 1);
                    }
                    Err(e) => fail = Some(e),
                }
            }
        }
        if let Some(s) = &mut sound {
            s.pump(start);
            // Geç gelen parçalar da yerini bulsun diye biraz geriden yazılır.
            let to = (now - if over { 0 } else { SEC / 4 }) * RATE / SEC;
            let at = s.mix.from;
            if to - at >= RATE / 20 || over {
                film.sound(at, &s.mix.take(to))?;
            }
        }
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
        if over || fail.is_some() {
            break;
        }
        if now > check {
            check = now + 5 * SEC;
            full = room(path) < ROOM;
        }
        #[cfg(feature = "dev")]
        {
            let t = clock() - start - now;
            (tally[4], tally[5]) = (tally[4].max(t), tally[5] + t);
        }
        let left = (n + 1) * step - (clock() - start);
        std::thread::sleep(Duration::from_nanos(left.clamp(0, step) as u64 * 100));
    }
    for b in border {
        let _ = DestroyWindow(b);
    }
    drop(sound);
    drop(lens);
    // Yarıda hata olsa bile o ana kadarki video kurtarılır.
    film.out.Finalize()?;
    #[cfg(feature = "dev")]
    println!("bitti: {}x{} {} kare/sn, son kare {last}, tur {}, yeni {}, bos kare yok {}, bakis en cok {} us, tur en cok {} us, ortalama {} us, hata {fail:?}", size.0, size.1, film.fps, tally[0], tally[1], tally[2], tally[3] / 10, tally[4] / 10, tally[5] / 10 / tally[0].max(1));
    if last < 0 {
        return Err(fail.unwrap_or_else(|| E_FAIL.into()));
    }
    Ok(full)
}

/// Geliştirme: gerçek ekran yerine dört renkli, her karede biraz değişen görüntü.
#[cfg(feature = "dev")]
unsafe fn chart(dev: &ID3D11Device, s: SizeInt32, n: i64) -> Result<ID3D11Texture2D> {
    let (w, h) = (s.Width as usize, s.Height as usize);
    let px: Vec<u32> = (0..w * h)
        .map(|i| match (i % w < w / 2, i / w < h / 2) {
            _ if i / w == 0 => 0xFF00_0000 | (n as u32 * 9000),
            (true, true) => 0xFFFF_0000,
            (false, true) => 0xFF20_C040,
            (true, false) => 0xFF10_30F0,
            _ => 0xFFF4_F4F7,
        })
        .collect();
    let d = D3D11_TEXTURE2D_DESC {
        Width: w as u32,
        Height: h as u32,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
        ..Default::default()
    };
    let data = D3D11_SUBRESOURCE_DATA { pSysMem: px.as_ptr() as *const _, SysMemPitch: w as u32 * 4, SysMemSlicePitch: 0 };
    let mut t = None;
    dev.CreateTexture2D(&d, Some(&data), Some(&mut t))?;
    t.ok_or_else(|| E_FAIL.into())
}

/// Geliştirme: videonun süresini, boyutunu, kare sayısını, dört noktasının rengini ve sesin en yükseğini basar.
#[cfg(feature = "dev")]
pub fn inspect(path: &str) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let _ = MFStartup(MF_VERSION, MFSTARTUP_LITE);
        if let Err(e) = look_at(path) {
            println!("okunamadi: {e}");
        }
    }
}

#[cfg(feature = "dev")]
unsafe fn look_at(path: &str) -> Result<()> {
    let (vid, aud) = (MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32);
    let a = attributes()?;
    a.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
    let r = MFCreateSourceReaderFromURL(PCWSTR(wide(path).as_ptr()), &a)?;
    let t = MFCreateMediaType()?;
    t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
    t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
    r.SetCurrentMediaType(vid, None, &t)?;
    let size = r.GetCurrentMediaType(vid)?.GetUINT64(&MF_MT_FRAME_SIZE)?;
    let (w, h) = ((size >> 32) as usize, (size & 0xFFFF_FFFF) as usize);
    let (mut count, mut first, mut end, mut spots, mut gap, mut old) = (0, -1, 0, String::new(), 0, 0);
    loop {
        let (mut flags, mut at, mut s) = (0, 0, None);
        r.ReadSample(vid, 0, None, Some(&mut flags), Some(&mut at), Some(&mut s))?;
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            break;
        }
        let Some(s) = s else { continue };
        if count == 0 {
            first = at;
        } else {
            gap = gap.max(at - old);
        }
        (count, end, old) = (count + 1, at, at);
        let b = s.ConvertToContiguousBuffer()?;
        let (mut p, mut n) = (std::ptr::null_mut(), 0);
        b.Lock(&mut p, None, Some(&mut n))?;
        let px = std::slice::from_raw_parts(p, n as usize);
        spots = [(1, 1), (3, 1), (1, 3), (3, 3)].iter().map(|(x, y)| {
            let i = (h * y / 4 * w + w * x / 4) * 4;
            format!("{:02X}{:02X}{:02X} ", px[i + 2], px[i + 1], px[i])
        }).collect();
        b.Unlock()?;
    }
    println!("video {w}x{h}, {count} kare, ilk {} ms, son {} ms, en uzun ara {} ms, renkler {spots}", first / 10_000, end / 10_000, gap / 10_000);
    let t = voice(&MFAudioFormat_PCM, RATE as u32 * 4)?;
    if r.SetCurrentMediaType(aud, None, &t).is_err() {
        println!("ses yok");
        return Ok(());
    }
    let (mut n, mut top, mut first, mut end, mut loud) = (0usize, 0i32, -1, 0, Vec::new());
    loop {
        let (mut flags, mut at, mut s) = (0, 0, None);
        r.ReadSample(aud, 0, None, Some(&mut flags), Some(&mut at), Some(&mut s))?;
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            break;
        }
        let Some(s) = s else { continue };
        if first < 0 {
            first = at;
        }
        end = at + s.GetSampleDuration().unwrap_or(0);
        let b = s.ConvertToContiguousBuffer()?;
        let (mut p, mut len) = (std::ptr::null_mut(), 0);
        b.Lock(&mut p, None, Some(&mut len))?;
        let v = std::slice::from_raw_parts(p as *const i16, len as usize / 2);
        let peak = v.iter().map(|x| (*x as i32).abs()).max().unwrap_or(0);
        if peak > 1000 && loud.last().is_none_or(|l: &i64| at / 10_000 - l > 300) {
            loud.push(at / 10_000);
        }
        (n, top) = (n + v.len() / 2, top.max(peak));
        b.Unlock()?;
    }
    println!("ses {n} ornek, ilk {} ms, son {} ms, en yuksek {top}, sesin geldigi anlar {loud:?}", first / 10_000, end / 10_000);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boyut_sinirlari() {
        assert_eq!(fit(1920, 1080), (1920, 1080));
        assert_eq!(fit(1367, 769), (1366, 768));
        assert_eq!(fit(5120, 1440), (3840, 1080));
        assert_eq!(fit(2160, 3840), (1214, 2160));
        assert_eq!(bits(1920, 1080, 60), 8_709_120);
        assert_eq!((bits(200, 200, 30), bits(3840, 2160, 60)), (2_000_000, 34_836_480));
        let r = |a, b, c, d| RECT { left: a, top: b, right: c, bottom: d };
        assert_eq!(crop(1900, 1070, 11, 9, 1920, 1080), r(1760, 952, 1920, 1080));
        assert_eq!(crop(-5, 10, 301, 201, 1920, 1080), r(0, 10, 300, 210));
        assert_eq!(place(1280, 1024, 1920, 1080), r(285, 0, 1635, 1080));
    }

    #[test]
    fn sesler_yerine_oturur() {
        let mut m = Mix::default();
        m.add(2, &[[0.5, 0.5]; 2]);
        m.add(3, &[[0.75, -0.5]; 2]);
        assert_eq!(m.take(4), [0, 0, 0, 0, 16383, 16383, 32767, 0]);
        // Geç kalan bölüm atılır, kalanı yerine yazılır; hiç gelmeyen yer sessizdir.
        m.add(2, &[[0.25, 0.0]; 4]);
        assert_eq!(m.take(7), [32767, -16383, 8191, 0, 0, 0]);
        m.add(0, &[[1.0, 1.0]; 3]);
        assert_eq!(m.take(8), [0, 0]);
        assert_eq!(m.take(5), []);
    }

    #[test]
    fn ses_saati_titremez() {
        assert_eq!(follow(None, 500), 500);
        assert_eq!(follow(Some(480), 500), 480);
        assert_eq!(follow(Some(480), 90_000), 90_000);
    }
}
