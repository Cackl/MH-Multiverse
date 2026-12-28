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
fn each_server_gets_its_own_copy() {
    assert_eq!(pak_name("Tahiti", "a1b2c3d4-e5f6", "patch.sip"), "multiverse-tahiti-patch-a1b2c3.sip");
    assert_eq!(pak_name("  COA: Event #2 ", "9f8e7d6c", "COA_Patch.SIP"), "multiverse-coa-event-2-coa-patch-9f8e7d.sip");
    assert_eq!(pak_name("!!!", "", "patch.sip"), "multiverse-patch.sip");
    assert_ne!(pak_name("Tahiti", "aaaaaa", "patch.sip"), pak_name("Tahiti", "bbbbbb", "patch.sip"));
    // Our copies stay out of the dropdown and pass the name check Launch makes.
    let name = pak_name("Café Server", "x1", "patch.sip");
    assert!(crate::jarvis::check_pak_name(&name).is_ok());
    assert!(crate::jarvis::user_pak_name(&name).is_err());

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(&name);
    write_pak(&path, b"KAPGdata").unwrap();
    assert_eq!(local_copy(&path), Some((8, crc32fast::hash(b"KAPGdata"))));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn profiles_with_the_same_link_share_one_file() {
    let server = |id: &str, link: &str, pak: &str| Server {
        id: id.into(),
        name: id.into(),
        host: String::new(),
        email: String::new(),
        is_local: false,
        use_https: false,
        password_enc: String::new(),
        password_nonce: String::new(),
        linked_id: String::new(),
        start_server: false,
        patch_paks: Vec::new(),
        manifest_url: link.into(),
        manifest_pak: pak.into(),
    };
    let link = "https://tahiti.example/pak-manifest.json";
    let mut config = AppConfig::default();
    config.servers = vec![server("main", link, "multiverse-tahiti-patch-main.sip"), server("alt", &format!(" {link} "), ""), server("other", "https://coa.example/m.json", "")];
    assert_eq!(saved_pak(&config, &config.servers[1]), "multiverse-tahiti-patch-main.sip");
    assert_eq!(saved_pak(&config, &config.servers[2]), "");
}
