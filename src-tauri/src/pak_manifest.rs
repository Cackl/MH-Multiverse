//! Pak manifest links. A server owner hosts a JSON file naming the server's patch pak with its
//! size and CRC32 (Crypto137's format), and Multiverse downloads the pak when the player's copy
//! differs. CRC32 is what Jarvis sends at login, so a match means the server's pak check passes.
//! Paks only: a server's link never supplies Jarvis, plugins or any other DLL. For those Multiverse
//! only compares the player's files with the server's list and links its download page.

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
        Err(format!("Links must start with https://, and {url} doesn't."))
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
    let stock = |name: &str| crate::game_data::FILES.iter().any(|f| f.eq_ignore_ascii_case(name));
    let pak = m.pak_files.into_iter().find(|p| !stock(&p.file_name)).ok_or("The pak manifest lists no patch pak.")?;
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

/// Named after the link, since two servers can both call their pak patch.sip. The `multiverse-` prefix
/// keeps it out of the patch pak dropdown.
pub(crate) fn pak_name(link: &str) -> String {
    let link = link.trim();
    let host = reqwest::Url::parse(link).map(|u| site(&u)).unwrap_or_default();
    let host: String = host.chars().take(60).map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    format!("multiverse-{host}-{:08x}.sip", crc32fast::hash(link.as_bytes()))
}

fn client_dir(game_exe: &str) -> Result<PathBuf, String> {
    crate::game_data::client_game_dir(game_exe).ok_or_else(|| "Cannot find the client's Data/Game folder.".into())
}

/// Redirects may change site, as GitHub Releases does. Debug builds allow http for local testing.
fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!("mh-multiverse/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(std::time::Duration::from_secs(15))
        .read_timeout(std::time::Duration::from_secs(30))
        .https_only(!cfg!(debug_assertions))
        .build()
        .map_err(|e| format!("Cannot create HTTP client: {e}"))
}

