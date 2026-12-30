//! A recording owns its controls, encoder and temporary MP4 for one modal session.
use super::*;
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

mod controls;
mod history;
pub(crate) mod preview;
mod video;
use controls::Controls;

const TIMER: usize = 94;
const INTERVAL: Duration = Duration::from_nanos(1_000_000_000 / FPS as u64);

use possu_capture::{
    codec::{FPS, LiveWriter, Writer},
    video::Clock,
};
mod frame;
#[cfg(test)]
use frame::capture;
fn record(
    bar: &mut Controls,
    encoder: &impl possu_capture::video::VideoSink,
    frame: &mut Surface,
    origin: Point,
    a: Area,
) -> Result<bool, String> {
    let region = Desktop::open()
        .and_then(|d| d.region(area(origin.x, origin.y, a.w(), a.h())))
        .ok_or("无法读取录屏选区。")?;
    let _timer = bar.window.timer(TIMER, 15);
    if !backend::sync_desktop() {
        return Err("无法同步录屏画面，请重试。".into());
    }
    let start = Instant::now();
    let mut clock = Clock::start(start);
    let mut next = Duration::ZERO;
    loop {
        let now = Instant::now();
        let elapsed = clock.time(now);
        let paused = clock.paused();
        if !paused && elapsed >= next {
            possu_capture::video::record_frame(
                &mut frame::Selection {
                    frame,
                    origin,
                    region: &region,
                },
                (a.w(), a.h()),
                encoder,
                elapsed,
            )?;
            // Keep the 30 Hz deadline anchored despite coarse timer wakeups.
            // After a stall, skip missed frames instead of recording a burst.
            next = if elapsed - next >= INTERVAL {
                elapsed + INTERVAL
            } else {
                next + INTERVAL
            };
        }
        bar.update(elapsed, paused);
        let key = match bar.window.event() {
            None => return Ok(true),
            Some(Event::DisplayChanged | Event::Close) => return Ok(true),
            Some(Event::Key {
                key, repeat: false, ..
            }) => key,
            Some(Event::Press(p)) => {
                let Some(key) = bar.key(p) else {
                    continue;
                };
                key
            }
            Some(Event::Paint) => {
                bar.present();
                continue;
            }
            _ => continue,
        };
        match key {
            Key::Space => clock.toggle(Instant::now()),
            Key::Escape => return Ok(false),
            Key::Enter => return Ok(true),
            _ => {}
        }
    }
}

use crate::popup::Destination;

fn publish(source: &Path, dest: &Destination) -> std::io::Result<()> {
    dest.write(|file| std::io::copy(&mut std::fs::File::open(source)?, file).map(|_| ()))
}

pub(super) fn run(e: &mut Editor, owner: Option<ToolWindow>) -> Result<(), String> {
    let a = e.state.sel;
    if a.w() < 16 || a.h() < 16 {
        return Err("录屏选区至少需要 16 × 16 像素。".into());
    }
    let origin = screen_point(pt(a.l, a.t), e.origin);
    let mut frame =
        Surface::software((a.w() + 1) & !1, (a.h() + 1) & !1).ok_or("录屏选区过大。")?;
    let root = history::root()?;
    let dir =
        tempfile::tempdir_in(&root).map_err(|err| format!("无法创建录屏临时目录。\n{err}"))?;
    let path = dir.path().join("record.mp4");
    let writer = LiveWriter::open(&path, frame.w as usize, frame.h as usize)
        .map_err(|err| format!("无法启动 H.264 录屏，请检查选区大小和保存目录。\n{err}"))?;
    let mut bar = Controls::new(e, owner)?;
    bar.show()?;
    let result = record(&mut bar, &writer, &mut frame, origin, a);
    drop(bar);
    if !result? {
        return Ok(());
    }
    if let Err(err) = writer.finish() {
        return Err(format!("无法完成 MP4 编码。\n{err}"));
    }
    let saved = match history::commit(&root, &path) {
        Ok(saved) => saved,
        Err(err) => {
            let saved = dir.keep().join("record.mp4");
            return Err(format!("{err}\n视频保留在 {}", saved.display()));
        }
    };
    history::save_region(&saved, area(origin.x, origin.y, a.w(), a.h()));
    e.recorded = Some(saved);
    Ok(())
}

