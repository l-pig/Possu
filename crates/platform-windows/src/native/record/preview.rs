//! Preview holds only a decoded frame. Encoding a selection runs on its own COM thread.
use super::*;
use std::{
    fs,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    thread,
};
use video::{TICKS, Video};
mod paint;

const VIEW: Area = Area {
    l: 256,
    t: 60,
    r: 944,
    b: 428,
};
const ROWS: usize = 7;
const STEP: i64 = TICKS / 10;

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Play,
    Back,
    Forward,
    Copy,
    Full,
    Save,
    Delete,
    Again,
    New,
    Close,
}
fn buttons() -> [(Area, Action); 10] {
    use self::Action::*;
    [
        (area(690, 7, 158, 30), Again),
        (area(856, 7, 88, 30), Close),
        (area(256, 512, 126, 32), Play),
        (area(390, 512, 76, 32), Back),
        (area(474, 512, 76, 32), Forward),
        (area(558, 512, 128, 32), Full),
        (area(694, 512, 148, 32), Save),
        (area(850, 512, 94, 32), Delete),
        (area(748, 552, 196, 32), Copy),
        (area(512, 224, 176, 40), New),
    ]
}
#[derive(Clone, Copy)]
enum Drag {
    Start,
    End,
    Head,
}
struct Job {
    percent: Arc<AtomicU32>,
    worker: thread::JoinHandle<Result<PathBuf, String>>,
    export: bool,
}

fn process(
    path: PathBuf,
    range: Option<(i64, i64)>,
    dest: Option<PathBuf>,
    progress: &AtomicU32,
) -> Result<PathBuf, String> {
    let root = path.parent().ok_or("录屏目录不可用")?;
    let stage = tempfile::tempdir_in(root).map_err(|err| err.to_string())?;
    let mut file = path.clone();
    if let Some((start, end)) = range {
        file = stage.path().join("clip.mp4");
        unsafe {
            Video::open(&path)
                .and_then(|mut v| {
                    v.trim(&file, start, end, |n| progress.store(n, Ordering::Relaxed))
                })
                .map_err(|err| format!("裁剪失败。\n{err}"))?;
        }
    }
    if let Some(out) = dest {
        publish(&file, &out).map_err(|err| format!("导出失败。\n{err}"))?;
        Ok(out)
    } else if range.is_some() {
        let clip = history::commit(root, &file)?;
        if let Some(r) = history::region(&path) {
            history::save_region(&clip, r)
        }
        Ok(clip)
    } else {
        Ok(path)
    }
}

