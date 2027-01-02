//! FFmpeg backend. Codec objects and the scaler stay on the producer thread.
use super::*;
use av::{codec, ffi, format, frame, media::Type, software};
use ffmpeg_next as av;
use std::ffi::{c_void, CString};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

fn error(e: av::Error) -> String {
    e.to_string()
}

pub struct Input {
    // Drop the input before releasing the callback's backing allocation.
    ctx: format::context::Input,
    cancel: Arc<AtomicBool>,
    start: i64,
    audio: usize,
    video: usize,
}

unsafe extern "C" fn interrupted(data: *mut c_void) -> i32 {
    // SAFETY: open() holds the Arc throughout opening and then moves it into Input.
    unsafe { &*data.cast::<AtomicBool>() }.load(Ordering::Relaxed) as i32
}

fn input(url: &str, cancel: &Arc<AtomicBool>) -> Result<format::context::Input> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err("Expected HTTP(S) URL".into());
    }
    let url = CString::new(url).map_err(|_| "Invalid URL")?;
    let mut options = av::Dictionary::new();
    options.set("protocol_whitelist", "http,https,tcp,tls,crypto");
    options.set("rw_timeout", "8000000");
    options.set("tls_verify", "1");
    // ffmpeg-next exposes options and interrupt separately. Install both before open.
    unsafe {
        let mut ctx = ffi::avformat_alloc_context();
        if ctx.is_null() {
            return Err("Cannot allocate input".into());
        }
        (*ctx).interrupt_callback = ffi::AVIOInterruptCB {
            callback: Some(interrupted),
            opaque: Arc::as_ptr(cancel).cast_mut().cast(),
        };
        let mut dict = options.disown();
        let code =
            ffi::avformat_open_input(&mut ctx, url.as_ptr(), std::ptr::null_mut(), &mut dict);
        ffi::av_dict_free(&mut dict);
        if code < 0 {
            return Err(error(code.into()));
        }
        let input = format::context::Input::wrap(ctx);
        let code = ffi::avformat_find_stream_info(ctx, std::ptr::null_mut());
        if code < 0 {
            return Err(error(code.into()));
        }
        Ok(input)
    }
}

impl Demux for Input {
    type Data = av::Packet;
    fn duration(&self) -> f64 {
        self.ctx.duration().max(0) as f64 / 1e6
    }
    fn seek(&mut self, seconds: f64) -> Result<()> {
        let target = self.start.saturating_add((seconds * 1e6) as i64);
        self.ctx.seek(target, ..target).map_err(error)
    }
    fn read(&mut self) -> Result<Option<Packet<Self::Data>>> {
        while !self.cancel.load(Ordering::Relaxed) {
            let mut p = av::Packet::empty();
            match p.read(&mut self.ctx) {
                Ok(()) if p.stream() == self.audio => return Ok(Some(Packet::Audio(p))),
                Ok(()) if p.stream() == self.video => return Ok(Some(Packet::Video(p))),
                Ok(()) => continue,
                Err(av::Error::Eof) => return Ok(None),
                Err(e) => return Err(error(e)),
            }
        }
        Err("Stopped".into())
    }
}

macro_rules! decoder {
    ($kind:ident) => {
        impl Decoder<av::Packet> for codec::decoder::$kind {
            type Frame = frame::$kind;
            fn reset(&mut self) {
                self.flush();
            }
            fn decode(&mut self, packet: Option<&av::Packet>) -> Result<Vec<Self::Frame>> {
                match packet {
                    Some(p) => self.send_packet(p),
                    None => self.send_eof(),
                }
                .map_err(error)?;
                let mut frames = Vec::new();
                loop {
                    let mut frame = frame::$kind::empty();
                    match self.receive_frame(&mut frame) {
                        Ok(()) => frames.push(frame),
                        Err(av::Error::Eof) => break,
                        Err(av::Error::Other { errno }) if errno == av::error::EAGAIN => break,
                        Err(e) => return Err(error(e)),
                    }
                }
                Ok(frames)
            }
        }
    };
}
decoder!(Audio);
decoder!(Video);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DecodeMode {
    Auto,
    Software,
    Hardware,
}

#[cfg(windows)]
unsafe extern "C" fn choose_d3d11(
    ctx: *mut ffi::AVCodecContext,
    mut fmt: *const ffi::AVPixelFormat,
) -> ffi::AVPixelFormat {
    let formats = fmt;
    // The list is an FFmpeg-owned array terminated by AV_PIX_FMT_NONE.
    while unsafe { *fmt } != ffi::AVPixelFormat::AV_PIX_FMT_NONE {
        if unsafe { *fmt } == ffi::AVPixelFormat::AV_PIX_FMT_D3D11 {
            return unsafe { *fmt };
        }
        fmt = unsafe { fmt.add(1) };
    }
    // FFmpeg asks again without a failed format if hardware init fails.
    unsafe { ffi::avcodec_default_get_format(ctx, formats) }
}

