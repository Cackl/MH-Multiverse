use chrono::{DateTime, Duration, Local, Utc};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter};
use tokio::io::AsyncWriteExt;

// ── App Version ───────────────────────────────────────────────────────────────

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

// ── Types ─────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub build_date: String,
    pub download_url: String,
    pub available: bool,
    /// Build date (YYYYMMDD) stamped into the installed MHServerEmu.exe, when it has one.
    #[serde(default)]
    pub installed_build_date: Option<String>,
    /// The installed build is at least as new as `build_date`, so updating would change nothing.
    #[serde(default)]
    pub up_to_date: bool,
    /// Why no nightly is offered for this server (Custom, or its game version wasn't detected).
    /// When set, `build_date` and `download_url` are empty.
    #[serde(default)]
    pub unavailable_reason: Option<String>,
}


#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupManifest {
    pub id: String,
    pub created_at: String,
    pub label: String,
    pub targets: Vec<String>,
    pub size_bytes: u64,
    /// Files a nightly update replaced, saved for its rollback. Restore leaves them out, because
    /// putting them back would put the old server back.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replaced: Vec<String>,
    /// A pre-update backup's versions, shown on its row in Ops > History.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update: Option<UpdateVersions>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateVersions {
    /// The active linked version's name.
    pub linked_name: Option<String>,
    /// The server exe's ProductVersion before and after, e.g. "1.0.3+build20261027131155".
    pub from: Option<String>,
    pub to: Option<String>,
}

/// What `run_update` did besides installing.
#[derive(Debug, Serialize)]
pub struct UpdateResult {
    pub kept: Vec<KeptFile>,
    /// Files the app had edited that the update replaced. The edited copies are in the backup.
    pub edited: Vec<String>,
    /// The pre-update backup, for putting those edits back.
    pub backup_id: String,
}

#[derive(Clone, Serialize)]
struct UpdateProgressPayload {
    stage: String,
    pct: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
}

// ── Path helpers ──────────────────────────────────────────────────────────────

fn server_dir_from_exe(server_exe: &str) -> Result<PathBuf, String> {
    crate::paths::server_dir(server_exe)
}

/// Build dates to try, newest first: today and yesterday (UTC). The nightly for a date appears
/// partway through that UTC day, so until then yesterday's is the newest build.
fn candidate_dates(now: DateTime<Utc>) -> [String; 2] {
    let fmt = |t: DateTime<Utc>| t.format("%Y%m%d").to_string();
    [fmt(now), fmt(now - Duration::days(1))]
}

/// Upstream builds one nightly per game version. The server's own dll says which one it is, so
/// updating never swaps a 1.48 or 1.53 server for a 1.52 build. A fork reads as its base version,
/// which is why Custom servers get no nightlies at all.
fn nightly_flavour(server_version: Option<&str>, custom: bool) -> Result<&'static str, String> {
    if custom {
        return Err("Nightly updates are off for Custom servers.".into());
    }
    match server_version {
        Some("1.48") => Ok("v48"),
        Some("1.52") => Ok("v52"),
        Some("1.53") => Ok("v53"),
        _ => Err("Couldn't tell which game version this server is for, so no nightly is offered.".into()),
    }
}

/// The flavour for this server, from its dll and the active linked version's Custom flag.
fn server_flavour(app: &AppHandle, server_exe: &str) -> Result<&'static str, String> {
    if server_exe.trim().is_empty() {
        return Err("Set the MHServerEmu executable in Settings first.".into());
    }
    let custom = crate::config::load_config(app).active_linked().is_some_and(|l| l.custom);
    nightly_flavour(crate::versions::server_version(server_exe), custom)
}

fn artifact_name(flavour: &str, build_date: &str) -> String {
    format!("MHServerEmu-nightly-{build_date}-Release-windows-{flavour}")
}

fn build_download_url(flavour: &str, build_date: &str) -> String {
    format!(
        "https://nightly.link/Crypto137/MHServerEmu/workflows/nightly-release-windows-{flavour}/master/{}.zip",
        artifact_name(flavour, build_date)
    )
}

/// A nightly zip is about 8 MB. The cap stops a bad response from filling the disk.
const MAX_NIGHTLY: u64 = 256 * 1024 * 1024;

#[derive(Deserialize)]
struct ArtifactList {
    artifacts: Vec<Artifact>,
}

#[derive(Deserialize)]
struct Artifact {
    size_in_bytes: u64,
    /// "sha256:<hex>" of the artifact zip, which is the file nightly.link serves.
    #[serde(default)]
    digest: Option<String>,
    #[serde(default)]
    expired: bool,
    workflow_run: Option<WorkflowRun>,
}

#[derive(Deserialize)]
struct WorkflowRun {
    head_branch: Option<String>,
}

/// (size, sha256) of each live master artifact GitHub lists. A re-run can add a second one by the same name.
fn master_digests(list: ArtifactList) -> Vec<(u64, String)> {
    list.artifacts
        .into_iter()
        .filter(|a| !a.expired && a.workflow_run.as_ref().and_then(|r| r.head_branch.as_deref()) == Some("master"))
        .filter_map(|a| Some((a.size_in_bytes, a.digest?.strip_prefix("sha256:")?.to_ascii_lowercase())))
        .filter(|(size, _)| *size > 0 && *size <= MAX_NIGHTLY)
        .collect()
}

/// What GitHub lists for a nightly, from its API (nightly.link gives no hash). Required: a nightly
/// without one isn't installed, as for releases.
async fn nightly_digests(client: &reqwest::Client, name: &str) -> Result<Vec<(u64, String)>, String> {
    let url = format!("https://api.github.com/repos/Crypto137/MHServerEmu/actions/artifacts?name={name}&per_page=20");
    let resp = client
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("Couldn't reach GitHub to check the download: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub returned HTTP {} when asked for the download's sha256. Nothing was installed.", resp.status().as_u16()));
    }
    let text = resp.text().await.map_err(|e| format!("Cannot read GitHub's answer: {e}"))?;
    let list: ArtifactList = serde_json::from_str(&text).map_err(|e| format!("Unexpected answer from GitHub: {e}"))?;
    let digests = master_digests(list);
    if digests.is_empty() {
        return Err("GitHub lists no sha256 for this nightly, so it can't be checked. Nothing was installed.".into());
    }
    Ok(digests)
}

