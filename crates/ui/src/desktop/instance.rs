use possu_platform::instance::WakeEvent;
pub(super) use possu_platform::instance::{Instance, join, start};
pub(super) fn listen(event: WakeEvent, handle: super::AppHandle) {
    std::thread::spawn(move || {
        while possu_platform::instance::wait(&event) {
            handle.update(|s, tx| {
                s.retry_shortcuts();
                s.show(tx);
            });
        }
    });
}
