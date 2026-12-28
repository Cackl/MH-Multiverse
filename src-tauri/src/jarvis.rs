//! Jarvis, Crypto137's client mod: a dinput8.dll beside the game exe. Detection, install and
//! remove, the patch pak a launch passes, and the login checks a local server will make.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::{load_config, save_config, AppConfig, Server};

const DLL: &str = "dinput8.dll";
/// The tag every Jarvis build writes its log lines with.
const MARKER: &[u8] = b"[Jarvis]";
/// The About tab's version line. The compiler stores its version and commit beside it.
const VERSION_LINE: &[u8] = b"JARVIS %s (%s";
/// Jarvis loads plugins from this folder beside the game exe.
const PLUGINS: &str = "Plugins";
/// The in-game browser's process, started by the game from this folder beside the exe. A DLL in it
/// loads into that process.
const WEB_HELPER: &str = "GazillionWebHelper";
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

/// `bytes` is a Jarvis release zip from a verified download. `version` is the linked version's, for a
/// client whose own can't be detected. Returns the status and the sha256 of the dll written.
pub(crate) fn install_bytes(game_exe: &str, version: &str, bytes: Vec<u8>) -> Result<(DllStatus, String), String> {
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

fn install(game_exe: &str, client: &str, mut bytes: Vec<u8>) -> Result<(DllStatus, String), String> {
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
    Ok((status_of(&bytes), sha256_of(&bytes)))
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

/// Paks a player can pick for a server: the .sip files in the client's Data/Game that aren't the
/// stock paks or our `multiverse-` copies, and have a name Jarvis can load.
fn patch_paks_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_file())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| user_pak_name(n).is_ok())
        .collect();
    names.sort_by_key(|n| n.to_ascii_lowercase());
    names
}

/// A pak name the player may add or pick: loadable, and not a stock pak or one of our copies.
pub(crate) fn user_pak_name(name: &str) -> Result<(), String> {
    check_pak_name(name)?;
    if crate::game_data::FILES.iter().any(|f| f.eq_ignore_ascii_case(name)) {
        return Err(format!("{name} is one of the game's own paks."));
    }
    if name.to_ascii_lowercase().starts_with("multiverse-") {
        return Err(format!("{name} is a copy Multiverse makes for local servers."));
    }
    Ok(())
}

#[tauri::command]
pub fn list_patch_paks(game_exe: String) -> Vec<String> {
    crate::game_data::client_game_dir(&game_exe).map(|d| patch_paks_in(&d)).unwrap_or_default()
}

/// Copies a pak the player picked into the client's Data/Game under its own name, replacing one
/// by that name (the UI asks first). Returns the name. Refuses a file that doesn't start like a pak.
#[tauri::command]
pub fn add_patch_pak(game_exe: String, file: String) -> Result<String, String> {
    let dir = crate::game_data::client_game_dir(&game_exe).ok_or("Cannot find the client's Data/Game folder.")?;
    add_pak(&dir, Path::new(&file))
}

fn add_pak(dir: &Path, src: &Path) -> Result<String, String> {
    let name = src.file_name().and_then(|n| n.to_str()).ok_or("That file has no usable name.")?.to_string();
    user_pak_name(&name)?;
    let mut sig = [0u8; 4];
    std::fs::File::open(src).and_then(|mut f| f.read_exact(&mut sig)).map_err(|e| format!("Cannot read {name}: {e}"))?;
    if u32::from_le_bytes(sig) != crate::calligraphy::PAK_SIGNATURE {
        return Err(format!("{name} isn't a game pak."));
    }
    let dst = dir.join(&name);
    if std::fs::canonicalize(src).ok().is_some_and(|s| std::fs::canonicalize(&dst).ok() == Some(s)) {
        return Ok(name);
    }
    let part = dir.join(format!("{name}.part"));
    std::fs::copy(src, &part).and_then(|_| std::fs::rename(&part, &dst)).map_err(|e| {
        let _ = std::fs::remove_file(&part);
        format!("Cannot copy {name} to the game's Data/Game folder: {e}")
    })?;
    Ok(name)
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

// ── Game folder trust ────────────────────────────────────────────────────────

/// A file the game loads code from that the player hasn't allowed, or that changed since.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct GameFile {
    /// Relative to the folder of the exe that runs, with forward slashes.
    pub file: String,
    pub sha256: String,
    /// Allowed before, with other contents.
    #[serde(default)]
    pub changed: bool,
    /// What it is, when Multiverse can tell: "labelled Jarvis 1.0.0-96ff754" or "not Jarvis". "labelled", since
    /// any dll can carry the Jarvis strings, and one Multiverse installed is already allowed.
    #[serde(default)]
    pub note: String,
}

