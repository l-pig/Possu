//! Streaming H.264 Baseline in MP4. One pending compressed sample supplies
//! accurate durations even when capture misses a frame or pauses.
use crate::video::VideoSink;
use mp4::{AvcConfig, Mp4Config, Mp4Reader, Mp4Sample, Mp4Writer, TrackConfig};
use rusty_h264::{Decoder, Encoder, EncoderConfig, YuvFrame};
use std::{
    cell::RefCell,
    fs::File,
    io::{self, BufReader, BufWriter, Read, Seek, Write},
    path::Path,
    sync::mpsc::{self, Receiver, SyncSender},
    thread::{self, JoinHandle},
    time::Duration,
};
const HZ: u32 = 90_000;
pub const FPS: u32 = 30;
const FRAME: u32 = HZ / FPS;
const MAX_PIXELS: usize = 4096 * 2160;
fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}
fn valid(w: usize, h: usize) -> bool {
    (16..=8192).contains(&w) && (16..=8192).contains(&h) && (w | h) & 1 == 0 && w * h <= MAX_PIXELS
}
// BT.601 limited-range 4:2:0. Average chroma over each complete 2x2 block.
fn convert(frame: &mut YuvFrame, pixels: &[u32]) {
    let w = frame.width;
    convert_rows(w, pixels, &mut frame.y, &mut frame.u, &mut frame.v);
}
fn convert_rows(w: usize, pixels: &[u32], y: &mut [u8], u: &mut [u8], v: &mut [u8]) {
    // Separate luma and chroma loops so LLVM can vectorize contiguous rows.
    for (dst, &pixel) in y.iter_mut().zip(pixels) {
        let [b, g, r, _] = pixel.to_le_bytes();
        *dst = (((66 * r as u32 + 129 * g as u32 + 25 * b as u32 + 128) >> 8) + 16) as u8;
    }
    for ((pair, u), v) in pixels
        .chunks_exact(w * 2)
        .zip(u.chunks_exact_mut(w / 2))
        .zip(v.chunks_exact_mut(w / 2))
    {
        let (top, bottom) = pair.split_at(w);
        for i in 0..w / 2 {
            let block = [top[2 * i], top[2 * i + 1], bottom[2 * i], bottom[2 * i + 1]];
            // Accumulate red and blue in separate 16-bit lanes without carries.
            let rb = block.map(|p| p & 0xff00ff).into_iter().sum::<u32>();
            let sg = block
                .map(|p| ((p >> 8) & 255) as i32)
                .into_iter()
                .sum::<i32>();
            let sr = (rb >> 16) as i32;
            let sb = (rb & 0xffff) as i32;
            u[i] = (((-38 * sr - 74 * sg + 112 * sb + 512) >> 10) + 128) as u8;
            v[i] = (((112 * sr - 94 * sg - 18 * sb + 512) >> 10) + 128) as u8;
        }
    }
}
fn rgb(frame: &YuvFrame, pixels: &mut [u32]) {
    let w = frame.width;
    for (y, row) in pixels.chunks_exact_mut(w).enumerate() {
        for (x, p) in row.iter_mut().enumerate() {
            let k = y / 2 * (w / 2) + x / 2;
            let l = 298 * (frame.y[y * w + x] as i32 - 16) + 128;
            let u = frame.u[k] as i32 - 128;
            let v = frame.v[k] as i32 - 128;
            let channel = |v: i32| ((l + v) >> 8).clamp(0, 255) as u32;
            *p = (channel(409 * v) << 16) | (channel(-100 * u - 208 * v) << 8) | channel(516 * u);
        }
    }
}
pub struct Writer(RefCell<(Stream, YuvFrame)>);
struct Stream {
    encoder: Encoder,
    mux: Mp4Writer<BufWriter<File>>,
    pending: Option<Mp4Sample>,
}
impl Writer {
    pub fn open(path: &Path, w: usize, h: usize) -> io::Result<Self> {
        if !valid(w, h) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "录屏宽高须为 16 到 8192 的偶数，总像素不能超过 4096 × 2160",
            ));
        }
        let mut cfg = EncoderConfig::baseline(w, h);
        cfg.gop_size = 30;
        cfg.qp = 22;
        cfg.framerate = FPS as f32;
        let encoder = Encoder::new(cfg).map_err(|_| invalid())?;
        let cfg = Mp4Config {
            major_brand: "isom".parse().unwrap(),
            minor_version: 512,
            compatible_brands: ["isom", "iso2", "avc1", "mp41", "pssu"]
                .map(|b| b.parse().unwrap())
                .into(),
            timescale: HZ,
        };
        let mux = Mp4Writer::write_start(BufWriter::new(File::create(path)?), &cfg)
            .map_err(io::Error::other)?;
        Ok(Self(RefCell::new((
            Stream {
                encoder,
                mux,
                pending: None,
            },
            YuvFrame::black(w, h),
        ))))
    }
    pub fn finish(self) -> io::Result<()> {
        self.0.into_inner().0.finish()
    }
}
impl Stream {
    fn finish(mut self) -> io::Result<()> {
        let last = self.pending.take().ok_or_else(invalid)?;
        self.mux.write_sample(1, &last).map_err(io::Error::other)?;
        self.mux.write_end().map_err(io::Error::other)?;
        self.mux.into_writer().flush()
    }
}
impl VideoSink for Writer {
    type Error = io::Error;
    fn write(&self, pixels: &[u32], at: Duration) -> io::Result<()> {
        let (stream, frame) = &mut *self.0.borrow_mut();
        if pixels.len() != frame.width * frame.height {
            return Err(invalid());
        }
        convert(frame, pixels);
        stream.encode(frame, at)
    }
}
impl Stream {
    fn encode(&mut self, frame: &YuvFrame, at: Duration) -> io::Result<()> {
        let Stream {
            encoder,
            mux,
            pending,
        } = self;
        let raw = encoder.try_encode(frame).map_err(|_| invalid())?;
        let mut bytes = Vec::with_capacity(raw.len());
        let mut sync = false;
        let (mut sps, mut pps) = (None, None);
        for nal in rusty_h264_common::nal::split_annex_b(&raw) {
            match nal.first().ok_or_else(invalid)? & 31 {
                7 => {
                    sps = Some(nal);
                    continue;
                }
                8 => {
                    pps = Some(nal);
                    continue;
                }
                5 => sync = true,
                _ => {}
            }
            bytes.extend_from_slice(&(nal.len() as u32).to_be_bytes());
            bytes.extend_from_slice(nal);
        }
        if bytes.is_empty() {
            return Err(invalid());
        }
        let mut time = ((at.as_nanos() * HZ as u128 + 500_000_000) / 1_000_000_000) as u64;
        if let Some(mut prev) = pending.take() {
            time = time.max(prev.start_time + 1);
            prev.duration = (time - prev.start_time).try_into().map_err(|_| invalid())?;
            mux.write_sample(1, &prev).map_err(io::Error::other)?;
        } else {
            let mut track = TrackConfig::from(AvcConfig {
                width: frame.width as u16,
                height: frame.height as u16,
                seq_param_set: sps.ok_or_else(invalid)?.to_vec(),
                pic_param_set: pps.ok_or_else(invalid)?.to_vec(),
            });
            track.timescale = HZ;
            mux.add_track(&track).map_err(io::Error::other)?;
            time = 0;
        }
        *pending = Some(Mp4Sample {
            start_time: time,
            duration: FRAME,
            rendering_offset: 0,
            is_sync: sync,
            bytes: bytes.into(),
        });
        Ok(())
    }
}

