//! Wait on the tray and hotkey thread without a polling timer.
#![forbid(unsafe_code)]
use irondash_run_loop::RunLoop;
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};

pub use crate::paths::{decode_path, encode_path};
pub enum Signal {
    Quit,
    Action,
}

const IDLE: u8 = 0;
const WAITING: u8 = 1;
const READY: u8 = 2;

#[derive(Default)]
pub struct Pump {
    state: Arc<AtomicU8>,
}
impl Pump {
    pub fn waker(&self) -> impl Fn() + Send + Sync + 'static + use<> {
        let sender = RunLoop::current().new_sender();
        let state = Arc::downgrade(&self.state);
        move || {
            // A notification can also arrive inside a nested tray menu.
            let state = state.clone();
            sender.send(move || {
                if let Some(flag) = state.upgrade()
                    && flag.swap(READY, Ordering::AcqRel) == WAITING
                {
                    RunLoop::current().stop();
                }
            });
        }
    }
    pub fn wait(&self) -> Signal {
        // The callback runs on this thread, including while a modal menu
        // dispatches messages. Only stop a loop that is actually waiting.
        if self.state.swap(IDLE, Ordering::AcqRel) == READY {
            return Signal::Action;
        }
        self.state.store(WAITING, Ordering::Release);
        RunLoop::current().run();
        if self.state.swap(IDLE, Ordering::AcqRel) == READY {
            Signal::Action
        } else {
            Signal::Quit
        }
    }
}

#[test]
fn wake_from_worker_and_reenter() {
    let pump = Pump::default();
    for _ in 0..3 {
        let wake = pump.waker();
        std::thread::spawn(move || {
            wake();
            wake();
        })
        .join()
        .unwrap();
        assert!(matches!(pump.wait(), Signal::Action));
    }
}
