// ── accounts.rs ────────────────────────────────────────────────────────────
//
// Account import: parse a !account download JSON export, remap all IDs to
// avoid collisions, and write the data into Account.db.

use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use pbkdf2::pbkdf2_hmac;
use rand::RngCore;
use regex::Regex;
use rusqlite::{params, Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use sha2::Sha512;
use tauri::AppHandle;

// ── JSON import types ──────────────────────────────────────────────────────

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ImportJson {
    email: String,
    player_name: String,
    password_hash: String,
    salt: String,
    user_level: u8,
    flags: i32,
    player: ImportPlayer,
    avatars: Vec<ImportEntity>,
    team_ups: Vec<ImportEntity>,
    items: Vec<ImportEntity>,
    controlled_entities: Vec<ImportEntity>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ImportPlayer {
    db_guid: i64,
    archive_data: String,
    start_target: i64,
    #[serde(rename = "AOIVolume")]
    aoi_volume: i32,
    gazillionite_balance: i64,
    last_logout_time: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ImportEntity {
    db_guid: i64,
    container_db_guid: i64,
    inventory_proto_guid: i64,
    slot: u32,
    entity_proto_guid: i64,
    archive_data: String,
}

// ── Public types ───────────────────────────────────────────────────────────

/// Summary returned to the frontend after parsing the import file.
#[derive(Serialize, Clone)]
pub struct ImportSummary {
    pub player_name: String,
    pub email: String,
    pub avatar_count: usize,
    pub team_up_count: usize,
    pub item_count: usize,
    pub controlled_entity_count: usize,
    pub user_level: u8,
    pub flags: i32,
    /// Game version the save is from, like "1.52". None when it has no readable one.
    pub version: Option<String>,
}

/// A single account entry. Used by the frontend both to pre-check Add-mode
/// email/player-name conflicts, and to resolve which account a server
/// profile's email corresponds to for Restore (Replace mode).
#[derive(Serialize)]
pub struct AccountEntry {
    /// Stored as a decimal string to preserve full i64 precision across the JS boundary.
    pub id: String,
    pub player_name: String,
    pub email: String,
}

/// A single backup file discovered in the game's Download/ folder.
#[derive(Serialize)]
pub struct BackupFileEntry {
    pub path: String,
    pub file_name: String,
    pub player_name: String,
    pub account_id_hex: String,
    /// ISO 8601 UTC timestamp parsed from the filename. Always Some in
    /// practice since the regex match already requires the date group;
    /// kept optional so a future looser pattern can't panic here.
    pub modified: Option<String>,
}

/// Frontend-supplied overrides applied on top of the imported JSON values.
#[derive(Deserialize)]
pub struct ImportOverrides {
    pub email: Option<String>,
    pub player_name: Option<String>,
    /// If Some and non-empty the password is re-hashed; otherwise the
    /// original PasswordHash / Salt blobs from the JSON are kept as-is.
    pub new_password: Option<String>,
    /// The account's user level, or None to keep the export's.
    pub user_level: Option<u8>,
}

// ── Helpers ────────────────────────────────────────────────────────────────

pub(crate) fn db_path(server_exe: &str) -> Result<PathBuf, String> {
    let name = crate::ini::read_merged_value(server_exe, "SQLiteDBManager", "FileName", "Account.db");
    // Plain names and subfolders only: an absolute, drive, UNC or `..` value
    // would escape Data/ (and a UNC path makes Windows open a network share).
    let plain = Path::new(&name).components().all(|c| matches!(c, Component::Normal(_)));
    if name.is_empty() || !plain {
        return Err(format!(
            "Invalid [SQLiteDBManager] FileName '{name}': must be a file name relative to Data/."
        ));
    }
    Ok(crate::paths::server_dir(server_exe)?.join("Data").join(name))
}

fn open_db(server_exe: &str) -> Result<Connection, String> {
    let path = db_path(server_exe)?;
    if !path.exists() {
        let name = path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
        return Err(format!("{name} not found. Start the server once to create it."));
    }
    // No CREATE flag: the server owns this file, and an empty one made here
    // would be picked up by MHServerEmu as an existing (schema-less) database.
    let conn = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(|e| format!("Failed to open database: {e}"))?;
    // The Item table has three FOREIGN KEY constraints on ContainerDbGuid
    // (Player, Avatar, TeamUp). SQLite checks all of them independently,
    // so a single ContainerDbGuid value can never satisfy all three at once.
    // MHServerEmu does not enable FK enforcement; we match that behaviour.
    // Referential integrity is maintained by the ID remap logic in this module.
    conn.execute_batch("PRAGMA foreign_keys = OFF;")
        .map_err(|e| format!("Failed to configure database: {e}"))?;
    Ok(conn)
}

fn read_varint(bytes: &[u8], pos: &mut usize) -> Option<u32> {
    let mut value: u64 = 0;
    for shift in (0..35).step_by(7) {
        let byte = *bytes.get(*pos)?;
        *pos += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return u32::try_from(value).ok();
        }
    }
    None
}

/// The game build number in a persistent archive's header: u32 size, varint archive version,
/// varint game build (MHServerEmu.Core/Serialization/Archive.cs WriteHeader).
fn save_game_build(archive: &[u8]) -> Option<u32> {
    let mut pos = 4;
    read_varint(archive, &mut pos)?;
    read_varint(archive, &mut pos)
}

/// A server reads saves in its own build's format and only warns on a mismatch, so a save from
/// another game version is refused before anything is written. With no detected server version
/// there is nothing to compare against, and the import goes ahead as before.
fn check_export_build(data: &ImportJson, server_version: Option<&str>) -> Result<(), String> {
    let Some(server_build) = server_version.and_then(crate::versions::game_build) else {
        return Ok(());
    };
    let player = BASE64
        .decode(&data.player.archive_data)
        .map_err(|e| format!("Invalid Player.ArchiveData: {e}"))?;
    match save_game_build(&player) {
        Some(build) if build == server_build => Ok(()),
        Some(build) => Err(format!(
            "This export is from {} and this server runs {}. Saves can't move between game versions.",
            crate::versions::build_label(build),
            crate::versions::build_label(server_build)
        )),
        None => Err("This export's save data has no readable game version.".into()),
    }
}

fn read_and_parse(json_path: &str) -> Result<ImportJson, String> {
    let raw = fs::read_to_string(json_path)
        .map_err(|e| format!("Failed to read file: {e}"))?;
    // Strip UTF-8 BOM if present.
    let content = raw.strip_prefix('\u{FEFF}').unwrap_or(&raw);
    serde_json::from_str(content).map_err(|e| format!("Failed to parse JSON: {e}"))
}

/// PBKDF2-HMAC-SHA512, 210 000 iterations, 64-byte key and salt.
/// Matches CryptographyHelper.HashPassword in MHServerEmu.
fn hash_password(password: &str) -> (Vec<u8>, Vec<u8>) {
    let mut salt = vec![0u8; 64];
    rand::thread_rng().fill_bytes(&mut salt);
    (derive_hash(password, &salt), salt)
}

fn derive_hash(password: &str, salt: &[u8]) -> Vec<u8> {
    let mut hash = vec![0u8; 64];
    pbkdf2_hmac::<Sha512>(password.as_bytes(), salt, 210_000, &mut hash);
    hash
}

/// Read-only: the server may be running and the launcher only needs to look.
fn open_db_read_only(server_exe: &str) -> Result<Connection, String> {
    let path = db_path(server_exe)?;
    Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| format!("Failed to open database: {e}"))
}

fn email_exists(conn: &Connection, email: &str) -> Result<bool, String> {
    Ok(count(conn, "SELECT COUNT(*) FROM Account WHERE Email = ?1 COLLATE NOCASE", email)? > 0)
}

/// True when `password` hashes to the stored hash for `email`. False for an unknown email.
fn password_matches(conn: &Connection, email: &str, password: &str) -> Result<bool, String> {
    let row = conn.query_row(
        "SELECT PasswordHash, Salt FROM Account WHERE Email = ?1 COLLATE NOCASE",
        params![email],
        |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, Vec<u8>>(1)?)),
    );
    match row {
        Ok((hash, salt)) => Ok(derive_hash(password, &salt) == hash),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}

