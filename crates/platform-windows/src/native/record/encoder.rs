//! Streaming H.264 encoder. No frames are retained by the editor.
use super::Surface;
use std::{path::Path, time::Duration};
use windows::{
    Win32::{Media::MediaFoundation::*, System::Com::*},
    core::{HSTRING, Result},
};

pub const FPS: u32 = 30;
const SECOND: i64 = 10_000_000;

pub(super) struct Runtime;
impl Runtime {
    pub(super) unsafe fn start() -> Result<Self> {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        if let Err(err) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
            CoUninitialize();
            return Err(err);
        }
        Ok(Self)
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

pub struct Encoder {
    writer: IMFSinkWriter,
    stream: u32,
    size: (i32, i32),
    // Must outlive the writer.
    _runtime: Runtime,
}

fn ratio(a: u32, b: u32) -> u64 {
    ((a as u64) << 32) | b as u64
}

impl Encoder {
    pub unsafe fn open(path: &Path, w: i32, h: i32) -> Result<Self> {
        let runtime = Runtime::start()?;
        let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path), None, None)?;
        let output = MFCreateMediaType()?;
        let input = MFCreateMediaType()?;
        for media in [&output, &input] {
            media.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            media.SetUINT64(&MF_MT_FRAME_SIZE, ratio(w as u32, h as u32))?;
            media.SetUINT64(&MF_MT_FRAME_RATE, ratio(FPS, 1))?;
            media.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, ratio(1, 1))?;
            media.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        }
        output.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
        output.SetUINT32(
            &MF_MT_AVG_BITRATE,
            (w * h * 5).clamp(800_000, 40_000_000) as u32,
        )?;
        let stream = writer.AddStream(&output)?;
        input.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        input.SetUINT32(&MF_MT_DEFAULT_STRIDE, (w * 4) as u32)?;
        writer.SetInputMediaType(stream, &input, None)?;
        writer.BeginWriting()?;
        Ok(Self {
            writer,
            stream,
            size: (w, h),
            _runtime: runtime,
        })
    }

    pub unsafe fn write(&self, frame: &mut Surface, at: Duration) -> Result<()> {
        assert_eq!((frame.w, frame.h), self.size);
        let pixels = frame.pixels();
        let len = std::mem::size_of_val(pixels) as u32;
        let buffer = MFCreateMemoryBuffer(len)?;
        let mut ptr = std::ptr::null_mut();
        buffer.Lock(&mut ptr, None, None)?;
        std::ptr::copy_nonoverlapping(pixels.as_ptr().cast::<u8>(), ptr, len as usize);
        buffer.Unlock()?;
        buffer.SetCurrentLength(len)?;
        let sample = MFCreateSample()?;
        sample.AddBuffer(&buffer)?;
        sample.SetSampleTime((at.as_nanos() / 100) as i64)?;
        sample.SetSampleDuration(SECOND / FPS as i64)?;
        self.writer.WriteSample(self.stream, &sample)
    }

    pub unsafe fn finish(self) -> Result<()> {
        self.writer.Finalize()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires Windows Media Foundation codecs"]
    fn round_trip_mp4() -> Result<()> {
        unsafe {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("录屏.mp4");
            let mut frame = Surface::new(320, 180).unwrap();
            let encoder = Encoder::open(&path, 320, 180)?;
            for n in 0..30 {
                frame.pixels()[..320 * 90].fill(if n < 15 { 0xffffff } else { 0x888888 });
                encoder.write(&mut frame, Duration::from_secs(n) / FPS)?;
            }
            encoder.finish()?;
            let _runtime = Runtime::start()?;
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path.as_path()), None)?;
            let video = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
            let native = reader.GetNativeMediaType(video, 0)?;
            assert_eq!(native.GetGUID(&MF_MT_SUBTYPE)?, MFVideoFormat_H264);
            assert_eq!(native.GetUINT64(&MF_MT_FRAME_SIZE)?, ratio(320, 180));
            let ty = MFCreateMediaType()?;
            ty.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            ty.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
            reader.SetCurrentMediaType(video, None, &ty)?;
            let mut count = 0;
            for _ in 0..50 {
                let mut sample = None;
                let mut flags = 0;
                reader.ReadSample(video, 0, None, Some(&mut flags), None, Some(&mut sample))?;
                if let Some(sample) = sample {
                    let data = sample.ConvertToContiguousBuffer()?;
                    let mut ptr = std::ptr::null_mut();
                    let mut len = 0;
                    data.Lock(&mut ptr, None, Some(&mut len))?;
                    let pixels = std::slice::from_raw_parts(ptr, len as usize);
                    let levels = (pixels[160], pixels[320 * 160 + 160]);
                    data.Unlock()?;
                    assert!(
                        levels.1 < 40
                            && if count < 15 {
                                levels.0 > 200
                            } else {
                                (90..170).contains(&levels.0)
                            },
                        "frame {count} {levels:?}"
                    );
                    assert!((sample.GetSampleTime()? - count * SECOND / 30).abs() < 10000);
                    count += 1;
                }
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    break;
                }
            }
            assert_eq!(count, 30);
            Ok(())
        }
    }
}
