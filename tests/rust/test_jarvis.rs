use super::*;
use std::fs;

/// A fake Jarvis build for `target`: the log tag and the null-terminated build string.
fn jarvis_dll(target: &str) -> Vec<u8> {
    let mut dll = b"MZ\x90\0[Jarvis]\0".to_vec();
    dll.extend_from_slice(target.as_bytes());
    dll.extend_from_slice(b"\0rest");
    dll
}

#[test]
fn status_tells_jarvis_from_other_dlls() {
    assert_eq!(status_of(&jarvis_dll("1.52.0.1700")), DllStatus::Jarvis { target: Some("1.52"), version: None });
    assert_eq!(status_of(&jarvis_dll("1.4.0.26")), DllStatus::Jarvis { target: None, version: None });
    assert_eq!(status_of(b"MZ some other dinput8 wrapper"), DllStatus::Other);
    assert_eq!(status(""), DllStatus::None);
}

#[test]
fn install_and_remove_never_touch_a_dll_that_isnt_jarvis() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("MarvelHeroesOmega.exe");
    let exe = exe.to_str().unwrap();
    let src = dir.path().join("build.dll");
    let dll = dir.path().join("dinput8.dll");

    fs::write(&src, b"not jarvis").unwrap();
    assert!(install(exe, "1.48", fs::read(&src).unwrap()).is_err());
    assert!(!dll.exists());

    fs::write(&src, jarvis_dll("1.48.0.1712")).unwrap();
    assert_eq!(install(exe, "1.48", fs::read(&src).unwrap()).unwrap().0, DllStatus::Jarvis { target: Some("1.48"), version: None });
    assert_eq!(status(exe), DllStatus::Jarvis { target: Some("1.48"), version: None });
    remove(exe).unwrap();
    assert!(!dll.exists());
    remove(exe).unwrap();

    fs::write(&dll, b"someone else's wrapper").unwrap();
    assert!(install(exe, "1.48", fs::read(&src).unwrap()).is_err());
    assert!(remove(exe).is_err());
    assert_eq!(fs::read(&dll).unwrap(), b"someone else's wrapper");
}

#[test]
fn pak_names_are_plain_sip_file_names() {
    for ok in ["patch.sip", "tahiti.SIP", "my-server_2.sip"] {
        assert!(check_pak_name(ok).is_ok(), "{ok}");
    }
    for bad in ["", ".sip", "patch", "my patch.sip", "patches/x.sip", r"..\x.sip", "patch.sip.zip"] {
        assert!(check_pak_name(bad).is_err(), "{bad}");
    }
}

#[test]
fn local_pak_name_is_per_linked_version() {
    assert_eq!(local_pak_name("3f2a9c1e-77aa-4b"), "multiverse-3f2a9c1e.sip");
    assert_eq!(local_pak_name(""), "multiverse-local.sip");
    assert!(check_pak_name(&local_pak_name("a-b")).is_ok());
}

#[test]
fn sync_copies_updates_and_removes_the_client_copy() {
    let (server, client) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let copy = client.path().join("multiverse-x.sip");

    assert!(!sync_local_pak(server.path(), client.path(), "multiverse-x.sip").unwrap());

    fs::write(server.path().join("patch.sip"), b"v1").unwrap();
    assert!(sync_local_pak(server.path(), client.path(), "multiverse-x.sip").unwrap());
    assert_eq!(fs::read(&copy).unwrap(), b"v1");

    fs::write(server.path().join("patch.sip"), b"v2 longer").unwrap();
    assert!(sync_local_pak(server.path(), client.path(), "multiverse-x.sip").unwrap());
    assert_eq!(fs::read(&copy).unwrap(), b"v2 longer");

    fs::remove_file(server.path().join("patch.sip")).unwrap();
    assert!(!sync_local_pak(server.path(), client.path(), "multiverse-x.sip").unwrap());
    assert!(!copy.exists());
}

