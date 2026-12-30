//! Use the Stitch recycle confirmation card on the preview's 960 × 600 canvas.
use super::*;
use possu_capture::raster::{blend, caption, rounded};

const INK: u32 = 0x0f172a;
const SUB: u32 = 0x64748b;
const LINE: u32 = 0xe2e8f0;
const DANGER: u32 = 0xdc2626;
const WHITE: u32 = 0xffffff;

fn card() -> Area {
    area(290, 205, 380, 190)
}
fn cancel() -> Area {
    area(471, 337, 91, 34)
}
fn delete() -> Area {
    area(570, 337, 80, 34)
}

#[derive(Default, Clone, Copy, PartialEq)]
pub(super) struct Dialog {
    destructive: bool,
    hover: Option<bool>,
}

impl Dialog {
    fn button(p: Point) -> Option<bool> {
        if cancel().contains(p) {
            Some(false)
        } else if delete().contains(p) {
            Some(true)
        } else {
            None
        }
    }

    fn input(&mut self, event: Event, w: i32, h: i32) -> Option<bool> {
        match event {
            Event::Close | Event::Cancel => return Some(false),
            Event::Press(p) => {
                let p = canvas_point(p, w, h);
                return if card().contains(p) {
                    Self::button(p)
                } else {
                    Some(false)
                };
            }
            Event::Move(p) => self.hover = Self::button(canvas_point(p, w, h)),
            Event::Key {
                key,
                repeat: false,
                ctrl: false,
            } => match key {
                Key::Escape => return Some(false),
                Key::Tab => self.destructive = !self.destructive,
                Key::Left => self.destructive = false,
                Key::Right => self.destructive = true,
                Key::Enter | Key::Space => return Some(self.destructive),
                _ => {}
            },
            _ => {}
        }
        None
    }

    // Blur once on entry. Playback is paused and the preview repaints on exit.
    pub(super) fn backdrop(f: &mut Surface) {
        let pixels = f.rgb();
        let src = image::RgbImage::from_fn(f.w as u32, f.h as u32, |x, y| {
            let p = pixels[y as usize * f.w as usize + x as usize];
            image::Rgb([(p >> 16) as u8, (p >> 8) as u8, p as u8])
        });
        let blurred = image::imageops::fast_blur(&src, 4.);
        for (dst, p) in f.pixels().iter_mut().zip(blurred.pixels()) {
            *dst = blend(u32::from_be_bytes([0, p[0], p[1], p[2]]), INK, 71);
        }
        draw::layer_shadow(f, card(), 20, 20, 12, 46., INK);
        rounded(f, card(), 14, LINE, 1, WHITE);
        rounded(f, area(310, 227, 36, 36), 10, 0xfef2f2, 0, 0xfef2f2);
        draw::symbol(
            f,
            possu_core::asset_text!("assets/material/delete_forever.svg"),
            pt(328, 245),
            20,
            DANGER,
        );
        caption(f, card(), pt(388, 235), "删除录屏", 15, true, INK);
        caption(
            f,
            card(),
            pt(424, 256),
            "将选中的录屏移入回收站",
            12,
            false,
            SUB,
        );
        rounded(f, area(310, 280, 340, 40), 8, 0xfecdd3, 1, 0xfff1f2);
        caption(
            f,
            card(),
            pt(460, 300),
            "移入回收站后，已复制的录屏文件可能无法再粘贴。",
            12,
            false,
            0x9f1239,
        );
    }

    pub(super) fn paint(&self, f: &mut Surface) {
        // Reset antialiased edges before moving the focus ring.
        let bounds = area(467, 333, 187, 42);
        rounded(f, bounds, 0, WHITE, 0, WHITE);
        for (a, destructive) in [(cancel(), false), (delete(), true)] {
            let ring = if self.destructive == destructive {
                0xff7eb6
            } else {
                WHITE
            };
            rounded(
                f,
                area(a.l - 4, a.t - 4, a.w() + 8, a.h() + 8),
                12,
                ring,
                2,
                WHITE,
            );
        }
        let bg = if self.hover == Some(false) {
            0xf1f5f9
        } else {
            0xf8fafc
        };
        rounded(f, cancel(), 8, LINE, 1, bg);
        caption(f, cancel(), pt(498, 354), "取消", 13, false, INK);
        rounded(f, area(517, 344, 31, 20), 4, 0xcbd5e1, 1, WHITE);
        caption(f, cancel(), pt(533, 354), "Esc", 11, false, SUB);
        let bg = if self.hover == Some(true) {
            0xb91c1c
        } else {
            DANGER
        };
        rounded(f, delete(), 8, bg, 0, bg);
        caption(f, delete(), pt(610, 354), "确认删除", 13, false, WHITE);
    }
}

pub(super) fn show(window: &ToolWindow, f: &mut Surface, w: i32, h: i32) -> bool {
    let mut dialog = Dialog::default();
    Dialog::backdrop(f);
    dialog.paint(f);
    window.present(f.rgb(), (f.w, f.h));
    while let Some(event) = window.event() {
        let previous = dialog;
        if let Some(accepted) = dialog.input(event, w, h) {
            return accepted;
        }
        if previous != dialog {
            dialog.paint(f);
        } else if event != Event::Paint {
            continue;
        }
        window.present(f.rgb(), (f.w, f.h));
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(key: Key) -> Event {
        Event::Key {
            key,
            repeat: false,
            ctrl: false,
        }
    }

    #[test]
    fn recording_confirmation_focus_round_trip() {
        let mut f = Surface::software(960, 600).unwrap();
        f.pixels().fill(WHITE);
        let mut dialog = Dialog::default();
        dialog.paint(&mut f);
        let before = f.rgb().to_vec();
        dialog.input(key(Key::Right), 960, 600);
        dialog.paint(&mut f);
        assert_ne!(before, f.rgb());
        dialog.input(key(Key::Left), 960, 600);
        dialog.paint(&mut f);
        assert_eq!(before, f.rgb());
    }

    #[test]
    fn recording_confirmation() {
        let mut dialog = Dialog::default();
        let mut send = |event| dialog.input(event, 1440, 900);
        for k in [Key::Enter, Key::Space, Key::Escape] {
            assert_eq!(send(key(k)), Some(false));
        }
        for k in [Key::Delete, Key::Down, Key::Up, Key::Tab] {
            assert_eq!(send(key(k)), None);
        }
        assert_eq!(
            send(Event::Key {
                key: Key::Enter,
                repeat: true,
                ctrl: false
            }),
            None
        );
        assert_eq!(
            send(Event::Key {
                key: Key::Enter,
                repeat: false,
                ctrl: true
            }),
            None
        );
        assert_eq!(send(key(Key::Enter)), Some(true));
        assert_eq!(send(key(Key::Left)), None);
        assert_eq!(send(key(Key::Enter)), Some(false));
        assert_eq!(send(key(Key::Right)), None);
        assert_eq!(send(key(Key::Space)), Some(true));
        assert_eq!(send(key(Key::Escape)), Some(false));
        assert_eq!(send(Event::Close), Some(false));
        let click = |x, y| Event::Press(pt(x * 3 / 2, y * 3 / 2));
        assert_eq!(send(click(400, 300)), None);
        assert_eq!(send(click(20, 20)), Some(false));
        assert_eq!(send(click(500, 354)), Some(false));
        assert_eq!(send(click(610, 354)), Some(true));
    }
}
