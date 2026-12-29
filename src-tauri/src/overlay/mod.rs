//! Third-party overlay integration. The user links a folder and trusts it (TOFU).
//! The only overlay executable run is its injector, MhInject.exe, and only while
//! the folder still matches the trusted hashes.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use tauri::{Emitter, Manager};

use crate::config::{load_config, save_config};
use crate::launcher::{Game, LaunchedGame};

mod inject;
mod pipe;
pub(crate) use pipe::sip_candidates;
#[cfg(test)]
mod tests;

const DLL_NAME: &str = "MhClientHook.dll";
/// The hook's loot-filter settings, under %LOCALAPPDATA%. User data outside the overlay folder, so never hashed.
const LOOT_CONFIG: &str = "MarvelHeroesOmega.LootFilter/loot-filter-config.json";
/// Stands in for the hash of a symlink or subfolder found inside a code folder.
const UNHASHABLE: &str = "!not-a-regular-file";

/// The overlay's own injector, run to load the hook.
const INJECTOR: &str = "MhInject.exe";

/// Code and static assets the hook loads, plus the injector and the .NET files it runs from. Every
/// other top-level DLL is hashed too (`scan_set`). Everything else in the overlay folder (its launcher,
/// updater, flags, panel layouts) is never hashed.
const CODE_FILES: &[&str] = &[
    DLL_NAME,
    "MhClientHook.terminals.bin",
    "MhClientHook.enum-names.bin",
    "LootFilter/loot-filter-config.default.json",
    INJECTOR,
    "MhInject.dll",
    "MhInject.deps.json",
    "MhInject.runtimeconfig.json",
    "MarvelHeroes.Injection.Core.dll",
];
const CODE_DIRS: &[&str] = &[
    "MhClientHook.dps-portraits",
    "MhClientHook.menu-icons",
    "MhClientHook.ui-fonts",
    "MhClientHook.ui-textures",
];
/// Control flags the hook reads next to the DLL.
const FLAGS: &[&str] = &[
    "MhClientHook.terminals-enabled.flag",
    "MhClientHook.dps-enabled.flag",
    "MhClientHook.detector-log.flag",
    "MhClientHook.scaleform-instrument.flag",
    "MhClientHook.skip-boot-loading-gate.flag",
];

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TrustRecord {
    pub set_hash: String,
    /// relative path (forward slashes) -> sha256 hex
    pub files: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OverlayConfig {
    #[serde(default)]
    pub dir: String,
    #[serde(default)]
    pub trusted: Option<TrustRecord>,
    /// Opt-in: inject after launch once trusted.
    #[serde(default)]
    pub auto_inject: bool,
    /// Opt-in: keep the overlay loot panel's `showOmega` on (Omega column and slots).
    #[serde(default)]
    pub omega_gear: bool,
}

#[derive(Debug, Serialize)]
pub struct OverlayStatus {
    /// not_linked | missing | untrusted | trusted | changed
    pub state: &'static str,
    pub dir: String,
    pub auto_inject: bool,
    pub omega_gear: bool,
    /// "changed: x" / "missing: x" / "added: x" lines when state == changed
    pub changes: Vec<String>,
}

// ── hashing ───────────────────────────────────────────────────────────────────

fn hash_file(path: &Path) -> Result<String, String> {
    let mut f = std::fs::File::open(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    let mut h = Sha256::new();
    std::io::copy(&mut f, &mut h).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    Ok(format!("{:x}", h.finalize()))
}

fn is_plain_file(path: &Path) -> bool {
    // symlink_metadata so a link can't redirect a hashed path elsewhere
    std::fs::symlink_metadata(path).map(|m| m.is_file()).unwrap_or(false)
}

/// Hash every present file of the code set under `dir`. The DLL is required.
fn scan_set(dir: &Path) -> Result<BTreeMap<String, String>, String> {
    let mut out = BTreeMap::new();
    for rel in CODE_FILES {
        let p = dir.join(rel);
        if is_plain_file(&p) {
            out.insert(rel.to_string(), hash_file(&p)?);
        }
    }
    // Windows can load any DLL beside MhInject.exe into it, listed or not.
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.to_ascii_lowercase().ends_with(".dll") && !out.contains_key(&name) {
            let p = e.path();
            let hash = if is_plain_file(&p) { hash_file(&p)? } else { UNHASHABLE.to_string() };
            out.insert(name, hash);
        }
    }
    for d in CODE_DIRS {
        let Ok(rd) = std::fs::read_dir(dir.join(d)) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let key = format!("{d}/{}", e.file_name().to_string_lossy());
            // symlinks and subfolders can't be hashed; record a marker so they surface as
            // "added" after trust, and so Trust can refuse them
            let hash = if is_plain_file(&p) { hash_file(&p)? } else { UNHASHABLE.to_string() };
            out.insert(key, hash);
        }
    }
    if !out.contains_key(DLL_NAME) {
        return Err(format!("{DLL_NAME} not found in {}", dir.display()));
    }
    Ok(out)
}

