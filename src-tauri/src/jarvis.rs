//! Jarvis, Crypto137's client mod: a dinput8.dll beside the game exe. Detection, install and
//! remove, the patch pak a launch passes, and the login checks a local server will make.

use std::io::Read;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::config::{AppConfig, Server};

const DLL: &str = "dinput8.dll";
/// The tag every Jarvis build writes its log lines with.
const MARKER: &[u8] = b"[Jarvis]";
/// The About tab's version line. The compiler stores its version and commit beside it.
const VERSION_LINE: &[u8] = b"JARVIS %s (%s";
/// The file MHServerEmu loads as its patch pak, from its own Data/Game.
const SERVER_PATCH_PAK: &str = "patch.sip";

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DllStatus {
    /// No dinput8.dll beside the game.
    None,
    /// A dinput8.dll that isn't Jarvis. Never replaced or removed.
    Other,
    /// `target` is the client build it is for and `version` is "1.0.0-96ff754", as Jarvis sends it
    /// at login. None when they can't be read.
    Jarvis { target: Option<&'static str>, version: Option<String> },
}

fn is_jarvis(bytes: &[u8]) -> bool {
    bytes.windows(MARKER.len()).any(|w| w == MARKER)
}

/// "<version>-<commit>" from the strings around `VERSION_LINE`. Only there, since ImGui's own version
/// is in the dll too. None unless there is exactly one of each.
fn version_in(bytes: &[u8]) -> Option<String> {
    let at = bytes.windows(VERSION_LINE.len()).position(|w| w == VERSION_LINE)?;
    let near = &bytes[at.saturating_sub(256)..(at + 256).min(bytes.len())];
    let only = |matches: fn(&str) -> bool| {
        let mut found = near.split(|b| *b == 0).filter_map(|s| std::str::from_utf8(s).ok()).filter(|s| matches(s));
        found.next().filter(|_| found.next().is_none())
    };
    let version = only(|s| {
        s.split('.').count() == 3 && s.split('.').all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    })?;
    let commit = only(|s| s.len() >= 7 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))?;
    Some(format!("{version}-{commit}"))
}

fn status_of(bytes: &[u8]) -> DllStatus {
    if is_jarvis(bytes) {
        DllStatus::Jarvis { target: crate::versions::jarvis_target_in(bytes), version: version_in(bytes) }
    } else {
        DllStatus::Other
    }
}

/// Beside the exe itself. Jarvis is 64-bit only, so the Win32 sibling Force 32-bit runs never loads it.
fn dll_path(game_exe: &str) -> PathBuf {
    Path::new(game_exe).with_file_name(DLL)
}

pub(crate) fn status(game_exe: &str) -> DllStatus {
    if game_exe.is_empty() {
        return DllStatus::None;
    }
    std::fs::read(dll_path(game_exe)).map_or(DllStatus::None, |bytes| status_of(&bytes))
}

#[tauri::command]
pub fn jarvis_status(game_exe: String) -> DllStatus {
    status(&game_exe)
}

/// `file` is a Jarvis dll or its release zip. `version` is the linked version's, for a client whose
/// own can't be detected.
#[tauri::command]
pub fn install_jarvis(game_exe: String, version: String, file: String) -> Result<DllStatus, String> {
    let bytes = std::fs::read(&file).map_err(|e| format!("Cannot read {file}: {e}"))?;
    install_bytes(&game_exe, &version, bytes)
}

/// `bytes` is a Jarvis dll or its release zip, from a file or a verified download.
pub(crate) fn install_bytes(game_exe: &str, version: &str, bytes: Vec<u8>) -> Result<DllStatus, String> {
    let client = crate::versions::client_version(game_exe).unwrap_or(version);
    install(game_exe, client, bytes)
}

#[tauri::command]
pub async fn remove_jarvis(game_exe: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || remove(&game_exe)).await.map_err(|e| e.to_string())?
}