/// The downloaded zip must match one of GitHub's digests, size and sha256.
fn check_nightly(data: &[u8], digests: &[(u64, String)]) -> Result<(), String> {
    use sha2::Digest;
    let hash = format!("{:x}", sha2::Sha256::digest(data));
    if digests.iter().any(|(size, sha)| *size == data.len() as u64 && *sha == hash) {
        Ok(())
    } else {
        Err("The download doesn't match GitHub's sha256. Nothing was installed.".into())
    }
}

/// nightly.link sends the zip from GitHub's artifact storage on Azure.
fn redirect_allowed(url: &reqwest::Url) -> bool {
    let host = url.host_str().unwrap_or_default();
    url.scheme() == "https"
        && (host == "nightly.link" || host.ends_with(".blob.core.windows.net") || host.ends_with(".githubusercontent.com"))
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(format!("mh-multiverse/{APP_VERSION}"))
        .https_only(true)
        .connect_timeout(std::time::Duration::from_secs(15))
        .read_timeout(std::time::Duration::from_secs(30))
        // ponytail: a host list, so a move of GitHub's storage stops updates with this error until it's added.
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() > 5 {
                attempt.error("too many redirects")
            } else if redirect_allowed(attempt.url()) {
                attempt.follow()
            } else {
                let host = attempt.url().host_str().unwrap_or_default().to_string();
                attempt.error(format!("nightly.link sent the download to {host}, which Multiverse doesn't download from"))
            }
        }))
        .build()
        .map_err(|e| format!("Cannot create HTTP client: {e}"))
}

/// The newest nightly that exists, as (build date, download url). Err when the site can't be reached.
async fn newest_build(client: &reqwest::Client, flavour: &str) -> Result<Option<(String, String)>, String> {
    for build_date in candidate_dates(Utc::now()) {
        let url = build_download_url(flavour, &build_date);
        let status = client
            .get(&url)
            .header("Range", "bytes=0-0")
            .send()
            .await
            .map_err(|e| format!("Couldn't reach nightly.link: {e}"))?
            .status();
        if status.is_success() {
            return Ok(Some((build_date, url)));
        }
    }
    Ok(None)
}

static CANCEL_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Err once Cancel was pressed. Checked until the install starts, never during it.
pub(crate) fn check_cancelled() -> Result<(), String> {
    if CANCEL_REQUESTED.load(Ordering::SeqCst) {
        return Err("Update cancelled.".into());
    }
    Ok(())
}

/// The exe's ProductVersion string, e.g. "1.0.3+build20261027131155". The numeric file version
/// drops the "+build" stamp that identifies a nightly.
pub(crate) fn product_version(path: &Path) -> Option<String> {
    use windows::core::{w, HSTRING};
    use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
    let p = HSTRING::from(path.as_os_str());
    unsafe {
        let size = GetFileVersionInfoSizeW(&p, None);
        if size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        GetFileVersionInfoW(&p, None, size, buf.as_mut_ptr().cast()).ok()?;
        // The string table is keyed by the file's first (language, codepage) pair.
        let mut ptr = std::ptr::null_mut();
        let mut len = 0u32;
        if !VerQueryValueW(buf.as_ptr().cast(), w!("\\VarFileInfo\\Translation"), &mut ptr, &mut len).as_bool() || len < 4 {
            return None;
        }
        let lang = std::slice::from_raw_parts(ptr as *const u16, 2);
        let key = HSTRING::from(format!("\\StringFileInfo\\{:04x}{:04x}\\ProductVersion", lang[0], lang[1]));
        if !VerQueryValueW(buf.as_ptr().cast(), &key, &mut ptr, &mut len).as_bool() || len == 0 {
            return None;
        }
        let text = std::slice::from_raw_parts(ptr as *const u16, len as usize);
        Some(String::from_utf16_lossy(text).trim_end_matches('\0').to_string())
    }
}

/// Build date (YYYYMMDD) from a ProductVersion like "1.0.3+build20261027131155".
fn build_date_from_version(version: &str) -> Option<String> {
    let date = version.split_once("+build")?.1.get(..8)?;
    date.bytes().all(|b| b.is_ascii_digit()).then(|| date.to_string())
}

/// Build date of the installed server, or None when its exe has no nightly stamp (e.g. a build
/// from source), in which case updates are never blocked.
fn installed_build_date(server_exe: &str) -> Option<String> {
    build_date_from_version(&product_version(Path::new(server_exe))?)
}

/// Both dates are YYYYMMDD, so string order is date order.
fn is_up_to_date(installed: Option<&str>, build_date: &str) -> bool {
    installed.is_some_and(|installed| installed >= build_date)
}

fn emit_progress(app: &AppHandle, stage: &str, pct: f32, message: Option<String>) {
    let _ = app.emit("update-progress", UpdateProgressPayload {
        stage: stage.to_string(),
        pct,
        message,
    });
}

// ── File utilities ────────────────────────────────────────────────────────────

// Files excluded from all backups regardless of target selection.
// These are large read-only game data files shipped with the server
// and replaced on every update — never modified by users.
const BACKUP_BLACKLIST: &[&str] = &[
    "Calligraphy.sip",
    "mu_cdata.sip",
];

fn is_blacklisted(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(|n| BACKUP_BLACKLIST.contains(&n))
        .unwrap_or(false)
}