fn set_hash(files: &BTreeMap<String, String>) -> String {
    let mut h = Sha256::new();
    for (k, v) in files {
        h.update(k.as_bytes());
        h.update([0]);
        h.update(v.as_bytes());
        h.update([b'\n']);
    }
    format!("{:x}", h.finalize())
}

fn diff(trusted: &BTreeMap<String, String>, now: &BTreeMap<String, String>) -> Vec<String> {
    let mut out = Vec::new();
    for (k, v) in trusted {
        match now.get(k) {
            None => out.push(format!("missing: {k}")),
            Some(n) if n != v => out.push(format!("changed: {k}")),
            _ => {}
        }
    }
    for k in now.keys().filter(|k| !trusted.contains_key(*k)) {
        out.push(format!("added: {k}"));
    }
    out
}

// ── status / trust ────────────────────────────────────────────────────────────

fn status_of(cfg: &OverlayConfig) -> OverlayStatus {
    let mk = |state, changes| OverlayStatus {
        state,
        dir: cfg.dir.clone(),
        auto_inject: cfg.auto_inject,
        omega_gear: cfg.omega_gear,
        changes,
    };
    if cfg.dir.is_empty() {
        return mk("not_linked", vec![]);
    }
    let Ok(now) = scan_set(Path::new(&cfg.dir)) else { return mk("missing", vec![]) };
    match &cfg.trusted {
        None => mk("untrusted", vec![]),
        Some(t) => {
            let changes = diff(&t.files, &now);
            if changes.is_empty() { mk("trusted", vec![]) } else { mk("changed", changes) }
        }
    }
}

