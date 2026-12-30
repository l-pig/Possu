//! Shared read-only volume protocol for inherited pipes and the optional service.
//! Frames have fixed-width fields. Never accept raw IOCTL codes or device paths.
use super::*;
use std::{
    io::{Read, Write},
    process::{Child, Command, Stdio},
    sync::Mutex,
};
const LIMIT: usize = 1024 * 1024;
static ENABLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Only executables implementing FLAG may opt in. Never respawn arbitrary library hosts.
pub fn enable() {
    ENABLED.store(true, std::sync::atomic::Ordering::Relaxed)
}
pub(super) fn enabled() -> bool {
    ENABLED.load(std::sync::atomic::Ordering::Relaxed)
}
pub const FLAG: &str = "--possu-volume-reader";
pub(super) enum Reader {
    Child(Child),
    #[cfg(feature = "index-service")]
    Service(service::Pipe),
}
impl Drop for Reader {
    fn drop(&mut self) {
        match self {
            Self::Child(child) => {
                drop(child.stdin.take());
                let _ = child.wait();
            }
            #[cfg(feature = "index-service")]
            Self::Service(pipe) => pipe.assume_flushed(),
        }
    }
}
fn number(r: &mut dyn Read) -> io::Result<u32> {
    let mut b = [0; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}
pub(super) fn spawn(path: &Path) -> io::Result<(VolumeFile, bool, u32)> {
    let reader = Reader::Child(
        Command::new(std::env::current_exe()?)
            .args([FLAG.as_ref(), path.as_os_str()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?,
    );
    handshake(reader)
}
pub(super) fn handshake(mut reader: Reader) -> io::Result<(VolumeFile, bool, u32)> {
    let out: &mut dyn Read = match &mut reader {
        Reader::Child(child) => child.stdout.as_mut().ok_or_else(invalid)?,
        #[cfg(feature = "index-service")]
        Reader::Service(pipe) => pipe,
    };
    if number(out)? != u32::from_le_bytes(*b"PSV1") {
        return Err(invalid());
    }
    let limited = number(out)? != 0;
    let serial = number(out)?;
    Ok((
        VolumeFile(Backend::Reader(Mutex::new(reader))),
        limited,
        serial,
    ))
}
pub(super) fn request(
    reader: &Mutex<Reader>,
    op: u8,
    start: u64,
    id: u64,
    out: &mut [u8],
) -> io::Result<usize> {
    if out.len() > LIMIT {
        return Err(invalid());
    }
    let mut reader = reader.lock().map_err(|_| invalid())?;
    let mut frame = [0u8; 21];
    frame[0] = op;
    frame[1..9].copy_from_slice(&start.to_le_bytes());
    frame[9..17].copy_from_slice(&id.to_le_bytes());
    frame[17..].copy_from_slice(&(out.len() as u32).to_le_bytes());
    let response: &mut dyn Read = match &mut *reader {
        Reader::Child(child) => {
            child
                .stdin
                .as_mut()
                .ok_or_else(invalid)?
                .write_all(&frame)?;
            child.stdout.as_mut().ok_or_else(invalid)?
        }
        #[cfg(feature = "index-service")]
        Reader::Service(pipe) => {
            pipe.write_all(&frame)?;
            pipe
        }
    };
    let n = number(response)? as usize;
    response.read_exact(out.get_mut(..n).ok_or_else(invalid)?)?;
    Ok(n)
}
pub fn serve(path: &Path) -> io::Result<()> {
    let (file, limited, serial) = open_local(path)?;
    serve_stream(
        file,
        limited,
        serial,
        io::stdin().lock(),
        io::stdout().lock(),
    )
}
pub(super) fn serve_stream(
    file: VolumeFile,
    limited: bool,
    serial: u32,
    mut r: impl Read,
    mut w: impl Write,
) -> io::Result<()> {
    w.write_all(b"PSV1")?;
    w.write_all(&(limited as u32).to_le_bytes())?;
    w.write_all(&serial.to_le_bytes())?;
    w.flush()?;
    let mut bytes = vec![0; LIMIT];
    let mut op = [0; 1];
    while r.read(&mut op)? != 0 {
        let mut start = [0; 8];
        let mut id = [0; 8];
        r.read_exact(&mut start)?;
        r.read_exact(&mut id)?;
        let start = u64::from_le_bytes(start);
        let len = number(&mut r)? as usize;
        let id = u64::from_le_bytes(id);
        let out = bytes.get_mut(..len).ok_or_else(invalid)?;
        let n = match op[0] {
            0 if len == 128 && start == 0 && id == 0 => {
                control(&file, FSCTL_QUERY_USN_JOURNAL, &(), out)?
            }
            1 if !limited && id == 0 && len == LIMIT => enumerate(&file, start, out)?.unwrap_or(0),
            2 if start <= i64::MAX as u64 && [4096, 128 * 1024, LIMIT].contains(&len) => {
                changes(&file, limited, start as i64, id, out)?
            }
            _ => return Err(invalid()),
        };
        w.write_all(&(n as u32).to_le_bytes())?;
        w.write_all(&out[..n])?;
        w.flush()?;
    }
    Ok(())
}

#[test]
fn reject_unbounded_and_unknown_frames() {
    for (op, len) in [(255, 128u32), (1, 1), (2, u32::MAX), (0, 1024)] {
        let mut frame = [0u8; 21];
        frame[0] = op;
        frame[17..].copy_from_slice(&len.to_le_bytes());
        let file = VolumeFile(Backend::Local(
            fs::File::open(std::env::current_exe().unwrap()).unwrap(),
        ));
        let mut response = Vec::new();
        assert_eq!(
            serve_stream(file, false, 1, &frame[..], &mut response)
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(response.len(), 12);
    }
}
