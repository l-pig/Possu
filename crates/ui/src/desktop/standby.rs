//! Before creating a renderer, a hidden launcher only needs a shortcut message
//! window, a tray and the single-instance event. A renderer that has already
//! run hands these responsibilities to a fresh copy of the same executable.
use super::*;
use integration::Action;
use possu_platform::clipboard::{self as history, Item};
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
    entries: Vec<Item>,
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
        history::encode_entries(&mut out, &self.entries, &self.clips);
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
        let (entries, clips) = history::decode_entries(input)?;
        Ok(Self {
            entries,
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
    endpoint: &cpui_desktop::SingleInstance,
    prefs: &settings::Preferences,
    handle: &AppHandle,
) -> Wake {
    // Release the standby registrations before mounting the main window.
    let pump = platform::Pump::default();
    let wake = cpui::Waker::new(pump.waker());
    endpoint.wake_with(handle.standby_waker(wake.clone()));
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
        match instance::requested(endpoint) {
            instance::Request::Stop => return Wake::Quit,
            instance::Request::Show => return Wake::Search,
            instance::Request::None => {}
        }
        match pump.wait() {
            Signal::Quit => return Wake::Quit,
            Signal::Action => {
                for action in integration::actions(Some(&keys), &bindings, tray.as_ref()) {
                    match action {
                        Action::Search => return Wake::Search,
                        Action::Command(crate::commands::Command::Clipboard) => {
                            return Wake::Clipboard(possu_platform::clipboard::paste_target());
                        }
                        Action::Command(tool) => {
                            if !system::screen_clip(tool) {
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
// File paths may expand to twice their in-memory byte count in UTF-16.
const LIMIT: usize = 8 * 1024 * 1024 + 2 * history::MAX_BYTES;
// The anonymous pipes carry session data only. Never put user paths,
// clipboard contents or search terms in arguments, logs or temporary files.
pub(super) fn receive() -> io::Result<(std::fs::File, Session)> {
    let mut input = io::stdin().lock();
    let mut size = [0; 4];
    input.read_exact(&mut size)?;
    let n = u32::from_le_bytes(size) as usize;
    if n > LIMIT {
        return Err(invalid());
    }
    let mut data = vec![0; n];
    input.read_exact(&mut data)?;
    let mut session = Session::decode(&data)?;
    drop(data);
    let transition = instance::transition()?;
    io::stdout().write_all(b"ready\n")?;
    io::stdout().flush()?;
    drop(input);
    possu_platform::handoff::wait(io::stdin())?;
    history::restore(std::mem::take(&mut session.entries));
    Ok((transition, session))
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
        if self.instance.is_none()
            || !self.low_memory
            || !self.prefs.low_memory
            || !self.prefs.standby
            || crate::visual()
        {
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
                    if s.transform.is_none() {
                        session.query = s.query.text.clone();
                    }
                    session.tab = s.tab;
                }
                let h = s.handle.clone();
                thread::spawn(move || {
                    session.entries = history::snapshot();
                    if let Ok(pipe) = prepare(session) {
                        h.update(move |s, _| {
                            // A show during process startup cancels the handoff by closing stdin.
                            if s.hide_epoch == epoch
                                && possu_platform::handoff::commit(pipe).is_ok()
                            {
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
    use history::Content;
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
        session.clips.insert("1".into());
        for (i, content) in [
            Content::Text("测试".into()),
            Content::image(1, 1, vec![1, 2, 3, 4]).unwrap(),
            Content::Files(session.pins.iter().cloned().collect()),
        ]
        .into_iter()
        .enumerate()
        {
            session.entries.push(Item {
                id: i.to_string(),
                time: "10:00".into(),
                source: "Possu".into(),
                content,
            });
        }
        let bytes = session.encode();
        let copy = Session::decode(&bytes).unwrap();
        assert_eq!(copy.entries.len(), 3);
        for (a, b) in session.entries.iter().zip(&copy.entries) {
            assert!(a.content == b.content);
            assert_eq!(a.id, b.id);
        }
        assert_eq!(session.pins, copy.pins);
        assert_eq!(session.clips, copy.clips);
        assert_eq!(session.query, copy.query);
        assert_eq!(session.tab, copy.tab);
        assert!(Session::decode(&bytes[..bytes.len() - 1]).is_err());
    }
}
