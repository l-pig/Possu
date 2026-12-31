//! Platform-independent data, time formatting and process accounting.
#![forbid(unsafe_code)]
pub mod brand;
pub mod commands;
#[cfg(feature = "preferences")]
pub mod preferences;
pub mod process;
pub mod resources;
pub mod shell;
pub mod time;

#[cfg(feature = "release")]
pub mod release;