fn sha256_of(bytes: &[u8]) -> String {
    use sha2::Digest;
    format!("{:x}", sha2::Sha256::digest(bytes))
}

/// Hashes already taken this session, by path, with the size and modified time they were taken at.
/// The stock DLLs come to about 150 MB, so Launch only rehashes a file when either changed. A swap that
/// also copies the old modified time back would get past this within one session, but a program that
/// can do that can as easily edit the trust record in multiverse.json.
static HASHES: std::sync::Mutex<BTreeMap<PathBuf, (u64, std::time::SystemTime, String)>> = std::sync::Mutex::new(BTreeMap::new());

fn cached_sha256(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    let (len, modified) = (meta.len(), meta.modified().ok()?);
    let mut hashes = HASHES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((l, m, h)) = hashes.get(path) {
        if *l == len && *m == modified {
            return Some(h.clone());
        }
    }
    let sha256 = sha256_of(&std::fs::read(path).ok()?);
    hashes.insert(path.to_path_buf(), (len, modified, sha256.clone()));
    Some(sha256)
}

/// `*.dll` files directly in `dir`, sorted. A folder named *.dll is left out, since it can't be read
/// or loaded.
fn dlls_in(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut dlls: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_file())
        .filter_map(|e| e.file_name().into_string().ok().map(|n| (n, e.path())))
        .filter(|(n, _)| n.to_ascii_lowercase().ends_with(".dll"))
        .collect();
    dlls.sort();
    dlls
}

/// The files in `dir` the game loads code from: dinput8.dll, the other DLLs beside the exe (a proxy
/// like version.dll loads the same way), those beside the web helper exe, and the DLLs in Plugins, which Jarvis's plugin loader runs
/// (every `*.dll` there, and its start-up code runs before a plugin can refuse itself).
fn code_files(dir: &Path) -> Vec<GameFile> {
    let mut out = Vec::new();
    if let Ok(bytes) = std::fs::read(dir.join(DLL)) {
        let note = match status_of(&bytes) {
            DllStatus::Jarvis { version: Some(v), .. } => format!("labelled Jarvis {v}"),
            DllStatus::Jarvis { .. } => "labelled Jarvis".into(),
            _ => "not Jarvis".into(),
        };
        out.push(GameFile { file: DLL.into(), sha256: sha256_of(&bytes), changed: false, note });
    }
    let read = |file: String, path: PathBuf| {
        cached_sha256(&path).map(|sha256| GameFile { file, sha256, changed: false, note: String::new() })
    };
    out.extend(dlls_in(dir).into_iter().filter(|(n, _)| !n.eq_ignore_ascii_case(DLL)).filter_map(|(n, p)| read(n, p)));
    out.extend(dlls_in(&dir.join(WEB_HELPER)).into_iter().filter_map(|(n, p)| read(format!("{WEB_HELPER}/{n}"), p)));
    out.extend(dlls_in(&dir.join(PLUGINS)).into_iter().filter_map(|(n, p)| read(format!("{PLUGINS}/{n}"), p)));
    out
}

