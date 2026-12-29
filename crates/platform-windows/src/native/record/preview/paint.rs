use super::*;
use possu_capture::raster;
use possu_core::brand::{BRAND, CAPTURE_FOCUS, CAPTURE_TINT};
const INK: u32 = 0x1a1c1e;
const SUB: u32 = 0x475569;
const LINE: u32 = 0xe2e8f0;
const WHITE: u32 = 0xffffff;
fn box_at(f: &mut Surface, a: Area, r: i32, fill: u32, stroke: u32) {
    raster::rounded(f, a, r, stroke, 1, fill);
}
fn label(f: &mut Surface, a: Area, s: &str, size: i32, color: u32) {
    draw::label(f, a, s, size, color);
}
fn clock(t: i64) -> String {
    let n = t * 10 / TICKS;
    format!("{:02}:{:02}.{}", n / 600, n / 10 % 60, n % 10)
}

fn date(p: &Path) -> String {
    let s = p
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_prefix("Possu_Record_"))
        .unwrap_or("");
    if s.is_ascii() && s.len() >= 15 {
        format!(
            "{}-{}-{}  {}:{}:{}",
            &s[..4],
            &s[4..6],
            &s[6..8],
            &s[9..11],
            &s[11..13],
            &s[13..15]
        )
    } else {
        "本地录屏".into()
    }
}

impl Panel {
    pub(super) unsafe fn paint(&self, f: &mut Surface) {
        f.pixels().fill(0xf8fafc);
        box_at(f, area(0, 0, 960, 44), 0, 0xf1f5f9, LINE);
        label(f, area(8, 0, 168, 44), "录屏历史与预览", 15, INK);
        label(f, area(220, 0, 420, 44), self.notice, 12, SUB);
        box_at(f, area(0, 44, 240, 556), 0, WHITE, LINE);
        label(
            f,
            area(8, 48, 170, 34),
            &format!("本地录屏  ({})", self.files.len()),
            13,
            INK,
        );
        for (row, path) in self.files.iter().skip(self.offset).take(ROWS).enumerate() {
            let y = 86 + row as i32 * 70;
            let active = self.offset + row == self.index;
            box_at(
                f,
                area(12, y, 216, 62),
                8,
                if active { CAPTURE_TINT } else { WHITE },
                if active { CAPTURE_FOCUS } else { LINE },
            );
            label(f, area(14, y + 5, 212, 26), &date(path), 13, INK);
            let bytes = self.sizes[self.offset + row];
            let size = if bytes < 1048576 {
                format!("{} KB", bytes.div_ceil(1024))
            } else {
                format!("{:.1} MB", bytes as f64 / 1048576.)
            };
            let meta = if let Some(v) = self.video.as_ref().filter(|_| active) {
                format!(
                    "{} · {}×{} · {size}",
                    clock(v.duration),
                    v.frame.w,
                    v.frame.h
                )
            } else {
                format!("H.264 MP4 · {size}")
            };
            label(f, area(14, y + 31, 212, 22), &meta, 11, SUB);
        }
        if self.files.is_empty() {
            label(f, area(0, 230, 240, 50), "暂无录屏记录", 14, SUB);
        }
        box_at(f, VIEW, 8, 0x0f172a, 0x0f172a);
        if let Some(v) = &self.video {
            let scale =
                (VIEW.w() as f64 / v.frame.w as f64).min(VIEW.h() as f64 / v.frame.h as f64);
            let (w, h) = (
                (v.frame.w as f64 * scale).round() as i32,
                (v.frame.h as f64 * scale).round() as i32,
            );
            SetStretchBltMode(f.dc, HALFTONE);
            StretchBlt(
                f.dc,
                VIEW.l + (VIEW.w() - w) / 2,
                VIEW.t + (VIEW.h() - h) / 2,
                w,
                h,
                v.frame.dc,
                0,
                0,
                v.frame.w,
                v.frame.h,
                SRCCOPY,
            );
            GdiFlush();
            label(
                f,
                area(256, 438, 220, 24),
                &format!("{} / {}", clock(v.at), clock(v.duration)),
                12,
                INK,
            );
            label(
                f,
                area(502, 438, 442, 24),
                &format!(
                    "裁剪选区  {} – {}  ({:.1}s)",
                    clock(self.start),
                    clock(self.end),
                    self.seconds()
                ),
                12,
                SUB,
            );
            let (l, r, x) = (self.x(self.start), self.x(self.end), self.x(v.at));
            box_at(f, area(264, 474, 672, 8), 4, LINE, LINE);
            box_at(f, area(l, 474, (r - l).max(1), 8), 3, BRAND, BRAND);
            for edge in [l, r] {
                box_at(
                    f,
                    area(edge - 5, 466, 10, 24),
                    4,
                    CAPTURE_FOCUS,
                    CAPTURE_FOCUS,
                );
                box_at(f, area(edge - 1, 472, 2, 12), 0, WHITE, WHITE);
            }
            box_at(f, area(x - 1, 463, 2, 30), 0, INK, INK);
        } else if !self.files.is_empty() {
            label(
                f,
                VIEW,
                "无法预览此录屏，可尝试复制完整视频或另存导出",
                14,
                WHITE,
            );
        }
        for (a, action) in buttons() {
            if !self.enabled(action) {
                continue;
            }
            let text = match action {
                Action::Play => {
                    if self.playing.is_some() {
                        "暂停  Space"
                    } else {
                        "播放  Space"
                    }
                }
                Action::Back => "← 0.1s",
                Action::Forward => "0.1s →",
                Action::Copy => &format!("复制选段 ({:.1}s)", self.seconds()),
                Action::Full => "复制完整视频",
                Action::Save => "另存导出  Ctrl+S",
                Action::Delete => "删除  Del",
                Action::Again => "原选区重录  Ctrl+R",
                Action::New => "新建区域录屏",
                Action::Close => "关闭  Esc",
            };
            let primary = matches!(action, Action::Copy | Action::New);
            box_at(
                f,
                a,
                7,
                if primary { BRAND } else { WHITE },
                if primary { BRAND } else { LINE },
            );
            label(
                f,
                a,
                text,
                if primary { 13 } else { 12 },
                if action == Action::Delete {
                    CAPTURE_FOCUS
                } else {
                    INK
                },
            );
        }
        if let Some(job) = &self.job {
            let progress = job.percent.load(std::sync::atomic::Ordering::Relaxed);
            label(
                f,
                area(256, 524, 688, 36),
                &format!("正在处理视频  {progress}%"),
                13,
                INK,
            );
            box_at(f, area(256, 566, 688, 4), 2, LINE, LINE);
            box_at(
                f,
                area(256, 566, (688 * progress as i32 / 100).max(1), 4),
                2,
                BRAND,
                BRAND,
            );
        }
    }
}