#[cfg(windows)]
fn d3d11_decoder(params: codec::Parameters) -> Result<codec::decoder::Video> {
    let c = codec::decoder::find(params.id()).ok_or("Missing video decoder")?;
    unsafe {
        let ty = ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_D3D11VA;
        let mut i = 0;
        loop {
            let config = ffi::avcodec_get_hw_config(c.as_ptr(), i);
            if config.is_null() {
                return Err("Decoder does not support D3D11VA".into());
            }
            if (*config).device_type == ty
                && (*config).pix_fmt == ffi::AVPixelFormat::AV_PIX_FMT_D3D11
                && ((*config).methods & (ffi::AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX as i32)) != 0
            {
                break;
            }
            i += 1;
        }
        let mut d = codec::context::Context::from_parameters(params)
            .map_err(error)?
            .decoder();
        let mut device = std::ptr::null_mut();
        let code =
            ffi::av_hwdevice_ctx_create(&mut device, ty, std::ptr::null(), std::ptr::null_mut(), 0);
        if code < 0 {
            return Err(error(code.into()));
        }
        // Ownership of device reference transfers to the codec. The codec also
        // releases it on avcodec_open2 failure when the Rust wrapper is dropped.
        (*d.as_mut_ptr()).hw_device_ctx = device;
        (*d.as_mut_ptr()).get_format = Some(choose_d3d11);
        d.open_as(c).and_then(|o| o.video()).map_err(error)
    }
}

fn open_video(params: codec::Parameters, mode: DecodeMode) -> Result<codec::decoder::Video> {
    #[cfg(windows)]
    if mode != DecodeMode::Software {
        match d3d11_decoder(params.clone()) {
            Ok(v) => return Ok(v),
            Err(e) if mode == DecodeMode::Hardware => return Err(e),
            Err(_) => (),
        }
    }
    #[cfg(not(windows))]
    if mode == DecodeMode::Hardware {
        return Err("D3D11VA is Windows-only".into());
    }
    codec::context::Context::from_parameters(params)
        .map_err(error)?
        .decoder()
        .video()
        .map_err(error)
}

struct TimeBase {
    unit: f64,
    start: f64,
}
impl TimeBase {
    fn pts(&self, stamp: Option<i64>) -> Result<f64> {
        Ok(stamp.ok_or("Missing timestamp")? as f64 * self.unit - self.start)
    }
}

pub struct Stereo(TimeBase, Option<software::resampling::Context>);
impl Convert<frame::Audio> for Stereo {
    type Output = Audio;
    fn convert(&mut self, mut f: frame::Audio) -> Result<Audio> {
        let pts = self.0.pts(f.timestamp())?;
        let rate = f.rate();
        if f.channel_layout().is_empty() {
            f.set_channel_layout(av::ChannelLayout::default(i32::from(f.channels())));
        }
        if self.1.as_ref().is_none_or(|c| {
            let i = c.input();
            (i.format, i.channel_layout, i.rate) != (f.format(), f.channel_layout(), rate)
        }) {
            self.1 = Some(
                software::resampling::Context::get(
                    f.format(),
                    f.channel_layout(),
                    rate,
                    format::Sample::F32(format::sample::Type::Packed),
                    av::ChannelLayout::STEREO,
                    rate,
                )
                .map_err(error)?,
            );
        }
        let mut pcm = frame::Audio::empty();
        self.1.as_mut().unwrap().run(&f, &mut pcm).map_err(error)?;
        Ok(Audio {
            pts,
            rate,
            samples: pcm.plane::<(f32, f32)>(0).to_vec(),
        })
    }
}

struct Pixels(frame::Video);
impl AsRef<[u8]> for Pixels {
    fn as_ref(&self) -> &[u8] {
        self.0.data(0)
    }
}

pub struct Bgra(
    TimeBase,
    Option<software::scaling::Context>,
    DecodeMode,
    usize,
);
impl Bgra {
    pub fn hardware_frames(&self) -> usize {
        self.3
    }
}
impl Convert<frame::Video> for Bgra {
    type Output = Video;
    fn before(&self, f: &frame::Video, position: f64) -> bool {
        self.0
            .pts(f.timestamp())
            .is_ok_and(|pts| pts + 0.001 < position)
    }

