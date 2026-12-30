#![forbid(unsafe_code)]

#[cfg(feature = "capture")]
pub use possu_clipboard::copy;

pub fn foreground() -> Option<(u64, u32)> {
    let window = deskwing::windows::active().ok()??;
    (window.id != 0 && window.pid != 0).then_some((window.id, window.pid))
}
/// Confirm both identities just before submitting a single key batch.
/// Do not steal focus or release a modifier the user is holding down.
pub fn paste_if_focused(target: (u64, u32)) -> bool {
    use winput::{
        Action::{Press, Release},
        Input, Vk,
    };
    if target.0 == 0
        || target.1 == 0
        || target.1 == std::process::id()
        || [Vk::Control, Vk::Shift, Vk::Alt, Vk::LeftWin, Vk::RightWin]
            .into_iter()
            .any(Vk::is_down)
    {
        return false;
    }
    let keys = [
        (Vk::Control, Press),
        (Vk::V, Press),
        (Vk::V, Release),
        (Vk::Control, Release),
    ]
    .map(|(vk, action)| Input::from_vk(vk, action));
    (0..2).all(|_| foreground() == Some(target)) && winput::send_inputs(&keys) == keys.len() as u32
}
