//! Top-down RGB32 frames. The source owns its graphics resources and the sink
//! only borrows the frame until write returns.
use crate::raster::Canvas;
use std::time::{Duration, Instant};

pub struct Clock {
    elapsed: Duration,
    since: Option<Instant>,
}
impl Clock {
    pub fn start(now: Instant) -> Self {
        Self {
            elapsed: Duration::ZERO,
            since: Some(now),
        }
    }
    pub fn paused(&self) -> bool {
        self.since.is_none()
    }
    pub fn time(&self, now: Instant) -> Duration {
        self.elapsed + self.since.map_or(Duration::ZERO, |t| now.duration_since(t))
    }
    pub fn toggle(&mut self, now: Instant) {
        self.elapsed = self.time(now);
        self.since = self.since.is_none().then_some(now);
    }
}

#[test]
fn paused_time_is_excluded() {
    let t = Instant::now();
    let mut c = Clock {
        since: Some(t),
        elapsed: Duration::ZERO,
    };
    c.toggle(t + Duration::from_secs(2));
    assert_eq!(c.time(t + Duration::from_secs(8)).as_secs(), 2);
    c.toggle(t + Duration::from_secs(9));
    assert_eq!(c.time(t + Duration::from_secs(10)).as_secs(), 3);
}

pub trait FrameSource {
    type Frame: Canvas;
    fn capture(&mut self) -> Option<&mut Self::Frame>;
}
pub fn record_frame(
    source: &mut impl FrameSource,
    selection: (i32, i32),
    sink: &impl VideoSink,
    at: Duration,
) -> Result<(), String> {
    let frame = source.capture().ok_or("无法读取录屏选区，录制已中止。")?;
    submit(frame, selection, sink, at)
}

pub trait VideoSink {
    type Error: std::fmt::Display;
    fn write(&self, frame: &[u32], at: Duration) -> Result<(), Self::Error>;
}

/// Replicate the selected edge pixels for codecs requiring even dimensions.
/// Never read from outside the requested region.
pub fn submit(
    canvas: &mut impl Canvas,
    selection: (i32, i32),
    sink: &impl VideoSink,
    at: Duration,
) -> Result<(), String> {
    let (w, h) = canvas.dimensions();
    let (width, height) = selection;
    if w <= 0
        || h <= 0
        || width <= 0
        || height <= 0
        || w % 2 != 0
        || h % 2 != 0
        || !(0..=1).contains(&(w - width))
        || !(0..=1).contains(&(h - height))
    {
        return Err("无效的录屏选区".into());
    }
    let (w, h) = (w as usize, h as usize);
    let pixels = canvas.pixels();
    if w.checked_mul(h) != Some(pixels.len()) {
        return Err("无效的录屏缓冲区".into());
    }
    if width as usize != w {
        for row in pixels.chunks_exact_mut(w) {
            row[w - 1] = row[w - 2]
        }
    }
    if height as usize != h {
        let len = pixels.len();
        pixels.copy_within(len - 2 * w..len - w, len - w);
    }
    sink.write(pixels, at)
        .map_err(|err| format!("写入视频失败，请检查可用磁盘空间。\n{err}"))
}
#[test]
fn odd_selection_never_leaks_adjacent_pixels() {
    struct Frame([u32; 8]);
    impl Canvas for Frame {
        fn dimensions(&self) -> (i32, i32) {
            (4, 2)
        }
        fn pixels(&mut self) -> &mut [u32] {
            &mut self.0
        }
    }
    struct Check;
    impl VideoSink for Check {
        type Error = String;
        fn write(&self, pixels: &[u32], at: Duration) -> Result<(), String> {
            assert_eq!(pixels, &[1, 2, 3, 3, 1, 2, 3, 3]);
            assert_eq!(at, Duration::ZERO);
            Ok(())
        }
    }
    let mut f = Frame([1, 2, 3, 99, 99, 99, 99, 99]);
    assert!(submit(&mut f, (5, 1), &Check, Duration::ZERO).is_err());
    submit(&mut f, (3, 1), &Check, Duration::ZERO).unwrap();
}
