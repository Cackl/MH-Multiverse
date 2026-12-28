//! Pak manifest links. A server owner hosts a JSON file naming the server's patch pak with its
//! size and CRC32 (Crypto137's format), and Multiverse downloads the pak when the player's copy
//! differs. CRC32 is what Jarvis sends at login, so a match means the server's pak check passes.
//! Paks only: a server's link never supplies Jarvis, plugins or any other DLL.

use crate::config::{load_config, save_config, AppConfig, Server};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const MAX_MANIFEST: u64 = 64 * 1024;
const MAX_PAK: u64 = 256 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Manifest {
    manifest_version: u32,
    cdn_host: String,
    pak_files: Vec<PakFile>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct PakFile {
    file_name: String,
    size: u64,
    crc32: u32,
}

/// The pak a manifest names, checked.
#[derive(Debug, PartialEq)]
struct Remote {
    url: reqwest::Url,
    file: String,
    size: u64,
    crc32: u32,
}

/// What the client setup card shows for a server with a manifest link.
#[derive(Debug, Default, Serialize)]
pub struct PakCheck {
    /// Size of this server's copy in the client, if there is one.
    have: Option<u64>,
    /// The site the pak comes from, or the manifest's site when the manifest couldn't be read.
    site: String,
    file: String,
    size: u64,
    crc32: u32,
    /// The copy matches the manifest's size and CRC32.
    current: bool,
    error: Option<String>,
}

/// HTTPS only. Debug builds also take http://localhost, for testing against a local manifest.
pub(crate) fn check_link(url: &str) -> Result<(), String> {
    let url = reqwest::Url::parse(url.trim()).map_err(|_| format!("\"{url}\" isn't a web address."))?;
    url_allowed(&url)
}

fn url_allowed(url: &reqwest::Url) -> Result<(), String> {
    let local_test = cfg!(debug_assertions) && url.scheme() == "http" && matches!(url.host_str(), Some("localhost" | "127.0.0.1"));
    if (url.scheme() == "https" && url.host_str().is_some()) || local_test {
        Ok(())
    } else {
        Err(format!("Pak links must start with https://, and {url} doesn't."))
    }
}

fn site(url: &reqwest::Url) -> String {
    url.host_str().unwrap_or_default().to_string()
}

fn parse_manifest(text: &str) -> Result<Remote, String> {
    let m: Manifest = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("The pak manifest can't be read: {e}"))?;
    if m.manifest_version != 1 {
        return Err(format!("The pak manifest is version {}. Multiverse reads version 1.", m.manifest_version));
    }
    // ponytail: Jarvis loads one patch pak, so only the first is used. Take more once Jarvis loads more.
    let pak = m.pak_files.into_iter().next().ok_or("The pak manifest lists no paks.")?;
    let name = &pak.file_name;
    let plain = name.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    if !plain || name.contains("..") || !name.to_ascii_lowercase().ends_with(".sip") || name.len() <= 4 {
        return Err(format!("The pak manifest names \"{name}\", which isn't a plain .sip file name."));
    }
    if pak.size == 0 || pak.size > MAX_PAK {
        return Err(format!("The pak manifest gives {name} a size of {} bytes.", pak.size));
    }
    let host = if m.cdn_host.ends_with('/') { m.cdn_host } else { format!("{}/", m.cdn_host) };
    let url = reqwest::Url::parse(&format!("{host}{name}")).map_err(|_| "The pak manifest's CdnHost isn't a web address.")?;
    url_allowed(&url)?;
    Ok(Remote { url, file: pak.file_name, size: pak.size, crc32: pak.crc32 })
}