struct Panel {
    root: PathBuf,
    files: Vec<PathBuf>,
    sizes: Vec<u64>,
    index: usize,
    offset: usize,
    video: Option<Video>,
    start: i64,
    end: i64,
    playing: Option<(Instant, i64)>,
    drag: Option<Drag>,
    notice: &'static str,
    job: Option<Job>,
}
impl Panel {
    unsafe fn new(root: PathBuf, latest: Option<&Path>) -> Result<Self, String> {
        let mut s = Self {
            root,
            files: vec![],
            sizes: vec![],
            index: 0,
            offset: 0,
            video: None,
            start: 0,
            end: 0,
            playing: None,
            drag: None,
            notice: "拖动时间轴两端裁剪 · [ 和 ] 设置起止点",
            job: None,
        };
        s.refresh()?;
        s.select(
            latest
                .and_then(|p| s.files.iter().position(|f| f == p))
                .unwrap_or(0),
        );
        Ok(s)
    }
    fn refresh(&mut self) -> Result<(), String> {
        self.files = history::list(&self.root).map_err(|err| err.to_string())?;
        self.sizes = self
            .files
            .iter()
            .map(|f| fs::metadata(f).map_or(0, |m| m.len()))
            .collect();
        Ok(())
    }
    unsafe fn select(&mut self, i: usize) {
        self.index = i.min(self.files.len().saturating_sub(1));
        self.offset = self
            .offset
            .min(self.index)
            .max((self.index + 1).saturating_sub(ROWS))
            .min(self.files.len().saturating_sub(ROWS));
        self.playing = None;
        self.drag = None;
        self.video = self.files.get(self.index).and_then(|p| Video::open(p).ok());
        self.start = 0;
        self.end = self.video.as_ref().map_or(0, |v| v.duration);
        self.notice = "拖动时间轴两端裁剪 · [ 和 ] 设置起止点";
    }
    fn enabled(&self, action: Action) -> bool {
        if self.job.is_some() {
            return false;
        }
        match action {
            Action::Close => true,
            Action::New => self.files.is_empty(),
            Action::Play | Action::Back | Action::Forward | Action::Copy => self.video.is_some(),
            _ => !self.files.is_empty(),
        }
    }
    fn seconds(&self) -> f64 {
        (self.end - self.start) as f64 / TICKS as f64
    }
    fn x(&self, t: i64) -> i32 {
        let len = self.video.as_ref().map_or(1, |v| v.duration);
        264 + (t.clamp(0, len) * 672 / len) as i32
    }
    unsafe fn adjust(&mut self, drag: Drag, t: i64) {
        let Some(v) = &mut self.video else { return };
        self.playing = None;
        let min = STEP.min(v.duration);
        let seek = match drag {
            Drag::Start => {
                self.start = t.clamp(0, self.end - min);
                self.start
            }
            Drag::End => {
                self.end = t.clamp(self.start + min, v.duration);
                (self.end - TICKS / 30).max(self.start)
            }
            Drag::Head => t.clamp(0, (v.duration - TICKS / 30).max(0)),
        };
        if v.seek(seek).is_err() {
            self.notice = "无法定位视频帧"
        }
    }
    unsafe fn slide(&mut self, x: i32) {
        if let (Some(d), Some(v)) = (self.drag, &self.video) {
            self.adjust(d, (x - 264).clamp(0, 672) as i64 * v.duration / 672)
        }
    }
    fn copy(&mut self, hwnd: HWND, p: &Path) {
        self.notice = if history::copy(hwnd, p) {
            "视频已复制，可粘贴到支持文件的应用"
        } else {
            "视频已保留，剪贴板不可用，请重试复制"
        };
    }
    unsafe fn tick(&mut self, hwnd: HWND) -> bool {
        if let Some(job) = &self.job {
            if job.worker.is_finished() {
                let job = self.job.take().unwrap();
                match job.worker.join() {
                    Ok(Ok(file)) => {
                        if job.export {
                            self.notice = "视频已导出"
                        } else {
                            let old = self.files[self.index].clone();
                            if self.refresh().is_ok() {
                                self.index = self.files.iter().position(|f| *f == old).unwrap_or(0);
                                self.offset =
                                    self.offset.max((self.index + 1).saturating_sub(ROWS));
                            }
                            self.copy(hwnd, &file);
                        }
                    }
                    Ok(Err(err)) => alert(hwnd, &err),
                    Err(_) => alert(hwnd, "视频处理失败。"),
                }
            }
            return true;
        }
        let (Some((when, from)), Some(v)) = (self.playing, &mut self.video) else {
            return false;
        };
        let target = from + (when.elapsed().as_nanos() / 100) as i64;
        if target >= self.end {
            self.playing = None;
            return true;
        }
        if v.at >= target {
            return false;
        }
        for _ in 0..5 {
            match v.next() {
                Ok(true) if v.at < target => continue,
                Ok(true) => break,
                _ => {
                    self.playing = None;
                    break;
                }
            }
        }
        true
    }
    unsafe fn act(&mut self, hwnd: HWND, action: Action) -> Result<(), String> {
        self.playing = None;
        let path = self.files[self.index].clone();
        match action {
            Action::Full => self.copy(hwnd, &path),
            Action::Save | Action::Copy => {
                let range = self.video.as_ref().and_then(|v| {
                    (self.start != 0 || self.end != v.duration).then_some((self.start, self.end))
                });
                if range.is_none() && action == Action::Copy {
                    self.copy(hwnd, &path);
                    return Ok(());
                }
                let dest = if action == Action::Save {
                    let Some(dest) = destination(hwnd)? else {
                        return Ok(());
                    };
                    if dest.parent().and_then(|p| p.canonicalize().ok())
                        == self.root.canonicalize().ok()
                    {
                        return Err("请导出到录屏历史目录之外。".into());
                    }
                    Some(dest)
                } else {
                    None
                };
                let percent = Arc::new(AtomicU32::new(0));
                let update = percent.clone();
                let worker = thread::spawn(move || process(path, range, dest, &update));
                self.job = Some(Job {
                    percent,
                    worker,
                    export: action == Action::Save,
                });
            }
            Action::Delete => {
                use std::os::windows::ffi::OsStrExt;
                use windows_sys::Win32::UI::Shell::{
                    FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, SHFILEOPSTRUCTW, SHFileOperationW,
                };
                if MessageBoxW(
                    hwnd,
                    windows_sys::w!("将这条录屏移入回收站？已复制的文件可能无法再粘贴。"),
                    windows_sys::w!("Possu"),
                    MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
                ) != IDYES
                {
                    return Ok(());
                }
                self.video = None;
                let names: Vec<u16> = path.as_os_str().encode_wide().chain([0, 0]).collect();
                let mut op = SHFILEOPSTRUCTW {
                    hwnd,
                    wFunc: FO_DELETE,
                    pFrom: names.as_ptr(),
                    fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION) as u16,
                    ..Default::default()
                };
                let ok = SHFileOperationW(&mut op) == 0 && op.fAnyOperationsAborted == 0;
                if ok {
                    let _ = fs::remove_file(path.with_extension("region"));
                }
                self.refresh()?;
                self.select(self.index);
                if !ok {
                    return Err("删除失败，文件可能正在使用。".into());
                }
            }
            Action::Back | Action::Forward => {
                let at = self.video.as_ref().unwrap().at;
                self.adjust(
                    Drag::Head,
                    at + if action == Action::Back { -STEP } else { STEP },
                );
            }
            _ => {}
        }
        Ok(())
    }
}

