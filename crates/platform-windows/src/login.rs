use windows_registry::CURRENT_USER;

const APP: &str = "Possu";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

pub fn login_enabled() -> bool {
    CURRENT_USER
        .open(RUN)
        .and_then(|k| k.get_string(APP))
        .is_ok_and(|cmd| !cmd.is_empty())
        && !CURRENT_USER
            .open(APPROVED)
            .and_then(|k| k.get_value(APP))
            .is_ok_and(|v| v.first().is_some_and(|b| b & 1 != 0))
}
pub fn set_login(enabled: bool) -> Result<bool, Box<dyn std::error::Error>> {
    let key = CURRENT_USER.create(RUN)?;
    if enabled {
        let exe = std::env::current_exe()?;
        let path = exe.to_str().ok_or("invalid executable path")?;
        key.set_string(APP, format!(r#""{path}" "--background""#))?;
    } else {
        key.remove_value(APP)?;
    }
    Ok(login_enabled())
}