/// Returns the highest ID currently stored across all entity tables so that
/// freshly generated IDs cannot collide with existing rows.
fn max_existing_id(conn: &Connection) -> Result<i64, rusqlite::Error> {
    conn.query_row(
        "SELECT COALESCE(MAX(id), 0) FROM (
            SELECT Id      AS id FROM Account
            UNION ALL SELECT DbGuid AS id FROM Player
            UNION ALL SELECT DbGuid AS id FROM Avatar
            UNION ALL SELECT DbGuid AS id FROM TeamUp
            UNION ALL SELECT DbGuid AS id FROM Item
            UNION ALL SELECT DbGuid AS id FROM ControlledEntity
        )",
        [],
        |row| row.get::<_, i64>(0),
    )
}

// ── Tauri commands ─────────────────────────────────────────────────────────

/// Parse the import file and return a summary. Does not touch the database.
/// Refuses an export from another game version than `server_exe`'s, as the import
/// would, so the modal says so before any fields are filled in.
#[tauri::command]
pub fn parse_import_json(json_path: String, server_exe: String) -> Result<ImportSummary, String> {
    let data = read_and_parse(&json_path)?;
    check_export_build(&data, crate::versions::server_version(&server_exe))?;
    let version = BASE64
        .decode(&data.player.archive_data)
        .ok()
        .and_then(|player| save_game_build(&player))
        .map(crate::versions::build_label);
    Ok(ImportSummary {
        player_name: data.player_name,
        email: data.email,
        avatar_count: data.avatars.len(),
        team_up_count: data.team_ups.len(),
        item_count: data.items.len(),
        controlled_entity_count: data.controlled_entities.len(),
        user_level: data.user_level,
        flags: data.flags,
        version,
    })
}

