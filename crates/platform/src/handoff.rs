//! Transfer ownership of the launcher without looking up a process by PID.
//! Only the parent holds the writing end. EOF after commit means it has exited.
use std::{
    io::{self, Read, Write},
    process::ChildStdin,
    sync::{OnceLock, mpsc},
    time::Duration,
};

const COMMIT: u8 = 1;
pub fn commit(mut pipe: ChildStdin) -> io::Result<()> {
    // Static items are not dropped at shutdown. The OS closes this pipe only
    // when the old process actually goes away, after it releases its hotkeys.
    static LIFETIME: OnceLock<ChildStdin> = OnceLock::new();
    if LIFETIME.get().is_some() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    pipe.write_all(&[COMMIT])?;
    LIFETIME
        .set(pipe)
        .map_err(|_| io::ErrorKind::AlreadyExists.into())
}

fn confirmed(mut input: impl Read) -> io::Result<()> {
    let mut byte = [0];
    input.read_exact(&mut byte)?;
    if byte[0] != COMMIT || input.read(&mut byte)? != 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}
pub fn wait(input: impl Read + Send + 'static) -> io::Result<()> {
    let (send, recv) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("possu-handoff".into())
        .spawn(move || {
            let _ = send.send(confirmed(input));
        })?;
    recv.recv_timeout(Duration::from_secs(15))
        .map_err(|_| io::ErrorKind::TimedOut)?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancel_and_bad_commit_never_activate() {
        for input in [vec![], vec![0], vec![1, 2]] {
            assert!(confirmed(input.as_slice()).is_err())
        }
    }
    #[test]
    fn commit_requires_the_writer_to_close() {
        let (r, mut w) = io::pipe().unwrap();
        let (tx, rx) = mpsc::channel();
        w.write_all(&[COMMIT]).unwrap();
        std::thread::spawn(move || tx.send(wait(r)).unwrap());
        assert!(matches!(
            rx.recv_timeout(Duration::from_millis(50)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        drop(w);
        rx.recv_timeout(Duration::from_secs(3)).unwrap().unwrap();
    }
}
