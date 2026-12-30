//! Keep the existing per-user entry names so upgrades never create a second entry.
use std::io;

pub fn is_supported() -> bool {
    cfg!(feature = "desktop")
}

#[cfg(feature = "desktop")]
pub use user::{login_enabled, set_login};
#[cfg(feature = "desktop")]
mod user {
    use super::*;
    use auto_launch::{AutoLaunch, AutoLaunchBuilder, WindowsEnableMode};
    const ID: &str = "Possu";
    fn entry() -> io::Result<AutoLaunch> {
        let exe = std::env::current_exe()?;
        let path = exe.to_str().ok_or(io::ErrorKind::InvalidData)?;
        if path.contains(['\r', '\n']) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        AutoLaunchBuilder::new()
            .set_app_name(ID)
            .set_app_path(path)
            .set_args(&["--background"])
            .set_windows_enable_mode(WindowsEnableMode::CurrentUser)
            .build()
            .map_err(io::Error::other)
    }

    // auto-launch 0.6.1 scopes enable() only. Its status and disable() also
    // access machine-wide registrations, even when configured for CurrentUser.
    pub fn login_enabled() -> bool {
        rightkit_autostart::windows_run::run_value_in_effect(ID).unwrap_or(false)
    }
    fn disable() -> io::Result<()> {
        use rightkit_autostart::windows_run::{RunOutcome, apply_run_value};
        // The install directory check only applies to enabling an installed copy.
        match apply_run_value(ID, ID, false) {
            RunOutcome::Removed => Ok(()),
            RunOutcome::Unavailable(code) | RunOutcome::RemoveFailed(code) => {
                Err(io::Error::from_raw_os_error(code))
            }
            outcome => Err(io::Error::other(format!(
                "Unexpected startup status {outcome:?}"
            ))),
        }
    }
    pub fn set_login(enabled: bool) -> io::Result<bool> {
        if enabled {
            entry()?.enable().map_err(io::Error::other)?;
        } else {
            disable()?;
        }
        Ok(login_enabled())
    }

    #[test]
    fn background_entry_uses_existing_identifier() {
        let spec = entry().unwrap();
        assert_eq!(spec.get_args(), ["--background"]);
        assert_eq!(
            std::path::Path::new(spec.get_app_path()),
            std::env::current_exe().unwrap()
        );
        assert_eq!(spec.get_app_name(), "Possu");
    }
}
#[cfg(not(feature = "desktop"))]
pub fn login_enabled() -> bool {
    false
}
#[cfg(not(feature = "desktop"))]
pub fn set_login(_: bool) -> io::Result<bool> {
    Err(io::ErrorKind::Unsupported.into())
}