/// DLLs the stock 1.48, 1.52 and 1.53 clients ship in Win64 and Win32, and in their GazillionWebHelper
/// (lowercase, all already among the first). Game builds never change, so this list doesn't either.
const STOCK_DLLS: &[&str] = &[
    "apex_clothingchecked_x64.dll", "apex_clothingchecked_x86.dll", "apex_clothinggpuchecked_x64.dll",
    "apex_clothinggpuchecked_x86.dll", "apex_destructiblechecked_x64.dll", "apex_destructiblechecked_x86.dll",
    "apexframeworkchecked_x64.dll", "apexframeworkchecked_x86.dll", "atexit.dll", "atexit64.dll",
    "avcodec-52.dll", "avformat-52.dll", "avutil-50.dll", "bink2w32.dll", "bink2w64.dll", "chrome_elf.dll",
    "cudart32_41_22.dll", "cudart64_30_9.dll", "cudart64_41_22.dll", "dbghelp.dll", "ffmpegsumo.dll",
    "icudt.dll", "icudt42.dll", "libcef.dll", "libeay32.dll", "libegl.dll", "libglesv2.dll", "libogg.dll",
    "libogg_64.dll", "libowgameevents.dll", "libvorbis.dll", "libvorbis_64.dll", "libvorbisfile.dll",
    "libvorbisfile_64.dll", "nvtt.dll", "nvtt_64.dll", "pdf.dll", "physxcooking.dll", "physxcooking64.dll",
    "physxcore.dll", "physxcore64.dll", "physxdevice.dll", "physxdevice64.dll", "physxextensions.dll",
    "physxextensions64.dll", "physxloader.dll", "physxloader64.dll", "ssleay32.dll", "steam.dll",
    "steam_api.dll", "steam_api64.dll", "tbbmalloc.dll", "widevinecdmadapter.dll",
];

/// Records the stock DLLs beside the exe and the web helper the first time a folder is checked, without asking: a stock
/// client ships about 30 the player can't judge. After that a new DLL is asked about even under a stock name, and so is
/// any other DLL and a change to one already recorded. Returns whether the config changed.
fn is_stock(file: &str) -> bool {
    let name = file.strip_prefix(&format!("{WEB_HELPER}/")).unwrap_or(file);
    !name.contains('/') && STOCK_DLLS.contains(&name.to_ascii_lowercase().as_str())
}

fn record_stock_dlls(config: &mut AppConfig, dir: &Path) -> bool {
    let record = config.trusted_game_files.entry(trust_key(dir)).or_default();
    // First check only. A Jarvis install records dinput8.dll before it, so look for stock names, not an empty record.
    if record.keys().any(|f| is_stock(f)) {
        return false;
    }
    let mut changed = false;
    for f in code_files(dir) {
        if is_stock(&f.file) && !record.contains_key(&f.file) {
            record.insert(f.file, f.sha256);
            changed = true;
        }
    }
    changed
}

/// The code files in `dir` that `trusted` (file -> sha256) doesn't have with the same contents.
fn untrusted_in(dir: &Path, trusted: Option<&BTreeMap<String, String>>) -> Vec<GameFile> {
    code_files(dir)
        .into_iter()
        .filter_map(|mut f| match trusted.and_then(|t| t.get(&f.file)) {
            Some(h) if *h == f.sha256 => None,
            Some(_) => {
                f.changed = true;
                Some(f)
            }
            None => Some(f),
        })
        .collect()
}

/// Windows paths ignore case, so the record's key does too.
fn trust_key(dir: &Path) -> String {
    dir.to_string_lossy().to_lowercase()
}

/// The folder of the exe Launch runs, which is where the game loads these files from.
fn running_dir(config: &AppConfig) -> Option<PathBuf> {
    let exe = crate::launcher::resolve_exe(config.game_exe.trim(), config.launch_options.force_32bit);
    Path::new(&exe).parent().filter(|d| !d.as_os_str().is_empty()).map(Path::to_path_buf)
}