/// Strip the `\\?\` prefix canonicalize adds on Windows.
fn clean_path(p: PathBuf) -> String {
    p.to_string_lossy().trim_start_matches(r"\\?\").to_string()
}

// async: hashes every overlay file, which would otherwise block the main thread (and the window)
#[tauri::command(async)]
pub fn overlay_status(app: tauri::AppHandle) -> OverlayStatus {
    status_of(&load_config(&app).overlay)
}

/// Link a folder. Changing folder drops any previous trust.
#[tauri::command]
pub fn overlay_set_dir(app: tauri::AppHandle, dir: String) -> Result<OverlayStatus, String> {
    let canon = std::fs::canonicalize(&dir).map_err(|e| format!("Cannot open folder: {e}"))?;
    if !canon.join(DLL_NAME).is_file() {
        return Err(format!("{DLL_NAME} not found in that folder."));
    }
    let mut config = load_config(&app);
    config.overlay.dir = clean_path(canon);
    config.overlay.trusted = None;
    config.overlay.auto_inject = false;
    save_config(&app, &config)?;
    Ok(status_of(&config.overlay))
}

#[tauri::command]
pub fn overlay_trust(app: tauri::AppHandle) -> Result<OverlayStatus, String> {
    let mut config = load_config(&app);
    if config.overlay.dir.is_empty() {
        return Err("No overlay folder linked.".into());
    }
    let files = scan_set(Path::new(&config.overlay.dir))?;
    if let Some(k) = files.iter().find(|(_, v)| *v == UNHASHABLE).map(|(k, _)| k) {
        return Err(format!("Cannot trust the overlay: {k} is a link or folder, not a plain file."));
    }
    config.overlay.trusted = Some(TrustRecord { set_hash: set_hash(&files), files });
    save_config(&app, &config)?;
    Ok(status_of(&config.overlay))
}

#[tauri::command]
pub fn overlay_untrust(app: tauri::AppHandle) -> Result<OverlayStatus, String> {
    let mut config = load_config(&app);
    config.overlay.trusted = None;
    config.overlay.auto_inject = false;
    save_config(&app, &config)?;
    Ok(status_of(&config.overlay))
}

#[tauri::command]
pub fn overlay_set_auto_inject(app: tauri::AppHandle, enabled: bool) -> Result<OverlayStatus, String> {
    let mut config = load_config(&app);
    if enabled && status_of(&config.overlay).state != "trusted" {
        return Err("Trust the overlay before enabling injection.".into());
    }
    config.overlay.auto_inject = enabled;
    save_config(&app, &config)?;
    Ok(status_of(&config.overlay))
}

/// Saves the setting and applies it now, on or off, so a running game picks it up live.
/// While on, every injected launch re-applies it; while off, launches leave the file alone.
/// Either direction writes into the overlay's settings, so both need a trusted overlay.
#[tauri::command]
pub fn overlay_set_omega_gear(app: tauri::AppHandle, enabled: bool) -> Result<OverlayStatus, String> {
    let mut config = load_config(&app);
    if status_of(&config.overlay).state != "trusted" {
        return Err("Trust the overlay before changing Omega gear.".into());
    }
    // The file first, so a failed write leaves the setting as it was.
    if let Some(path) = loot_config_path() {
        set_show_omega_at(&path, enabled)?;
    }
    config.overlay.omega_gear = enabled;
    save_config(&app, &config)?;
    Ok(status_of(&config.overlay))
}

// ── injection + flags ──────────────────────────────────────────────────────────

#[derive(Clone, Serialize)]
struct InjectPayload {
    ok: bool,
    message: String,
    /// Set off by Launch (Inject on launch), not Inject now. Only these show on the Launch page.
    on_launch: bool,
}

/// Called right after the game is spawned. When injection is enabled, a background
/// thread verifies the hashes (refusing if anything changed), waits for the game to
/// settle, re-verifies right before loading, and injects. Never blocks or fails the launch;
/// the outcome is emitted as an `overlay-inject` event.
pub(crate) fn on_game_spawned(app: &tauri::AppHandle, cfg: OverlayConfig, sips: Vec<PathBuf>, game: Game) {
    if cfg.auto_inject {
        run_inject(app, cfg, sips, game, true);
    }
}

/// The hook is built for the 1.52 client: its codes and indices come from 1.52 data, so it is
/// never loaded into a 1.48 or 1.53 client.
pub(crate) fn supported(config: &crate::config::AppConfig) -> bool {
    !config.client_is_1_48_or_1_53()
}

/// Injects into the game this app launched, for when "Inject on launch" is off. Same trust
/// checks as a launch; the outcome arrives as `overlay-inject`.
#[tauri::command]
pub fn overlay_inject_now(app: tauri::AppHandle) -> Result<(), String> {
    let config = load_config(&app);
    if !supported(&config) {
        return Err(format!("The overlay isn't available for the {} client.", config.active_version()));
    }
    let game = app.state::<LaunchedGame>().get().ok_or("Launch the game from MH Multiverse first.")?;
    if !game.is_running() {
        return Err("The game is not running.".into());
    }
    let sips = sip_candidates(&config.game_exe, &config.server_exe);
    run_inject(&app, config.overlay.clone(), sips, game, false);
    Ok(())
}

/// `fresh_launch` arms the hook's loading gate; a game that is already past boot skips it.
/// The pipe thread keeps the game handle to know when the game has exited.
fn run_inject(app: &tauri::AppHandle, cfg: OverlayConfig, sips: Vec<PathBuf>, game: Game, fresh_launch: bool) {
    let app = app.clone();
    let _ = std::thread::Builder::new().name("overlay-inject".into()).spawn(move || {
        let pid = game.pid;
        let mut alive = move || game.is_running();
        // Once before injecting, for an existing config, and once after: on a first run the hook
        // creates the file while attaching and picks the second write up through its live reload.
        sync_show_omega(&app, &cfg);
        let result = if !fresh_launch && inject::module_loaded(pid, DLL_NAME) {
            Err("The overlay is already loaded in the running game.".into())
        } else {
            inject_into(&cfg, pid, fresh_launch, &mut alive)
        };
        if result.is_ok() {
            sync_show_omega(&app, &cfg);
        }
        let payload = match result {
            Ok(()) => {
                pipe::spawn(app.clone(), PathBuf::from(&cfg.dir), sips, alive);
                InjectPayload { ok: true, message: "Overlay injected.".into(), on_launch: fresh_launch }
            }
            Err(m) => InjectPayload { ok: false, message: m, on_launch: fresh_launch },
        };
        let _ = app.emit("overlay-inject", payload);
    });
}

/// Sets `showOmega` in the hook's loot-filter config, which only changes the in-game panel layout
/// (Omega rarity column and Omega Slot 1-5 rows). The hook re-reads the file when its write time
/// changes, so a write after injection applies live.
/// - A missing file is left missing: the hook seeds the user's config from the default file only when
///   it is absent, and a stub here would stop that.
/// - Anything that isn't a JSON object is left untouched and reported.
/// - An already-correct value is not rewritten, so the write time (the hook's reload trigger) stays put.
/// - Other keys are kept; serde_json may reorder them.
fn set_show_omega_at(path: &Path, on: bool) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("Cannot read loot-filter-config.json: {e}"))?;
    let mut v: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("loot-filter-config.json is not valid JSON: {e}"))?;
    let obj = v.as_object_mut().ok_or("loot-filter-config.json is not a JSON object")?;
    if obj.get("showOmega") == Some(&serde_json::Value::Bool(on)) {
        return Ok(());
    }
    obj.insert("showOmega".into(), on.into());
    let out = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, out).map_err(|e| format!("Cannot write loot-filter-config.json: {e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("Cannot write loot-filter-config.json: {e}"))
}

fn loot_config_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|local| Path::new(&local).join(LOOT_CONFIG))
}

