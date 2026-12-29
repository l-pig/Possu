//! A recording owns its controls, encoder and temporary MP4 for one modal session.
use super::*;
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Graphics::Dwm::DwmFlush, System::SystemInformation::GetLocalTime, UI::Controls::Dialogs::*,
};
mod controls;
mod encoder;
mod history;
pub(crate) mod preview;
mod video;
use controls::Controls;

const TIMER: usize = 94;
const INTERVAL: Duration = Duration::from_nanos(1_000_000_000 / encoder::FPS as u64);

struct Clock {
    elapsed: Duration,
    since: Option<Instant>,
}
impl Clock {
    fn time(&self, now: Instant) -> Duration {
        self.elapsed + self.since.map_or(Duration::ZERO, |t| now.duration_since(t))
    }
    fn toggle(&mut self, now: Instant) {
        self.elapsed = self.time(now);
        self.since = self.since.is_none().then_some(now);
    }
}

unsafe fn draw_cursor(frame: &mut Surface, origin: POINT) {
    let mut cursor = CURSORINFO {
        cbSize: size_of::<CURSORINFO>() as _,
        ..Default::default()
    };
    let mut icon = ICONINFO::default();
    if GetCursorInfo(&mut cursor) == 0
        || cursor.flags != CURSOR_SHOWING
        || GetIconInfo(cursor.hCursor, &mut icon) == 0
    {
        return;
    }
    let x = cursor.ptScreenPos.x - origin.x - icon.xHotspot as i32;
    let y = cursor.ptScreenPos.y - origin.y - icon.yHotspot as i32;
    DrawIconEx(
        frame.dc,
        x,
        y,
        cursor.hCursor,
        0,
        0,
        0,
        null_mut(),
        DI_NORMAL,
    );
    for bitmap in [icon.hbmMask, icon.hbmColor] {
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
    }
}

unsafe fn capture(frame: &mut Surface, origin: POINT, a: Area) -> bool {
    let dc = GetDC(null_mut());
    if dc.is_null() {
        return false;
    }
    let ok = BitBlt(
        frame.dc,
        0,
        0,
        a.w(),
        a.h(),
        dc,
        origin.x,
        origin.y,
        SRCCOPY | CAPTUREBLT,
    );
    ReleaseDC(null_mut(), dc);
    draw_cursor(frame, origin);
    GdiFlush();
    // Pad odd edges from the selection itself. Never sample the next desktop pixel.
    let w = frame.w as usize;
    if a.w() != frame.w {
        for row in frame.pixels().chunks_exact_mut(w) {
            row[w - 1] = row[w - 2];
        }
    }
    if a.h() != frame.h {
        let len = frame.pixels().len();
        frame.pixels().copy_within(len - 2 * w..len - w, len - w);
    }
    ok != 0
}

unsafe fn record(
    bar: &mut Controls,
    encoder: &encoder::Encoder,
    frame: &mut Surface,
    origin: POINT,
    a: Area,
) -> Result<bool, String> {
    let hwnd = bar.hwnd;
    if SetTimer(hwnd, TIMER, 15, None) == 0 {
        return Err("无法启动录屏计时器。".into());
    }
    DwmFlush();
    let start = Instant::now();
    let mut clock = Clock {
        elapsed: Duration::ZERO,
        since: Some(start),
    };
    let mut next = Duration::ZERO;
    let mut msg = MSG::default();
    loop {
        let now = Instant::now();
        let elapsed = clock.time(now);
        let paused = clock.since.is_none();
        if !paused && elapsed >= next {
            if !capture(frame, origin, a) {
                return Err("无法读取录屏选区，录制已中止。".into());
            }
            encoder
                .write(frame, elapsed)
                .map_err(|err| format!("写入视频失败，请检查可用磁盘空间。\n{err}"))?;
            next = elapsed + INTERVAL.saturating_sub(Duration::from_millis(3));
        }
        bar.update(elapsed, paused);
        if GetMessageW(&mut msg, null_mut(), 0, 0) <= 0 {
            return Ok(false);
        }
        if msg.message == WM_DISPLAYCHANGE {
            return Ok(true);
        }
        if msg.hwnd != hwnd {
            DispatchMessageW(&msg);
            continue;
        }
        let key = match msg.message {
            WM_TIMER if msg.wParam == TIMER => continue,
            WM_CLOSE => VK_RETURN,
            WM_KEYDOWN if msg.lParam & (1 << 30) == 0 => msg.wParam as u16,
            WM_LBUTTONDOWN => bar.key(pt(
                msg.lParam as i16 as i32,
                (msg.lParam >> 16) as i16 as i32,
            )),
            WM_PAINT => {
                bar.present();
                continue;
            }
            _ => {
                DispatchMessageW(&msg);
                continue;
            }
        };
        match key {
            VK_SPACE => clock.toggle(Instant::now()),
            VK_ESCAPE => return Ok(false),
            VK_RETURN => return Ok(true),
            _ => {}
        }
    }
}

