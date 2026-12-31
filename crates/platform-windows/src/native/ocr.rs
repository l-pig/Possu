use super::*;
pub(super) mod results;
use possu_capture::{ocr::Selection, raster};
use std::{
    thread::JoinHandle,
    time::{Duration, Instant},
};

type Outcome = Result<(String, Duration), &'static str>;

pub(super) const FAILED: &str = "本地文字识别失败，请重试";
pub(super) enum Status {
    Idle,
    Working(JoinHandle<Outcome>),
    Notice(&'static str),
    Copied(usize),
    CopiedAll,
}

fn selection(e: &mut Editor) -> Option<Selection> {
    let a = e.state.sel;
    if !e.frame.copy(&mut e.source, a, a.l, a.t) {
        return None;
    }
    for m in &e.state.history.marks {
        match m.tool {
            // Never let OCR see the original pixels, even for a coarse mosaic.
            Tool::Mosaic => possu_capture::mosaic::redact(&mut e.frame, a, m),
            Tool::Pen | Tool::Highlighter => {
                draw::marks(
                    &mut e.frame,
                    a,
                    std::slice::from_ref(m),
                    None,
                    None,
                    None,
                    0,
                );
            }
            _ => {}
        }
    }
    Selection::from_canvas(&mut e.frame, a)
}

pub(super) fn start(e: &mut Editor) -> Status {
    let started = Instant::now();
    e.state.finish();
    let Some(crop) = selection(e) else {
        return Status::Notice(FAILED);
    };
    std::thread::Builder::new()
        .name("ocr".into())
        .spawn(move || {
            let text = crop.recognize().map_err(|_| FAILED)?;
            // Stop before the event loop polls the worker or writes the clipboard.
            Ok((text, started.elapsed()))
        })
        .map_or(Status::Notice(FAILED), Status::Working)
}

impl Status {
    pub fn publish(
        e: &mut Editor,
        result: Outcome,
        copy: impl FnOnce(&str) -> std::io::Result<()>,
    ) -> Self {
        e.results = None;
        match result {
            Err(message) => Self::Notice(message),
            Ok((text, _)) if text.is_empty() => Self::Notice("未识别到文字，请调整选区后重试"),
            Ok((text, elapsed)) => {
                let status = if copy(&text).is_ok() {
                    Self::Copied(text.lines().count())
                } else {
                    Self::Notice("剪贴板不可用，请重试")
                };
                e.results = Some(results::Results::new(e, text, elapsed));
                status
            }
        }
    }
}

pub(super) fn feedback(e: &mut Editor) {
    let message = match e.ocr {
        Status::Idle | Status::CopiedAll => return,
        Status::Working(_) => "正在本地识别文字（已排除打码区域）… · Esc 取消".to_owned(),
        Status::Notice(message) => message.to_owned(),
        Status::Copied(n) => format!("已识别并复制 {n} 行文字（已排除打码区域）"),
    };
    let bar = bars(e).0;
    let screen = e.monitor_at(pt(bar.l, bar.t));
    let d = |v| e.state.px(v);
    let copied = matches!(e.ocr, Status::Copied(_));
    let hint = "· 可继续编辑、调整选区或按 W 重新识别";
    let width = |text: &str| {
        text.chars()
            .map(|c| if c.is_ascii() { 7 } else { 12 })
            .sum::<i32>()
    };
    let w = if copied {
        d(52 + width(&message) + width(hint))
    } else {
        d(24 + width(&message))
    };
    let y = if bar.t - d(36) >= screen.t {
        bar.t - d(36)
    } else {
        bar.b + d(8)
    };
    let bounds = area(bar.l + (bar.w() - w) / 2, y, w, d(28));
    if copied {
        raster::translucent_panel(&mut e.frame, bounds, d(8), 0x2d3133, 242);
        draw::symbol(
            &mut e.frame,
            possu_core::asset_text!("assets/material/check_circle.svg"),
            pt(bounds.l + d(22), y + d(14)),
            d(16),
            0x22c55e,
        );
        let start = bounds.l + d(38);
        draw::label(
            &mut e.frame,
            area(start, y, d(width(&message)), bounds.h()),
            &message,
            d(12),
            0xeff1f3,
        );
        draw::label(
            &mut e.frame,
            area(start + d(width(&message)), y, d(width(hint)), bounds.h()),
            hint,
            d(12),
            raster::blend(0x2d3133, 0xeff1f3, 191),
        );
    } else {
        raster::translucent_panel(&mut e.frame, bounds, d(8), 0x1e293b, 235);
        draw::label(&mut e.frame, bounds, &message, d(12), 0xffffff);
    }
}

#[test]
fn only_publish_nonempty_results() {
    let mut e = super::tests::sample();
    for result in [Ok((String::new(), Duration::ZERO)), Err(FAILED)] {
        assert!(matches!(
            Status::publish(&mut e, result, |_| panic!("unexpected copy")),
            Status::Notice(_)
        ));
    }
    let text = "文字识别\r\nHello 123";
    let status = Status::publish(&mut e, Ok((text.into(), Duration::from_millis(342))), |s| {
        assert_eq!(s, text);
        Ok(())
    });
    assert!(matches!(status, Status::Copied(2)));
    assert!(matches!(
        Status::publish(
            &mut e,
            Ok((text.into(), Duration::from_millis(342))),
            |_| Err(std::io::ErrorKind::WouldBlock.into())
        ),
        Status::Notice(_)
    ));
}