/// Code files the game would load that the player hasn't allowed. Launch refuses while there are any.
pub(crate) fn untrusted(config: &AppConfig) -> Vec<GameFile> {
    running_dir(config).map_or_else(Vec::new, |d| untrusted_in(&d, config.trusted_game_files.get(&trust_key(&d))))
}

/// Run by the Launch button before `launch_game`, which refuses while any are listed.
#[tauri::command(async)]
pub fn check_game_files(app: tauri::AppHandle) -> Result<Vec<GameFile>, String> {
    let mut config = load_config(&app);
    if let Some(dir) = running_dir(&config) {
        if record_stock_dlls(&mut config, &dir) {
            save_config(&app, &config)?;
        }
    }
    Ok(untrusted(&config))
}

/// Allows the files the player was shown, by the contents they were shown with. A file that changed
/// again since is still refused.
#[tauri::command]
pub fn trust_game_files(app: tauri::AppHandle, files: Vec<GameFile>) -> Result<(), String> {
    let mut config = load_config(&app);
    let dir = running_dir(&config).ok_or("Set the client first.")?;
    let record = config.trusted_game_files.entry(trust_key(&dir)).or_default();
    for f in files {
        record.insert(f.file, f.sha256);
    }
    save_config(&app, &config)
}

/// Allows the dinput8.dll Install just wrote, since the player clicked Install for it. `sha256` is of
/// the bytes Install wrote, not read back, so a file swapped in meanwhile isn't allowed.
pub(crate) fn trust_installed(app: &tauri::AppHandle, game_exe: &str, sha256: String) -> Result<(), String> {
    let path = dll_path(game_exe);
    let Some(dir) = path.parent() else { return Ok(()) };
    let mut config = load_config(app);
    config.trusted_game_files.entry(trust_key(dir)).or_default().insert(DLL.into(), sha256);
    save_config(app, &config)
}

// ── Login checks ─────────────────────────────────────────────────────────────

/// The Launch error for a client a server that requires Jarvis would turn away, or None.
const NEEDS_JARVIS: &str = "This server only lets in clients running Jarvis.";

fn jarvis_problem(jarvis: &DllStatus, client: Option<&str>, force_32bit: bool) -> Option<String> {
    match jarvis {
        DllStatus::None => Some(format!("{NEEDS_JARVIS} Install it in Settings under Game installs.")),
        DllStatus::Other => Some(format!("{NEEDS_JARVIS} The dinput8.dll in the client folder isn't Jarvis.")),
        DllStatus::Jarvis { target: Some(t), .. } if client.is_some_and(|c| c != *t) => {
            Some(format!("{NEEDS_JARVIS} The installed Jarvis is for {t}, not this {} client.", client.unwrap_or_default()))
        }
        _ if force_32bit => Some(
            "This server only lets in clients running Jarvis, which only loads in the 64-bit client. Turn off Force 32-bit client in Settings.".into(),
        ),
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
        // Without Jarvis nothing loads a patch pak.
        if !installed {
            return Ok(None);
        }
        if !server.manifest_url.is_empty() {
            let name = crate::pak_manifest::saved_pak(config, server);
            return match check_client_pak(&config.game_exe, &name) {
                Ok(()) => Ok(Some(name)),
                Err(_) => Err("Download this server's patch pak before launching.".into()),
            };
        }
        // Only the first is used until Jarvis can load more than one.
        let Some(name) = server.patch_paks.first().filter(|n| !n.is_empty()) else { return Ok(None) };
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
        return Err(why);
    }
    if let Some(why) = version_problem(&jarvis, &versions) {
        return Err(format!("This server only lets in certain Jarvis versions (AllowedJarvisVersions). {why}"));
    }
    Ok(patch)
}

#[cfg(test)]
#[path = "../../tests/rust/test_jarvis.rs"]
mod tests;