unsafe fn destination(hwnd: HWND) -> Result<Option<PathBuf>, String> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    let mut t = SYSTEMTIME::default();
    GetLocalTime(&mut t);
    let default = wide(&format!(
        "Possu_Record_{:04}{:02}{:02}_{:02}{:02}{:02}.mp4",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    ));
    let mut name = vec![0u16; 32768];
    name[..default.len()].copy_from_slice(&default);
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as _,
        hwndOwner: hwnd,
        lpstrFilter: windows_sys::w!("MP4 (*.mp4)\0*.mp4\0"),
        lpstrFile: name.as_mut_ptr(),
        nMaxFile: name.len() as _,
        lpstrDefExt: windows_sys::w!("mp4"),
        Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER,
        ..Default::default()
    };
    if GetSaveFileNameW(&mut dialog) == 0 {
        if CommDlgExtendedError() != 0 {
            return Err("无法打开保存对话框。".into());
        }
        return Ok(None);
    }
    let len = name.iter().position(|c| *c == 0).unwrap_or(name.len());
    Ok(Some(OsString::from_wide(&name[..len]).into()))
}

// Stage on the destination volume so a failed copy cannot truncate an existing video.
fn publish(source: &Path, path: &Path) -> std::io::Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
    std::io::copy(&mut std::fs::File::open(source)?, &mut file)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

pub(super) unsafe fn run(hwnd: HWND, e: &mut Editor) -> Result<(), String> {
    let a = e.state.sel;
    if a.w() < 16 || a.h() < 16 {
        return Err("录屏选区至少需要 16 × 16 像素。".into());
    }
    let origin = screen_point(pt(a.l, a.t), e.origin);
    let mut frame = Surface::new((a.w() + 1) & !1, (a.h() + 1) & !1).ok_or("录屏选区过大。")?;
    let root = history::root()?;
    let dir =
        tempfile::tempdir_in(&root).map_err(|err| format!("无法创建录屏临时目录。\n{err}"))?;
    let path = dir.path().join("record.mp4");
    let writer = encoder::Encoder::open(&path, frame.w, frame.h).map_err(|err| {
        format!("无法启动 H.264 录屏，请缩小选区或检查 Windows 媒体功能。\n{err}")
    })?;
    let mut bar = Controls::new(e)?;
    ReleaseCapture();
    ShowWindow(hwnd, SW_HIDE);
    bar.show();
    let result = record(&mut bar, &writer, &mut frame, origin, a);
    drop(bar);
    if matches!(result, Ok(false)) {
        return Ok(());
    }
    if let Err(err) = result {
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        return Err(err);
    }
    if let Err(err) = writer.finish() {
        ShowWindow(hwnd, SW_SHOW);
        return Err(format!("无法完成 MP4 编码。\n{err}"));
    }
    let saved = match history::commit(&root, &path) {
        Ok(saved) => saved,
        Err(err) => {
            ShowWindow(hwnd, SW_SHOW);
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

    #[test]
    fn save_error_does_not_damage_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let dst = dir.path().join("已有.mp4");
        let src = dir.path().join("temp.mp4");
        std::fs::write(&dst, b"old").unwrap();
        assert!(publish(&src, &dst).is_err());
        assert_eq!(std::fs::read(&dst).unwrap(), b"old");
        std::fs::write(&src, b"new").unwrap();
        publish(&src, &dst).unwrap();
        assert_eq!(std::fs::read(&dst).unwrap(), b"new");
    }

    #[test]
    #[ignore = "requires an interactive Windows desktop"]
    fn live_record() {
        unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let mut e =
                Editor::create(pt(100, 120), Surface::new(640, 320).unwrap(), vec![]).unwrap();
            e.state.sel = area(0, 0, 639, 319);
            e.state.chosen = true;
            let backing = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                windows_sys::w!("STATIC"),
                null(),
                WS_POPUP | 6 | 256, // SS_WHITERECT | SS_NOTIFY
                100,
                120,
                640,
                320,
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
            let encoder = encoder::Encoder::open(&path, 640, 320).unwrap();
            let mut bar = Controls::new(&e).unwrap();
            bar.show();
            let mut frame = Surface::new(640, 320).unwrap();
            let origin = POINT { x: 100, y: 120 };
            DwmFlush();
            assert_eq!(WindowFromPoint(POINT { x: 360, y: 260 }), backing);
            assert!(capture(&mut frame, origin, e.state.sel));
            let white = frame.pixels()[22 * 640 + 100..22 * 640 + 540]
                .iter()
                .filter(|v| **v & 0xffffff == 0xffffff)
                .count();
            assert!(
                white > 380,
                "control bar leaked into the video, white pixels {white}"
            );
            let id = bar.hwnd as usize;
            let driver = std::thread::spawn(move || {
                for k in [VK_SPACE, VK_SPACE, VK_RETURN] {
                    std::thread::sleep(Duration::from_millis(300));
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
        }
    }
}