/// The Jarvis build for `client` in a release zip, which has one dinput8.dll per client build.
/// Goes by what each dll targets, not by its folder.
fn dll_from_zip(zip: &[u8], client: &str) -> Result<Vec<u8>, String> {
    if client.is_empty() {
        return Err("Set the version of this client first, so the right Jarvis can be picked from the zip.".into());
    }
    let bad = |e: &dyn std::fmt::Display| format!("Cannot read the zip: {e}");
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip)).map_err(|e| bad(&e))?;
    let mut any = false;
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|e| bad(&e))?;
        if !entry.enclosed_name().and_then(|p| p.file_name().map(|n| n.eq_ignore_ascii_case(DLL))).unwrap_or(false) {
            continue;
        }
        // Jarvis is under 1 MB. The cap stops a bad zip from filling memory.
        let mut dll = Vec::new();
        entry.take(32 << 20).read_to_end(&mut dll).map_err(|e| bad(&e))?;
        if let DllStatus::Jarvis { target, .. } = status_of(&dll) {
            if target == Some(client) {
                return Ok(dll);
            }
            any = true;
        }
    }
    Err(if any { format!("That zip has no Jarvis build for {client}.") } else { "That zip has no Jarvis build in it.".into() })
}

fn install(game_exe: &str, client: &str, mut bytes: Vec<u8>) -> Result<DllStatus, String> {
    if game_exe.is_empty() {
        return Err("Set the client first.".into());
    }
    if bytes.starts_with(b"PK\x03\x04") {
        bytes = dll_from_zip(&bytes, client)?;
    }
    if !is_jarvis(&bytes) {
        return Err("That file isn't a Jarvis build.".into());
    }
    if status(game_exe) == DllStatus::Other {
        return Err("The client folder already has a dinput8.dll that isn't Jarvis. Multiverse won't replace it.".into());
    }
    let dst = dll_path(game_exe);
    let part = dst.with_extension("dll.part");
    std::fs::write(&part, &bytes).and_then(|_| std::fs::rename(&part, &dst)).map_err(|e| {
        let _ = std::fs::remove_file(&part);
        format!("Cannot copy Jarvis: {e}. Close the game if it's running.")
    })?;
    Ok(status_of(&bytes))
}

fn remove(game_exe: &str) -> Result<(), String> {
    match status(game_exe) {
        DllStatus::None => Ok(()),
        DllStatus::Other => Err("The dinput8.dll in the client folder isn't Jarvis, so Multiverse leaves it alone.".into()),
        DllStatus::Jarvis { .. } => crate::recycle::recycle(&dll_path(game_exe))
            .map_err(|e| format!("Cannot remove Jarvis: {e}. Close the game if it's running.")),
    }
}

// ── Patch paks ───────────────────────────────────────────────────────────────

/// A name Jarvis can load from the client's Data/Game: a .sip file name with no spaces, since
/// launch arguments split on whitespace, and no folders, which are untested.
pub(crate) fn check_pak_name(name: &str) -> Result<(), String> {
    if name.chars().any(|c| c.is_whitespace() || c == '/' || c == '\\') {
        return Err(format!("The patch pak name \"{name}\" can't have spaces or folders."));
    }
    if !name.to_ascii_lowercase().ends_with(".sip") || name.len() <= 4 {
        return Err(format!("The patch pak name \"{name}\" must be a .sip file name."));
    }
    Ok(())
}

/// A usable name, and a file by that name in the client's Data/Game.
fn check_client_pak(game_exe: &str, name: &str) -> Result<(), String> {
    check_pak_name(name)?;
    let dir = crate::game_data::client_game_dir(game_exe).ok_or("Cannot find the client's Data/Game folder.")?;
    if !dir.join(name).is_file() {
        return Err(format!("No patch pak named '{name}' found in {}.", dir.display()));
    }
    Ok(())
}

/// Run when a remote profile is saved, so a missing pak shows there and not first at launch.
#[tauri::command]
pub fn check_patch_pak(game_exe: String, name: String) -> Result<(), String> {
    check_client_pak(&game_exe, &name)
}

/// The client's copy of a local server's patch.sip. One per linked version, so versions that
/// share a client folder keep their own.
fn local_pak_name(linked_id: &str) -> String {
    let id: String = linked_id.chars().filter(char::is_ascii_alphanumeric).take(8).collect();
    format!("multiverse-{}.sip", if id.is_empty() { "local" } else { &id })
}