/// Re-applies the Omega gear setting at launch when it is on and the overlay is still trusted (an
/// overlay in the "changed" state gets no help from us). Never fails the launch: a problem is only
/// noted in the log.
fn sync_show_omega(app: &tauri::AppHandle, cfg: &OverlayConfig) {
    if !cfg.omega_gear || status_of(cfg).state != "trusted" {
        return;
    }
    let Some(path) = loot_config_path() else { return };
    if let Err(e) = set_show_omega_at(&path, true) {
        pipe::status(app, &format!("Omega gear setting not applied: {e}"));
    }
}

fn inject_into(cfg: &OverlayConfig, pid: u32, fresh_launch: bool, mut alive: impl FnMut() -> bool) -> Result<(), String> {
    use inject::InjectError;
    if status_of(cfg).state != "trusted" {
        return Err("The overlay files changed since you trusted them. Re-trust them in Settings to inject.".into());
    }
    let dir = PathBuf::from(&cfg.dir);
    // '0' on a fresh launch so the hook arms its loading gate (a stale '1' would skip it)
    write_flag(&dir, "MhClientHook.skip-boot-loading-gate.flag", !fresh_launch)?;
    let dll = dir.join(DLL_NAME);
    let injector = dir.join(INJECTOR);
    if !is_plain_file(&injector) {
        return Err(format!("{INJECTOR} not found in the overlay folder."));
    }

    inject::wait_input_idle(pid);
    for attempt in 1..=5 {
        if !alive() {
            return Err("The game exited before the overlay could be injected.".into());
        }
        // verify right before running; anything changed since Trust is refused
        if status_of(cfg).state != "trusted" {
            return Err("The overlay files changed since you trusted them, so they weren't injected.".into());
        }
        match inject::inject(pid, &injector, &dll) {
            // MhInject picks the game by name: confirm it landed in ours
            Ok(()) if inject::wait_module(pid, DLL_NAME, 2) => return Ok(()),
            Ok(()) => return Err("The overlay injector did not load the overlay into this game.".into()),
            // the remote LoadLibrary may still finish after our wait: give it a moment
            // before retrying (or giving up) and accept it if the module shows up
            Err(InjectError::Timeout) => {
                let grace = if attempt < 5 { 2 } else { 10 };
                if inject::wait_module(pid, DLL_NAME, grace) {
                    return Ok(());
                }
                if attempt == 5 {
                    return Err("Timed out waiting for the overlay to initialise.".into());
                }
            }
            Err(InjectError::Failed(m)) => return Err(m),
        }
    }
    unreachable!()
}

