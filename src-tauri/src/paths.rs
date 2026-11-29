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
    Err("MHServerEmu not detected. Select MHServerEmu.exe instead".into())
}

/// Refuses the server picked as the game, the other half of `check_server_exe`.
pub(crate) fn check_game_exe(game_exe: &str) -> Result<(), String> {
    match Path::new(game_exe).parent() {
        Some(dir) if dir.join("MHServerEmu.dll").is_file() => {
            Err("MHServerEmu detected. Select the game exe instead".into())
        }
        _ => Ok(()),
    }
}

/// Returns the directory containing `server_exe`.
pub(crate) fn server_dir(server_exe: &str) -> Result<PathBuf, String> {
    Path::new(server_exe)
        .parent()
        .map(|p| p.to_path_buf())
        .ok_or_else(|| "Cannot determine server directory from exe path".to_string())
}