/// Two reusable YUV buffers bound memory and apply backpressure when encoding
/// falls behind capture. Only the worker touches the encoder and MP4 file.
pub struct LiveWriter {
    len: usize,
    lanes: usize,
    ready: Option<SyncSender<(YuvFrame, Duration)>>,
    free: Receiver<YuvFrame>,
    worker: RefCell<Option<JoinHandle<io::Result<()>>>>,
}
impl LiveWriter {
    pub fn open(path: &Path, w: usize, h: usize) -> io::Result<Self> {
        let (mut stream, frame) = Writer::open(path, w, h)?.0.into_inner();
        let (ready, frames) = mpsc::sync_channel::<(YuvFrame, Duration)>(2);
        let (recycle, free) = mpsc::sync_channel(2);
        recycle.send(frame).map_err(|_| invalid())?;
        recycle.send(YuvFrame::black(w, h)).map_err(|_| invalid())?;
        let worker = thread::Builder::new()
            .name("possu-h264".into())
            .spawn(move || {
                for (frame, at) in frames {
                    stream.encode(&frame, at)?;
                    recycle.send(frame).map_err(|_| invalid())?;
                }
                stream.finish()
            })?;
        Ok(Self {
            len: w * h,
            lanes: thread::available_parallelism()
                .map_or(1, usize::from)
                .saturating_sub(1)
                .clamp(1, 4)
                .min((w * h / 1_500_000).max(1)),
            ready: Some(ready),
            free,
            worker: RefCell::new(Some(worker)),
        })
    }
    fn join(&self) -> io::Result<()> {
        let worker = self.worker.take().ok_or_else(invalid)?;
        worker
            .join()
            .map_err(|_| io::Error::other("录屏编码线程异常退出"))?
    }
    fn failure(&self) -> io::Error {
        self.join().err().unwrap_or_else(invalid)
    }
    pub fn finish(mut self) -> io::Result<()> {
        self.ready.take();
        self.join()
    }
}
impl Drop for LiveWriter {
    fn drop(&mut self) {
        // Close the temporary file before the recording directory is removed.
        self.ready.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
impl VideoSink for LiveWriter {
    type Error = io::Error;
    fn write(&self, pixels: &[u32], at: Duration) -> io::Result<()> {
        if pixels.len() != self.len {
            return Err(invalid());
        }
        let mut frame = self.free.recv().map_err(|_| self.failure())?;
        if self.lanes == 1 {
            convert(&mut frame, pixels);
        } else {
            let w = frame.width;
            let block = (frame.height / 2).div_ceil(self.lanes) * 2 * w;
            // Split only between pairs of rows so chroma samples stay intact.
            let result = thread::scope(|scope| -> io::Result<()> {
                let mut bands = pixels
                    .chunks(block)
                    .zip(frame.y.chunks_mut(block))
                    .zip(frame.u.chunks_mut(block / 4))
                    .zip(frame.v.chunks_mut(block / 4));
                let (((p, y), u), v) = bands.next().ok_or_else(invalid)?;
                for (((p, y), u), v) in bands {
                    thread::Builder::new()
                        .spawn_scoped(scope, move || convert_rows(w, p, y, u, v))?;
                }
                convert_rows(w, p, y, u, v);
                Ok(())
            });
            if result.is_err() {
                // A helper thread could not start. Reuse the buffer on this thread.
                convert(&mut frame, pixels);
            }
        }
        self.ready
            .as_ref()
            .ok_or_else(invalid)?
            .send((frame, at))
            .map_err(|_| self.failure())
    }
}

pub struct Reader {
    file: Mp4Reader<BufReader<File>>,
    decoder: Decoder,
    header: Vec<u8>,
    next: u32,
    keys: Vec<(i64, u32)>,
    count: u32,
    hz: u32,
    pub size: (usize, usize),
    pub duration: i64,
}
fn ticks(n: u64, hz: u32) -> i64 {
    (u128::from(n) * 10_000_000 / u128::from(hz)) as i64
}
impl Reader {
    /// Accept the current writer and the previous Windows MP4 sink.
    pub fn open(path: &Path) -> io::Result<Self> {
        let mut file = File::open(path)?;
        let len = file.metadata()?.len();
        let mut header = [0; 36];
        file.read_exact(&mut header)?;
        let current = &header[4..12] == b"ftypisom" && &header[32..] == b"pssu";
        let legacy = &header[4..12] == b"ftypmp42" && &header[16..24] == b"mp41isom";
        if !current && !legacy {
            return Err(invalid());
        }
        file.rewind()?;
        let file = Mp4Reader::read_header(BufReader::new(file), len).map_err(io::Error::other)?;
        let tr = file.tracks().get(&1).ok_or_else(invalid)?;
        let size = (tr.width() as usize, tr.height() as usize);
        if !tr.trafs.is_empty() {
            return Err(invalid());
        }
        let count = tr.sample_count();
        let hz = tr.timescale();
        let table = &tr.trak.mdia.minf.stbl;
        let avc = table.stsd.avc1.as_ref().ok_or_else(invalid)?;
        // Both writers use four-byte NAL lengths and display frames in decode order.
        if avc.avcc.length_size_minus_one != 3 || table.ctts.is_some() {
            return Err(invalid());
        }
        if !valid(size.0, size.1)
            || !(1..=10_000_000).contains(&hz)
            || count == 0
            || count > 10_000_000
        {
            return Err(invalid());
        }
        let mut header = Vec::new();
        for set in [tr.sequence_parameter_set(), tr.picture_parameter_set()] {
            header.extend_from_slice(&[0, 0, 0, 1]);
            header.extend_from_slice(set.map_err(io::Error::other)?);
        }
        let mut keys = Vec::new();
        let mut time = 0u64;
        let mut id = 1;
        for run in &table.stts.entries {
            if run.sample_delta == 0 || run.sample_count > count + 1 - id {
                return Err(invalid());
            }
            for _ in 0..run.sample_count {
                if table
                    .stss
                    .as_ref()
                    .is_none_or(|ss| ss.entries.binary_search(&id).is_ok())
                {
                    keys.push((ticks(time, hz), id));
                }
                time += u64::from(run.sample_delta);
                if time > u64::from(hz) * 86400 * 30 {
                    return Err(invalid());
                }
                id += 1;
            }
        }
        if id != count + 1 || keys.first() != Some(&(0, 1)) {
            return Err(invalid());
        }
        Ok(Self {
            file,
            decoder: Decoder::new(),
            header,
            next: 1,
            keys,
            count,
            hz,
            size,
            duration: ticks(time, hz),
        })
    }
    pub fn read(&mut self, out: &mut [u32]) -> io::Result<Option<i64>> {
        if self.next > self.count {
            return Ok(None);
        }
        if out.len() != self.size.0 * self.size.1 {
            return Err(invalid());
        }
        let sample = self
            .file
            .read_sample(1, self.next)
            .map_err(io::Error::other)?
            .ok_or_else(invalid)?;
        let mut bytes = &sample.bytes[..];
        let mut packet = Vec::new();
        if sample.is_sync {
            packet.extend_from_slice(&self.header);
        }
        while !bytes.is_empty() {
            let n = u32::from_be_bytes(*bytes.first_chunk().ok_or_else(invalid)?) as usize;
            let (nal, rest) = bytes[4..].split_at_checked(n).ok_or_else(invalid)?;
            packet.extend_from_slice(&[0, 0, 0, 1]);
            packet.extend_from_slice(nal);
            bytes = rest;
        }
        let frame = self
            .decoder
            .decode(&packet)
            .map_err(|_| invalid())?
            .ok_or_else(invalid)?;
        if (frame.width, frame.height) != self.size {
            return Err(invalid());
        }
        rgb(&frame, out);
        self.next += 1;
        Ok(Some(ticks(sample.start_time, self.hz)))
    }
    pub fn seek(&mut self, out: &mut [u32], at: i64) -> io::Result<i64> {
        let i = self
            .keys
            .partition_point(|(t, _)| *t <= at)
            .saturating_sub(1);
        self.next = self.keys[i].1;
        self.decoder = Decoder::new();
        loop {
            let t = self.read(out)?.ok_or_else(invalid)?;
            if t >= at || self.next > self.count {
                return Ok(t);
            }
        }
    }
}
#[test]
fn reject_invalid_recording_metadata() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("invalid.mp4");
    let src = include_bytes!("../tests/fixtures/legacy.mp4");
    for (tag, offset, value) in [
        (b"mdhd", 16, 0u32),
        (b"stts", 16, 0),
        (b"stts", 12, 91),
        (b"avc1", 28, (8192 << 16) | 8192),
    ] {
        let mut data = src.to_vec();
        let i = data.windows(4).position(|w| w == tag).unwrap() + offset;
        data[i..i + 4].copy_from_slice(&value.to_be_bytes());
        std::fs::write(&path, data)?;
        assert!(Reader::open(&path).is_err(), "{tag:?} at {offset}");
    }
    Ok(())
}

#[test]
fn legacy_windows_recording() -> io::Result<()> {
    // Synthetic 30 kHz track from the previous Windows encoder, 30 frames per color.
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("legacy.mp4");
    std::fs::write(&path, include_bytes!("../tests/fixtures/legacy.mp4"))?;
    let mut v = Reader::open(&path)?;
    assert_eq!(v.size, (320, 180));
    assert_eq!(v.duration, 30_000_000);
    let mut out = vec![0; 320 * 180];
    for n in 0..90 {
        assert_eq!(v.read(&mut out)?, Some(n * 10_000_000 / 30));
        assert!(out[32] & 255 > 220);
        assert!((out[240] >> (16 - 8 * (n / 30))) & 255 > 220);
    }
    assert_eq!(v.read(&mut out)?, None);
    assert_eq!(v.seek(&mut out, 15_000_000)?, 15_000_000);
    assert!(out[240] & 0xff00 > 0xe000);
    Ok(())
}

#[test]
fn sample_timing_colors_and_seek() -> io::Result<()> {
    let d = tempfile::tempdir()?;
    let file = d.path().join("视频.mp4");
    let w = Writer::open(&file, 320, 180)?;
    for i in 0..42 {
        w.write(
            &vec![if i < 20 { 0xff0000 } else { 0x00ff00 }; 320 * 180],
            Duration::from_millis(i * 40),
        )?;
    }
    w.finish()?;
    let mut v = Reader::open(&file)?;
    let mut out = vec![0; 320 * 180];
    assert_eq!(v.read(&mut out)?, Some(0));
    assert!(out[0] >> 16 > 230 && out[0] & 255 < 20);
    assert_eq!(v.seek(&mut out, 14_000_000)?, 14_000_000);
    assert!(out[0] >> 8 & 255 > 230);
    assert_eq!(v.seek(&mut out, 0)?, 0);
    assert!(out[0] >> 16 > 230);
    Ok(())
}

#[test]
fn conversion_matches_bt601() {
    fn reference(frame: &mut YuvFrame, pixels: &[u32]) {
        let w = frame.width;
        for y in (0..frame.height).step_by(2) {
            for x in (0..w).step_by(2) {
                let i = y * w + x;
                let (mut sr, mut sg, mut sb) = (0, 0, 0);
                for j in [i, i + 1, i + w, i + w + 1] {
                    let [b, g, r, _] = pixels[j].to_le_bytes();
                    let (r, g, b) = (r as i32, g as i32, b as i32);
                    frame.y[j] = (((66 * r + 129 * g + 25 * b + 128) >> 8) + 16) as u8;
                    sr += r;
                    sg += g;
                    sb += b;
                }
                let k = y / 2 * (w / 2) + x / 2;
                frame.u[k] = (((-38 * sr - 74 * sg + 112 * sb + 512) >> 10) + 128) as u8;
                frame.v[k] = (((112 * sr - 94 * sg - 18 * sb + 512) >> 10) + 128) as u8;
            }
        }
    }

    let mut frame = YuvFrame::black(70, 34);
    let mut expected = YuvFrame::black(70, 34);
    let pixels: Vec<_> = (0..70 * 34u32)
        .map(|i| i.wrapping_mul(0x9e3779b9))
        .collect();
    reference(&mut expected, &pixels);
    convert(&mut frame, &pixels);
    assert_eq!(frame.y, expected.y);
    assert_eq!(frame.u, expected.u);
    assert_eq!(frame.v, expected.v);
}

#[test]
fn live_writer_preserves_frames_and_timing() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("live.mp4");
    let reference = dir.path().join("serial.mp4");
    let serial = Writer::open(&reference, 70, 34)?;
    let mut live = LiveWriter::open(&path, 70, 34)?;
    live.lanes = 4; // also exercise a short final band
    for _ in 0..3 {
        assert!(live.write(&[], Duration::ZERO).is_err());
    }
    let mut pixels = vec![0u32; 70 * 34];
    for n in 0..37 {
        for (i, p) in pixels.iter_mut().enumerate() {
            *p = (i as u32 + n).wrapping_mul(0x9e3779b9);
        }
        let at = Duration::from_millis(u64::from(n) * 34 + if n >= 12 { 80 } else { 0 });
        serial.write(&pixels, at)?;
        live.write(&pixels, at)?;
    }
    live.finish()?;
    serial.finish()?;
    assert_eq!(std::fs::read(path)?, std::fs::read(reference)?);
    Ok(())
}