/// Copies the server's patch.sip to `client_game/name` when that copy is missing or differs in
/// size or modified time (a copy keeps the modified time). Removes the copy when the server has
/// none. Returns whether there is a pak to pass.
fn sync_local_pak(server_game: &Path, client_game: &Path, name: &str) -> Result<bool, String> {
    let src = server_game.join(SERVER_PATCH_PAK);
    let dst = client_game.join(name);
    let Ok(src_meta) = std::fs::metadata(&src) else {
        let _ = std::fs::remove_file(&dst);
        return Ok(false);
    };
    let same = std::fs::metadata(&dst)
        .is_ok_and(|d| d.len() == src_meta.len() && d.modified().ok() == src_meta.modified().ok());
    if !same {
        let part = client_game.join(format!("{name}.part"));
        std::fs::copy(&src, &part).and_then(|_| std::fs::rename(&part, &dst)).map_err(|e| {
            let _ = std::fs::remove_file(&part);
            format!("Cannot copy the server's patch.sip to the client: {e}")
        })?;
    }
    Ok(true)
}

// ── Login checks ─────────────────────────────────────────────────────────────

/// Why this client would be turned away by a server that requires Jarvis, or None.
fn jarvis_problem(jarvis: &DllStatus, client: Option<&str>, force_32bit: bool) -> Option<String> {
    match jarvis {
        DllStatus::None => Some("Install it in Settings under Linked versions.".into()),
        DllStatus::Other => Some("The dinput8.dll in the client folder isn't Jarvis.".into()),
        DllStatus::Jarvis { target: Some(t), .. } if client.is_some_and(|c| c != *t) => {
            Some(format!("The installed Jarvis is for {t}, not this {} client.", client.unwrap_or_default()))
        }
        _ if force_32bit => Some("Jarvis only loads in the 64-bit client. Turn off Force 32-bit client in Settings.".into()),
        _ => None,
    }
}

/// Why AllowedJarvisVersions (";" between versions, empty allows any) would refuse this Jarvis, or
/// None. A version that can't be read isn't refused.
fn version_problem(jarvis: &DllStatus, allowed: &str) -> Option<String> {
    let DllStatus::Jarvis { version: Some(v), .. } = jarvis else { return None };
    let list: Vec<&str> = allowed.split(';').map(str::trim).filter(|a| !a.is_empty()).collect();
    (!list.is_empty() && !list.contains(&v.as_str())).then(|| format!("The installed Jarvis is {v} and the server allows {}.", list.join(", ")))
}

fn config_is_true(server_exe: &str, key: &str) -> bool {
    crate::ini::read_merged_value(server_exe, "PlayerManager", key, "false").trim().eq_ignore_ascii_case("true")
}

/// Run before a launch. Copies a local server's patch.sip to the client, and checks that Jarvis will
/// run, in an allowed version, when a local server requires it. Returns the patch pak to pass with -patchpak, or why the
/// login would be refused, since the game itself only says a patch is required. Pak contents aren't
/// compared: the patch pak is our own copy, and the stock paks are meant to stay unedited.
pub(crate) fn prepare(config: &AppConfig, server: &Server) -> Result<Option<String>, String> {
    let jarvis = status(&config.game_exe);
    let installed = matches!(jarvis, DllStatus::Jarvis { .. });
    let client_game = crate::game_data::client_game_dir(&config.game_exe);

    if !server.is_local {
        // Only the first is used until Jarvis can load more than one. Without Jarvis nothing loads it.
        let Some(name) = server.patch_paks.first().filter(|n| installed && !n.is_empty()) else { return Ok(None) };
        check_client_pak(&config.game_exe, name)?;
        return Ok(Some(name.clone()));
    }

    if config.server_exe.is_empty() {
        return Ok(None);
    }
    let server_game = crate::game_data::server_game_dir(&config.server_exe)?;
    let patch = match &client_game {
        Some(dir) if installed => {
            let name = local_pak_name(&config.active_linked_id);
            sync_local_pak(&server_game, dir, &name)?.then_some(name)
        }
        _ => None,
    };

    let validate = config_is_true(&config.server_exe, "ValidateClientPakFiles");
    let versions = crate::ini::read_merged_value(&config.server_exe, "PlayerManager", "AllowedJarvisVersions", "");
    if !validate && versions.trim().is_empty() {
        return Ok(patch);
    }
    let client = crate::versions::client_version(&config.game_exe);
    if let Some(why) = jarvis_problem(&jarvis, client, config.launch_options.force_32bit) {
        return Err(format!("This server only lets in clients running Jarvis. {why}"));
    }
    if let Some(why) = version_problem(&jarvis, &versions) {
        return Err(format!("This server only lets in certain Jarvis versions (AllowedJarvisVersions). {why}"));
    }
    Ok(patch)
}

#[cfg(test)]
#[path = "../../tests/rust/test_jarvis.rs"]
mod tests;