/// Scan `<game_exe_dir>/Download` for account export files written by the
/// in-game `!account download` command. Filenames follow the pattern
/// `0x{IdHex}_{PlayerName}_{yyyy-MM-dd_HH.mm.ss}.json` (see FileHelper on
/// the MHServerEmu side — time components are dot-separated, not
/// underscore-separated). Non-matching files are silently skipped rather
/// than surfaced as errors. Returns an empty list if game_exe is unset or
/// the Download folder doesn't exist — the frontend falls back to the
/// upload button in either case.
#[tauri::command]
pub fn scan_download_backups(game_exe: String) -> Result<Vec<BackupFileEntry>, String> {
    if game_exe.trim().is_empty() {
        return Ok(Vec::new());
    }

    let dir = match Path::new(&game_exe).parent() {
        Some(p) => p.join("Download"),
        None => return Ok(Vec::new()),
    };

    if !dir.is_dir() {
        return Ok(Vec::new());
    }

    let re = Regex::new(r"^(0x[0-9A-Fa-f]+)_(.+)_(\d{4}-\d{2}-\d{2}_\d{2}\.\d{2}\.\d{2})\.json$")
        .map_err(|e| format!("Invalid pattern: {e}"))?;

    let entries = fs::read_dir(&dir)
        .map_err(|e| format!("Failed to read Download folder: {e}"))?;

    let mut backups: Vec<BackupFileEntry> = Vec::new();

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(caps) = re.captures(file_name) else {
            continue;
        };

        let date_raw = &caps[3];
        let modified = date_raw
            .split_once('_')
            .map(|(date, time)| format!("{date}T{}Z", time.replace('.', ":")));

        backups.push(BackupFileEntry {
            path: path.to_string_lossy().to_string(),
            file_name: file_name.to_string(),
            player_name: caps[2].to_string(),
            account_id_hex: caps[1].to_string(),
            modified,
        });
    }

    // Newest first.
    backups.sort_by(|a, b| b.modified.cmp(&a.modified));

    Ok(backups)
}

