// ── paths.rs ──────────────────────────────────────────────────────────────
//
// Shared path-derivation helper. Previously reimplemented independently in
// ini.rs, store.rs, updater.rs, tuning.rs, patches.rs, calligraphy.rs, and
// accounts.rs.

use std::path::{Path, PathBuf};

/// Refuses an exe with no `MHServerEmu.dll` beside it, such as the game client. Empty means none is set.
pub(crate) fn check_server_exe(server_exe: &str) -> Result<(), String> {
    if server_exe.is_empty() || server_dir(server_exe)?.join("MHServerEmu.dll").is_file() {
        return Ok(());
    }
    Err("This isn't the MHServerEmu server. Pick MHServerEmu.exe from the folder that has MHServerEmu.dll.".into())
}

/// Returns the directory containing `server_exe`.
pub(crate) fn server_dir(server_exe: &str) -> Result<PathBuf, String> {
    Path::new(server_exe)
        .parent()
        .map(|p| p.to_path_buf())
        .ok_or_else(|| "Cannot determine server directory from exe path".to_string())
}