    fn convert(&mut self, f: frame::Video) -> Result<Video> {
        let pts = self.0.pts(f.timestamp())?;
        let (width, height) = (f.width(), f.height());
        if width == 0 || height == 0 || width > 4096 || height > 2160 {
            return Err("Unsupported frame size".into());
        }
        // The current VideoSink contract takes CPU BGRA. Copy only frames
        // which will actually be presented, not discarded seek preroll.
        // This is hardware decoding with readback, not a zero-copy GPU path.
        let f = if f.format() == format::Pixel::D3D11 {
            let mut cpu = frame::Video::empty();
            unsafe {
                let code = ffi::av_hwframe_transfer_data(cpu.as_mut_ptr(), f.as_ptr(), 0);
                if code < 0 {
                    return Err(format!("D3D11 transfer: {}", error(code.into())));
                }
                let code = ffi::av_frame_copy_props(cpu.as_mut_ptr(), f.as_ptr());
                if code < 0 {
                    return Err(error(code.into()));
                }
            }
            self.3 += 1;
            cpu
        } else {
            if self.2 == DecodeMode::Hardware {
                return Err("D3D11VA fell back to software".into());
            }
            f
        };
        if self.1.as_ref().is_none_or(|c| {
            let i = c.input();
            (i.format, i.width, i.height) != (f.format(), width, height)
        }) {
            self.1 = Some(
                software::scaling::Context::get(
                    f.format(),
                    width,
                    height,
                    format::Pixel::BGRA,
                    width,
                    height,
                    software::scaling::Flags::BILINEAR,
                )
                .map_err(error)?,
            );
        }
        let mut bgra = frame::Video::empty();
        self.1.as_mut().unwrap().run(&f, &mut bgra).map_err(error)?;
        Ok(Video {
            pts,
            width,
            height,
            stride: bgra.stride(0),
            pixels: Box::new(Pixels(bgra)),
        })
    }
}

pub type Reader = Pipeline<Input, codec::decoder::Audio, codec::decoder::Video, Stereo, Bgra>;

fn decode_mode(value: Option<&str>) -> DecodeMode {
    match value {
        Some("d3d11va") => DecodeMode::Hardware,
        Some("auto") => DecodeMode::Auto,
        _ => DecodeMode::Software,
    }
}

/// Keep software decoding as the default until a true GPU-to-GPU presentation
/// path eliminates readback. The 1080p synthetic release comparison measured
/// higher process CPU time and private commit with D3D11VA + CPU BGRA readback.
/// Set MOVEX_HWDEC=auto for opportunistic D3D11VA or d3d11va to require it.
pub fn open(url: &str, cancel: Arc<AtomicBool>) -> Result<Reader> {
    let mode = decode_mode(std::env::var("MOVEX_HWDEC").ok().as_deref());
    open_with_decode_mode(url, cancel, mode)
}

#[cfg(test)]
mod tests {
    use super::{decode_mode, DecodeMode};

    #[test]
    fn hardware_decode_requires_opt_in() {
        assert_eq!(decode_mode(None), DecodeMode::Software);
        assert_eq!(decode_mode(Some("software")), DecodeMode::Software);
        assert_eq!(decode_mode(Some("cpu")), DecodeMode::Software);
        assert_eq!(decode_mode(Some("unknown")), DecodeMode::Software);
        assert_eq!(decode_mode(Some("auto")), DecodeMode::Auto);
        assert_eq!(decode_mode(Some("d3d11va")), DecodeMode::Hardware);
    }
}

pub fn open_with_decode_mode(
    url: &str,
    cancel: Arc<AtomicBool>,
    mode: DecodeMode,
) -> Result<Reader> {
    av::init().map_err(error)?;
    let ctx = input(url, &cancel)?;
    // AVFormatContext owns the start timestamp for the common A/V timeline.
    let start = unsafe { (*ctx.as_ptr()).start_time };
    let start = if start == ffi::AV_NOPTS_VALUE {
        0
    } else {
        start
    };
    let track = |kind| {
        let stream = ctx.streams().best(kind).ok_or("Missing track")?;
        let params = stream.parameters().clone();
        Ok::<_, String>((
            stream.index(),
            TimeBase {
                unit: stream.time_base().into(),
                start: start as f64 / 1e6,
            },
            params,
        ))
    };
    let (a, at, audio) = track(Type::Audio)?;
    let (v, vt, video) = track(Type::Video)?;
    let audio = codec::context::Context::from_parameters(audio)
        .map_err(error)?
        .decoder()
        .audio()
        .map_err(error)?;
    let video = open_video(video, mode)?;
    Ok(Pipeline {
        demux: Input {
            ctx,
            cancel,
            start,
            audio: a,
            video: v,
        },
        audio,
        video,
        resample: Stereo(at, None),
        scale: Bgra(vt, None, mode, 0),
    })
}

/// Opt in at the application level. libav's default logger prints signed segment URLs.
pub fn silence_library_logs() {
    av::log::set_level(av::log::Level::Quiet);
}