/// Recursively copy a file or directory. Silently skips missing sources.
fn copy_path(src: &Path, dst: &Path) -> Result<(), String> {
    if !src.exists() {
        return Ok(());
    }
    if is_blacklisted(src) {
        return Ok(());
    }
    if src.is_file() {
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Cannot create directory {}: {e}", parent.display()))?;
        }
        std::fs::copy(src, dst)
            .map_err(|e| format!("Cannot copy {}: {e}", src.display()))?;
    } else if src.is_dir() {
        std::fs::create_dir_all(dst)
            .map_err(|e| format!("Cannot create directory {}: {e}", dst.display()))?;
        for entry in std::fs::read_dir(src)
            .map_err(|e| format!("Cannot read directory {}: {e}", src.display()))?
        {
            let entry = entry.map_err(|e| format!("Directory entry error: {e}"))?;
            copy_path(&entry.path(), &dst.join(entry.file_name()))?;
        }
    }
    Ok(())
}

/// Copy the contents of src directory into dst directory.
fn copy_dir_contents(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst)
        .map_err(|e| format!("Cannot create destination directory: {e}"))?;
    for entry in std::fs::read_dir(src)
        .map_err(|e| format!("Cannot read source directory: {e}"))?
    {
        let entry = entry.map_err(|e| format!("Directory entry error: {e}"))?;
        copy_path(&entry.path(), &dst.join(entry.file_name()))?;
    }
    Ok(())
}

fn dir_size(path: &Path) -> u64 {
    if path.is_file() {
        return std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    }
    if path.is_dir() {
        return std::fs::read_dir(path)
            .map(|entries| {
                entries
                    .filter_map(|e| e.ok())
                    .map(|e| dir_size(&e.path()))
                    .sum()
            })
            .unwrap_or(0);
    }
    0
}

/// If the staging directory contains exactly one subdirectory and no loose files,
/// treat that subdirectory as the top-level wrapper and return it. Otherwise return
/// staging itself.
fn detect_source_dir(staging: &Path) -> Result<PathBuf, String> {
    let entries: Vec<_> = std::fs::read_dir(staging)
        .map_err(|e| format!("Cannot read staging directory: {e}"))?
        .filter_map(|e| e.ok())
        .collect();

    let has_files = entries.iter().any(|e| e.path().is_file());
    let dirs: Vec<_> = entries.iter().filter(|e| e.path().is_dir()).collect();

    if !has_files && dirs.len() == 1 {
        Ok(dirs[0].path())
    } else {
        Ok(staging.to_path_buf())
    }
}

// ── Switched stock files ──────────────────────────────────────────────────────

/// A stock file the update shipped in the other state, kept as the user had switched it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct KeptFile {
    pub file: String,
    pub enabled: bool,
}

/// Each `.json` file the update ships where the app can switch it: its name, where it ships, where
/// its copy switched the other way lives, and whether that copy is the switched-on one. Live
/// Tuning switches a root file off with an `OFF_` prefix, Patches and the Store with an Off folder.
fn switchable_files(source: &Path) -> Vec<(String, String, String, bool)> {
    const TUNING: &str = "Data/Game/LiveTuning";
    let folders = [
        (TUNING, TUNING, false),
        ("Data/Game/Patches", "Data/Game/Patches/Off", false),
        ("Data/Game/Patches/Off", "Data/Game/Patches", true),
        ("Data/Game/MTXStore", "Data/Game/MTXStore/Off", false),
        ("Data/Game/MTXStore/Off", "Data/Game/MTXStore", true),
    ];
    let mut out = Vec::new();
    for (dir, other_dir, other_on) in folders {
        let Ok(entries) = std::fs::read_dir(source.join(dir)) else { continue };
        for entry in entries.flatten().filter(|e| e.path().is_file()) {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.ends_with(".json") || (dir == TUNING && !name.starts_with("LiveTuningData")) {
                continue;
            }
            let other = if dir == TUNING { format!("OFF_{name}") } else { name.clone() };
            out.push((name.clone(), format!("{dir}/{name}"), format!("{other_dir}/{other}"), other_on));
        }
    }
    out
}

/// The user's copies of stock files switched the other way from how the update ships them, as
/// paths relative to the server folder. `keep_switched_files` replaces them after the install, so
/// the pre-update backup saves them with the files the install replaces.
fn switched_copies(source: &Path, server_dir: &Path) -> Vec<String> {
    switchable_files(source)
        .into_iter()
        .filter(|(_, _, other, _)| server_dir.join(other).is_file())
        .map(|(_, _, other, _)| other)
        .collect()
}

/// Puts back the user's on/off choice for stock files the update shipped in the other state.
/// Only a switch moves a stock file out of the place it ships in, so when both copies exist, the
/// other one is the user's choice. The update's copy replaces it. The user's copy is in the
/// pre-update backup (`switched_copies`).
fn keep_switched_files(server_dir: &Path, source: &Path) -> Result<Vec<KeptFile>, String> {
    let mut kept = Vec::new();
    for (name, shipped, other, other_on) in switchable_files(source) {
        let (shipped_path, other_path) = (server_dir.join(&shipped), server_dir.join(&other));
        if !shipped_path.is_file() || !other_path.is_file() {
            continue;
        }
        std::fs::rename(&shipped_path, &other_path)
            .map_err(|e| format!("Cannot move {}: {e}", shipped_path.display()))?;
        kept.push(KeptFile { file: name, enabled: other_on });
    }
    Ok(kept)
}

// ── Backup internals ──────────────────────────────────────────────────────────

