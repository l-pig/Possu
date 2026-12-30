use super::*;
pub(in crate::native) use possu_capture::raster::lettering::text_metrics;
pub(in crate::native) fn text_box(a: Area, dpi: i32) -> Area {
    let px = |n| (n * dpi + 48) / 96;
    area(a.l - px(7), a.t - px(3), a.w() + px(18), a.h() + px(6))
}