#[test]
fn cancelled_live_writer_releases_file() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("cancel.mp4");
    let live = LiveWriter::open(&path, 32, 32)?;
    live.write(&[0; 1024], Duration::ZERO)?;
    drop(live);
    std::fs::remove_file(&path)?;
    assert!(LiveWriter::open(&path, 32, 32)?.finish().is_err());
    Ok(())
}

#[test]
#[ignore = "release-mode software recording throughput"]
fn throughput() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    for (w, h) in [
        (640, 360),
        (1280, 720),
        (1920, 1080),
        (2560, 1440),
        (3840, 2160),
    ] {
        let file = dir.path().join("moving.mp4");
        let enc = LiveWriter::open(&file, w, h)?;
        let mut frame = vec![0; w * h];
        let count = if w == 3840 { 90 } else { 20 };
        let start = std::time::Instant::now();
        for n in 0..count {
            for (i, p) in frame.iter_mut().enumerate() {
                *p = if ((i / w + n * 8) / 20) % 2 == 0 {
                    0xffffff
                } else {
                    0x18212e
                };
            }
            enc.write(&frame, Duration::from_secs(n as u64) / 30)?;
        }
        enc.finish()?;
        eprintln!(
            "{w}x{h}: {:.1} fps",
            count as f64 / start.elapsed().as_secs_f64()
        );
        let mut reader = Reader::open(&file)?;
        assert_eq!(reader.size, (w, h));
        assert_eq!(reader.count, count as u32);
        assert_eq!(reader.seek(&mut frame, 1_000_000)?, 1_000_000);
        assert!(frame[0] & 255 < 100);
    }
    Ok(())
}