/// Return every account in the database, ordered by player name.
/// Used for client-side email/player-name conflict checking during Add.
#[tauri::command]
pub fn list_accounts_for_import(server_exe: String) -> Result<Vec<AccountEntry>, String> {
    let conn = open_db(&server_exe)?;
    let mut stmt = conn
        .prepare(
            "SELECT Id, PlayerName, Email \
             FROM Account \
             ORDER BY PlayerName COLLATE NOCASE",
        )
        .map_err(|e| e.to_string())?;

    let rows = stmt
        .query_map([], |row| {
            let id: i64 = row.get(0)?;
            Ok(AccountEntry {
                id: id.to_string(),
                player_name: row.get(1)?,
                email: row.get(2)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    Ok(rows)
}

/// Whether an account with this email exists. Errors while the database is missing or
/// locked, so callers polling after a console command should treat an error as "not yet".
#[tauri::command]
pub fn account_exists(server_exe: String, email: String) -> Result<bool, String> {
    email_exists(&open_db_read_only(&server_exe)?, email.trim())
}

/// Whether `password` is the account's current password, checked against the stored
/// hash and salt. Used to confirm a console `!account create` or `!account password` landed.
#[tauri::command]
pub fn account_password_matches(server_exe: String, email: String, password: String) -> Result<bool, String> {
    password_matches(&open_db_read_only(&server_exe)?, email.trim(), &password)
}

/// Lowercased names from `Data/PlayerNameBlacklist.txt`, which the server refuses for new
/// accounts. Empty when the file is absent.
#[tauri::command]
pub fn blocked_player_names(server_exe: String) -> Result<Vec<String>, String> {
    let path = crate::paths::server_dir(&server_exe)?.join("Data").join("PlayerNameBlacklist.txt");
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(&path).map_err(|e| format!("Failed to read PlayerNameBlacklist.txt: {e}"))?;
    Ok(raw
        .trim_start_matches('\u{FEFF}')
        .lines()
        .map(|l| l.trim().to_lowercase())
        .filter(|l| !l.is_empty())
        .collect())
}

/// Perform the account import.
///
/// `mode` is either `"add"` (create a new account) or `"replace"` (overwrite
/// the game-data of an existing account identified by `target_id`).
/// `overrides` only applies to `"add"` — Replace never touches Email,
/// PlayerName, Password, UserLevel, or Flags, so it's ignored if supplied.
///
/// Conflict errors are returned with a prefix that the frontend can parse:
///   `EMAIL_CONFLICT:...`
///   `NAME_CONFLICT:...`
/// (Add only — Replace can't produce these since it never touches identity.)
/// Replace first copies Account.db and returns the copy's file name.
#[tauri::command]
pub fn import_account(
    server_exe: String,
    json_path: String,
    mode: String,
    target_id: Option<String>,
    overrides: Option<ImportOverrides>,
    app: AppHandle,
) -> Result<Option<String>, String> {
    // A running server holds the account in memory and writes it back over the import.
    if crate::server::server_running(&app, &server_exe) {
        return Err("Stop the server before importing an account.".into());
    }

    let data = read_and_parse(&json_path)?;
    check_export_build(&data, crate::versions::server_version(&server_exe))?;

    let mut conn = open_db(&server_exe)?;
    // Replace overwrites an account's progress, so keep a copy to undo it with.
    let copy = if mode == "replace" { Some(copy_account_db(&server_exe, &conn)?) } else { None };
    let tx = conn.transaction().map_err(|e| e.to_string())?;

    let result = match mode.as_str() {
        "add" => {
            let overrides = overrides.unwrap_or(ImportOverrides {
                email: None,
                player_name: None,
                new_password: None,
                user_level: None,
            });
            do_add_with_overrides(&tx, &overrides, &data)
        }
        "replace" => {
            let target: i64 = match target_id {
                Some(t) => t
                    .parse()
                    .map_err(|e| format!("Invalid target account id '{t}': {e}"))?,
                None => return Err("A target account must be selected for Replace mode.".to_owned()),
            };
            do_replace(&tx, target, &data)
        }
        other => Err(format!("Unknown import mode: {other}")),
    };

    result?;
    // On Err above the transaction is dropped, triggering an automatic rollback.
    tx.commit().map_err(|e| e.to_string())?;
    Ok(copy)
}

/// Copy Account.db next to itself, like the JSON save copy. VACUUM INTO writes a standalone
/// database holding every committed change, including ones still in the server's `-wal` file
/// that a plain file copy of Account.db would miss. It can't run inside a transaction.
fn copy_account_db(server_exe: &str, conn: &Connection) -> Result<String, String> {
    copy_save(server_exe, "SQLiteDBManager", &db_path(server_exe)?, |target| {
        conn.execute("VACUUM INTO ?1", [target.to_string_lossy()])
            .map(|_| ())
            .map_err(|e| format!("Failed to copy the account database: {e}"))
    })
}

/// Restore a `!account download` file as the save of a JSON-storage server
/// ([PlayerManager] UseJsonDBManager=true). That file has the same shape as the
/// server's save and the loader doesn't check the Id, so it is written as is,
/// with UserLevel forced to Admin. The backup's player name goes to
/// [JsonDBManager] PlayerName, which the server applies on every start.
/// Returns the file name of the copy made of the previous save, if there was one.
#[tauri::command]
pub fn restore_json_account(
    server_exe: String,
    json_path: String,
    app: AppHandle,
) -> Result<Option<String>, String> {
    // A running server rewrites the save from memory on every player save.
    if crate::server::server_running(&app, &server_exe) {
        return Err("Stop the server before restoring a backup.".into());
    }
    restore_json_save(&server_exe, &json_path)
}

pub(crate) fn json_save_path(server_exe: &str) -> Result<PathBuf, String> {
    let name = crate::ini::read_merged_value(server_exe, "JsonDBManager", "FileName", "DefaultAccount.json");
    // A single plain name: the copies made below are looked up next to it in Data/.
    let mut parts = Path::new(&name).components();
    if !matches!((parts.next(), parts.next()), (Some(Component::Normal(_)), None)) {
        return Err(format!("Invalid [JsonDBManager] FileName '{name}': must be a file name in Data/."));
    }
    Ok(crate::paths::server_dir(server_exe)?.join("Data").join(name))
}

fn restore_json_save(server_exe: &str, json_path: &str) -> Result<Option<String>, String> {
    let data = read_and_parse(json_path)?;
    check_export_build(&data, crate::versions::server_version(server_exe))?;
    if data.player_name.chars().any(char::is_control) {
        return Err("The backup's player name contains control characters.".into());
    }
    let save = json_save_path(server_exe)?;

    let raw = fs::read_to_string(json_path).map_err(|e| format!("Failed to read file: {e}"))?;
    let mut account: serde_json::Value = serde_json::from_str(raw.strip_prefix('\u{FEFF}').unwrap_or(&raw))
        .map_err(|e| format!("Failed to parse JSON: {e}"))?;
    account["UserLevel"] = 2.into();
    let content = serde_json::to_string(&account).map_err(|e| e.to_string())?;

    let copy = if save.exists() {
        let copy_to = |target: &Path| {
            fs::copy(&save, target).map(|_| ()).map_err(|e| format!("Failed to copy the current save: {e}"))
        };
        Some(copy_save(server_exe, "JsonDBManager", &save, copy_to)?)
    } else {
        None
    };
    let copy_note = copy.as_ref().map(|c| format!(" The previous save is in Data\\{c}.")).unwrap_or_default();

    // The ini first, so a failure there leaves the save untouched.
    let updates = HashMap::from([(
        "JsonDBManager".to_string(),
        HashMap::from([("PlayerName".to_string(), data.player_name)]),
    )]);
    crate::ini::write_config(server_exe.to_string(), updates)
        .map_err(|e| format!("Couldn't set the player name: {e}. The save wasn't changed.{copy_note}"))?;
    // Atomic: a write cut off halfway would leave a save the server resets to a new account.
    crate::store::write_atomic(&save, &content)
        .map_err(|e| format!("The save wasn't written ({e}).{copy_note}"))?;
    Ok(copy)
}

/// Copy the current save (via `copy_to`) to `<FileName>.multiverse-<timestamp>.bak`,
/// then keep the oldest copy and the newest `[<section>] MaxBackupNumber` (at least one).
/// The oldest is the save from before the first restore.
/// Separate from the server's own rotating backups, which would push this copy
/// out after a few saves.
fn copy_save(
    server_exe: &str,
    section: &str,
    save: &Path,
    copy_to: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<String, String> {
    let dir = save.parent().ok_or("Invalid save path")?;
    let prefix = format!("{}.multiverse-", save.file_name().unwrap_or_default().to_string_lossy());
    let name = format!("{prefix}{}.bak", chrono::Local::now().format("%Y%m%d-%H%M%S"));
    let target = dir.join(&name);
    if target.exists() {
        return Err(format!("{name} already exists. Try again in a moment."));
    }
    copy_to(&target)?;

    let keep = crate::ini::read_merged_value(server_exe, section, "MaxBackupNumber", "5")
        .trim()
        .parse::<usize>()
        .unwrap_or(5)
        .max(1);
    // The timestamp sorts by name, newest last.
    let mut copies: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| format!("Failed to read Data folder: {e}"))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let n = p.file_name().unwrap_or_default().to_string_lossy();
            n.starts_with(&prefix) && n.ends_with(".bak")
        })
        .collect();
    copies.sort();
    if copies.len() > keep + 1 {
        for old in &copies[1..copies.len() - keep] {
            let _ = fs::remove_file(old);
        }
    }
    Ok(name)
}

// ── Import modes ───────────────────────────────────────────────────────────

/// Resolve overrides on top of the parsed JSON, then delegate to `do_add`.
/// Only used by Add mode — Replace has no identity fields to resolve.
fn do_add_with_overrides(
    conn: &Connection,
    overrides: &ImportOverrides,
    data: &ImportJson,
) -> Result<(), String> {
    let final_email = overrides
        .email
        .as_deref()
        .unwrap_or(&data.email)
        .trim()
        .to_owned();

    let final_name = overrides
        .player_name
        .as_deref()
        .unwrap_or(&data.player_name)
        .trim()
        .to_owned();

    if final_email.is_empty() {
        return Err("Email cannot be empty.".into());
    }
    if final_name.is_empty() {
        return Err("Player name cannot be empty.".into());
    }

    let (final_hash, final_salt) = match overrides
        .new_password
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        Some(pw) => hash_password(pw),
        None => {
            let h = BASE64
                .decode(&data.password_hash)
                .map_err(|e| format!("Invalid PasswordHash in import file: {e}"))?;
            let s = BASE64
                .decode(&data.salt)
                .map_err(|e| format!("Invalid Salt in import file: {e}"))?;
            (h, s)
        }
    };

    let user_level = overrides.user_level.unwrap_or(data.user_level);
    do_add(conn, &final_email, &final_name, &final_hash, &final_salt, user_level, data)
}

fn do_add(
    conn: &Connection,
    email: &str,
    player_name: &str,
    password_hash: &[u8],
    salt: &[u8],
    user_level: u8,
    data: &ImportJson,
) -> Result<(), String> {
    // Uniqueness checks.
    if count(
        conn,
        "SELECT COUNT(*) FROM Account WHERE Email = ?1 COLLATE NOCASE",
        email,
    )? > 0
    {
        return Err(format!("EMAIL_CONFLICT:Email '{email}' is already registered."));
    }
    if count(
        conn,
        "SELECT COUNT(*) FROM Account WHERE PlayerName = ?1 COLLATE NOCASE",
        player_name,
    )? > 0
    {
        return Err(format!(
            "NAME_CONFLICT:Player name '{player_name}' is already in use."
        ));
    }

    let base = max_existing_id(conn).map_err(|e| e.to_string())?;
    let new_account_id = base + 1;

    conn.execute(
        "INSERT INTO Account (Id, Email, PlayerName, PasswordHash, Salt, UserLevel, Flags) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            new_account_id,
            email,
            player_name,
            password_hash,
            salt,
            user_level as i32,
            data.flags
        ],
    )
    .map_err(|e| format!("Failed to insert account: {e}"))?;

    // Entity IDs begin one above the new account ID.
    insert_player_data(conn, new_account_id, new_account_id + 1, data)?;

    // Like the server's own importer: on first login the server clears the friend and ignore
    // lists, whose ids point at the other server, then the flag. Schema 6 added the column.
    let has_flags = conn
        .query_row("SELECT COUNT(*) FROM pragma_table_info('Player') WHERE name = 'Flags'", [], |r| r.get::<_, i64>(0))
        .map_err(|e| e.to_string())?
        > 0;
    if has_flags {
        conn.execute("UPDATE Player SET Flags = Flags | 1 WHERE DbGuid = ?1", params![new_account_id])
            .map_err(|e| format!("Failed to mark the player as imported: {e}"))?;
    }
    Ok(())
}