/// Files under `source` whose installed copy in `server_dir` differs, as paths relative to both.
/// These are what an install overwrites. Blacklisted game data is left out, as in every backup.
fn changed_files(source: &Path, server_dir: &Path) -> Result<Vec<String>, String> {
    let same = |a: &Path, b: &Path| {
        let len = |p: &Path| std::fs::metadata(p).map(|m| m.len()).ok();
        len(a) == len(b) && matches!((std::fs::read(a), std::fs::read(b)), (Ok(x), Ok(y)) if x == y)
    };
    let mut out = Vec::new();
    let mut dirs = vec![PathBuf::new()];
    while let Some(rel) = dirs.pop() {
        let dir = source.join(&rel);
        for entry in std::fs::read_dir(&dir)
            .map_err(|e| format!("Cannot read {}: {e}", dir.display()))?
            .flatten()
        {
            let (path, rel) = (entry.path(), rel.join(entry.file_name()));
            if path.is_dir() {
                dirs.push(rel);
            } else if !is_blacklisted(&path) && server_dir.join(&rel).is_file() && !same(&path, &server_dir.join(&rel)) {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    out.sort();
    Ok(out)
}

/// `rel` is one of `targets` or inside one.
fn under_target(rel: &str, targets: &[String]) -> bool {
    targets.iter().any(|t| rel == t || rel.starts_with(&format!("{t}/")))
}

/// The target for player data: it stands for both the SQLite database and the JSON save named
/// in the config, whatever the persistence mode. A backup saves whichever exist.
pub(crate) const PLAYERS_TARGET: &str = "Players";

/// The targets with `PLAYERS_TARGET` swapped for the account files' paths, so a manifest only
/// holds real paths and restoring needs nothing else.
fn resolve_targets(server_exe: &str, targets: Vec<String>) -> Result<Vec<String>, String> {
    let server_dir = server_dir_from_exe(server_exe)?;
    let mut out = Vec::new();
    for target in targets {
        if target != PLAYERS_TARGET {
            out.push(target);
            continue;
        }
        for path in [crate::accounts::db_path(server_exe)?, crate::accounts::json_save_path(server_exe)?] {
            let rel = path.strip_prefix(&server_dir).map_err(|e| e.to_string())?;
            out.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
    out.dedup();
    Ok(out)
}

fn create_backup_inner(
    server_dir: &Path,
    targets: Vec<String>,
    replaced: Vec<String>,
    update: Option<UpdateVersions>,
    label: &str,
) -> Result<BackupManifest, String> {
    let now = Local::now();
    let stamp = now.format("%Y%m%d-%H%M%S").to_string();
    let created_at = now.to_rfc3339();

    std::fs::create_dir_all(server_dir.join("Backups"))
        .map_err(|e| format!("Cannot create backup directory: {e}"))?;
    // Not create_dir_all: a failed backup removes its folder, which must never be another backup's.
    let (mut id, mut n) = (stamp.clone(), 1);
    let backup_dir = loop {
        let dir = server_dir.join("Backups").join(&id);
        match std::fs::create_dir(&dir) {
            Ok(()) => break dir,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                id = format!("{stamp}-{n}");
                n += 1;
            }
            Err(e) => return Err(format!("Cannot create backup directory: {e}")),
        }
    };

    // A backup without its manifest never shows in the list, so a failed one is removed.
    let result = (|| {
        let mut backed_up = Vec::new();
        for target in &targets {
            let src = server_dir.join(target);
            if !src.exists() {
                continue;
            }
            copy_path(&src, &backup_dir.join(target))?;
            backed_up.push(target.clone());
        }
        // Files under a target are already in the backup.
        for file in replaced.iter().filter(|f| !under_target(f, &targets)) {
            copy_path(&server_dir.join(file), &backup_dir.join(file))?;
        }

        let manifest = BackupManifest {
            id: id.clone(),
            created_at,
            label: label.to_string(),
            targets: backed_up,
            size_bytes: dir_size(&backup_dir),
            replaced,
            update,
        };
        let json = serde_json::to_string_pretty(&manifest)
            .map_err(|e| format!("Cannot serialise manifest: {e}"))?;
        std::fs::write(backup_dir.join("manifest.json"), json)
            .map_err(|e| format!("Cannot write manifest: {e}"))?;
        Ok(manifest)
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&backup_dir);
    }
    result
}

// ── Update internals ──────────────────────────────────────────────────────────

async fn download_with_progress(app: &AppHandle, url: &str, dest: &Path, max: u64) -> Result<(), String> {
    let mut response = client()?.get(url).send().await
        .map_err(|e| format!("Download request failed: {e}"))?;

    if !response.status().is_success() {
        return Err(format!("Download failed with HTTP {}", response.status()));
    }

    let total_size = response.content_length().unwrap_or(0);
    let mut downloaded: u64 = 0;

    let mut file = tokio::fs::File::create(dest).await
        .map_err(|e| format!("Cannot create download file: {e}"))?;

    while let Some(chunk) = response.chunk().await
        .map_err(|e| format!("Download stream error: {e}"))?
    {
        check_cancelled()?;
        downloaded += chunk.len() as u64;
        if downloaded > max {
            return Err("The download is larger than GitHub lists it. Nothing was installed.".into());
        }

        file.write_all(&chunk).await
            .map_err(|e| format!("Cannot write download chunk: {e}"))?;

        if total_size > 0 {
            let pct = (downloaded as f32 / total_size as f32) * 100.0;
            emit_progress(app, "downloading", pct, None);
        }
    }

    file.flush().await
        .map_err(|e| format!("Cannot flush download file: {e}"))?;

    Ok(())
}

fn extract_zip_to(app: &AppHandle, zip_path: &Path, staging_dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(staging_dir)
        .map_err(|e| format!("Cannot create staging directory: {e}"))?;

    let file = std::fs::File::open(zip_path)
        .map_err(|e| format!("Cannot open zip file: {e}"))?;

    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("Cannot read zip archive: {e}"))?;

    let total = archive.len();

    for i in 0..total {
        let mut entry = archive.by_index(i)
            .map_err(|e| format!("Cannot read zip entry {i}: {e}"))?;

        let out_path = match entry.enclosed_name() {
            Some(p) => staging_dir.join(p),
            None => continue,
        };

        emit_progress(
            app,
            "extracting",
            (i + 1) as f32 / total as f32 * 100.0,
            entry.name().ok().map(|n| n.into_owned()),
        );

        if entry.is_dir() {
            std::fs::create_dir_all(&out_path)
                .map_err(|e| format!("Cannot create directory {}: {e}", out_path.display()))?;
        } else {
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("Cannot create parent directory: {e}"))?;
            }
            let mut out_file = std::fs::File::create(&out_path)
                .map_err(|e| format!("Cannot create file {}: {e}", out_path.display()))?;
            std::io::copy(&mut entry, &mut out_file)
                .map_err(|e| format!("Cannot extract {}: {e}", out_path.display()))?;
        }
    }

    Ok(())
}

async fn run_update_inner(
    app: &AppHandle,
    server_exe: &str,
    server_dir: &Path,
    zip_path: &Path,
    staging_dir: &Path,
    backup_targets: Vec<String>,
) -> Result<UpdateResult, String> {
    if crate::server::server_running(app, server_exe) {
        return Err("Cannot update while the server is running. Stop the server first.".into());
    }

    let flavour = server_flavour(app, server_exe)?;
    // Shown before the lookups below, so the bar appears at once instead of after them.
    emit_progress(app, "downloading", 0.0, None);
    let (build_date, url) = newest_build(&client()?, flavour)
        .await?
        .ok_or("No nightly build is available yet. Try again later.")?;
    if is_up_to_date(installed_build_date(server_exe).as_deref(), &build_date) {
        return Err(format!("This server already has the {build_date} build or a newer one."));
    }

    // Download, then check it against GitHub's sha256 before anything is extracted.
    let client = client()?;
    let digests = nightly_digests(&client, &artifact_name(flavour, &build_date)).await?;
    let max = digests.iter().map(|(size, _)| *size).max().unwrap_or(0);
    download_with_progress(app, &url, zip_path, max).await?;
    emit_progress(app, "verifying", 0.0, None);
    let data = tokio::fs::read(zip_path).await.map_err(|e| format!("Cannot read the download: {e}"))?;
    tokio::task::spawn_blocking(move || check_nightly(&data, &digests))
        .await
        .map_err(|e| format!("Check task failed: {e}"))??;
    check_cancelled()?;

    // Extract zip to staging dir
    emit_progress(app, "extracting", 0.0, None);
    {
        let app_clone = app.clone();
        let zip = zip_path.to_path_buf();
        let staging = staging_dir.to_path_buf();
        tokio::task::spawn_blocking(move || extract_zip_to(&app_clone, &zip, &staging))
            .await
            .map_err(|e| format!("Extraction task failed: {e}"))??;
    }
    check_cancelled()?;

    // Pre-update backup: the chosen targets, and every file the install will replace. After the
    // download, so a failed download leaves nothing behind.
    emit_progress(app, "backing_up", 0.0, None);
    let linked_name = crate::config::load_config(app).active_linked().map(|l| l.name.clone());
    let manifest = {
        let (dir, staging, exe) = (server_dir.to_path_buf(), staging_dir.to_path_buf(), PathBuf::from(server_exe));
        tokio::task::spawn_blocking(move || {
            let source = detect_source_dir(&staging)?;
            let mut replaced = changed_files(&source, &dir)?;
            replaced.extend(switched_copies(&source, &dir));
            replaced.sort();
            replaced.dedup();
            let update = UpdateVersions {
                linked_name,
                from: product_version(&exe),
                to: exe.file_name().and_then(|name| product_version(&source.join(name))),
            };
            create_backup_inner(&dir, resolve_targets(&exe.to_string_lossy(), backup_targets)?, replaced, Some(update), "pre-update")
        })
        .await
        .map_err(|e| format!("Backup task failed: {e}"))??
    };
    if let Err(e) = check_cancelled() {
        let _ = std::fs::remove_dir_all(server_dir.join("Backups").join(&manifest.id));
        return Err(e);
    }

    // Copy staged files into server dir
    emit_progress(app, "installing", 0.0, None);
    {
        let staging = staging_dir.to_path_buf();
        let dst = server_dir.to_path_buf();
        let m = manifest.clone();
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            let source = detect_source_dir(&staging)?;
            copy_dir_contents(&source, &dst).map_err(|e| roll_back(&dst, &m, e))
        })
        .await
        .map_err(|e| format!("Install task failed: {e}"))??;
    }

    // The targets aren't copied back, so upstream fixes to them always land. Edits the update
    // replaced are reported and can be put back from the backup with `put_back_edits`.
    let result = UpdateResult {
        edited: edited_files(server_dir, &manifest).iter().map(|rel| crate::store::file_name_of(Path::new(rel))).collect(),
        kept: keep_switched_files(server_dir, &detect_source_dir(staging_dir)?)?,
        backup_id: manifest.id,
    };
    let (dir, keep) = (server_dir.to_path_buf(), crate::config::load_config(app).keep_auto_backups);
    let _ = tokio::task::spawn_blocking(move || prune_auto_backups(&dir, keep, &[])).await;
    Ok(result)
}