unsafe fn handle_input(s: &mut Panel, hwnd: HWND, msg: &MSG, w: i32, h: i32) -> Option<Action> {
    use self::Action::*;
    let p = pt(
        msg.lParam as i16 as i32 * 960 / w,
        (msg.lParam >> 16) as i16 as i32 * 600 / h,
    );
    match msg.message {
        WM_CLOSE => return Some(Close),
        WM_KEYDOWN => {
            let k = msg.wParam as u16;
            let repeat = msg.lParam & (1 << 30) != 0;
            if repeat && !matches!(k, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN) {
                return None;
            }
            if GetKeyState(VK_CONTROL as i32) < 0 {
                return match k {
                    VK_C => Some(Copy),
                    VK_S => Some(Save),
                    VK_R => Some(Again),
                    _ => None,
                };
            }
            match k {
                VK_ESCAPE => return Some(Close),
                VK_LEFT => return Some(Back),
                VK_RIGHT => return Some(Forward),
                VK_SPACE => return Some(Play),
                VK_DELETE => return Some(Delete),
                VK_UP => s.select(s.index.saturating_sub(1)),
                VK_DOWN => s.select(s.index + 1),
                VK_OEM_4 | VK_OEM_6 => {
                    if let Some(v) = &s.video {
                        s.adjust(
                            if k == VK_OEM_4 {
                                Drag::Start
                            } else {
                                Drag::End
                            },
                            v.at,
                        )
                    }
                }
                _ => {}
            }
        }
        WM_MOUSEWHEEL => {
            let delta = (msg.wParam >> 16) as i16;
            s.offset = if delta > 0 {
                s.offset.saturating_sub(1)
            } else {
                (s.offset + 1).min(s.files.len().saturating_sub(ROWS))
            };
        }
        WM_LBUTTONDOWN => {
            if let Some((_, action)) = buttons()
                .into_iter()
                .find(|(a, action)| a.contains(p) && s.enabled(*action))
            {
                return Some(action);
            }
            if p.y < 44 {
                ReleaseCapture();
                SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as usize, 0);
            } else if p.x < 240 && p.y >= 86 {
                let row = (p.y - 86) as usize / 70;
                if row < ROWS && s.offset + row < s.files.len() {
                    s.select(s.offset + row)
                }
            } else if VIEW.contains(p) {
                return Some(Play);
            } else if area(256, 460, 688, 38).contains(p) && s.video.is_some() {
                let l = s.x(s.start);
                let r = s.x(s.end);
                s.drag = Some(
                    if (p.x - l).abs() <= 9 && (p.x - l).abs() < (p.x - r).abs() {
                        Drag::Start
                    } else if (p.x - r).abs() <= 9 {
                        Drag::End
                    } else {
                        Drag::Head
                    },
                );
                SetCapture(hwnd);
                s.slide(p.x);
            }
        }
        WM_MOUSEMOVE if s.drag.is_some() => s.slide(p.x),
        WM_LBUTTONUP | WM_CAPTURECHANGED if s.drag.take().is_some() => {
            ReleaseCapture();
        }
        _ => {}
    }
    None
}

