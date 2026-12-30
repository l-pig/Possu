use std::path::PathBuf;

pub fn default_roots() -> Vec<(PathBuf, bool)> {
    use known_folders::{KnownFolder, get_known_folder_path};
    [
        (KnownFolder::Programs, true),
        (KnownFolder::CommonPrograms, true),
        (KnownFolder::Desktop, false),
        (KnownFolder::PublicDesktop, false),
        (KnownFolder::Documents, false),
        (KnownFolder::Downloads, false),
    ]
    .into_iter()
    .filter_map(|(folder, menu)| get_known_folder_path(folder).map(|path| (path, menu)))
    .collect()
}

pub fn lock_workstation() -> bool {
    sysctrlcmd::SystemCommandsImpl::lock().is_ok()
}
