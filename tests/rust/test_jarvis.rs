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
    assert_eq!(status_of(&jarvis_dll("1.52.0.1700")), DllStatus::Jarvis { target: Some("1.52") });
    assert_eq!(status_of(&jarvis_dll("1.4.0.26")), DllStatus::Jarvis { target: None });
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
    assert!(install(exe, &src).is_err());
    assert!(!dll.exists());

    fs::write(&src, jarvis_dll("1.48.0.1712")).unwrap();
    assert_eq!(install(exe, &src).unwrap(), DllStatus::Jarvis { target: Some("1.48") });
    assert_eq!(status(exe), DllStatus::Jarvis { target: Some("1.48") });
    remove(exe).unwrap();
    assert!(!dll.exists());
    remove(exe).unwrap();

    fs::write(&dll, b"someone else's wrapper").unwrap();
    assert!(install(exe, &src).is_err());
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
    let j52 = DllStatus::Jarvis { target: Some("1.52") };
    assert!(jarvis_problem(&DllStatus::None, Some("1.52"), false).is_some());
    assert!(jarvis_problem(&DllStatus::Other, Some("1.52"), false).is_some());
    assert!(jarvis_problem(&j52, Some("1.48"), false).unwrap().contains("for 1.52"));
    assert!(jarvis_problem(&j52, Some("1.52"), true).unwrap().contains("32-bit"));
    assert_eq!(jarvis_problem(&j52, Some("1.52"), false), None);
    // An unknown client or target can't be checked, so it isn't refused.
    assert_eq!(jarvis_problem(&j52, None, false), None);
    assert_eq!(jarvis_problem(&DllStatus::Jarvis { target: None }, Some("1.52"), false), None);
}
