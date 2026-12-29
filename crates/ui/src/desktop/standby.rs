//! Before creating a renderer, a hidden launcher only needs a shortcut message
//! window, a tray and the single-instance event. A renderer that has already
//! run hands these responsibilities to a fresh copy of the same executable.
use super::*;
use integration::Action;
use possu_platform::standby::{self as platform, Signal};
use std::{
    collections::HashSet,
    io::{self, Read, Write},
    process::{Command, Stdio},
    time::Duration,
};
const HANDOFF: &str = "--possu-standby";
const IDLE: Duration = Duration::from_secs(6);
#[derive(Default)]
pub(super) struct Session {
    pub pins: HashSet<PathBuf>,
    pub clips: HashSet<String>,
    pub query: String,
    pub tab: usize,
}
fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}
fn put(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend((bytes.len() as u64).to_le_bytes());
    out.extend(bytes);
}
fn number(input: &mut &[u8]) -> io::Result<usize> {
    let mut b = [0; 8];
    input.read_exact(&mut b)?;
    usize::try_from(u64::from_le_bytes(b)).map_err(|_| invalid())
}
fn take<'a>(input: &mut &'a [u8]) -> io::Result<&'a [u8]> {
    let n = number(input)?;
    let (bytes, tail) = input.split_at_checked(n).ok_or_else(invalid)?;
    *input = tail;
    Ok(bytes)
}
impl Session {
    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend((self.tab as u64).to_le_bytes());
        put(&mut out, self.query.as_bytes());
        out.extend((self.pins.len() as u64).to_le_bytes());
        for p in &self.pins {
            put(&mut out, &platform::encode_path(p));
        }
        for id in &self.clips {
            put(&mut out, id.as_bytes());
        }
        out
    }
    fn decode(mut input: &[u8]) -> io::Result<Self> {
        let tab = number(&mut input)?;
        if tab >= TABS.len() {
            return Err(invalid());
        }
        let query = std::str::from_utf8(take(&mut input)?)
            .map_err(|_| invalid())?
            .to_owned();
        let mut pins = HashSet::new();
        for _ in 0..number(&mut input)? {
            pins.insert(platform::decode_path(take(&mut input)?)?);
        }
        let mut clips = HashSet::new();
        while !input.is_empty() {
            clips.insert(
                std::str::from_utf8(take(&mut input)?)
                    .map_err(|_| invalid())?
                    .to_owned(),
            );
        }
        Ok(Self {
            query,
            tab,
            pins,
            clips,
        })
    }
}

#[derive(Clone, Copy, Default)]
pub(super) enum Wake {
    #[default]
    Search,
    Clipboard(possu_platform::clipboard::PasteTarget),
    Settings,
    Index,
    Quit,
}

pub(super) fn wait(
    event: &possu_platform::instance::WakeEvent,
    prefs: &settings::Preferences,
) -> Wake {
    // Release the standby registrations before mounting the main window.
    let wake = cpui::Waker::new(platform::waker());
    let Ok(mut keys) = integration::Keys::new(wake.clone()) else {
        return Wake::Search;
    };
    let mut bindings = std::collections::HashMap::new();
    for i in prefs.global_keys() {
        let key = &prefs.keys[i];
        if key.is_empty() {
            continue;
        }
        let Ok(short) = keys.register(key) else {
            return Wake::Search;
        };
        bindings.insert(i, short);
    }
    let tray = if prefs.tray {
        let Ok(t) = integration::tray(wake) else {
            return Wake::Search;
        };
        Some(t)
    } else if prefs.keys[0].is_empty() {
        return Wake::Search;
    } else {
        None
    };
    loop {
        match platform::next(event) {
            Signal::Instance => return Wake::Search,
            Signal::Quit => return Wake::Quit,
            Signal::Action => {
                for action in integration::actions(Some(&keys), &bindings, tray.as_ref()) {
                    match action {
                        Action::Search => return Wake::Search,
                        Action::Clipboard => {
                            return Wake::Clipboard(possu_platform::clipboard::paste_target());
                        }
                        Action::Screenshot => {
                            if !system::screen_clip(system::CaptureMode::Screenshot) {
                                return Wake::Search;
                            }
                        }
                        Action::Settings => return Wake::Settings,
                        Action::Index => return Wake::Index,
                        Action::Quit => return Wake::Quit,
                        Action::Direct(n) => {
                            if let Some(path) = prefs.direct.get(n)
                                && !system::shell_open(path)
                            {
                                return Wake::Search;
                            }
                        }
                    }
                }
            }
        }
    }
}

