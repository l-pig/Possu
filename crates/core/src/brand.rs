//! Possu • Stitch fdb41513ee5647b79180cd54b40895a5, shared sRGB interface colors.
pub const BRAND: u32 = 0xff7eb6;
pub const ON_BRAND: u32 = 0x1a121b;
pub const BRAND_HOVER: u32 = 0xf25c9d;
pub const ACCENT_LIGHT: u32 = 0xc81e6e;
pub const ACCENT_DARK: u32 = 0xff8ec2;
pub const SELECTED_LIGHT: u32 = 0xfff0f6;
pub const SELECTED_DARK: u32 = 0x38283a;
pub const CAPTURE_FOCUS: u32 = 0xe11d74;
pub const CAPTURE_INK: u32 = 0xbe185d;
pub const CAPTURE_ON_DARK: u32 = 0xff8ec2;
pub const CAPTURE_TINT: u32 = 0xffeaf2;
pub const CAPTURE_TINT_DARK: u32 = 0x3e293c;

// Do not inline TTF byte arrays into both the editor and launcher.
#[cfg(feature = "fonts")]
#[cfg_attr(not(feature = "distribution"), inline(never))]
pub fn harmony_regular() -> &'static [u8] {
    crate::asset!("assets/fonts/harmonyos-sans/HarmonyOS_Sans_SC_Regular.ttf")
}
#[cfg(feature = "fonts")]
#[cfg_attr(not(feature = "distribution"), inline(never))]
pub fn harmony_medium() -> &'static [u8] {
    crate::asset!("assets/fonts/harmonyos-sans/HarmonyOS_Sans_SC_Medium.ttf")
}
#[cfg(feature = "fonts")]
#[cfg_attr(not(feature = "distribution"), inline(never))]
pub fn harmony_bold() -> &'static [u8] {
    crate::asset!("assets/fonts/harmonyos-sans/HarmonyOS_Sans_SC_Bold.ttf")
}