/// Each server's copy of its pak in the client's Data/Game, named so a player can tell them apart:
/// `multiverse-<profile name>-<file>-<id>.sip`. Two servers can both call theirs patch.sip and two
/// profiles can share a name, so the profile id ends it. The `multiverse-` prefix keeps it out of
/// the patch pak dropdown.
fn pak_name(server_name: &str, server_id: &str, file: &str) -> String {
    let slug = |s: &str, max: usize| {
        let s: String = s.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
        s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-").chars().take(max).collect::<String>()
    };
    let stem = file.get(..file.len().saturating_sub(4)).unwrap_or(file);
    let id: String = server_id.chars().filter(char::is_ascii_alphanumeric).take(6).collect();
    let parts = [slug(server_name, 24), slug(stem, 24), id];
    let parts: Vec<&str> = parts.iter().map(|p| p.trim_matches('-')).filter(|p| !p.is_empty()).collect();
    format!("multiverse-{}.sip", parts.join("-"))
}

/// The file a profile's pak is saved as: its own, or that of another profile with the same manifest
/// link, so two accounts on one server share one file. Empty when none has been downloaded.
pub(crate) fn saved_pak(config: &AppConfig, server: &Server) -> String {
    let link = server.manifest_url.trim();
    if !server.manifest_pak.is_empty() || link.is_empty() {
        return server.manifest_pak.clone();
    }
    config
        .servers
        .iter()
        .find(|s| s.manifest_url.trim() == link && !s.manifest_pak.is_empty())
        .map(|s| s.manifest_pak.clone())
        .unwrap_or_default()
}

/// The game install a profile plays on, as the client setup card picks it.
fn game_exe_for(config: &AppConfig, linked_id: &str) -> String {
    let id = if linked_id.is_empty() { &config.active_linked_id } else { linked_id };
    config
        .linked
        .iter()
        .find(|l| l.id == *id && !l.game_exe.is_empty())
        .map_or_else(|| config.game_exe.clone(), |l| l.game_exe.clone())
}

/// The profile, with `manifest_pak` set to the file it uses, and the client's Data/Game.
fn target(config: &AppConfig, server_id: &str) -> Result<(Server, PathBuf), String> {
    let server = config.servers.iter().find(|s| s.id == server_id).ok_or("Server not found.")?;
    if server.manifest_url.is_empty() {
        return Err("This server has no manifest link.".into());
    }
    let dir = crate::game_data::client_game_dir(&game_exe_for(config, &server.linked_id))
        .ok_or("Cannot find the client's Data/Game folder.")?;
    Ok((Server { manifest_pak: saved_pak(config, server), ..server.clone() }, dir))
}

/// Redirects stay on the site the player was shown.
fn client(site: String) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!("mh-multiverse/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(std::time::Duration::from_secs(15))
        .read_timeout(std::time::Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::custom(move |a| {
            if a.previous().len() > 5 {
                a.error("too many redirects")
            } else if a.url().host_str() == Some(site.as_str()) && url_allowed(a.url()).is_ok() {
                a.follow()
            } else {
                a.error(format!("redirected away from {site}"))
            }
        }))
        .build()
        .map_err(|e| format!("Cannot create HTTP client: {e}"))
}

async fn get_limited(url: &reqwest::Url, max: u64) -> Result<Vec<u8>, String> {
    let site = site(url);
    let mut resp = client(site.clone())?.get(url.clone()).send().await.map_err(|e| format!("Can't reach {site}: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("{site} returned HTTP {}.", resp.status().as_u16()));
    }
    let mut data = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| format!("The download from {site} stopped: {e}"))? {
        data.extend_from_slice(&chunk);
        if data.len() as u64 > max {
            return Err(format!("{site} sent more than expected."));
        }
    }
    Ok(data)
}

async fn fetch_manifest(link: &str) -> Result<Remote, String> {
    let url = reqwest::Url::parse(link.trim()).map_err(|_| "The manifest link isn't a web address.")?;
    url_allowed(&url)?;
    parse_manifest(&String::from_utf8_lossy(&get_limited(&url, MAX_MANIFEST).await?))
}