/// After a failed install, copies the replaced files and then the targets back from the pre-update
/// backup, carrying on past errors. Returns the install error with what happened to the rollback.
/// Files new in the build and the blacklisted .sip files stay as the update left them.
fn roll_back(server_dir: &Path, manifest: &BackupManifest, error: String) -> String {
    let backup_dir = server_dir.join("Backups").join(&manifest.id);
    let mut failed = None;
    for rel in manifest.replaced.iter().chain(&manifest.targets) {
        if let Err(e) = copy_path(&backup_dir.join(rel), &server_dir.join(rel)) {
            failed.get_or_insert(e);
        }
    }
    let id = &manifest.id;
    match failed {
        None => format!("Install failed: {error}. The replaced files were put back from the Pre-update backup {id}."),
        Some(e) => format!("Install failed: {error}. Some files couldn't be put back ({e}). Copy them from Backups\\{id} in the server folder."),
    }
}

/// Replaced files the app had saved over (`write_with_backup` leaves a `.json.bak` beside them),
/// as paths relative to the server folder.
fn edited_files(server_dir: &Path, manifest: &BackupManifest) -> Vec<String> {
    manifest
        .replaced
        .iter()
        .filter(|rel| rel.ends_with(".json") && server_dir.join(rel).with_extension("json.bak").is_file())
        .cloned()
        .collect()
}