/// Overwrite an existing account's game data (Player, Avatar, TeamUp, Item,
/// ControlledEntity) from `data`. Never touches Email, PlayerName,
/// Password, UserLevel, or Flags on the Account row — those are considered
/// identity, not game data, and the caller is responsible for having
/// already verified `data` actually belongs to `target_id` if that matters
/// for the calling context (see the ServerModal Restore tab, which blocks
/// on a player-name/email mismatch before ever calling this).
fn do_replace(
    conn: &Connection,
    target_id: i64,
    data: &ImportJson,
) -> Result<(), String> {
    // Target must exist.
    if count(
        conn,
        "SELECT COUNT(*) FROM Account WHERE Id = ?1",
        target_id,
    )? == 0
    {
        return Err("Target account not found.".into());
    }

    // Delete existing player data. `open_db` sets `PRAGMA foreign_keys = OFF`
    // (Item's three container FKs can't all be satisfied at once), so
    // `ON DELETE CASCADE` never fires here - every child table must be
    // cleared explicitly, in dependency order. `insert_entities` shows Item
    // and ControlledEntity rows can be contained by an Avatar or TeamUp as
    // well as directly by the Player, so those must be removed before their
    // container rows or they're orphaned rather than deleted.
    conn.execute(
        "DELETE FROM Item WHERE ContainerDbGuid = ?1 \
         OR ContainerDbGuid IN (SELECT DbGuid FROM Avatar WHERE ContainerDbGuid = ?1) \
         OR ContainerDbGuid IN (SELECT DbGuid FROM TeamUp WHERE ContainerDbGuid = ?1)",
        params![target_id],
    )
    .map_err(|e| format!("Failed to remove existing item data: {e}"))?;

    conn.execute(
        "DELETE FROM ControlledEntity WHERE ContainerDbGuid = ?1 \
         OR ContainerDbGuid IN (SELECT DbGuid FROM Avatar WHERE ContainerDbGuid = ?1) \
         OR ContainerDbGuid IN (SELECT DbGuid FROM TeamUp WHERE ContainerDbGuid = ?1)",
        params![target_id],
    )
    .map_err(|e| format!("Failed to remove existing controlled entity data: {e}"))?;

    conn.execute(
        "DELETE FROM Avatar WHERE ContainerDbGuid = ?1",
        params![target_id],
    )
    .map_err(|e| format!("Failed to remove existing avatar data: {e}"))?;

    conn.execute(
        "DELETE FROM TeamUp WHERE ContainerDbGuid = ?1",
        params![target_id],
    )
    .map_err(|e| format!("Failed to remove existing team-up data: {e}"))?;

    conn.execute(
        "DELETE FROM Player WHERE DbGuid = ?1",
        params![target_id],
    )
    .map_err(|e| format!("Failed to remove existing player data: {e}"))?;

    // Recompute max AFTER the cascade delete so new IDs don't collide with
    // any other account's entities that remain in the database.
    let base = max_existing_id(conn).map_err(|e| e.to_string())?;
    insert_player_data(conn, target_id, base + 1, data)
}