pub(super) fn incoming() -> bool {
    std::env::args_os().any(|arg| arg == HANDOFF)
}
const LIMIT: usize = 8 * 1024 * 1024;
// The anonymous pipes carry session data only. Never put user paths,
// clipboard contents or search terms in arguments, logs or temporary files.
pub(super) fn receive() -> io::Result<(possu_platform::instance::WakeEvent, Session)> {
    let mut input = io::stdin().lock();
    let mut pid = [0; 4];
    input.read_exact(&mut pid)?;
    let parent = platform::parent(u32::from_le_bytes(pid))?;
    let event = instance::join()?;
    let mut size = [0; 4];
    input.read_exact(&mut size)?;
    let n = u32::from_le_bytes(size) as usize;
    if n > LIMIT {
        return Err(invalid());
    }
    let mut data = vec![0; n];
    input.read_exact(&mut data)?;
    let session = Session::decode(&data)?;
    io::stdout().write_all(b"ready\n")?;
    io::stdout().flush()?;
    let mut commit = [0];
    input.read_exact(&mut commit)?;
    if commit != [1] || !platform::exited(&parent) {
        return Err(invalid());
    }
    Ok((event, session))
}
fn prepare(session: Session) -> io::Result<std::process::ChildStdin> {
    let data = session.encode();
    if data.len() > LIMIT {
        return Err(invalid());
    }
    let mut child = Command::new(std::env::current_exe()?)
        .arg(HANDOFF)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut pipe = child.stdin.take().ok_or_else(invalid)?;
    pipe.write_all(&std::process::id().to_le_bytes())?;
    pipe.write_all(&(data.len() as u32).to_le_bytes())?;
    pipe.write_all(&data)?;
    let mut ready = [0; 6];
    child
        .stdout
        .take()
        .ok_or_else(invalid)?
        .read_exact(&mut ready)?;
    if &ready != b"ready\n" {
        return Err(invalid());
    }
    Ok(pipe)
}
impl Launcher {
    pub(super) fn schedule_standby(&mut self) {
        if !self.low_memory || !self.prefs.low_memory || !self.prefs.standby || crate::visual() {
            return;
        }
        let epoch = self.hide_epoch;
        let h = self.handle.clone();
        thread::spawn(move || {
            thread::sleep(IDLE);
            h.update(move |s, _| {
                if s.hide_epoch != epoch
                    || !s.can_hide()
                    || !s.settings_error.is_empty()
                    || s.loading
                {
                    return;
                }
                let mut session = Session {
                    pins: s.pinned.clone(),
                    clips: s.clips.pinned.clone(),
                    ..Default::default()
                };
                if s.prefs.keep_query && !s.clips.active {
                    session.query = s.query.text.clone();
                    session.tab = s.tab;
                }
                let h = s.handle.clone();
                thread::spawn(move || {
                    if let Ok(mut pipe) = prepare(session) {
                        h.update(move |s, _| {
                            // A show during process startup cancels the handoff by closing stdin.
                            if s.hide_epoch == epoch && pipe.write_all(&[1]).is_ok() {
                                s.handle.quit();
                            }
                        });
                    }
                });
            });
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn session_roundtrip() {
        let mut session = Session {
            query: "中文\n😀".into(),
            tab: 2,
            ..Default::default()
        };
        session
            .pins
            .insert(platform::decode_path(&[65, 0, 0, 0xd8, 66, 0]).unwrap());
        session.clips.insert("id".into());
        let bytes = session.encode();
        let copy = Session::decode(&bytes).unwrap();
        assert_eq!(session.pins, copy.pins);
        assert_eq!(session.clips, copy.clips);
        assert_eq!(session.query, copy.query);
        assert_eq!(session.tab, copy.tab);
        assert!(Session::decode(&bytes[..bytes.len() - 1]).is_err());
    }
}
