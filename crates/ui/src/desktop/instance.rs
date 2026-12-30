//! One CPUI endpoint for the regular launcher, standby and basic builds.
use cpui_desktop::{Acquired, SingleInstance};

pub(super) const ID: &str = "com.possu.launcher";

/// Prevent another launch from claiming the endpoint between the outgoing
/// renderer exiting and its standby child taking ownership. Never write session
/// data here. The OS releases the lock on every exit, including a crash.
pub(super) fn transition() -> std::io::Result<std::fs::File> {
    let dir = possu_platform::paths::config_dir().ok_or(std::io::ErrorKind::NotFound)?;
    std::fs::create_dir_all(&dir)?;
    lock(&dir.join("launcher.lock"))
}

fn lock(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    let file = std::fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)?;
    file.lock()?;
    Ok(file)
}

pub(super) fn start() -> Result<Acquired, cpui_desktop::Error> {
    let _transition = transition().ok();
    SingleInstance::acquire(ID)
}

const STOP: &str = "--possu-update-stop";

pub fn stop_for_update() -> bool {
    let Some(root) = possu_core::resources::root() else {
        return false;
    };
    matches!(
        SingleInstance::acquire_with(ID, [std::ffi::OsString::from(STOP), root.into_os_string()]),
        Ok(Acquired::Forwarded)
    )
}

#[derive(PartialEq, Eq)]
pub(super) enum Request {
    Show,
    Stop,
    None,
}

pub(super) fn requested(endpoint: &SingleInstance) -> Request {
    let mut request = Request::None;
    for a in endpoint.activations() {
        if let [flag, path] = a.args()
            && flag == STOP
        {
            if let Some(root) = possu_core::resources::root()
                && root.as_os_str() == path
                && let Ok(file) = std::fs::File::open(root.join(".update.lock"))
                && matches!(
                    file.try_lock_shared(),
                    Err(std::fs::TryLockError::WouldBlock)
                )
            {
                return Request::Stop;
            }
        } else if !a.args().iter().any(|v| v == "--background") {
            request = Request::Show;
        }
    }
    request
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn launch_during_handoff_reaches_new_endpoint() {
        use std::{sync::mpsc, time::Duration};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("transition.lock");
        let id = format!("com.possu.test.{}", std::process::id());
        let acquire = || match SingleInstance::acquire_with(&id, ["--background"]).unwrap() {
            Acquired::Held(s) => s,
            _ => panic!("endpoint already in use"),
        };
        let old = acquire();
        let guard = lock(&path).unwrap();
        drop(old);
        let (send, receive) = mpsc::channel();
        std::thread::scope(|scope| {
            let forwarded = scope.spawn(|| {
                let _lock = lock(&path).unwrap();
                for arg in ["--background", "--show"] {
                    assert!(matches!(
                        SingleInstance::acquire_with(&id, [arg]),
                        Ok(Acquired::Forwarded)
                    ));
                }
            });
            let new = acquire();
            new.wake_with(cpui::Waker::new(move || {
                let _ = send.send(());
            }));
            drop(guard);
            for _ in 0..2 {
                receive.recv_timeout(Duration::from_secs(5)).unwrap();
            }
            forwarded.join().unwrap();
            assert!(requested(&new) == Request::Show);
            assert!(requested(&new) == Request::None);
        });
    }
}