// ── Tauri commands ────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn check_update_available(app: AppHandle, server_exe: Option<String>) -> Result<UpdateInfo, String> {
    let installed_build_date = server_exe.as_deref().and_then(installed_build_date);
    let flavour = match server_flavour(&app, server_exe.as_deref().unwrap_or_default()) {
        Ok(flavour) => flavour,
        Err(reason) => {
            return Ok(UpdateInfo {
                build_date: String::new(),
                download_url: String::new(),
                available: false,
                installed_build_date,
                up_to_date: false,
                unavailable_reason: Some(reason),
            })
        }
    };
    Ok(match newest_build(&client()?, flavour).await? {
        Some((build_date, download_url)) => UpdateInfo {
            up_to_date: is_up_to_date(installed_build_date.as_deref(), &build_date),
            installed_build_date,
            build_date,
            download_url,
            available: true,
            unavailable_reason: None,
        },
        None => {
            let [build_date, _] = candidate_dates(Utc::now());
            UpdateInfo {
                download_url: build_download_url(flavour, &build_date),
                build_date,
                available: false,
                installed_build_date,
                up_to_date: false,
                unavailable_reason: None,
            }
        }
    })
}

static UPDATE_RUNNING: AtomicBool = AtomicBool::new(false);

/// True while `run_update` holds the lock.
pub(crate) fn update_running() -> bool {
    UPDATE_RUNNING.load(Ordering::SeqCst)
}

/// Held while an update runs. Two runs would share `_update.zip` and the staging folder, and the
/// UI can't prevent it: leaving the tab resets its own "updating" flag while the run continues.
struct UpdateLock;

impl UpdateLock {
    fn acquire() -> Option<Self> {
        UPDATE_RUNNING
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| {
                CANCEL_REQUESTED.store(false, Ordering::SeqCst);
                Self
            })
    }
}

/// Stops the running update at its next check. The install itself can't be cancelled.
#[tauri::command]
pub fn cancel_update() {
    CANCEL_REQUESTED.store(true, Ordering::SeqCst);
}

impl Drop for UpdateLock {
    fn drop(&mut self) {
        UPDATE_RUNNING.store(false, Ordering::SeqCst);
    }
}

#[tauri::command]
pub async fn run_update(
    app: AppHandle,
    server_exe: String,
    backup_targets: Vec<String>,
) -> Result<UpdateResult, String> {
    // Before anything else: the cleanup below would delete the running update's files
    let _lock = UpdateLock::acquire().ok_or("An update is already running.")?;
    let server_dir = server_dir_from_exe(&server_exe)?;
    let zip_path = server_dir.join("_update.zip");
    let staging_dir = server_dir.join("_update_staging");

    let result = run_update_inner(&app, &server_exe, &server_dir, &zip_path, &staging_dir, backup_targets).await;

    // Always clean up temp files regardless of outcome
    let _ = std::fs::remove_file(&zip_path);
    let _ = std::fs::remove_dir_all(&staging_dir);

    if result.is_ok() {
        emit_progress(&app, "done", 100.0, None);
    }

    result
}

fn ensure_server_stopped(app: &AppHandle, server_exe: &str) -> Result<(), String> {
    if crate::server::server_running(app, server_exe) {
        return Err("Stop the server first".into());
    }
    Ok(())
}

/// Runs file copies off the main thread, so the window doesn't freeze while they run.
async fn off_main<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn create_backup(
    app: AppHandle,
    server_exe: String,
    targets: Vec<String>,
    label: String,
) -> Result<BackupManifest, String> {
    // A copy of Account.db taken mid-write is torn.
    ensure_server_stopped(&app, &server_exe)?;
    off_main(move || backup(&server_exe, targets, &label)).await
}

fn backup(server_exe: &str, targets: Vec<String>, label: &str) -> Result<BackupManifest, String> {
    create_backup_inner(&server_dir_from_exe(server_exe)?, resolve_targets(server_exe, targets)?, vec![], None, label)
}

#[tauri::command]
pub fn list_backups(server_exe: String) -> Result<Vec<BackupManifest>, String> {
    list_manifests(&server_dir_from_exe(&server_exe)?)
}

/// Deletes the oldest automatic (pre-update and pre-restore) backups beyond the newest `keep`,
/// except `spare`. 0 keeps all. Manual backups are never deleted.
/// Best effort, a backup that can't be deleted is left for the next run.
fn prune_auto_backups(server_dir: &Path, keep: u32, spare: &[&str]) {
    if keep == 0 {
        return;
    }
    let Ok(all) = list_manifests(server_dir) else { return };
    for m in all.iter().filter(|m| m.label != "manual").skip(keep as usize) {
        if !spare.contains(&m.id.as_str()) {
            let _ = std::fs::remove_dir_all(server_dir.join("Backups").join(&m.id));
        }
    }
}

/// The backups in the server's Backups folder, newest first.
fn list_manifests(server_dir: &Path) -> Result<Vec<BackupManifest>, String> {
    let backups_dir = server_dir.join("Backups");

    if !backups_dir.exists() {
        return Ok(vec![]);
    }

    let mut manifests: Vec<BackupManifest> = Vec::new();

    for entry in std::fs::read_dir(&backups_dir)
        .map_err(|e| format!("Cannot read Backups directory: {e}"))?
    {
        let entry = entry.map_err(|e| format!("Directory entry error: {e}"))?;
        if !entry.path().is_dir() {
            continue;
        }
        let manifest_path = entry.path().join("manifest.json");
        if !manifest_path.exists() {
            continue;
        }
        let contents = match std::fs::read_to_string(&manifest_path) {
            Ok(s) => s,
            Err(_) => continue,
        };
        if let Ok(m) = serde_json::from_str::<BackupManifest>(&contents) {
            manifests.push(m);
        }
    }

    // Newest first
    manifests.sort_by(|a, b| b.created_at.cmp(&a.created_at));

    Ok(manifests)
}