#[test]
fn jarvis_problem_covers_each_way_jarvis_wont_run() {
    let j52 = DllStatus::Jarvis { target: Some("1.52"), version: None };
    assert!(jarvis_problem(&DllStatus::None, Some("1.52"), false).is_some());
    assert!(jarvis_problem(&DllStatus::Other, Some("1.52"), false).is_some());
    assert!(jarvis_problem(&j52, Some("1.48"), false).unwrap().contains("for 1.52"));
    assert!(jarvis_problem(&j52, Some("1.52"), true).unwrap().contains("32-bit"));
    assert_eq!(jarvis_problem(&j52, Some("1.52"), false), None);
    // An unknown client or target can't be checked, so it isn't refused.
    assert_eq!(jarvis_problem(&j52, None, false), None);
    assert_eq!(jarvis_problem(&DllStatus::Jarvis { target: None, version: None }, Some("1.52"), false), None);
}

#[test]
fn version_is_read_only_beside_the_version_line() {
    // Laid out as in 1.0.0 RC1, with ImGui's version far away.
    let build = |near: &[u8]| {
        let mut dll = b"MZ\0".to_vec();
        dll.extend_from_slice(near);
        dll.extend_from_slice(b"JARVIS %s (%s @ %s)\x002026.12.22 04:54:53 UTC\0");
        dll.extend_from_slice(&[0; 400]);
        dll.extend_from_slice(b"1.93.2\0");
        dll
    };
    let version = |near: &[u8]| version_in(&build(near));
    assert_eq!(version(b"Game\0About\x0096ff754\0\0master\0\x001.0.0\0").as_deref(), Some("1.0.0-96ff754"));
    assert_eq!(version(b"unknown\0master\x001.0.0\0"), None);
    assert_eq!(version(b"96ff754\x001.0.0\x002.0.0\0"), None);
    assert_eq!(version_in(b"96ff754\x001.0.0\0"), None);
}

#[test]
fn version_problem_follows_allowed_jarvis_versions() {
    let jarvis = |v: Option<&str>| DllStatus::Jarvis { target: None, version: v.map(Into::into) };
    let rc = jarvis(Some("1.0.0-96ff754"));
    for allowed in ["", " ; ", "1.0.0-96ff754", "0.1.0-57dcfbb; 1.0.0-96ff754"] {
        assert_eq!(version_problem(&rc, allowed), None, "{allowed}");
    }
    // The server compares the whole string, commit included.
    assert!(version_problem(&rc, "1.0.0").is_some());
    assert!(version_problem(&rc, "1.0.1-abcdef0").unwrap().contains("1.0.1-abcdef0"));
    assert_eq!(version_problem(&jarvis(None), "1.0.0"), None);
}

