use super::*;

fn manifest(cdn: &str, name: &str, size: u64) -> String {
    format!(r#"{{"ManifestVersion":1,"CdnHost":"{cdn}","PakFiles":[{{"FileName":"{name}","Size":{size},"Crc32":7}},{{"FileName":"b.sip","Size":1,"Crc32":1}}]}}"#)
}

#[test]
fn reads_crypto_manifest_and_uses_the_first_pak() {
    let r = parse_manifest(&format!("\u{feff}{}", manifest("https://example.com/pak-cdn/", "patch.sip", 10))).unwrap();
    assert_eq!(r.url.as_str(), "https://example.com/pak-cdn/patch.sip");
    assert_eq!((r.file.as_str(), r.size, r.crc32), ("patch.sip", 10, 7));
    // A CdnHost without the trailing slash still points into its folder.
    assert_eq!(parse_manifest(&manifest("https://example.com/cdn", "a.sip", 1)).unwrap().url.as_str(), "https://example.com/cdn/a.sip");
}

#[test]
fn skips_the_games_own_paks() {
    for stock in ["Calligraphy.sip", "MU_CDATA.sip"] {
        assert_eq!(parse_manifest(&manifest("https://example.com/", stock, 1)).unwrap().file, "b.sip");
    }
    let only_stock = r#"{"ManifestVersion":1,"CdnHost":"https://x/","PakFiles":[{"FileName":"Calligraphy.sip","Size":1,"Crc32":1}]}"#;
    assert!(parse_manifest(only_stock).unwrap_err().contains("no patch pak"));
}

#[test]
fn refuses_unsafe_names_sizes_and_links() {
    for name in ["../patch.sip", "a/b.sip", "C:x.sip", "a%2f.sip", "patch.dll", ".sip", "a b.sip"] {
        assert!(parse_manifest(&manifest("https://example.com/", name, 1)).is_err(), "{name}");
    }
    assert!(parse_manifest(&manifest("https://example.com/", "a.sip", 0)).is_err());
    assert!(parse_manifest(&manifest("https://example.com/", "a.sip", MAX_PAK + 1)).is_err());
    assert!(parse_manifest(&manifest("http://example.com/", "a.sip", 1)).is_err());
    assert!(parse_manifest(&manifest("file:///C:/", "a.sip", 1)).is_err());
    assert!(parse_manifest(r#"{"ManifestVersion":2,"CdnHost":"https://x/","PakFiles":[]}"#).is_err());
    assert!(parse_manifest(r#"{"ManifestVersion":1,"CdnHost":"https://x/","PakFiles":[]}"#).is_err());
    assert!(check_link("https://example.com/pak-manifest.json").is_ok());
    assert!(check_link("http://example.com/pak-manifest.json").is_err());
    assert_eq!(check_link("http://localhost:8000/m.json").is_ok(), cfg!(debug_assertions));
}

#[test]
fn downloaded_pak_must_match_manifest_and_be_a_pak() {
    let mut pak = crate::calligraphy::PAK_SIGNATURE.to_le_bytes().to_vec();
    pak.extend_from_slice(b"data");
    let remote = |data: &[u8]| Remote {
        url: reqwest::Url::parse("https://example.com/a.sip").unwrap(),
        file: "a.sip".into(),
        size: data.len() as u64,
        crc32: crc32fast::hash(data),
    };
    assert!(check_pak(&pak, &remote(&pak)).is_ok());
    assert!(check_pak(b"MZ\x90\0data", &remote(b"MZ\x90\0data")).is_err());
    let mut changed = pak.clone();
    changed[5] ^= 1;
    assert!(check_pak(&changed, &remote(&pak)).is_err());
}

#[test]
fn each_link_gets_its_own_file() {
    let link = "https://tahiti.example/pak-manifest.json";
    let name = pak_name(link);
    assert!(name.starts_with("multiverse-tahiti-example-"), "{name}");
    assert_eq!(pak_name(&format!(" {link} ")), name, "profiles with the same link share one file");
    assert_ne!(pak_name("https://tahiti.example/test/pak-manifest.json"), name, "same host, another link");
    assert_ne!(pak_name("https://coa.example/pak-manifest.json"), name);
    // Our copies stay out of the dropdown and pass the name check Launch makes.
    let long = format!("https://{}example/m.json", "sub.".repeat(60));
    for link in [link, "http://127.0.0.1:8000/m.json", "https://[::1]/m.json", "https://café.example/m.json", &long] {
        let name = pak_name(link);
        assert!(crate::jarvis::check_pak_name(&name).is_ok(), "{name}");
        assert!(crate::jarvis::user_pak_name(&name).is_err(), "{name}");
        assert!(name.is_ascii() && name.len() < 100, "{name}");
    }
}

#[test]
fn saving_a_pak_leaves_only_the_pak() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("multiverse-a.sip");
    write_pak(&path, b"KAPGdata").unwrap();
    assert_eq!(local_copy(&path), Some((8, crc32fast::hash(b"KAPGdata"))));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

/// GitHub sends a release file from another host than the link's. Only debug builds take the http
/// this local server speaks.
#[cfg(debug_assertions)]
#[test]
fn follows_a_redirect_to_another_host() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let mut conn = conn.unwrap();
            let mut buf = [0u8; 2048];
            let n = conn.read(&mut buf).unwrap();
            let reply = if buf[..n].starts_with(b"GET /link ") {
                format!("HTTP/1.1 302 Found\r\nLocation: http://localhost:{port}/file\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            } else {
                "HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\npak".into()
            };
            conn.write_all(reply.as_bytes()).unwrap();
        }
    });
    let url = reqwest::Url::parse(&format!("http://127.0.0.1:{port}/link")).unwrap();
    let get = |max| tauri::async_runtime::block_on(get_limited(&url, max));
    assert_eq!(get(3).unwrap(), b"pak");
    assert!(get(2).is_err(), "the size limit holds after a redirect");
}
