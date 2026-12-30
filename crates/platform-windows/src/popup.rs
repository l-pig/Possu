//! CPUI owns the dialogs. A separate invocation avoids nesting two winit event
//! loops in the editor and also works when the capture window failed to open.
#[cfg(feature = "visual-test")]
mod fixtures;
#[cfg(feature = "visual-test")]
pub use fixtures::Popup;

#[cfg(feature = "capture")]
pub use capture::*;

#[cfg(feature = "capture")]
mod capture {
    use crate::{
        paths,
        standby::{Pump, Signal},
    };
    use std::{
        io::{self, Read, Write},
        path::PathBuf,
        process::{Command, Stdio},
    };

    #[cfg(test)]
    pub(crate) const CAPTURE_TITLE: *const u16 = windows_sys::w!("Possu Capture");
    pub const FLAG: &str = "--possu-dialog";

    pub enum Request {
        Error(String),
        Warning(String),
        Png,
        Mp4,
    }

    pub struct Destination {
        pub path: PathBuf,
        pub replace: bool,
    }
    impl Destination {
        pub(crate) fn write(
            &self,
            write: impl FnOnce(&mut std::fs::File) -> io::Result<()>,
        ) -> io::Result<()> {
            let parent = self.path.parent().ok_or(io::ErrorKind::InvalidInput)?;
            let mut temp = tempfile::NamedTempFile::new_in(parent)?;
            write(temp.as_file_mut())?;
            temp.as_file().sync_all()?;
            if self.replace {
                temp.persist(&self.path)?;
            } else {
                temp.persist_noclobber(&self.path)?;
            }
            Ok(())
        }
    }

    // Text and paths stay off the command line. Preserve non-Unicode paths.
    pub fn serve(show: impl FnOnce(Request) -> io::Result<Option<Destination>>) -> io::Result<()> {
        let mut data = String::new();
        io::stdin().take(65536).read_to_string(&mut data)?;
        let request = match data.as_str() {
            "png" => Request::Png,
            "mp4" => Request::Mp4,
            _ if data.starts_with("error:") => Request::Error(data[6..].into()),
            _ if data.starts_with("warn:") => Request::Warning(data[5..].into()),
            _ => return Err(io::ErrorKind::InvalidInput.into()),
        };
        if let Some(dest) = show(request)? {
            let mut out = io::stdout().lock();
            out.write_all(&[u8::from(dest.replace)])?;
            out.write_all(&paths::encode_path(&dest.path))?;
            out.flush()?;
        }
        Ok(())
    }

    pub(crate) fn ask(request: Request) -> io::Result<Option<Destination>> {
        let text = match request {
            Request::Error(s) => format!("error:{s}"),
            Request::Warning(s) => format!("warn:{s}"),
            Request::Png => "png".into(),
            Request::Mp4 => "mp4".into(),
        };
        let mut child = Command::new(std::env::current_exe()?)
            .arg(FLAG)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        // Keep processing paints and close notifications while waiting.
        let pump = Pump::default();
        let wake = pump.waker();
        let worker = std::thread::spawn(move || {
            let sent = child.stdin.take().unwrap().write_all(text.as_bytes());
            let output = child.wait_with_output();
            wake();
            sent.and(output)
        });
        if matches!(pump.wait(), Signal::Quit) {
            return Ok(None);
        }
        let output = worker
            .join()
            .map_err(|_| io::Error::other("弹窗进程异常"))??;
        if !output.status.success() {
            return Err(io::Error::other("无法打开 Possu 弹窗"));
        }
        let Some((&replace, raw)) = output.stdout.split_first() else {
            return Ok(None);
        };
        let path = paths::decode_path(raw)?;
        if replace > 1 || !path.is_absolute() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(Some(Destination {
            path,
            replace: replace == 1,
        }))
    }
}

#[cfg(all(test, feature = "capture"))]
#[test]
fn destination_requires_explicit_overwrite_and_successful_encode() {
    use std::{
        fs,
        io::{self, Write},
    };
    let dir = tempfile::tempdir().unwrap();
    let mut dest = Destination {
        path: dir.path().join("capture.png"),
        replace: false,
    };
    fs::write(&dest.path, b"late").unwrap();
    assert!(dest.write(|file| file.write_all(b"new")).is_err());
    assert_eq!(fs::read(&dest.path).unwrap(), b"late");
    dest.replace = true;
    assert!(
        dest.write(|file| {
            file.write_all(b"partial")?;
            Err(io::Error::other("test"))
        })
        .is_err()
    );
    assert_eq!(fs::read(&dest.path).unwrap(), b"late");
    dest.write(|file| file.write_all(b"new")).unwrap();
    assert_eq!(fs::read(&dest.path).unwrap(), b"new");
}