pub(super) fn restore(e: &Editor, r: Area) -> Option<Area> {
    let a = Area {
        l: r.l.checked_sub(e.origin.x)?,
        t: r.t.checked_sub(e.origin.y)?,
        r: r.r.checked_sub(e.origin.x)?,
        b: r.b.checked_sub(e.origin.y)?,
    };
    (a.l >= 0
        && a.t >= 0
        && a.r <= e.state.bounds.r
        && a.b <= e.state.bounds.b
        && a.r > a.l
        && a.b > a.t)
        .then_some(a)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_G, VK_RETURN, VK_SPACE};

    #[test]
    fn save_error_does_not_damage_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let dst = dir.path().join("已有.mp4");
        let src = dir.path().join("temp.mp4");
        std::fs::write(&dst, b"old").unwrap();
        let mut target = Destination {
            path: dst.clone(),
            replace: false,
        };
        assert!(publish(&src, &target).is_err());
        assert_eq!(std::fs::read(&dst).unwrap(), b"old");
        std::fs::write(&src, b"new").unwrap();
        assert!(publish(&src, &target).is_err());
        assert_eq!(std::fs::read(&dst).unwrap(), b"old");
        target.replace = true;
        publish(&src, &target).unwrap();
        assert_eq!(std::fs::read(&dst).unwrap(), b"new");
    }

    #[test]
    #[ignore = "requires an interactive Windows desktop"]
    fn live_record() {
        test_recording(100, 120, 640, 320, 300, true);
    }

    #[test]
    #[ignore = "record again without an editor"]
    fn replay_region_recording() {
        test_recording(100, 120, 640, 320, 300, false);
    }

    #[test]
    #[ignore = "covers the primary Windows display with a synthetic recording target"]
    fn primary_recording_rate() {
        possu_capture::overlay::initialize(session::configure_loop).unwrap();
        let display = Desktop::open()
            .unwrap()
            .displays()
            .iter()
            .find(|d| d.rect.l == 0 && d.rect.t == 0)
            .unwrap()
            .rect;
        test_recording(0, 0, display.w() & !1, display.h() & !1, 1000, false);
    }

    fn test_recording(x: i32, y: i32, w: i32, h: i32, ms: u64, from_editor: bool) {
        unsafe {
            possu_capture::overlay::initialize(session::configure_loop).unwrap();
            let mut e = Editor::create(pt(x, y), Surface::new(w, h).unwrap(), vec![]).unwrap();
            e.state.sel = area(0, 0, w - 1, h - 1);
            e.state.chosen = true;
            let backing = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                windows_sys::w!("STATIC"),
                null(),
                WS_POPUP | 4 | 256, // SS_BLACKRECT | SS_NOTIFY
                x,
                y,
                w,
                h,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            assert!(!backing.is_null());
            ShowWindow(backing, SW_SHOWNOACTIVATE);
            UpdateWindow(backing);
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("video.mp4");
            let encoder = LiveWriter::open(&path, w as usize, h as usize).unwrap();
            let owner = if from_editor {
                Some(crate::native::tests::start_from_editor(
                    &mut e,
                    509,
                    Some((VK_G, 0x220001)),
                ))
            } else {
                None
            };
            let mut bar = Controls::new(&e, owner).unwrap();
            bar.show().unwrap();
            let mut frame = Surface::software(w, h).unwrap();
            let origin = pt(x, y);
            assert!(backend::sync_desktop());
            assert_eq!(
                WindowFromPoint(POINT {
                    x: x + w / 2,
                    y: y + h / 2
                }),
                backing
            );
            let region = Desktop::open()
                .unwrap()
                .region(area(origin.x, origin.y, w - 1, h - 1))
                .unwrap();
            assert!(capture(&mut frame, origin, &region));
            let mid = (22 * w + w / 2) as usize;
            // Static controls use a theme-dependent fill. Compare with an
            // unobstructed patch of the same test window.
            let fill = frame.pixels()[(w * h / 2 + w / 2) as usize] & 0xffffff;
            let matches = frame.pixels()[mid - 220..mid + 220]
                .iter()
                .filter(|v| **v & 0xffffff == fill)
                .count();
            assert!(
                matches > 380,
                "control bar leaked into the video, matching pixels {matches}"
            );
            // The test selection reaches the simulated display edges, so
            // all four strips overlap the input and must be capture-excluded.
            for i in [w / 2, (h - 2) * w + w / 2, h / 2 * w, h / 2 * w + w - 2] {
                assert_eq!(
                    frame.rgb()[i as usize] & 0xffffff,
                    fill,
                    "border leaked at {i}"
                );
            }
            let id = bar.window.raw() as usize;
            let driver = std::thread::spawn(move || {
                for k in [VK_SPACE, VK_SPACE, VK_RETURN] {
                    std::thread::sleep(Duration::from_millis(ms));
                    assert_ne!(PostMessageW(id as HWND, WM_KEYDOWN, k as usize, 0), 0);
                }
            });
            let save = record(&mut bar, &encoder, &mut frame, origin, e.state.sel).unwrap();
            driver.join().unwrap();
            drop(bar);
            DestroyWindow(backing);
            assert!(save);
            encoder.finish().unwrap();
            assert!(path.metadata().unwrap().len() > 500);
            let mut saved = possu_capture::codec::Reader::open(&path).unwrap();
            let mut count = 0;
            while saved.read(frame.pixels()).unwrap().is_some() {
                // Check every encoded frame, including the first frame after
                // resume. Allow compression noise and a cursor-sized exception.
                // Compare against the original fixture, not another pixel in
                // the same frame: a fading full-window snapshot affects both.
                let background = fill;
                let matches = frame.rgb()[mid - 220..mid + 220]
                    .iter()
                    .filter(|&&p| {
                        [0, 8, 16].into_iter().all(|shift| {
                            ((p >> shift) & 255u32).abs_diff((background >> shift) & 255u32) <= 12
                        })
                    })
                    .count();
                assert!(
                    matches > 380,
                    "unexpected overlay in saved frame {count}, {matches} background pixels"
                );
                count += 1;
            }
            eprintln!(
                "live recording {w}x{h}: {count} frames, {} ms",
                saved.duration / 10_000
            );
            assert!(count > 1);
        }
    }
    #[test]
    #[ignore = "checks composited recording edges on an interactive Windows desktop"]
    fn visible_record_border() {
        unsafe {
            possu_capture::overlay::initialize(session::configure_loop).unwrap();
            let mut e =
                Editor::create(pt(100, 120), Surface::new(680, 360).unwrap(), vec![]).unwrap();
            e.state.sel = area(20, 20, 640, 320);
            e.state.chosen = true;
            let backing = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                windows_sys::w!("STATIC"),
                null(),
                WS_POPUP | 4 | 256,
                100,
                120,
                680,
                360,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            assert!(!backing.is_null());
            ShowWindow(backing, SW_SHOWNOACTIVATE);
            UpdateWindow(backing);
            let owner = crate::native::tests::start_from_editor(&mut e, 509, None);
            let original = owner.raw();
            let mut bar = Controls::new(&e, Some(owner)).unwrap();
            bar.show().unwrap();
            assert_ne!(IsWindowVisible(original), 0);
            assert_eq!(WindowFromPoint(POINT { x: 300, y: 280 }), backing);
            let region = Desktop::open()
                .unwrap()
                .region(area(110, 130, 660, 340))
                .unwrap();
            let mut shot = Surface::software(660, 340).unwrap();
            // Allow the system window opening animation to finish.
            let _timer = bar.window.timer(TIMER, 350);
            while !matches!(bar.window.event().unwrap(), Event::Timer(TIMER)) {}
            for paused in [false, true] {
                bar.update(Duration::from_millis(800), paused);
                while !matches!(bar.window.event().unwrap(), Event::Timer(TIMER)) {}
                assert!(backend::sync_desktop());
                let mut alpha = 0;
                assert_ne!(
                    GetLayeredWindowAttributes(original, null_mut(), &mut alpha, null_mut()),
                    0,
                    "style {:x} visible {}",
                    GetWindowLongPtrW(original, GWL_EXSTYLE),
                    IsWindowVisible(original)
                );
                assert_eq!(alpha, if paused { 255 } else { 142 });
                assert!(region.read(&mut shot));
                let is_pink = |p: u32| (p >> 16 & 255) > (p >> 8 & 255) + 65;
                let counts = [
                    (10..650)
                        .filter(|x| is_pink(shot.rgb()[9 * 660 + x]))
                        .count(),
                    (10..650)
                        .filter(|x| is_pink(shot.rgb()[330 * 660 + x]))
                        .count(),
                    (10..330)
                        .filter(|y| is_pink(shot.rgb()[y * 660 + 9]))
                        .count(),
                    (10..330)
                        .filter(|y| is_pink(shot.rgb()[y * 660 + 650]))
                        .count(),
                ];
                eprintln!(
                    "paused={paused} edges={counts:?} sample={:x}",
                    shot.rgb()[9 * 660 + 30]
                );
                if let Some(dir) = std::env::var_os("POSSU_BORDER_FIXTURE") {
                    let file =
                        Path::new(&dir).join(if paused { "paused.png" } else { "active.png" });
                    shot.encode(std::fs::File::create(file).unwrap()).unwrap();
                }
                assert!(counts[0] > 600 && counts[1] > 600 && counts[2] > 280 && counts[3] > 280);
            }
            DestroyWindow(backing);
        }
    }
}