/// The downloaded pak must match the manifest and start like a game pak.
fn check_pak(data: &[u8], r: &Remote) -> Result<(), String> {
    let from = format!("The {} from {}", r.file, site(&r.url));
    if data.len() as u64 != r.size || crc32fast::hash(data) != r.crc32 {
        return Err(format!("{from} doesn't match its manifest, so it wasn't saved."));
    }
    if data.get(..4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])) != Some(crate::calligraphy::PAK_SIGNATURE) {
        return Err(format!("{from} isn't a game pak, so it wasn't saved."));
    }
    Ok(())
}

fn local_copy(path: &Path) -> Option<(u64, u32)> {
    let bytes = std::fs::read(path).ok()?;
    Some((bytes.len() as u64, crc32fast::hash(&bytes)))
}

fn write_pak(path: &Path, data: &[u8]) -> Result<(), String> {
    let part = path.with_extension("sip.part");
    std::fs::write(&part, data).and_then(|_| std::fs::rename(&part, path)).map_err(|e| {
        let _ = std::fs::remove_file(&part);
        format!("Cannot save the patch pak to the game's Data/Game folder: {e}. Close the game if it's running.")
    })
}

/// Reads the profile's manifest and compares the pak it names with the player's copy. Downloads
/// nothing. A manifest that can't be read comes back in `error`, with `have` still filled in.
#[tauri::command]
pub async fn check_pak_manifest(app: tauri::AppHandle, server_id: String) -> Result<PakCheck, String> {
    let (server, dir) = target(&load_config(&app), &server_id)?;
    let link = server.manifest_url;
    let path = (!server.manifest_pak.is_empty()).then(|| dir.join(&server.manifest_pak));
    let have = tokio::task::spawn_blocking(move || path.and_then(|p| local_copy(&p))).await.map_err(|e| e.to_string())?;
    let mut check = PakCheck {
        have: have.map(|h| h.0),
        site: reqwest::Url::parse(&link).map(|u| site(&u)).unwrap_or_default(),
        ..Default::default()
    };
    match fetch_manifest(&link).await {
        Ok(r) => {
            check.current = have == Some((r.size, r.crc32));
            check.site = site(&r.url);
            (check.file, check.size, check.crc32) = (r.file, r.size, r.crc32);
        }
        Err(e) => check.error = Some(e),
    }
    Ok(check)
}

/// Downloads the pak the player was shown, after the player clicked Download. Reads the manifest
/// again and refuses when it no longer names the same site, size and CRC32.
#[tauri::command]
pub async fn download_manifest_pak(app: tauri::AppHandle, server_id: String, site: String, size: u64, crc32: u32) -> Result<PakCheck, String> {
    let (server, dir) = target(&load_config(&app), &server_id)?;
    let r = fetch_manifest(&server.manifest_url).await?;
    if self::site(&r.url) != site || r.size != size || r.crc32 != crc32 {
        return Err("The server's pak manifest changed. Check it again before downloading.".into());
    }
    let data = get_limited(&r.url, r.size).await?;
    check_pak(&data, &r)?;
    let name = match server.manifest_pak.as_str() {
        "" => pak_name(&server.name, &server.id, &r.file),
        saved => saved.to_string(),
    };
    let path = dir.join(&name);
    tokio::task::spawn_blocking(move || write_pak(&path, &data)).await.map_err(|e| e.to_string())??;
    // Every profile with this link and no file of its own uses this one.
    let mut config = load_config(&app);
    let mut changed = false;
    for s in config.servers.iter_mut().filter(|s| s.manifest_url.trim() == server.manifest_url.trim() && s.manifest_pak.is_empty()) {
        s.manifest_pak = name.clone();
        changed = true;
    }
    if changed {
        save_config(&app, &config)?;
    }
    Ok(PakCheck { have: Some(size), site, file: r.file, size, crc32, current: true, error: None })
}

#[cfg(test)]
#[path = "../../tests/rust/test_pak_manifest.rs"]
mod tests;
