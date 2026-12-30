use super::{Surface, Writer};
use possu_capture::codec;
use possu_capture::video::VideoSink;
use std::io::{Error, ErrorKind, Result};
use std::{path::Path, time::Duration};
fn invalid() -> Error {
    ErrorKind::InvalidData.into()
}
pub(super) const TICKS: i64 = 10_000_000;

pub(super) struct Video {
    source: codec::Reader,
    pub frame: Surface,
    pub duration: i64,
    pub at: i64,
}
impl Video {
    pub fn open(path: &Path) -> Result<Self> {
        let mut decoder = codec::Reader::open(path)?;
        let (w, h) = decoder.size;
        let mut frame = Surface::software(w as i32, h as i32).ok_or_else(invalid)?;
        let at = decoder.read(frame.pixels())?.ok_or_else(invalid)?;
        Ok(Self {
            frame,
            at,
            duration: decoder.duration,
            source: decoder,
        })
    }

    pub fn next(&mut self) -> Result<bool> {
        let Some(at) = self.source.read(self.frame.pixels())? else {
            return Ok(false);
        };
        self.at = at;
        Ok(true)
    }
    pub fn seek(&mut self, target: i64) -> Result<()> {
        let target = target.clamp(0, self.duration - 1);
        self.at = self.source.seek(self.frame.pixels(), target)?;
        Ok(())
    }
    pub fn trim(
        &mut self,
        path: &Path,
        start: i64,
        end: i64,
        mut progress: impl FnMut(u32),
    ) -> Result<()> {
        self.seek(start)?;
        let first = self.at;
        if first >= end {
            return Err(invalid());
        }
        let writer = Writer::open(path, self.frame.w as usize, self.frame.h as usize)?;
        loop {
            progress(((self.at - first) * 100 / (end - first)) as u32);
            writer.write(
                self.frame.pixels(),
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
    fn trim_legacy_recording() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("legacy.mp4");
        std::fs::write(
            &path,
            include_bytes!("../../../../capture/tests/fixtures/legacy.mp4"),
        )?;
        let mut video = Video::open(&path)?;
        let dest = dir.path().join("clip.mp4");
        video.trim(&dest, TICKS, 2 * TICKS, |_| {})?;
        let mut clip = Video::open(&dest)?;
        assert_eq!(clip.duration, TICKS);
        assert!(clip.frame.pixels()[240] & 0xff00 > 0xe000);
        Ok(())
    }

    #[test]
    fn preview_seek_and_trim() -> Result<()> {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("原始.mp4");
        let dest = dir.path().join("剪辑.mp4");
        let writer = Writer::open(&source, 840, 180)?;
        let mut frame = Surface::software(840, 180).unwrap();
        for i in 0..60 {
            for row in frame.pixels().as_chunks_mut::<840>().0.iter_mut().take(90) {
                row[..420].fill(if i < 30 { 0xffffff } else { 0xff0000 });
            }
            writer.write(frame.pixels(), Duration::from_secs(i) / 30)?;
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
        assert!(pixel > 0xf0f0f0, "{pixel:x}");
        video.seek(TICKS + TICKS / 2)?;
        assert!(video.frame.pixels()[160] & 0xff < 20);
        video.trim(&dest, TICKS, 2 * TICKS, |_| {})?;
        let mut clip = Video::open(&dest)?;
        assert!((clip.duration - TICKS).abs() < TICKS / 20);
        assert!(clip.frame.pixels()[160] & 0xff0000 > 0xe00000);
        Ok(())
    }
}
