//! Local-only read-only NTFS broker. The client never supplies a device name.
use super::*;
use interprocess::os::windows::{
    named_pipe::{DuplexPipeStream, PipeListenerOptions, pipe_mode},
    security_descriptor::SecurityDescriptor,
};
use std::{
    io::{Read, Write},
    os::windows::{fs::OpenOptionsExt, io::OwnedHandle},
    sync::Arc,
};
use windows_service::{
    service::{ServiceAccess, ServiceState},
    service_manager::{ServiceManager, ServiceManagerAccess},
};
use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OVERLAPPED;
pub const NAME: &str = "PossuIndex";
const PIPE: &str = r"\\.\pipe\Possu.Index.v1";
// Read/write data, read attributes and synchronize. Never grant CREATE_PIPE_INSTANCE.
const CLIENT: u32 = 0x100083;
pub(super) type Pipe = DuplexPipeStream<pipe_mode::Bytes>;

fn open_pipe(name: &str) -> io::Result<Pipe> {
    let file = fs::OpenOptions::new()
        .access_mode(CLIENT)
        .custom_flags(FILE_FLAG_OVERLAPPED)
        .security_qos_flags(0)
        .open(name)?;
    Pipe::try_from(OwnedHandle::from(file)).map_err(|_| invalid())
}
fn verify(pipe: &Pipe, pid: Option<u32>) -> io::Result<()> {
    if pid == Some(0) || Some(pipe.server_process_id()?) != pid {
        return Err(invalid());
    }
    Ok(())
}
pub(super) fn connect(path: &Path) -> io::Result<(VolumeFile, bool, u32)> {
    let [letter, b':', b'\\'] = path.as_os_str().as_encoded_bytes() else {
        return Err(invalid());
    };
    if !letter.is_ascii_alphabetic() {
        return Err(invalid());
    }
    let mut pipe = open_pipe(PIPE)?;
    let status = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)
        .and_then(|m| m.open_service(NAME, ServiceAccess::QUERY_STATUS))
        .and_then(|s| s.query_status())
        .map_err(io::Error::other)?;
    if status.current_state != ServiceState::Running {
        return Err(invalid());
    }
    verify(&pipe, status.process_id)?;
    pipe.write_all(&[b'P', b'S', b'I', b'1', *letter])?;
    let volume = helper::handshake(helper::Reader::Service(pipe))?;
    journal(&volume.0)?;
    Ok(volume)
}
pub fn descriptor(sid: &str) -> io::Result<SecurityDescriptor> {
    if !(sid.starts_with("S-1-5-21-") || sid.starts_with("S-1-12-1-"))
        || sid.split('-').count() != 8
        || !sid
            .split('-')
            .skip(4)
            .all(|s| s.bytes().all(|b| b.is_ascii_digit()) && s.parse::<u32>().is_ok())
    {
        return Err(invalid());
    }
    let acl = widestring::U16CString::from_str(format!("D:P(A;;GA;;;SY)(A;;0x{CLIENT:x};;;{sid})"))
        .map_err(|_| invalid())?;
    SecurityDescriptor::deserialize(&acl)
}
fn serve(mut pipe: &Pipe) -> io::Result<()> {
    let mut hello = [0; 5];
    pipe.read_exact(&mut hello)?;
    let [b'P', b'S', b'I', b'1', drive] = hello else {
        return Err(invalid());
    };
    if !drive.is_ascii_alphabetic() {
        return Err(invalid());
    }
    let path = format!("{}:\\", drive as char);
    let (file, limited, serial) = open_local(Path::new(&path))?;
    if limited {
        return Err(invalid());
    }
    helper::serve_stream(file, false, serial, pipe, pipe)
}
pub fn listen(sid: &str) -> io::Result<impl FnOnce() -> io::Result<()> + Send + 'static> {
    let listener = PipeListenerOptions::new()
        .path(PIPE)
        .accept_remote(false)
        .inheritable(false)
        .security_descriptor(Some(descriptor(sid)?))
        .create_duplex::<pipe_mode::Bytes>()?;
    Ok(move || {
        let sessions = Arc::new(());
        loop {
            let pipe = listener.accept()?;
            if Arc::strong_count(&sessions) > 32 {
                continue;
            }
            let session = sessions.clone();
            std::thread::Builder::new().spawn(move || {
                let _guard = session;
                let _ = serve(&pipe);
                pipe.assume_flushed();
            })?;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restricted_owner() {
        assert!(descriptor("S-1-5-21-1-2-3-1001").is_ok());
        for s in [
            "WD",
            "S-1-5-18",
            "S-1-5-21-1-2-3-1001)(A;;GA;;;WD",
            "S-1-12-1-1-2-3-",
        ] {
            assert!(descriptor(s).is_err());
        }
    }
    #[test]
    fn pipe_identity_and_read_only_frames() {
        let name = format!(r"\\.\pipe\Possu.Test.{}", std::process::id());
        let listener = PipeListenerOptions::new()
            .path(name.as_str())
            .accept_remote(false)
            .create_duplex::<pipe_mode::Bytes>()
            .unwrap();
        let t = std::thread::spawn(move || {
            let mut p = listener.accept().unwrap();
            p.write_all(b"PSV1\0\0\0\0\x17\0\0\0").unwrap();
            let mut request = [0; 21];
            p.read_exact(&mut request).unwrap();
            assert_eq!(&request[..17], &[0; 17]);
            assert_eq!(&request[17..], &128u32.to_le_bytes());
            p.write_all(&128u32.to_le_bytes()).unwrap();
            p.write_all(&[1; 128]).unwrap();
            p.flush().unwrap();
            let bad = listener.accept().unwrap();
            assert_eq!(serve(&bad).unwrap_err().kind(), io::ErrorKind::InvalidData);
        });
        let p = open_pipe(&name).unwrap();
        assert!(verify(&p, Some(1)).is_err());
        verify(&p, Some(std::process::id())).unwrap();
        let (file, limited, serial) = helper::handshake(helper::Reader::Service(p)).unwrap();
        assert!(!limited);
        assert_eq!(serial, 23);
        assert_eq!(journal(&file).unwrap().id, u64::from_le_bytes([1; 8]));
        let mut bad = open_pipe(&name).unwrap();
        bad.write_all(b"PSI1/").unwrap();
        t.join().unwrap();
    }

    #[test]
    fn absent_service_uses_existing_volume_reader() {
        let root = std::path::PathBuf::from(format!(r"{}\", std::env::var("SystemDrive").unwrap()));
        let (_, expected, serial) = open_local(&root).unwrap();
        if open_pipe(PIPE).is_err() {
            let (volume, limited, id) = open_volume(&root).unwrap();
            assert!(matches!(volume.0, Backend::Local(_)));
            assert_eq!((limited, id), (expected, serial));
        }
    }
}