// ── Entity insertion ───────────────────────────────────────────────────────

/// Insert a Player row and all entity collections, assigning fresh IDs to
/// every entity and rewriting ContainerDbGuid references accordingly.
fn insert_player_data(
    conn: &Connection,
    account_id: i64,
    first_entity_id: i64,
    data: &ImportJson,
) -> Result<(), String> {
    let player_archive = BASE64
        .decode(&data.player.archive_data)
        .map_err(|e| format!("Invalid Player.ArchiveData: {e}"))?;

    conn.execute(
        "INSERT INTO Player \
         (DbGuid, ArchiveData, StartTarget, AOIVolume, GazillioniteBalance, LastLogoutTime) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            account_id,
            player_archive,
            data.player.start_target,
            data.player.aoi_volume,
            data.player.gazillionite_balance,
            data.player.last_logout_time
        ],
    )
    .map_err(|e| format!("Failed to insert player: {e}"))?;

    // Map every old DbGuid to a new one.  The player/account ID stays as
    // account_id; all entity rows get sequential IDs from first_entity_id.
    let mut remap: HashMap<i64, i64> = HashMap::new();
    remap.insert(data.player.db_guid, account_id);

    let mut next = first_entity_id;

    let mut new_avatars: Vec<(i64, &ImportEntity)> = Vec::new();
    for e in &data.avatars {
        remap.insert(e.db_guid, next);
        new_avatars.push((next, e));
        next += 1;
    }

    let mut new_team_ups: Vec<(i64, &ImportEntity)> = Vec::new();
    for e in &data.team_ups {
        remap.insert(e.db_guid, next);
        new_team_ups.push((next, e));
        next += 1;
    }

    let mut new_items: Vec<(i64, &ImportEntity)> = Vec::new();
    for e in &data.items {
        remap.insert(e.db_guid, next);
        new_items.push((next, e));
        next += 1;
    }

    let mut new_controlled: Vec<(i64, &ImportEntity)> = Vec::new();
    for e in &data.controlled_entities {
        remap.insert(e.db_guid, next);
        new_controlled.push((next, e));
        next += 1;
    }

    // Items can reference a Player, Avatar, or TeamUp as their container.
    // The remap covers all three, so a single lookup resolves correctly
    // regardless of which table the original ContainerDbGuid belonged to.
    insert_entities(conn, &new_avatars, &remap, account_id, "Avatar")?;
    insert_entities(conn, &new_team_ups, &remap, account_id, "TeamUp")?;
    insert_entities(conn, &new_items, &remap, account_id, "Item")?;
    insert_entities(conn, &new_controlled, &remap, account_id, "ControlledEntity")?;

    Ok(())
}