unsafe fn show(hwnd: HWND, s: &mut Panel, f: &mut Surface, w: i32, h: i32) -> Option<Option<Area>> {
    if SetTimer(hwnd, TIMER, 20, None) == 0 {
        alert(hwnd, "无法启动预览。");
        return None;
    }
    let mut msg = MSG::default();
    loop {
        s.paint(f);
        present(hwnd, f, w, h);
        loop {
            if GetMessageW(&mut msg, null_mut(), 0, 0) <= 0 {
                return None;
            }
            if msg.hwnd != hwnd {
                DispatchMessageW(&msg);
                continue;
            }
            if msg.message == WM_PAINT {
                present(hwnd, f, w, h);
                continue;
            }
            if msg.message == WM_TIMER && msg.wParam == TIMER {
                if s.tick(hwnd) {
                    break;
                }
                continue;
            }
            if msg.message == WM_MOUSEMOVE && s.drag.is_none() {
                continue;
            }
            if !matches!(
                msg.message,
                WM_LBUTTONDOWN
                    | WM_LBUTTONUP
                    | WM_MOUSEMOVE
                    | WM_MOUSEWHEEL
                    | WM_CAPTURECHANGED
                    | WM_KEYDOWN
                    | WM_CLOSE
            ) {
                DispatchMessageW(&msg);
                continue;
            }
            if s.job.is_some() {
                if msg.message == WM_CLOSE {
                    s.notice = "正在处理视频，请稍候再关闭"
                }
                continue;
            }
            if let Some(action) = handle_input(s, hwnd, &msg, w, h).filter(|a| s.enabled(*a)) {
                match action {
                    Action::Close => return None,
                    Action::New => return Some(None),
                    Action::Again => return Some(history::region(&s.files[s.index])),
                    Action::Play => {
                        if s.playing.take().is_none()
                            && let Some(v) = &mut s.video
                        {
                            if v.at < s.start || v.at + TICKS / 30 >= s.end {
                                let _ = v.seek(s.start);
                            }
                            s.playing = Some((Instant::now(), v.at));
                        }
                    }
                    _ => {
                        if let Err(err) = s.act(hwnd, action) {
                            alert(hwnd, &err)
                        }
                    }
                }
            }
            break;
        }
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // Route synchronous close requests (e.g. Alt+F4) through the modal loop
    // so a background export can finish before the process exits.
    if msg == WM_CLOSE {
        PostMessageW(hwnd, WM_CLOSE, 0, 0);
        return 0;
    }
    DefWindowProcW(hwnd, msg, w, l)
}

unsafe fn create() -> Result<(HWND, i32, i32), String> {
    let instance = GetModuleHandleW(null());
    let class = windows_sys::w!("PossuRecordingPreview");
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(procedure),
        hInstance: instance,
        lpszClassName: class,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        ..Default::default()
    });
    let mut work = RECT::default();
    if SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut work).cast(), 0) == 0 {
        return Err("无法获取桌面范围。".into());
    }
    let scale = (GetDpiForSystem() as i32)
        .min((work.right - work.left) / 10)
        .min((work.bottom - work.top) * 96 / 600)
        .max(1);
    let (w, h) = (960 * scale / 96, 600 * scale / 96);
    let hwnd = CreateWindowExW(
        WS_EX_APPWINDOW,
        class,
        windows_sys::w!("Possu 录屏历史与预览"),
        WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX,
        (work.left + work.right - w) / 2,
        (work.top + work.bottom - h) / 2,
        w,
        h,
        null_mut(),
        null_mut(),
        instance,
        null(),
    );
    if hwnd.is_null() {
        return Err("无法创建录屏预览窗口。".into());
    }
    Ok((hwnd, w, h))
}