/// A zip of (path, contents).
fn zip_of(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    use std::io::Write;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (path, bytes) in files {
        zip.start_file(*path, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[test]
fn a_release_zip_installs_the_build_for_the_client() {
    let zip = zip_of(&[
        ("README.txt", b"[Jarvis]".to_vec()),
        ("v48/dinput8.dll", jarvis_dll("1.48.0.1712")),
        ("v52/dinput8.dll", jarvis_dll("1.52.0.1700")),
    ]);
    assert_eq!(dll_from_zip(&zip, "1.52").unwrap(), jarvis_dll("1.52.0.1700"));
    assert!(dll_from_zip(&zip, "1.53").unwrap_err().contains("1.53"));
    assert!(dll_from_zip(&zip, "").is_err());
    assert!(dll_from_zip(&zip_of(&[("dinput8.dll", b"other".to_vec())]), "1.52").is_err());
    assert!(dll_from_zip(b"PK\x03\x04 broken", "1.52").is_err());

    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("MarvelHeroesOmega.exe");
    let src = dir.path().join("Jarvis.zip");
    fs::write(&src, &zip).unwrap();
    let (_, sha256) = install(exe.to_str().unwrap(), "1.48", zip.clone()).unwrap();
    assert_eq!(fs::read(dir.path().join("dinput8.dll")).unwrap(), jarvis_dll("1.48.0.1712"));
    // The hash Install hands to the trust record is of the dll it wrote, not of the zip.
    assert_eq!(sha256, sha256_of(&jarvis_dll("1.48.0.1712")));
}

#[test]
fn a_remote_pak_must_be_in_the_client_folder() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("UnrealEngine3/Binaries/Win64");
    let game = dir.path().join("Data/Game");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(&game).unwrap();
    // What marks a folder as the client's Data/Game.
    fs::write(game.join("Calligraphy.sip"), b"").unwrap();
    fs::write(game.join("mu_cdata.sip"), b"").unwrap();
    let exe = bin.join("MarvelHeroesOmega.exe");
    let exe = exe.to_str().unwrap();

    assert!(check_client_pak(exe, "test.sip").unwrap_err().contains("No patch pak named 'test.sip'"));
    fs::write(game.join("test.sip"), b"pak").unwrap();
    assert_eq!(check_client_pak(exe, "test.sip"), Ok(()));
    assert!(check_client_pak(exe, "../Game/test.sip").is_err());
}

#[test]
fn the_pak_list_leaves_out_stock_paks_and_our_copies() {
    let dir = tempfile::tempdir().unwrap();
    for n in ["Calligraphy.sip", "mu_cdata.sip", "multiverse-abc.sip", "tahiti.sip", "B.SIP", "a b.sip", "notes.txt"] {
        fs::write(dir.path().join(n), b"").unwrap();
    }
    fs::create_dir(dir.path().join("folder.sip")).unwrap();
    assert_eq!(patch_paks_in(dir.path()), ["B.SIP", "tahiti.sip"]);
}

#[test]
fn add_pak_copies_only_a_real_pak_under_a_usable_name() {
    let src = tempfile::tempdir().unwrap();
    let game = tempfile::tempdir().unwrap();
    let pak = |name: &str, bytes: &[u8]| {
        let p = src.path().join(name);
        fs::write(&p, bytes).unwrap();
        p
    };
    let real = [&crate::calligraphy::PAK_SIGNATURE.to_le_bytes()[..], b"rest"].concat();

    assert_eq!(add_pak(game.path(), &pak("tahiti.sip", &real)).unwrap(), "tahiti.sip");
    assert_eq!(fs::read(game.path().join("tahiti.sip")).unwrap(), real);
    // Replacing is allowed (the UI asks first), and adding the file already there is a no-op.
    assert!(add_pak(game.path(), &pak("tahiti.sip", &[&real[..], b"v2"].concat())).is_ok());
    assert!(add_pak(game.path(), &game.path().join("tahiti.sip")).is_ok());
    assert!(fs::read(game.path().join("tahiti.sip")).unwrap().ends_with(b"v2"));

    assert!(add_pak(game.path(), &pak("fake.sip", b"MZ not a pak")).unwrap_err().contains("isn't a game pak"));
    assert!(add_pak(game.path(), &pak("Calligraphy.sip", &real)).is_err());
    assert!(add_pak(game.path(), &pak("multiverse-x.sip", &real)).is_err());
    assert!(add_pak(game.path(), &pak("my pak.sip", &real)).is_err());
    assert!(!game.path().join("fake.sip").exists());
}

#[test]
fn untrusted_lists_new_and_changed_code_files_until_allowed() {
    let dir = tempfile::tempdir().unwrap();
    assert!(untrusted_in(dir.path(), None).is_empty());

    fs::write(dir.path().join("dinput8.dll"), jarvis_dll("1.52.0.1700")).unwrap();
    let new = untrusted_in(dir.path(), None);
    assert_eq!(new.len(), 1);
    assert_eq!((new[0].file.as_str(), new[0].changed, new[0].note.as_str()), ("dinput8.dll", false, "labelled Jarvis"));

    let trusted: BTreeMap<String, String> = new.into_iter().map(|f| (f.file, f.sha256)).collect();
    assert!(untrusted_in(dir.path(), Some(&trusted)).is_empty());

    fs::write(dir.path().join("dinput8.dll"), b"someone else's wrapper").unwrap();
    let changed = untrusted_in(dir.path(), Some(&trusted));
    assert_eq!((changed[0].changed, changed[0].note.as_str()), (true, "not Jarvis"));
}

#[test]
fn plugins_dlls_count_as_code_files() {
    let dir = tempfile::tempdir().unwrap();
    let plugins = dir.path().join("Plugins");
    fs::create_dir_all(plugins.join("folder.dll")).unwrap();
    fs::write(plugins.join("b.DLL"), b"b").unwrap();
    fs::write(plugins.join("a.dll"), b"a").unwrap();
    fs::write(plugins.join("off.dll.disabled"), b"x").unwrap();
    let files: Vec<String> = untrusted_in(dir.path(), None).into_iter().map(|f| f.file).collect();
    assert_eq!(files, ["Plugins/a.dll", "Plugins/b.DLL"]);
}

#[test]
fn stock_dlls_beside_the_exe_are_recorded_silently_and_others_asked_about() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("steam_api64.dll"), b"stock").unwrap();
    fs::write(dir.path().join("version.dll"), b"proxy").unwrap();
    fs::write(dir.path().join("dinput8.dll"), jarvis_dll("1.52.0.1700")).unwrap();
    fs::create_dir_all(dir.path().join("Plugins")).unwrap();
    fs::write(dir.path().join("Plugins").join("p.dll"), b"plugin").unwrap();
    // A stock name in Plugins is still a plugin, so it's asked about.
    fs::write(dir.path().join("Plugins").join("libcef.dll"), b"plugin").unwrap();
    fs::create_dir_all(dir.path().join("GazillionWebHelper")).unwrap();
    fs::write(dir.path().join("GazillionWebHelper").join("libcef.dll"), b"stock").unwrap();
    fs::write(dir.path().join("GazillionWebHelper").join("version.dll"), b"proxy").unwrap();
    fs::write(dir.path().join("readme.txt"), b"not code").unwrap();
    let listed = |c: &AppConfig| -> Vec<(String, bool)> {
        untrusted_in(dir.path(), c.trusted_game_files.get(&trust_key(dir.path()))).into_iter().map(|f| (f.file, f.changed)).collect()
    };
    let new = |f: &str| (f.to_string(), false);

    let mut config = AppConfig::default();
    assert!(record_stock_dlls(&mut config, dir.path()));
    // Only the stock names are recorded. Jarvis, the unknown proxies and the plugins are asked about.
    assert_eq!(
        listed(&config),
        [new("dinput8.dll"), new("version.dll"), new("GazillionWebHelper/version.dll"), new("Plugins/libcef.dll"), new("Plugins/p.dll")]
    );
    assert!(!record_stock_dlls(&mut config, dir.path()), "nothing new to record");

    fs::write(dir.path().join("steam_api64.dll"), b"swapped").unwrap();
    assert!(!record_stock_dlls(&mut config, dir.path()));
    assert!(listed(&config).contains(&("steam_api64.dll".to_string(), true)));

    // A stock name that turns up after the first check is asked about, not recorded.
    fs::write(dir.path().join("dbghelp.dll"), b"dropped later").unwrap();
    assert!(!record_stock_dlls(&mut config, dir.path()));
    assert!(listed(&config).contains(&("dbghelp.dll".to_string(), false)));
}

#[test]
fn stock_dlls_are_recorded_after_a_jarvis_install() {
    // Install trusts dinput8.dll before the first Launch, which must still record the stock DLLs.
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("dinput8.dll"), b"jarvis").unwrap();
    fs::write(dir.path().join("steam_api64.dll"), b"stock").unwrap();
    let mut config = AppConfig::default();
    config.trusted_game_files.entry(trust_key(dir.path())).or_default().insert("dinput8.dll".into(), sha256_of(b"jarvis"));
    assert!(record_stock_dlls(&mut config, dir.path()));
    assert!(untrusted_in(dir.path(), config.trusted_game_files.get(&trust_key(dir.path()))).is_empty());
}