fn insert_entities(
    conn: &Connection,
    entities: &[(i64, &ImportEntity)],
    remap: &HashMap<i64, i64>,
    fallback_container: i64,
    table: &str,
) -> Result<(), String> {
    let sql = format!(
        "INSERT INTO {table} \
         (DbGuid, ContainerDbGuid, InventoryProtoGuid, Slot, EntityProtoGuid, ArchiveData) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)"
    );

    for (new_guid, e) in entities {
        let container = remap
            .get(&e.container_db_guid)
            .copied()
            .unwrap_or(fallback_container);

        let archive = BASE64
            .decode(&e.archive_data)
            .map_err(|err| format!("Invalid {table}.ArchiveData: {err}"))?;

        conn.execute(
            &sql,
            params![
                new_guid,
                container,
                e.inventory_proto_guid,
                e.slot,
                e.entity_proto_guid,
                archive
            ],
        )
        .map_err(|err| format!("Failed to insert {table} row: {err}"))?;
    }

    Ok(())
}

// ── Misc ───────────────────────────────────────────────────────────────────

fn count<P: rusqlite::types::ToSql>(
    conn: &Connection,
    sql: &str,
    param: P,
) -> Result<i64, String> {
    conn.query_row(sql, [param], |r| r.get::<_, i64>(0))
        .map_err(|e| e.to_string())
}

#[cfg(test)]
#[path = "../../tests/rust/test_accounts.rs"]
mod tests;