//! Compose the system cursor after the shared desktop read.
use super::*;
pub(super) struct Selection<'a> {
    pub frame: &'a mut Surface,
    pub origin: Point,
    pub region: &'a Region,
}
impl possu_capture::video::FrameSource for Selection<'_> {
    type Frame = Surface;
    fn capture(&mut self) -> Option<&mut Surface> {
        // The frame is uniquely borrowed from the active recording.
        capture(self.frame, self.origin, self.region).then_some(self.frame)
    }
}
pub(super) fn capture(frame: &mut Surface, origin: Point, region: &Region) -> bool {
    if !region.read(frame) {
        return false;
    }
    // Keep the same hotspot, transparency and XOR handling as screenshot export.
    if let Some(pointer) = cursor::capture(origin) {
        pointer.draw_clipped(frame, area(0, 0, frame.w, frame.h));
    }
    true
}
