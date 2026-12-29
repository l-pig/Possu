use super::{
    Surface,
    encoder::{Encoder, Runtime},
};
use std::{path::Path, time::Duration};
use windows::{
    Win32::{Media::MediaFoundation::*, System::Com::StructuredStorage::PROPVARIANT},
    core::{Error, GUID, HSTRING, Interface, Result},
};

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
pub(super) const TICKS: i64 = 10_000_000;

pub(super) struct Video {
    reader: IMFSourceReader,
    pub frame: Surface,
    pub duration: i64,
    pub at: i64,
    stride: i32,
    _runtime: Runtime,
}

impl Video {
    pub unsafe fn open(path: &Path) -> Result<Self> {
        let runtime = Runtime::start()?;
        let mut options = None;
        MFCreateAttributes(&mut options, 1)?;
        let options = options.ok_or_else(Error::empty)?;
        options.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), &options)?;
        let duration = u64::try_from(
            &reader
                .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)?,
        )? as i64;
        let ty = MFCreateMediaType()?;
        ty.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        ty.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        reader.SetCurrentMediaType(VIDEO, None, &ty)?;
        let media = reader.GetCurrentMediaType(VIDEO)?;
        let size = media.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let (w, h) = ((size >> 32) as i32, size as i32);
        let frame = Surface::new(w, h).ok_or_else(Error::empty)?;
        let stride = media
            .GetUINT32(&MF_MT_DEFAULT_STRIDE)
            .map(|v| v as i32)
            .unwrap_or(-w * 4);
        let mut video = Self {
            reader,
            frame,
            duration,
            at: 0,
            stride,
            _runtime: runtime,
        };
        if duration <= 0 || !video.next()? {
            return Err(Error::empty());
        }
        Ok(video)
    }

    pub unsafe fn next(&mut self) -> Result<bool> {
        loop {
            let mut sample = None;
            let mut flags = 0;
            let mut time = 0;
            self.reader.ReadSample(
                VIDEO,
                0,
                None,
                Some(&mut flags),
                Some(&mut time),
                Some(&mut sample),
            )?;
            if let Some(sample) = sample {
                let data = sample.ConvertToContiguousBuffer()?;
                // The decoder may pad RGB rows to a hardware alignment that
                // differs from the nominal media type, including negative pitch.
                let (mut first, mut base, mut len, mut pitch) =
                    (std::ptr::null_mut(), std::ptr::null_mut(), 0, self.stride);
                let (w, h) = (self.frame.w as usize, self.frame.h as usize);
                let rows = data.cast::<IMF2DBuffer2>().ok();
                if let Some(rows) = &rows {
                    rows.Lock2DSize(
                        MF2DBuffer_LockFlags_Read,
                        &mut first,
                        &mut pitch,
                        &mut base,
                        &mut len,
                    )?;
                } else {
                    data.Lock(&mut base, None, Some(&mut len))?;
                    // The software H.264 decoder can expose a linear RGB buffer
                    // with both dimensions padded to complete 16x16 macroblocks.
                    let padded_width = w.next_multiple_of(16);
                    let padded_height = h.next_multiple_of(16);
                    if len as usize == padded_width * padded_height * 4 {
                        pitch = pitch.signum() * (padded_width * 4) as i32;
                    } else if (len as usize).is_multiple_of(h) {
                        pitch = pitch.signum() * (len as usize / h) as i32;
                    }
                    first = if pitch < 0 {
                        base.wrapping_add((h - 1) * pitch.unsigned_abs() as usize)
                    } else {
                        base
                    };
                }
                let src = std::slice::from_raw_parts(base, len as usize);
                let start = first as i64 - base as i64;
                let mut valid = true;
                for (y, row) in self.frame.pixels().chunks_exact_mut(w).enumerate() {
                    let offset = (start + pitch as i64 * y as i64) as usize;
                    let Some(line) = src.get(offset..offset.saturating_add(w * 4)) else {
                        valid = false;
                        break;
                    };
                    std::ptr::copy_nonoverlapping(
                        line.as_ptr(),
                        row.as_mut_ptr().cast::<u8>(),
                        line.len(),
                    );
                }
                if let Some(rows) = rows {
                    rows.Unlock2D()?
                } else {
                    data.Unlock()?
                }
                if !valid {
                    return Err(Error::empty());
                }
                self.at = time.max(0);
                return Ok(true);
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return Ok(false);
            }
        }
    }

    pub unsafe fn seek(&mut self, target: i64) -> Result<()> {
        let target = target.clamp(0, self.duration - 1);
        self.reader
            .SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(target))?;
        while self.next()? && self.at < target {}
        Ok(())
    }

    pub unsafe fn trim(
        &mut self,
        path: &Path,
        start: i64,
        end: i64,
        mut progress: impl FnMut(u32),
    ) -> Result<()> {
        self.seek(start)?;
        let first = self.at;
        if first >= end {
            return Err(Error::empty());
        }
        let writer = Encoder::open(path, self.frame.w, self.frame.h)?;
        loop {
            progress(((self.at - first) * 100 / (end - first)) as u32);
            writer.write(
                &mut self.frame,
                Duration::from_nanos((self.at - first) as u64 * 100),
            )?;
            if !self.next()? || self.at >= end {
                break;
            }
        }
        writer.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires Windows Media Foundation"]
    fn preview_seek_and_trim() -> Result<()> {
        unsafe {
            let dir = tempfile::tempdir().unwrap();
            let source = dir.path().join("原始.mp4");
            let dest = dir.path().join("剪辑.mp4");
            let writer = Encoder::open(&source, 840, 180)?;
            let mut frame = Surface::new(840, 180).unwrap();
            for i in 0..60 {
                for row in frame.pixels().as_chunks_mut::<840>().0.iter_mut().take(90) {
                    row[..420].fill(if i < 30 { 0xffffff } else { 0xff0000 });
                }
                writer.write(&mut frame, Duration::from_secs(i) / 30)?;
            }
            writer.finish()?;
            let mut video = Video::open(&source)?;
            assert!((video.duration - 2 * TICKS).abs() < 10000);
            let pixel = video.frame.pixels()[160] & 0xffffff;
            for row in video
                .frame
                .pixels()
                .as_chunks::<840>()
                .0
                .iter()
                .skip(3)
                .take(82)
            {
                assert!(row[160] & 0xff > 220 && row[700] & 0xff < 20);
            }
            assert!(pixel > 0xf0f0f0, "{pixel:x} stride {}", video.stride);
            video.seek(TICKS + TICKS / 2)?;
            assert!(video.frame.pixels()[160] & 0xff < 20);
            video.trim(&dest, TICKS, 2 * TICKS, |_| {})?;
            let mut clip = Video::open(&dest)?;
            assert!((clip.duration - TICKS).abs() < TICKS / 20);
            assert!(clip.frame.pixels()[160] & 0xff0000 > 0xe00000);
            Ok(())
        }
    }
}