/// `roll_back` also copies back the server files an update replaced, putting the old build back.
/// `only` restores just those of the backup's targets, all of them when left out.
#[tauri::command]
pub async fn restore_backup(
    app: AppHandle,
    server_exe: String,
    backup_id: String,
    roll_back: Option<bool>,
    only: Option<Vec<String>>,
) -> Result<Vec<String>, String> {
    // A running server writes its players back over the restored files.
    ensure_server_stopped(&app, &server_exe)?;
    if update_running() {
        return Err("Wait for the update to finish first".into());
    }
    let keep = crate::config::load_config(&app).keep_auto_backups;
    off_main(move || {
        let moved = restore_from(&server_exe, &backup_id, roll_back.unwrap_or(false), only.as_deref())?;
        prune_auto_backups(&server_dir_from_exe(&server_exe)?, keep, &[&backup_id]);
        Ok(moved)
    })
    .await
}

#[cfg(test)]
fn restore(server_exe: &str, backup_id: &str) -> Result<Vec<String>, String> {
    restore_from(server_exe, backup_id, false, None)
}

/// Copies the backup's targets back (or just `only` of them), and with `roll_back` the files its
/// update replaced, after backing up what they replace. Returns the names that copies switched the
/// other way were moved aside to.
/// A roll back leaves files new in the newer build in place, as a failed install does.
fn restore_from(server_exe: &str, backup_id: &str, roll_back: bool, only: Option<&[String]>) -> Result<Vec<String>, String> {
    let (server_dir, backup_dir) = backup_dir(server_exe, backup_id)?;

    if !backup_dir.exists() {
        return Err(format!("Backup '{backup_id}' not found"));
    }

    let manifest = read_manifest(&backup_dir)?;
    if roll_back && manifest.replaced.is_empty() {
        return Err("This backup has no server files to roll back to".into());
    }
    let targets = match only {
        None => manifest.targets.clone(),
        Some(only) => {
            if let Some(t) = only.iter().find(|t| !manifest.targets.contains(t)) {
                return Err(format!("This backup has no '{t}'"));
            }
            manifest.targets.iter().filter(|t| only.contains(t)).cloned().collect()
        }
    };
    let replaced = if roll_back { manifest.replaced.clone() } else { vec![] };
    // A roll back's own backup holds the newer server files and versions, so it can be undone the same way.
    let update = roll_back.then(|| UpdateVersions {
        linked_name: manifest.update.as_ref().and_then(|u| u.linked_name.clone()),
        from: product_version(Path::new(server_exe)),
        to: manifest.update.as_ref().and_then(|u| u.from.clone()),
    });

    // So a restore can be undone, a partial one included.
    let before = create_backup_inner(&server_dir, targets.clone(), replaced.clone(), update, "pre-restore")?;
    let failed = |e: String| format!("{e}. The files from before the restore are in backup {}.", before.id);

    let copied: Vec<String> = targets.into_iter().chain(replaced).collect();
    for rel in &copied {
        copy_path(&backup_dir.join(rel), &server_dir.join(rel)).map_err(failed)?;
    }

    // Copying merges, so a file switched the other way since the backup would now be in both
    // places, and the next update would take that copy as the user's choice. Move it aside.
    let mut moved = Vec::new();
    for (_, shipped, other, _) in switchable_files(&backup_dir) {
        let other_path = server_dir.join(&other);
        if under_target(&shipped, &copied) && !backup_dir.join(&other).is_file() && other_path.is_file() {
            let bak = crate::store::move_aside(&other_path).map_err(failed)?;
            moved.push(crate::store::file_name_of(&bak));
        }
    }
    Ok(moved)
}

/// The server folder and `Backups/<backup_id>` in it. The id comes from the frontend, so it must be
/// one plain folder name: `..`, separators or a drive would point outside Backups.
fn backup_dir(server_exe: &str, backup_id: &str) -> Result<(PathBuf, PathBuf), String> {
    let mut parts = Path::new(backup_id).components();
    if !matches!((parts.next(), parts.next()), (Some(std::path::Component::Normal(_)), None)) {
        return Err("Invalid backup id".into());
    }
    let server_dir = server_dir_from_exe(server_exe)?;
    let dir = server_dir.join("Backups").join(backup_id);
    Ok((server_dir, dir))
}

fn read_manifest(backup_dir: &Path) -> Result<BackupManifest, String> {
    let contents = std::fs::read_to_string(backup_dir.join("manifest.json"))
        .map_err(|e| format!("Cannot read backup manifest: {e}"))?;
    serde_json::from_str(&contents).map_err(|e| format!("Cannot parse backup manifest: {e}"))
}

#[tauri::command]
pub async fn put_back_edits(app: AppHandle, server_exe: String, backup_id: String) -> Result<(), String> {
    ensure_server_stopped(&app, &server_exe)?;
    let keep = crate::config::load_config(&app).keep_auto_backups;
    off_main(move || {
        restore_edits(&server_exe, &backup_id)?;
        prune_auto_backups(&server_dir_from_exe(&server_exe)?, keep, &[&backup_id]);
        Ok(())
    })
    .await
}