unsafe fn open(latest: Option<PathBuf>) -> Result<Option<Option<Area>>, String> {
    let mut s = Panel::new(history::root()?, latest.as_deref())?;
    let mut frame = Surface::new(960, 600).ok_or("无法创建预览画布。")?;
    let (hwnd, w, h) = create()?;
    ShowWindow(hwnd, SW_SHOW);
    SetForegroundWindow(hwnd);
    if let Some(file) = latest {
        s.copy(hwnd, &file)
    }
    let result = show(hwnd, &mut s, &mut frame, w, h);
    KillTimer(hwnd, TIMER);
    DestroyWindow(hwnd);
    Ok(result)
}
pub(crate) fn run(latest: Option<PathBuf>) -> Option<Option<Area>> {
    unsafe {
        match open(latest) {
            Ok(result) => result,
            Err(err) => {
                alert(null_mut(), &err);
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "interactive Windows session and Media Foundation"]
    fn stitch_preview() {
        unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            draw::load_font();
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let (hwnd, w, h) = create().unwrap();
            ShowWindow(hwnd, SW_SHOW);
            let mut f = Surface::new(960, 600).unwrap();
            let mut snapshot = |s: &Panel, name: &str| {
                s.paint(&mut f);
                present(hwnd, &f, w, h);
                let mut actual = Surface::new(w, h).unwrap();
                let dc = GetDC(hwnd);
                assert_ne!(BitBlt(actual.dc, 0, 0, w, h, dc, 0, 0, SRCCOPY), 0);
                GdiFlush();
                ReleaseDC(hwnd, dc);
                actual
                    .encode(
                        fs::File::create(format!("../../target/capture-preview-{name}-client.png"))
                            .unwrap(),
                    )
                    .unwrap();
            };
            let empty = Panel::new(root.to_owned(), None).unwrap();
            assert!(empty.enabled(Action::New) && !empty.enabled(Action::Save));
            snapshot(&empty, "empty");
            let file = root.join("Possu_Record_20261228_143208_000.mp4");
            let mut sample = crate::native::tests::sample();
            let mut frame = sample.output().unwrap();
            let writer = encoder::Encoder::open(&file, frame.w, frame.h).unwrap();
            for n in 0..60 {
                writer
                    .write(&mut frame, Duration::from_secs(n) / 30)
                    .unwrap();
            }
            writer.finish().unwrap();
            let region = area(-320, 15, 840, 520);
            history::save_region(&file, region);
            let mut s = Panel::new(root.to_owned(), Some(&file)).unwrap();
            assert!(s.video.is_some());
            s.adjust(Drag::Start, TICKS / 2);
            s.adjust(Drag::End, TICKS * 3 / 2);
            s.adjust(Drag::Head, TICKS);
            assert_eq!(s.seconds(), 1.);
            let copy = process(
                file.clone(),
                Some((s.start, s.end)),
                None,
                &AtomicU32::new(0),
            )
            .unwrap();
            assert_eq!(history::region(&copy), Some(region));
            assert_eq!(history::list(root).unwrap().len(), 2);
            let trimmed = Video::open(&copy).unwrap();
            assert!((trimmed.duration - TICKS).abs() < TICKS / 10);
            let mut source = frame.pixels().to_vec();
            let mut clip = trimmed;
            let err = clip
                .frame
                .pixels()
                .iter()
                .zip(source.drain(..))
                .map(|(a, b)| ((a & 255) as i64 - (b & 255) as i64).unsigned_abs())
                .sum::<u64>();
            assert!(
                err < (frame.w * frame.h) as u64 * 12,
                "trimmed frame lost alignment"
            );
            let original = Video::open(&file).unwrap();
            assert!((original.duration - 2 * TICKS).abs() < 10000);
            let mut s = Panel::new(root.to_owned(), Some(&file)).unwrap();
            s.adjust(Drag::Start, TICKS / 2);
            s.adjust(Drag::End, TICKS * 3 / 2);
            s.adjust(Drag::Head, TICKS);
            snapshot(&s, "trim");
            let out = root.join("export.mp4");
            process(file.clone(), None, Some(out.clone()), &AtomicU32::new(0)).unwrap();
            assert_eq!(fs::read(out).unwrap(), fs::read(file).unwrap());
            PostMessageW(hwnd, WM_KEYDOWN, VK_UP as usize, 0);
            PostMessageW(hwnd, WM_KEYDOWN, VK_SPACE as usize, 0);
            PostMessageW(hwnd, WM_KEYDOWN, VK_ESCAPE as usize, 0);
            assert!(show(hwnd, &mut s, &mut f, w, h).is_none());
            assert_eq!(s.files[s.index], copy);
            assert!(s.playing.is_some());
            DestroyWindow(hwnd);
        }
    }
}
