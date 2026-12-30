//! Preview holds only a decoded frame. Encoding a selection runs on its own worker.
use super::*;
#[cfg(test)]
use possu_capture::video::VideoSink;
use std::{
    fs,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    thread,
};
use video::{TICKS, Video};

mod confirm;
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
    dest: Option<Destination>,
    progress: &AtomicU32,
) -> Result<PathBuf, String> {
    let root = path.parent().ok_or("录屏目录不可用")?;
    let stage = tempfile::tempdir_in(root).map_err(|err| err.to_string())?;
    let mut file = path.clone();
    if let Some((start, end)) = range {
        file = stage.path().join("clip.mp4");
        Video::open(&path)
            .and_then(|mut v| v.trim(&file, start, end, |n| progress.store(n, Ordering::Relaxed)))
            .map_err(|err| format!("裁剪失败。\n{err}"))?;
    }
    if let Some(out) = dest {
        publish(&file, &out).map_err(|err| format!("导出失败。\n{err}"))?;
        Ok(out.path)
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
    fn new(root: PathBuf, latest: Option<&Path>) -> Result<Self, String> {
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
    fn select(&mut self, i: usize) {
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
    fn adjust(&mut self, drag: Drag, t: i64) {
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
    fn slide(&mut self, x: i32) {
        if let (Some(d), Some(v)) = (self.drag, &self.video) {
            self.adjust(d, (x - 264).clamp(0, 672) as i64 * v.duration / 672)
        }
    }
    fn copy(&mut self, p: &Path) {
        self.notice = if history::copy(p) {
            "视频已复制，可粘贴到支持文件的应用"
        } else {
            "视频已保留，剪贴板不可用，请重试复制"
        };
    }
    fn tick(&mut self) -> bool {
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
                            self.copy(&file);
                        }
                    }
                    Ok(Err(err)) => alert(&err),
                    Err(_) => alert("视频处理失败。"),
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
    fn act(&mut self, action: Action, confirm_delete: impl FnOnce() -> bool) -> Result<(), String> {
        self.playing = None;
        let path = self.files[self.index].clone();
        match action {
            Action::Full => self.copy(&path),
            Action::Save | Action::Copy => {
                let range = self.video.as_ref().and_then(|v| {
                    (self.start != 0 || self.end != v.duration).then_some((self.start, self.end))
                });
                if range.is_none() && action == Action::Copy {
                    self.copy(&path);
                    return Ok(());
                }
                let dest = if action == Action::Save {
                    let Some(dest) = crate::popup::ask(crate::popup::Request::Mp4)
                        .map_err(|err| err.to_string())?
                    else {
                        return Ok(());
                    };
                    if dest.path.parent().and_then(|p| p.canonicalize().ok())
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
                if self.drag.is_some() || !confirm_delete() {
                    return Ok(());
                }
                self.video = None;
                let ok = trash2::delete(&path).is_ok();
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

fn canvas_point(p: Point, w: i32, h: i32) -> Point {
    pt(p.x * 960 / w, p.y * 600 / h)
}

fn handle_input(
    s: &mut Panel,
    window: &ToolWindow,
    event: Event,
    w: i32,
    h: i32,
) -> Option<Action> {
    use self::Action::*;
    let canvas = |p: Point| canvas_point(p, w, h);
    match event {
        Event::Close => return Some(Close),
        Event::Key {
            key: k,
            repeat,
            ctrl,
        } => {
            if repeat && !matches!(k, Key::Left | Key::Right | Key::Up | Key::Down) {
                return None;
            }
            if ctrl {
                return match k {
                    Key::C => Some(Copy),
                    Key::S => Some(Save),
                    Key::R => Some(Again),
                    _ => None,
                };
            }
            match k {
                Key::Escape => return Some(Close),
                Key::Left => return Some(Back),
                Key::Right => return Some(Forward),
                Key::Space => return Some(Play),
                Key::Delete => return Some(Delete),
                Key::Up => s.select(s.index.saturating_sub(1)),
                Key::Down => s.select(s.index + 1),
                Key::LeftBracket | Key::RightBracket => {
                    if let Some(v) = &s.video {
                        s.adjust(
                            if k == Key::LeftBracket {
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
        Event::Wheel { delta, .. } => {
            s.offset = if delta > 0 {
                s.offset.saturating_sub(1)
            } else {
                (s.offset + 1).min(s.files.len().saturating_sub(ROWS))
            };
        }
        Event::Press(point) => {
            let p = canvas(point);
            if let Some((_, action)) = buttons()
                .into_iter()
                .find(|(a, action)| a.contains(p) && s.enabled(*action))
            {
                return Some(action);
            }
            if p.y < 44 {
                let _ = window.window().drag_window();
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

                s.slide(p.x);
            }
        }
        Event::Move(point) if s.drag.is_some() => s.slide(canvas(point).x),
        Event::Release => s.drag = None,
        _ => {}
    }
    None
}

fn show(
    window: &ToolWindow,
    s: &mut Panel,
    f: &mut Surface,
    w: i32,
    h: i32,
) -> Option<Option<Area>> {
    let _timer = window.timer(TIMER, 20);
    loop {
        s.paint(f);
        window.present(f.rgb(), (f.w, f.h));
        loop {
            let event = window.event()?;
            match event {
                Event::Paint => {
                    window.present(f.rgb(), (f.w, f.h));
                    continue;
                }
                Event::Timer(TIMER) => {
                    if s.tick() {
                        break;
                    }
                    continue;
                }
                Event::Timer(_) | Event::Cancel | Event::DisplayChanged => continue,
                Event::Move(_) if s.drag.is_none() => continue,
                _ => {}
            }
            if s.job.is_some() {
                if event == Event::Close {
                    s.notice = "正在处理视频，请稍候再关闭"
                }
                continue;
            }
            if let Some(action) = handle_input(s, window, event, w, h).filter(|a| s.enabled(*a)) {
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
                        if let Err(err) = s.act(action, || confirm::show(window, f, w, h)) {
                            alert(&err)
                        }
                    }
                }
            }
            break;
        }
    }
}

fn open(latest: Option<PathBuf>) -> Result<Option<Option<Area>>, String> {
    let mut s = Panel::new(history::root()?, latest.as_deref())?;
    let mut frame = Surface::software(960, 600).ok_or("无法创建预览画布。")?;
    let (window, w, h) = backend::preview()?;
    window.show();

    if let Some(file) = latest {
        s.copy(&file)
    }
    Ok(show(&window, &mut s, &mut frame, w, h))
}
pub(crate) fn run(latest: Option<PathBuf>) -> Option<Option<Area>> {
    match open(latest) {
        Ok(result) => result,
        Err(err) => {
            alert(&err);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        VK_DELETE, VK_ESCAPE, VK_RETURN, VK_SPACE, VK_TAB, VK_UP,
    };

    // Match physical extended keys and release each key before the next one.
    unsafe fn press(hwnd: HWND, key: u16) {
        let scan = match key {
            VK_DELETE => 0x153,
            VK_UP => 0x148,
            VK_RETURN => 0x1c,
            VK_TAB => 0xf,
            VK_SPACE => 0x39,
            VK_ESCAPE => 1,
            _ => unreachable!(),
        };
        let flags = (scan << 16) | 1;
        assert_ne!(PostMessageW(hwnd, WM_KEYDOWN, key as usize, flags), 0);
        assert_ne!(
            PostMessageW(hwnd, WM_KEYUP, key as usize, flags | 0xc0000000),
            0
        );
    }

    #[test]
    #[ignore = "interactive Windows session"]
    fn stitch_preview() {
        unsafe {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let (window, w, h) = backend::preview().unwrap();
            let hwnd = window.raw();
            window.show();
            let icon = SendMessageW(hwnd, WM_GETICON, ICON_BIG as usize, 0) as HICON;
            assert!(!icon.is_null());
            let mut icon_frame = Surface::new(32, 32).unwrap();
            icon_frame.pixels().fill(0xffffff);
            assert_ne!(
                DrawIconEx(
                    icon_frame.dc(),
                    0,
                    0,
                    icon,
                    32,
                    32,
                    0,
                    null_mut(),
                    DI_NORMAL
                ),
                0
            );
            icon_frame
                .encode(fs::File::create("../../target/preview-icon.png").unwrap())
                .unwrap();
            let mut f = Surface::software(960, 600).unwrap();
            let mut snapshot = |s: &Panel, name: &str, dialog: Option<confirm::Dialog>| {
                s.paint(&mut f);
                if let Some(d) = dialog {
                    confirm::Dialog::backdrop(&mut f);
                    d.paint(&mut f);
                    f.encode(
                        fs::File::create(format!("../../target/capture-preview-{name}-canvas.png"))
                            .unwrap(),
                    )
                    .unwrap();
                }
                window.present(f.rgb(), (f.w, f.h));
                let mut actual = Surface::new(w, h).unwrap();
                let dc = GetDC(hwnd);
                assert_ne!(BitBlt(actual.dc(), 0, 0, w, h, dc, 0, 0, SRCCOPY), 0);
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
            snapshot(&empty, "empty", None);
            let file = root.join("Possu_Record_20261228_143208_000.mp4");
            let mut sample = crate::native::tests::sample();
            let mut frame = sample.output().unwrap();
            let writer = Writer::open(&file, frame.w as usize, frame.h as usize).unwrap();
            for n in 0..60 {
                writer
                    .write(frame.pixels(), Duration::from_secs(n) / 30)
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
            snapshot(&s, "trim", None);
            snapshot(&s, "delete", Some(confirm::Dialog::default()));
            let range = (s.start, s.end, s.index);
            for key in [VK_DELETE, VK_UP, VK_RETURN, VK_ESCAPE] {
                press(hwnd, key);
            }
            assert!(show(&window, &mut s, &mut f, w, h).is_none());
            assert_eq!((s.start, s.end, s.index), range);
            assert!(s.video.is_some() && file.is_file());
            assert_eq!(history::region(&file), Some(region));
            // Exercise explicit consent without sending a file to the user's recycle bin.
            for key in [VK_TAB, VK_RETURN] {
                press(hwnd, key);
            }
            assert!(confirm::show(&window, &mut f, w, h));
            let out = root.join("export.mp4");
            process(
                file.clone(),
                None,
                Some(Destination {
                    path: out.clone(),
                    replace: false,
                }),
                &AtomicU32::new(0),
            )
            .unwrap();
            assert_eq!(fs::read(out).unwrap(), fs::read(file).unwrap());
            press(hwnd, VK_UP);
            press(hwnd, VK_SPACE);
            press(hwnd, VK_ESCAPE);
            assert!(show(&window, &mut s, &mut f, w, h).is_none());
            assert_eq!(s.files[s.index], copy);
            assert!(s.playing.is_some());
        }
    }
}
