//! The server needs the client's game data files in its own Data/Game. Copies them over
//! when they are missing, never replacing one that is there.

use std::path::{Path, PathBuf};

pub(crate) const FILES: [&str; 2] = ["Calligraphy.sip", "mu_cdata.sip"];

/// Size and CRC32 of each client's original `FILES`, in that order. Jarvis sends the CRC32s at login, so these
/// are what a server compares. Game builds never change, so this list doesn't either.
const ORIGINALS: [(&str, [(u64, u32); 2]); 3] = [
    ("1.48", [(41_904_297, 0x404d2b51), (26_507_218, 0xf9e199e1)]),
    ("1.52", [(47_001_699, 0xfefad0a7), (27_831_934, 0x3acc38d0)]),
    ("1.53", [(50_011_662, 0x7bf3d7c8), (28_488_519, 0x8a92dc5d)]),
];

/// The files missing from a Data/Game folder.
fn missing_in(game_dir: &Path) -> Vec<&'static str> {
    FILES.into_iter().filter(|f| !game_dir.join(f).is_file()).collect()
}

/// Copies the files `to` is missing from `from`. Each one goes to a .part file first, so a
/// copy that stops halfway never looks like a finished one. Returns the files copied.
fn copy_missing(from: &Path, to: &Path) -> Result<Vec<&'static str>, String> {
    let missing = missing_in(to);
    std::fs::create_dir_all(to).map_err(|e| format!("Cannot create {}: {e}", to.display()))?;
    for f in &missing {
        let part = to.join(format!("{f}.part"));
        std::fs::copy(from.join(f), &part).map_err(|e| format!("Cannot copy {f}: {e}"))?;
        std::fs::rename(&part, to.join(f)).map_err(|e| format!("Cannot copy {f}: {e}"))?;
    }
    Ok(missing)
}

/// Checks the exe first, so a client picked as the server never gets the files in its own folder.
pub(crate) fn server_game_dir(server_exe: &str) -> Result<PathBuf, String> {
    crate::paths::check_server_exe(server_exe)?;
    Ok(crate::paths::server_dir(server_exe)?.join("Data").join("Game"))
}

/// The client's Data/Game: searched up from the game exe, as `overlay::sip_candidates` does.
pub(crate) fn client_game_dir(game_exe: &str) -> Option<PathBuf> {
    Path::new(game_exe)
        .ancestors()
        .skip(1)
        .take(5)
        .map(|d| d.join("Data").join("Game"))
        .find(|d| missing_in(d).is_empty())
}

/// The files in `game_dir` that don't match `originals`.
fn changed_in(game_dir: &Path, originals: [(u64, u32); 2]) -> Vec<&'static str> {
    FILES.into_iter().zip(originals).filter(|(f, o)| crate::pak_manifest::local_copy(&game_dir.join(f)) != Some(*o)).map(|(f, _)| f).collect()
}

/// Which of the client's `FILES` aren't the game's originals. None for a client version we don't know.
#[tauri::command]
pub async fn changed_game_data(game_exe: String) -> Result<Vec<&'static str>, String> {
    tokio::task::spawn_blocking(move || {
        let version = crate::versions::client_version(&game_exe);
        let originals = ORIGINALS.iter().find(|(v, _)| Some(*v) == version).map(|(_, o)| *o);
        client_game_dir(&game_exe).zip(originals).map_or_else(Vec::new, |(dir, o)| changed_in(&dir, o))
    })
    .await
    .map_err(|e| e.to_string())
}

/// The client's root folder, which holds Data and UnrealEngine3. The exe's own folder when Data/Game isn't found.
#[tauri::command]
pub fn get_client_dir(game_exe: String) -> Result<String, String> {
    client_game_dir(&game_exe)
        .and_then(|d| d.ancestors().nth(2).map(Path::to_path_buf))
        .or_else(|| Path::new(&game_exe).parent().map(Path::to_path_buf))
        .map(|d| d.to_string_lossy().to_string())
        .ok_or_else(|| "Cannot find the game folder.".into())
}

#[tauri::command]
pub fn missing_game_data(server_exe: String) -> Result<Vec<&'static str>, String> {
    Ok(missing_in(&server_game_dir(&server_exe)?))
}

#[tauri::command]
pub async fn copy_game_data(game_exe: String, server_exe: String) -> Result<Vec<&'static str>, String> {
    let from = client_game_dir(&game_exe).ok_or("The game folder has no Calligraphy.sip and mu_cdata.sip")?;
    let to = server_game_dir(&server_exe)?;
    tokio::task::spawn_blocking(move || copy_missing(&from, &to)).await.map_err(|e| e.to_string())?
}

#[cfg(test)]
#[path = "../../tests/rust/test_game_data.rs"]
mod tests;