/// Copies the edited files a pre-update backup's update replaced back over the update's copies,
/// after backing those copies up.
fn restore_edits(server_exe: &str, backup_id: &str) -> Result<(), String> {
    let (server_dir, backup_dir) = backup_dir(server_exe, backup_id)?;
    let files = edited_files(&server_dir, &read_manifest(&backup_dir)?);
    if files.is_empty() {
        return Ok(());
    }
    let before = create_backup_inner(&server_dir, files.clone(), vec![], None, "pre-restore")?;
    for rel in &files {
        copy_path(&backup_dir.join(rel), &server_dir.join(rel))
            .map_err(|e| format!("{e}. The update's copies are in backup {}.", before.id))?;
    }
    Ok(())
}

#[tauri::command]
pub async fn delete_backup(server_exe: String, backup_id: String) -> Result<(), String> {
    off_main(move || remove_backup(&server_exe, &backup_id)).await
}

fn remove_backup(server_exe: &str, backup_id: &str) -> Result<(), String> {
    let (_, backup_dir) = backup_dir(server_exe, backup_id)?;

    if !backup_dir.exists() {
        return Err(format!("Backup '{backup_id}' not found"));
    }

    crate::recycle::recycle(&backup_dir).map_err(|e| format!("Cannot delete backup: {e}"))
}

#[tauri::command]
pub fn get_backups_dir(server_exe: String) -> Result<String, String> {
    let server_dir = server_dir_from_exe(&server_exe)?;
    let backups_dir = server_dir.join("Backups");
    std::fs::create_dir_all(&backups_dir)
        .map_err(|e| format!("Cannot create Backups directory: {e}"))?;
    backups_dir
        .to_str()
        .ok_or_else(|| "Backups path contains invalid UTF-8".to_string())
        .map(|s| s.to_string())
}

// ── New local server ─────────────────────────────────────────────────────────

/// A folder to put a new server in: beside the game's own folder, named for the build.
#[tauri::command]
pub fn suggest_server_dir(game_exe: String, version: String) -> Option<String> {
    let root = crate::game_data::client_game_dir(&game_exe)?.parent()?.parent()?.to_path_buf();
    let parent = root.parent()?;
    (1..10)
        .map(|n| parent.join(if n == 1 { format!("MHServerEmu {version}") } else { format!("MHServerEmu {version} ({n})") }))
        .find(|d| check_install_dir(d).is_ok())
        .map(|d| d.to_string_lossy().into_owned())
}

/// A new server only goes into a folder that is empty or not there yet, so nothing is overwritten.
/// `install_server` relies on this: when an install fails it deletes everything in the folder. Keep
/// the two together, and never let a non-empty folder past this check.
fn check_install_dir(dir: &Path) -> Result<(), String> {
    if !dir.is_absolute() {
        return Err("Pick a full folder path to install to.".into());
    }
    if dir.exists() {
        let mut entries = std::fs::read_dir(dir).map_err(|_| format!("{} isn't a folder.", dir.display()))?;
        if entries.next().is_some() {
            return Err(format!("{} isn't empty. Pick an empty or new folder.", dir.display()));
        }
    }
    Ok(())
}

/// Installs MHServerEmu release `release_tag` from Crypto137's GitHub (checked against GitHub's
/// sha256) into `dir` and returns the path of its MHServerEmu.exe. Refuses a server for another game
/// build than `version`. Shares the update lock, since both use the progress events and Cancel.
#[tauri::command]
pub async fn install_server(app: AppHandle, version: String, dir: String, release_tag: String) -> Result<String, String> {
    let _lock = UpdateLock::acquire().ok_or("A server update is running. Try again when it ends.")?;
    let dir = PathBuf::from(dir.trim());
    check_install_dir(&dir)?;
    let created = !dir.exists();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
    let zip_path = dir.join("_download.zip");
    let staging = dir.join("_download_staging");

    let result = async {
        emit_progress(&app, "downloading", 0.0, None);
        let zip = crate::app_update::download_server_release(&release_tag).await?;
        tokio::fs::write(&zip_path, zip).await.map_err(|e| format!("Cannot save the download: {e}"))?;
        check_cancelled()?;
        emit_progress(&app, "extracting", 0.0, None);
        let (a, z, st, d, v) = (app.clone(), zip_path.clone(), staging.clone(), dir.clone(), version.clone());
        tokio::task::spawn_blocking(move || -> Result<PathBuf, String> {
            extract_zip_to(&a, &z, &st)?;
            check_cancelled()?;
            let source = detect_source_dir(&st)?;
            for entry in std::fs::read_dir(&source).map_err(|e| format!("Cannot read the download: {e}"))?.flatten() {
                std::fs::rename(entry.path(), d.join(entry.file_name()))
                    .map_err(|e| format!("Cannot move {}: {e}", entry.file_name().to_string_lossy()))?;
            }
            // The release has the server in MHServerEmu\ with Apache24\ beside it, the layout Start Apache expects.
            let exe = d.join("MHServerEmu").join("MHServerEmu.exe");
            if !exe.is_file() {
                return Err("The download has no MHServerEmu\\MHServerEmu.exe in it.".into());
            }
            match crate::versions::server_version(&exe.to_string_lossy()) {
                Some(found) if found == v => Ok(exe),
                Some(found) => Err(format!("That MHServerEmu is for game {found}, not {v}. Nothing was kept.")),
                None => Err("Couldn't tell which game build that MHServerEmu is for, so it wasn't kept.".into()),
            }
        })
        .await
        .map_err(|e| format!("Install task failed: {e}"))?
    }
    .await;

    let _ = std::fs::remove_file(&zip_path);
    let _ = std::fs::remove_dir_all(&staging);
    match result {
        Ok(exe) => {
            emit_progress(&app, "done", 100.0, None);
            Ok(exe.to_string_lossy().into_owned())
        }
        Err(e) => {
            // check_install_dir passed above, so the folder was empty or new and everything in it now
            // came from this install. Safe only while that check stays.
            if created {
                let _ = std::fs::remove_dir_all(&dir);
            } else if let Ok(entries) = std::fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    let _ = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
                }
            }
            Err(e)
        }
    }
}

#[cfg(test)]
#[path = "../../tests/rust/test_updater.rs"]
mod tests;