async fn get_limited(url: &reqwest::Url, max: u64) -> Result<Vec<u8>, String> {
    let site = site(url);
    let mut resp = client()?.get(url.clone()).send().await.map_err(|e| format!("Can't reach {site}: {e}"))?;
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

/// A file's size and CRC32.
pub(crate) fn local_copy(path: &Path) -> Option<(u64, u32)> {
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

/// Reads the manifest and compares the pak it names with the player's copy. Downloads nothing.
/// A manifest that can't be read comes back in `error`, with `have` still filled in.
#[tauri::command]
pub async fn check_pak_manifest(link: String, game_exe: String) -> Result<PakCheck, String> {
    let path = client_dir(&game_exe)?.join(pak_name(&link));
    let have = tokio::task::spawn_blocking(move || local_copy(&path)).await.map_err(|e| e.to_string())?;
    let mut check = PakCheck {
        have: have.map(|h| h.0),
        site: reqwest::Url::parse(link.trim()).map(|u| site(&u)).unwrap_or_default(),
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
pub async fn download_manifest_pak(link: String, game_exe: String, site: String, size: u64, crc32: u32) -> Result<PakCheck, String> {
    let path = client_dir(&game_exe)?.join(pak_name(&link));
    let r = fetch_manifest(&link).await?;
    if self::site(&r.url) != site || r.size != size || r.crc32 != crc32 {
        return Err("The server's pak manifest changed. Check it again before downloading.".into());
    }
    let data = get_limited(&r.url, r.size).await?;
    check_pak(&data, &r)?;
    tokio::task::spawn_blocking(move || write_pak(&path, &data)).await.map_err(|e| e.to_string())??;
    Ok(PakCheck { have: Some(size), site, file: r.file, size, crc32, current: true, error: None })
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct FileList {
    list_version: u32,
    #[serde(default)]
    download_page: String,
    files: Vec<ListedFile>,
    package: Option<Package>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Package {
    files: Vec<ListedFile>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ListedFile {
    path: String,
    sha256: String,
    #[serde(default)]
    kind: String,
}

/// How the player's Jarvis, plugins and screens compare with the server's list.
#[derive(Debug, PartialEq, Serialize)]
pub struct ServerFiles {
    /// Names of files that are missing or differ.
    outdated: Vec<String>,
    /// The server's download page and its site, when it gives a safe one.
    page: Option<String>,
    site: String,
}

/// Plain names in the folders a server's files go in, so a list can't point a read anywhere else.
fn listed_path_ok(path: &str) -> bool {
    let plain = |n: &str| !n.is_empty() && !n.starts_with('.') && n.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    let win64 = "UnrealEngine3/Binaries/Win64/";
    path.strip_prefix(win64).is_some_and(|n| n == "dinput8.dll" || n.strip_prefix("Plugins/").is_some_and(plain))
        || path.strip_prefix("Data/GFx/MarvelHUD/").is_some_and(plain)
}

/// Compares the files under `root` with the list. A file can have several allowed versions. A missing file
/// counts when it's Jarvis or in the server's package, since other plugins may be optional.
/// The list's signature isn't checked, so nothing here may lead to a download.
fn compare_files(text: &str, root: &Path) -> Result<ServerFiles, String> {
    let list: FileList = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("The file list can't be read: {e}"))?;
    if list.list_version != 1 {
        return Err(format!("The file list is version {}. Multiverse reads version 1.", list.list_version));
    }
    // path -> (name, allowed hashes, needed)
    let mut wanted = std::collections::BTreeMap::<String, (String, Vec<String>, bool)>::new();
    let package = list.package.map(|p| p.files).unwrap_or_default();
    let listed = list.files.into_iter().filter(|f| f.kind != "Game").map(|f| (f.kind == "Jarvis", f));
    for (needed, f) in listed.chain(package.into_iter().map(|f| (true, f))) {
        let path = f.path.replace('\\', "/");
        if !listed_path_ok(&path) {
            continue;
        }
        let name = path.rsplit('/').next().unwrap_or_default().to_string();
        let entry = wanted.entry(path.to_ascii_lowercase()).or_insert((name, Vec::new(), false));
        entry.1.push(f.sha256.to_ascii_lowercase());
        entry.2 |= needed;
    }
    if wanted.is_empty() {
        return Err("The file list has no Jarvis or plugin files.".into());
    }
    let outdated = wanted
        .into_iter()
        .filter(|(path, (_, hashes, needed))| match std::fs::read(root.join(path)) {
            Ok(bytes) => !hashes.contains(&crate::jarvis::sha256_of(&bytes)),
            Err(_) => *needed,
        })
        .map(|(_, (name, ..))| name)
        .collect();
    let page = reqwest::Url::parse(&list.download_page)
        .ok()
        .filter(|u| url_allowed(u).is_ok() && u.username().is_empty() && u.password().is_none());
    Ok(ServerFiles { outdated, site: page.as_ref().map(site).unwrap_or_default(), page: page.map(String::from) })
}

/// Reads the server's file list (Tahiti's approved-files.json format) and compares the player's files
/// with it. Downloads nothing else.
#[tauri::command]
pub async fn check_server_files(link: String, game_exe: String) -> Result<ServerFiles, String> {
    let game_data = client_dir(&game_exe)?;
    let root = game_data.ancestors().nth(2).ok_or("Cannot find the game folder.")?.to_path_buf();
    let url = reqwest::Url::parse(link.trim()).map_err(|_| "The file list link isn't a web address.")?;
    url_allowed(&url)?;
    let data = get_limited(&url, MAX_MANIFEST).await?;
    tokio::task::spawn_blocking(move || compare_files(&String::from_utf8_lossy(&data), &root)).await.map_err(|e| e.to_string())?
}

#[cfg(test)]
#[path = "../../tests/rust/test_pak_manifest.rs"]
mod tests;