/// Write a control flag atomically ('1' / '0', as the hook expects).
pub(crate) fn write_flag(dir: &Path, name: &str, on: bool) -> Result<(), String> {
    if !FLAGS.contains(&name) {
        return Err(format!("Unknown flag: {name}"));
    }
    let tmp = dir.join(format!("{name}.tmp"));
    std::fs::write(&tmp, if on { b"1" } else { b"0" }).map_err(|e| format!("Cannot write {name}: {e}"))?;
    std::fs::rename(&tmp, dir.join(name)).map_err(|e| format!("Cannot write {name}: {e}"))
}

/// User-facing toggles: key, flag file, value when the file is absent.
/// Terminals/DPS default on (the overlay's own launcher defaults them on, and the
/// injector treats an absent terminals flag as enabled); logging defaults off.
const USER_FLAGS: &[(&str, &str, bool)] = &[
    ("terminals", "MhClientHook.terminals-enabled.flag", true),
    ("dps", "MhClientHook.dps-enabled.flag", true),
    ("detector_log", "MhClientHook.detector-log.flag", false),
];

/// Missing or empty file = `default`; otherwise on only if the first byte
/// (after an optional UTF-8 BOM) is '1'.
fn read_flag(dir: &Path, name: &str, default: bool) -> bool {
    let Ok(b) = std::fs::read(dir.join(name)) else { return default };
    match b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&b).first() {
        None => default,
        Some(c) => *c == b'1',
    }
}

fn read_flags(dir: &Path) -> BTreeMap<&'static str, bool> {
    USER_FLAGS.iter().map(|(k, f, d)| (*k, read_flag(dir, f, *d))).collect()
}

fn linked_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = load_config(app).overlay.dir;
    if dir.is_empty() {
        return Err("No overlay folder linked.".into());
    }
    Ok(PathBuf::from(dir))
}

#[tauri::command]
pub fn overlay_get_flags(app: tauri::AppHandle) -> Result<BTreeMap<&'static str, bool>, String> {
    Ok(read_flags(&linked_dir(&app)?))
}

#[tauri::command]
pub fn overlay_set_flag(app: tauri::AppHandle, key: String, on: bool) -> Result<BTreeMap<&'static str, bool>, String> {
    if status_of(&load_config(&app).overlay).state != "trusted" {
        return Err("Trust the overlay before changing its features.".into());
    }
    let dir = linked_dir(&app)?;
    let (_, file, _) = USER_FLAGS.iter().find(|(k, _, _)| *k == key).ok_or("Unknown flag.")?;
    write_flag(&dir, file, on)?;
    Ok(read_flags(&dir))
}
