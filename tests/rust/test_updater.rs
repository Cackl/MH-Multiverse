use super::*;
use crate::test_helpers::empty_server;
use std::fs;
use std::path::Path;

#[test]
fn create_backup_copies_targets() {
    let (_tmp, server_exe) = empty_server();
    let dir = crate::paths::server_dir(&server_exe).unwrap();
    fs::create_dir_all(dir.join("Data/Game/LiveTuning")).unwrap();
    fs::write(dir.join("Config.ini"), "[A]\nX=1\n").unwrap();
    fs::write(dir.join("Data/Game/LiveTuning/LiveTuningDataBugFixes.json"), "[]").unwrap();

    let manifest = backup(
        &server_exe,
        vec!["Config.ini".to_string(), "Data/Game/LiveTuning".to_string()],
        "pre-update",
    )
    .unwrap();

    assert_eq!(manifest.targets, vec!["Config.ini".to_string(), "Data/Game/LiveTuning".to_string()]);
    let backup_dir = dir.join("Backups").join(&manifest.id);
    assert!(backup_dir.join("Config.ini").exists());
    assert!(backup_dir.join("Data/Game/LiveTuning/LiveTuningDataBugFixes.json").exists());
}

#[test]
fn create_backup_writes_manifest() {
    let (_tmp, server_exe) = empty_server();
    let dir = crate::paths::server_dir(&server_exe).unwrap();
    fs::write(dir.join("Config.ini"), "[A]\nX=1\n").unwrap();

    let manifest = backup(&server_exe, vec!["Config.ini".to_string()], "pre-update").unwrap();

    let manifest_path = dir.join("Backups").join(&manifest.id).join("manifest.json");
    let reread: BackupManifest = serde_json::from_str(&fs::read_to_string(manifest_path).unwrap()).unwrap();
    assert_eq!(reread.id, manifest.id);
    assert_eq!(reread.label, "pre-update");
}

#[test]
fn create_backup_skips_blacklisted() {
    let (_tmp, server_exe) = empty_server();
    let dir = crate::paths::server_dir(&server_exe).unwrap();
    fs::create_dir_all(dir.join("Data/Game")).unwrap();
    fs::write(dir.join("Data/Game/Calligraphy.sip"), "dummy-pak-bytes").unwrap();

    let manifest = backup(
        &server_exe,
        vec!["Data/Game/Calligraphy.sip".to_string()],
        "pre-update",
    )
    .unwrap();

    // The target is recorded as attempted (the source file existed) even
    // though copy_path silently no-ops for a blacklisted file.
    assert_eq!(manifest.targets, vec!["Data/Game/Calligraphy.sip".to_string()]);
    let backup_dir = dir.join("Backups").join(&manifest.id);
    assert!(!backup_dir.join("Data/Game/Calligraphy.sip").exists());
}

#[test]
fn a_failed_backup_leaves_no_folder() {
    use std::os::windows::fs::OpenOptionsExt;
    let (_tmp, server_exe) = empty_server();
    let dir = crate::paths::server_dir(&server_exe).unwrap();
    fs::write(dir.join("Config.ini"), "x").unwrap();
    // No sharing, so the copy can't read it.
    let _lock = fs::OpenOptions::new().read(true).share_mode(0).open(dir.join("Config.ini")).unwrap();

    assert!(backup(&server_exe, vec!["Config.ini".to_string()], "manual").is_err());
    assert_eq!(fs::read_dir(dir.join("Backups")).unwrap().count(), 0);
}

#[test]
fn restore_backup_overwrites_files() {
    let (_tmp, server_exe) = empty_server();
    let dir = crate::paths::server_dir(&server_exe).unwrap();
    fs::write(dir.join("Config.ini"), "original").unwrap();

    let manifest = backup(&server_exe, vec!["Config.ini".to_string()], "pre-update").unwrap();
    fs::write(dir.join("Config.ini"), "modified").unwrap();

    restore(&server_exe, &manifest.id).unwrap();
    assert_eq!(fs::read_to_string(dir.join("Config.ini")).unwrap(), "original");
}

#[test]
fn restore_backs_up_first_and_keeps_one_state_per_file() {
    let (_tmp, server_exe) = empty_server();
    let dir = crate::paths::server_dir(&server_exe).unwrap();
    let patches = dir.join("Data/Game/Patches");
    fs::create_dir_all(patches.join("Off")).unwrap();
    fs::write(patches.join("A.json"), "backed up").unwrap();
    let manifest = backup(&server_exe, vec!["Data/Game/Patches".to_string()], "manual").unwrap();

    // Switched off after the backup
    fs::rename(patches.join("A.json"), patches.join("Off/A.json")).unwrap();

    let moved = restore(&server_exe, &manifest.id).unwrap();
    assert_eq!(fs::read_to_string(patches.join("A.json")).unwrap(), "backed up");
    assert!(!patches.join("Off/A.json").exists());
    assert_eq!(moved.len(), 1);
    assert!(patches.join("Off").join(&moved[0]).exists());

    let before = list_backups(server_exe).unwrap().into_iter().find(|b| b.label == "pre-restore").unwrap();
    assert!(dir.join("Backups").join(before.id).join("Data/Game/Patches/Off/A.json").exists());
}

#[test]
fn roll_back_puts_the_server_files_back_and_can_be_undone() {
    let (_tmp, server_exe) = empty_server();
    let dir = crate::paths::server_dir(&server_exe).unwrap();
    let read = |rel: &str| fs::read_to_string(dir.join(rel)).unwrap();
    fs::write(dir.join("MHServerEmu.dll"), "old build").unwrap();
    fs::write(dir.join("Config.ini"), "mine").unwrap();
    let update = UpdateVersions { linked_name: Some("1.52".into()), from: Some("1.1.0+build20261120".into()), to: None };
    let pre_update = create_backup_inner(&dir, vec!["Config.ini".into()], vec!["MHServerEmu.dll".into()], Some(update), "pre-update").unwrap();
    fs::write(dir.join("MHServerEmu.dll"), "new build").unwrap();
    fs::write(dir.join("Config.ini"), "changed").unwrap();

    // A plain restore leaves the server files alone.
    restore(&server_exe, &pre_update.id).unwrap();
    assert_eq!((read("MHServerEmu.dll"), read("Config.ini")), ("new build".into(), "mine".into()));

    fs::write(dir.join("Config.ini"), "changed").unwrap();
    restore_from(&server_exe, &pre_update.id, true, None).unwrap();
    assert_eq!((read("MHServerEmu.dll"), read("Config.ini")), ("old build".into(), "mine".into()));

    // Its own backup holds the newer files and versions, so rolling that back undoes it.
    let undo = list_backups(server_exe.clone()).unwrap().into_iter()
        .find(|b| b.label == "pre-restore" && !b.replaced.is_empty()).unwrap();
    assert_eq!(undo.update.as_ref().unwrap().to.as_deref(), Some("1.1.0+build20261120"));
    restore_from(&server_exe, &undo.id, true, None).unwrap();
    assert_eq!((read("MHServerEmu.dll"), read("Config.ini")), ("new build".into(), "changed".into()));

    // A backup without server files can't be rolled back to.
    let manual = backup(&server_exe, vec!["Config.ini".into()], "manual").unwrap();
    assert!(restore_from(&server_exe, &manual.id, true, None).is_err());
}

#[test]
fn restore_backup_missing_errors() {
    let (_tmp, server_exe) = empty_server();
    let err = restore(&server_exe, "nonexistent").unwrap_err();
    assert!(err.contains("not found"));
}

#[test]
fn list_backups_sorted_newest_first() {
    let (_tmp, server_exe) = empty_server();
    let dir = crate::paths::server_dir(&server_exe).unwrap();

    for (id, created_at) in [("20260101-000000", "2026-01-01T00:00:00+00:00"), ("20260102-000000", "2026-01-02T00:00:00+00:00")] {
        let backup_dir = dir.join("Backups").join(id);
        fs::create_dir_all(&backup_dir).unwrap();
        let manifest = BackupManifest {
            id: id.to_string(),
            created_at: created_at.to_string(),
            label: "test".to_string(),
            targets: vec![],
            size_bytes: 0,
            replaced: vec![],
            update: None,
        };
        fs::write(backup_dir.join("manifest.json"), serde_json::to_string(&manifest).unwrap()).unwrap();
    }

    let backups = list_backups(server_exe).unwrap();
    assert_eq!(backups.len(), 2);
    assert_eq!(backups[0].id, "20260102-000000"); // newest first
    assert_eq!(backups[1].id, "20260101-000000");
}

#[test]
fn delete_backup_removes_directory() {
    let (_tmp, server_exe) = empty_server();
    let dir = crate::paths::server_dir(&server_exe).unwrap();
    fs::write(dir.join("Config.ini"), "content").unwrap();
    let manifest = backup(&server_exe, vec!["Config.ini".to_string()], "pre-update").unwrap();

    let backup_dir = dir.join("Backups").join(&manifest.id);
    assert!(backup_dir.exists());

    remove_backup(&server_exe, &manifest.id).unwrap();
    assert!(!backup_dir.exists());
}

#[test]
fn delete_backup_missing_errors() {
    let (_tmp, server_exe) = empty_server();
    let err = remove_backup(&server_exe, "nonexistent").unwrap_err();
    assert!(err.contains("not found"));
}

#[test]
fn backup_ids_outside_backups_are_refused() {
    let (_tmp, server_exe) = empty_server();
    let dir = crate::paths::server_dir(&server_exe).unwrap();
    fs::create_dir_all(dir.join("Backups")).unwrap();
    fs::create_dir_all(dir.join("Keep")).unwrap();

    for id in ["..", "../Keep", "..\\Keep", "a/b", "C:", "C:\\Keep", ""] {
        assert_eq!(remove_backup(&server_exe, id).unwrap_err(), "Invalid backup id", "{id}");
        assert_eq!(restore_from(&server_exe, id, false, None).unwrap_err(), "Invalid backup id", "{id}");
        assert_eq!(restore_edits(&server_exe, id).unwrap_err(), "Invalid backup id", "{id}");
    }
    assert!(dir.join("Keep").exists());
    assert!(dir.join("Backups").exists());
}

#[test]
fn detect_source_dir_wrapper() {
    let tmp = tempfile::tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("MHServerEmu-1.0")).unwrap();
    fs::write(tmp.path().join("MHServerEmu-1.0/MHServerEmu.exe"), "").unwrap();

    let result = detect_source_dir(tmp.path()).unwrap();
    assert_eq!(result, tmp.path().join("MHServerEmu-1.0"));
}

#[test]
fn detect_source_dir_flat() {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(tmp.path().join("MHServerEmu.exe"), "").unwrap();

    let result = detect_source_dir(tmp.path()).unwrap();
    assert_eq!(result, tmp.path().to_path_buf());
}

#[test]
fn copy_path_skips_missing() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("does-not-exist.txt");
    let dst = tmp.path().join("dst.txt");
    copy_path(&src, &dst).unwrap();
    assert!(!dst.exists());
}

#[test]
fn is_blacklisted_matches() {
    assert!(is_blacklisted(Path::new("Calligraphy.sip")));
    assert!(is_blacklisted(Path::new("mu_cdata.sip")));
    assert!(is_blacklisted(Path::new("/some/dir/Calligraphy.sip")));
    assert!(!is_blacklisted(Path::new("Config.ini")));
}

#[test]
fn get_backups_dir_creates_directory() {
    let (_tmp, server_exe) = empty_server();
    let path = get_backups_dir(server_exe).unwrap();
    assert!(Path::new(&path).is_dir());
}

#[test]
fn candidate_dates_are_today_then_yesterday_in_utc() {
    use chrono::TimeZone;
    // (y, m, d, h, min, expected). Times either side of the old 07:15 cutoff must agree.
    let cases = [
        (2026, 10, 28, 7, 55, ["20261028", "20261027"]),
        (2026, 10, 28, 7, 14, ["20261028", "20261027"]),
        (2026, 10, 28, 23, 59, ["20261028", "20261027"]),
        (2026, 3, 1, 0, 30, ["20260301", "20260228"]),
        (2026, 1, 1, 0, 30, ["20260101", "20251231"]),
    ];
    for (y, mo, d, h, mi, expected) in cases {
        let now = Utc.with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap();
        assert_eq!(candidate_dates(now), expected, "at {now}");
    }
}

#[test]
fn nightly_url_is_the_windows_build_for_that_flavour_and_date() {
    assert_eq!(
        build_download_url("v48", "20261117"),
        "https://nightly.link/Crypto137/MHServerEmu/workflows/nightly-release-windows-v48/master/MHServerEmu-nightly-20261117-Release-windows-v48.zip"
    );
}

#[test]
fn nightly_flavour_follows_the_server_version_and_is_off_for_custom_and_unknown() {
    for (version, custom, want) in [
        (Some("1.48"), false, Some("v48")),
        (Some("1.52"), false, Some("v52")),
        (Some("1.53"), false, Some("v53")),
        (Some("1.52"), true, None),
        (Some("1.48"), true, None),
        (None, false, None),
    ] {
        assert_eq!(nightly_flavour(version, custom).ok(), want, "{version:?} custom={custom}");
    }
}

#[test]
fn build_date_comes_from_the_nightly_stamp() {
    let cases = [
        ("1.0.3+build20261027131155", Some("20261027")),
        ("1.0.2+build20260901123337", Some("20260901")),
        ("1.0.2+build20260901", Some("20260901")),
        ("1.0.2", None),
        ("", None),
        ("1.0.2+build", None),
        ("1.0.2+build2026", None),
        ("1.0.2+buildabcdefgh", None),
        ("1.0.2+g1a2b3c4d", None),
    ];
    for (version, expected) in cases {
        assert_eq!(build_date_from_version(version).as_deref(), expected, "for {version:?}");
    }
}

#[test]
fn up_to_date_needs_an_installed_build_at_least_as_new() {
    let cases = [
        (Some("20261027"), "20261027", true),
        (Some("20261028"), "20261027", true),
        (Some("20261026"), "20261027", false),
        (Some("20251231"), "20260101", false),
        // no stamp (e.g. built from source): never blocks an update
        (None, "20261027", false),
    ];
    for (installed, build_date, expected) in cases {
        assert_eq!(is_up_to_date(installed, build_date), expected, "{installed:?} vs {build_date}");
    }
}

#[test]
fn update_backs_up_the_files_it_replaces() {
    let (_tmp, server_exe) = empty_server();
    let server = crate::paths::server_dir(&server_exe).unwrap();
    let source = tempfile::tempdir().unwrap();
    let write = |root: &Path, rel: &str, text: &str| {
        fs::create_dir_all(root.join(rel).parent().unwrap()).unwrap();
        fs::write(root.join(rel), text).unwrap();
    };
    const EDITED: &str = "Data/Game/Patches/PatchDataBugFixes.json";
    for (rel, shipped, installed) in [
        ("MHServerEmu.Core.dll", "new", Some("old")),
        ("Same.dll", "same", Some("same")),
        ("New.dll", "new", None),
        ("Data/Game/Calligraphy.sip", "new", Some("old")),
        ("Config.ini", "new", Some("mine")),
        (EDITED, "new", Some("mine")),
    ] {
        write(source.path(), rel, shipped);
        if let Some(text) = installed {
            write(&server, rel, text);
        }
    }
    write(&server, &format!("{EDITED}.bak"), "older");

    let replaced = changed_files(source.path(), &server).unwrap();
    assert_eq!(replaced, ["Config.ini", EDITED, "MHServerEmu.Core.dll"]);

    let targets = vec!["Config.ini".into(), "Data/Game/Patches".into()];
    let manifest = create_backup_inner(&server, targets, replaced, None, "pre-update").unwrap();
    let backup_dir = server.join("Backups").join(&manifest.id);
    assert_eq!(fs::read_to_string(backup_dir.join(EDITED)).unwrap(), "mine");
    assert_eq!(fs::read_to_string(backup_dir.join("MHServerEmu.Core.dll")).unwrap(), "old");
    // Targets aren't put back after an install, so an edited file under one is reported too.
    // Config.ini has no `.bak`, so the app never saved over it.
    assert_eq!(edited_files(&server, &manifest), [EDITED]);

    // Putting the edits back backs up the update's copy, then copies the user's over it.
    write(&server, EDITED, "new");
    restore_edits(&server_exe, &manifest.id).unwrap();
    assert_eq!(fs::read_to_string(server.join(EDITED)).unwrap(), "mine");
    let before = list_backups(server_exe.clone()).unwrap().into_iter().find(|b| b.label == "pre-restore").unwrap();
    assert_eq!(before.targets, [EDITED]);
    assert_eq!(fs::read_to_string(server.join("Backups").join(&before.id).join(EDITED)).unwrap(), "new");

    // A failed install puts the replaced files and the targets back, and names the backup.
    write(&server, "MHServerEmu.Core.dll", "half-installed");
    write(&server, "Config.ini", "shipped");
    let error = roll_back(&server, &manifest, "Cannot copy X".into());
    assert_eq!(fs::read_to_string(server.join("MHServerEmu.Core.dll")).unwrap(), "old");
    assert_eq!(fs::read_to_string(server.join("Config.ini")).unwrap(), "mine");
    assert!(error.contains("Cannot copy X") && error.contains(&manifest.id), "{error}");
}

#[test]
fn only_one_update_can_run_at_a_time() {
    let first = UpdateLock::acquire().expect("lock is free");
    assert!(UpdateLock::acquire().is_none(), "a second run while the first holds the lock");
    cancel_update();
    assert!(check_cancelled().is_err());
    drop(first);
    assert!(UpdateLock::acquire().is_some(), "free again once the first run ends");
    assert!(check_cancelled().is_ok(), "a new run starts uncancelled");
}

#[test]
fn update_keeps_switched_stock_files_as_the_user_had_them() {
    const P: &str = "Data/Game/Patches";
    const LT: &str = "Data/Game/LiveTuning";
    const MTX: &str = "Data/Game/MTXStore";
    let bug_off_pair = || vec![
        (format!("{P}/PatchDataBugFixes.json"), "new"),
        (format!("{P}/Off/PatchDataBugFixes.json"), "mine"),
    ];
    let carnival_on_pair = || vec![
        (format!("{P}/PatchDataCarnival.json"), "mine"),
        (format!("{P}/Off/PatchDataCarnival.json"), "new"),
    ];
    // (case, files the update ships, server files after install, files kept,
    // server files afterwards where None means gone)
    type Case = (&'static str, Vec<String>, Vec<(String, &'static str)>, Vec<(&'static str, bool)>, Vec<(String, Option<&'static str>)>);
    let cases: Vec<Case> = vec![
        (
            "switched off, the update adds an on copy",
            vec![format!("{P}/PatchDataBugFixes.json")],
            bug_off_pair(),
            vec![("PatchDataBugFixes.json", false)],
            vec![
                (format!("{P}/PatchDataBugFixes.json"), None),
                (format!("{P}/Off/PatchDataBugFixes.json"), Some("new")),
                (format!("{P}/Off/PatchDataBugFixes.json.bak"), None),
            ],
        ),
        (
            "switched a stock-off pack on, the update adds an off copy",
            vec![format!("{P}/Off/PatchDataCarnival.json")],
            carnival_on_pair(),
            vec![("PatchDataCarnival.json", true)],
            vec![
                (format!("{P}/PatchDataCarnival.json"), Some("new")),
                (format!("{P}/PatchDataCarnival.json.bak"), None),
                (format!("{P}/Off/PatchDataCarnival.json"), None),
            ],
        ),
        (
            "Live Tuning keeps its OFF_ copy",
            vec![format!("{LT}/LiveTuningDataPvP.json")],
            vec![(format!("{LT}/LiveTuningDataPvP.json"), "new"), (format!("{LT}/OFF_LiveTuningDataPvP.json"), "mine")],
            vec![("LiveTuningDataPvP.json", false)],
            vec![
                (format!("{LT}/LiveTuningDataPvP.json"), None),
                (format!("{LT}/OFF_LiveTuningDataPvP.json"), Some("new")),
                (format!("{LT}/OFF_LiveTuningDataPvP.json.bak"), None),
            ],
        ),
        (
            "a store catalog leaves its MODIFIED file in Off",
            vec![format!("{MTX}/CatalogBundles.json")],
            vec![
                (format!("{MTX}/CatalogBundles.json"), "new"),
                (format!("{MTX}/Off/CatalogBundles.json"), "mine"),
                (format!("{MTX}/Off/CatalogBundlesMODIFIED.json"), "edits"),
            ],
            vec![("CatalogBundles.json", false)],
            vec![
                (format!("{MTX}/CatalogBundles.json"), None),
                (format!("{MTX}/Off/CatalogBundles.json"), Some("new")),
                (format!("{MTX}/Off/CatalogBundlesMODIFIED.json"), Some("edits")),
            ],
        ),
        (
            "untouched: one copy, files the update doesn't ship, files the app can't switch",
            vec![
                format!("{P}/PatchDataMissions.json"),
                format!("{LT}/Events/LiveTuningDataCosmic.json"),
                format!("{LT}/Events.json"),
            ],
            vec![
                (format!("{P}/PatchDataMissions.json"), "new"),
                (format!("{P}/PatchDataMine.json"), "mine"),
                (format!("{P}/Off/PatchDataMine.json"), "mine too"),
                (format!("{LT}/Events/LiveTuningDataCosmic.json"), "new"),
                (format!("{LT}/Events/OFF_LiveTuningDataCosmic.json"), "mine"),
                (format!("{LT}/Events.json"), "new"),
                (format!("{LT}/OFF_Events.json"), "mine"),
            ],
            vec![],
            vec![
                (format!("{P}/PatchDataMissions.json"), Some("new")),
                (format!("{P}/PatchDataMine.json"), Some("mine")),
                (format!("{P}/Off/PatchDataMine.json"), Some("mine too")),
                (format!("{LT}/Events/LiveTuningDataCosmic.json"), Some("new")),
                (format!("{LT}/Events/OFF_LiveTuningDataCosmic.json"), Some("mine")),
                (format!("{LT}/Events.json"), Some("new")),
                (format!("{LT}/OFF_Events.json"), Some("mine")),
            ],
        ),
    ];
    let write = |root: &Path, rel: &str, text: &str| {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    for (case, ships, server_files, kept, after) in cases {
        let (source, server) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        ships.iter().for_each(|rel| write(source.path(), rel, "new"));
        server_files.iter().for_each(|(rel, text)| write(server.path(), rel, text));

        // The user's copies the update will replace, which the pre-update backup saves.
        let copies = switched_copies(source.path(), server.path());
        let got = keep_switched_files(server.path(), source.path()).unwrap();
        assert_eq!(copies.len(), got.len(), "{case}: {copies:?} backed up");

        let got_pairs: Vec<(String, bool)> = got.iter().map(|k| (k.file.clone(), k.enabled)).collect();
        let want: Vec<(String, bool)> = kept.into_iter().map(|(file, enabled)| (file.into(), enabled)).collect();
        assert_eq!(got_pairs, want, "{case}: kept");
        // `X.json.bak` in a case stands for a timestamped copy `move_aside` would make of X.json.
        for (rel, text) in after {
            let path = match rel.strip_suffix(".bak") {
                Some(orig) => crate::test_helpers::moved_aside(&server.path().join(orig)),
                None => Some(server.path().join(&rel)),
            };
            assert_eq!(path.and_then(|p| fs::read_to_string(p).ok()).as_deref(), text, "{case}: {rel}");
        }
    }
}

#[test]
fn missing_or_unversioned_exe_has_no_build_date() {
    let (_tmp, server_exe) = empty_server();
    assert_eq!(installed_build_date(&server_exe), None);
    assert_eq!(installed_build_date("C:/definitely/not/here/MHServerEmu.exe"), None);
}

#[test]
fn players_target_backs_up_the_account_files_the_config_names() {
    let (_tmp, server_exe) = empty_server();
    let dir = crate::paths::server_dir(&server_exe).unwrap();
    let targets = || vec!["Config.ini".to_string(), PLAYERS_TARGET.to_string()];
    assert_eq!(resolve_targets(&server_exe, targets()).unwrap(), ["Config.ini", "Data/Account.db", "Data/DefaultAccount.json"]);

    fs::write(dir.join("ConfigOverride.ini"), "[SQLiteDBManager]\nFileName=Saves/Mine.db\n[JsonDBManager]\nFileName=Solo.json\n").unwrap();
    assert_eq!(resolve_targets(&server_exe, targets()).unwrap(), ["Config.ini", "Data/Saves/Mine.db", "Data/Solo.json"]);

    // Only the save that exists is backed up, under its real path.
    fs::create_dir_all(dir.join("Data")).unwrap();
    fs::write(dir.join("Data/Solo.json"), "{}").unwrap();
    let manifest = backup(&server_exe, vec![PLAYERS_TARGET.to_string()], "manual").unwrap();
    assert_eq!(manifest.targets, ["Data/Solo.json"]);
}

#[test]
fn restore_can_put_back_just_some_targets() {
    let (_tmp, server_exe) = empty_server();
    let dir = crate::paths::server_dir(&server_exe).unwrap();
    let patches = dir.join("Data/Game/Patches");
    fs::create_dir_all(patches.join("Off")).unwrap();
    fs::write(dir.join("Config.ini"), "backed up").unwrap();
    fs::write(patches.join("A.json"), "backed up").unwrap();
    let manifest = backup(&server_exe, vec!["Config.ini".into(), "Data/Game/Patches".into()], "manual").unwrap();
    fs::write(dir.join("Config.ini"), "changed").unwrap();
    // Switched off since, in a target that isn't restored: left alone.
    fs::rename(patches.join("A.json"), patches.join("Off/A.json")).unwrap();

    let only = ["Config.ini".to_string()];
    assert!(restore_from(&server_exe, &manifest.id, false, Some(&only)).unwrap().is_empty());
    assert_eq!(fs::read_to_string(dir.join("Config.ini")).unwrap(), "backed up");
    assert!(patches.join("Off/A.json").exists() && !patches.join("A.json").exists());
    let before = list_backups(server_exe.clone()).unwrap().into_iter().find(|b| b.label == "pre-restore").unwrap();
    assert_eq!(before.targets, ["Config.ini"]);

    assert!(restore_from(&server_exe, &manifest.id, false, Some(&["Data/Account.db".to_string()])).is_err());
}

#[test]
fn pruning_keeps_the_newest_automatic_backups_and_every_manual_one() {
    let (_tmp, server_exe) = empty_server();
    let dir = crate::paths::server_dir(&server_exe).unwrap();
    fs::write(dir.join("Config.ini"), "x").unwrap();
    let make = |label: &str| create_backup_inner(&dir, vec!["Config.ini".into()], vec![], None, label).unwrap().id;
    let manual = make("manual");
    let oldest = make("pre-update");
    let _older = make("pre-restore");
    let newer = make("pre-update");
    let newest = make("pre-restore");
    let ids = || list_manifests(&dir).unwrap().into_iter().map(|m| m.id).collect::<Vec<_>>();

    prune_auto_backups(&dir, 0, &[]);
    assert_eq!(ids().len(), 5, "0 keeps all");

    prune_auto_backups(&dir, 2, &[&oldest]);
    assert_eq!(ids(), [newest.clone(), newer.clone(), oldest, manual.clone()]);

    prune_auto_backups(&dir, 1, &[]);
    assert_eq!(ids(), [newest, manual]);
}

#[test]
fn install_dir_must_be_absolute_and_empty_or_new() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(check_install_dir(tmp.path()).is_ok());
    assert!(check_install_dir(&tmp.path().join("new")).is_ok());
    assert!(check_install_dir(Path::new("relative\\dir")).is_err());
    fs::write(tmp.path().join("file.txt"), "x").unwrap();
    assert!(check_install_dir(tmp.path()).is_err());
    assert!(check_install_dir(&tmp.path().join("file.txt")).is_err());
}

#[test]
fn a_new_server_moves_only_when_it_is_there_and_for_the_right_game() {
    let tmp = tempfile::tempdir().unwrap();
    let (source, dir) = (tmp.path().join("staging"), tmp.path().join("server"));
    fs::create_dir_all(source.join("MHServerEmu")).unwrap();
    fs::create_dir_all(source.join("Apache24")).unwrap();
    fs::create_dir_all(&dir).unwrap();
    let nothing_moved = || fs::read_dir(&dir).unwrap().next().is_none();

    assert!(move_new_server(&source, &dir, "1.52").is_err(), "no exe");
    assert!(nothing_moved());
    fs::write(source.join("MHServerEmu/MHServerEmu.exe"), "").unwrap();
    assert!(move_new_server(&source, &dir, "1.52").is_err(), "unknown game version");
    assert!(nothing_moved());
    let dll: Vec<u8> = "1.52.0.1700".encode_utf16().flat_map(u16::to_le_bytes).collect();
    fs::write(source.join("MHServerEmu/MHServerEmu.dll"), dll).unwrap();
    assert!(move_new_server(&source, &dir, "1.48").is_err(), "another game version");
    assert!(nothing_moved());

    let exe = move_new_server(&source, &dir, "1.52").unwrap();
    assert_eq!(exe, dir.join("MHServerEmu").join("MHServerEmu.exe"));
    assert!(exe.is_file() && dir.join("Apache24").is_dir());
}

#[test]
fn nightly_redirects_stay_on_https_and_known_hosts() {
    let ok = |u: &str| redirect_allowed(&reqwest::Url::parse(u).unwrap());
    assert!(ok("https://productionresultssa32.blob.core.windows.net/actions-results/x.zip"));
    assert!(ok("https://nightly.link/Crypto137/MHServerEmu/x.zip"));
    assert!(!ok("http://productionresultssa32.blob.core.windows.net/x.zip"));
    assert!(!ok("https://example.com/x.zip"));
    assert!(!ok("https://blob.core.windows.net.example.com/x.zip"));
}

#[test]
fn a_nightly_must_match_a_digest_github_lists_for_master() {
    use sha2::Digest;
    let zip = b"nightly zip".to_vec();
    let hex = format!("{:x}", sha2::Sha256::digest(&zip));
    let list: ArtifactList = serde_json::from_value(serde_json::json!({ "artifacts": [
        { "size_in_bytes": zip.len(), "digest": format!("sha256:{}", hex.to_uppercase()), "expired": false, "workflow_run": { "head_branch": "master" } },
        { "size_in_bytes": 5, "digest": "sha256:aa", "expired": false, "workflow_run": { "head_branch": "some-fork-branch" } },
        { "size_in_bytes": 5, "digest": "sha256:bb", "expired": true, "workflow_run": { "head_branch": "master" } },
        { "size_in_bytes": 5, "expired": false, "workflow_run": { "head_branch": "master" } },
    ]})).unwrap();
    let digests = master_digests(list);
    assert_eq!(digests, [(zip.len() as u64, hex.clone())], "only live master artifacts with a digest");

    assert!(check_nightly(&zip, &digests).is_ok());
    assert!(check_nightly(b"tampered zp", &digests).is_err(), "same size, other bytes");
    assert!(check_nightly(b"nightly zip!", &digests).is_err());
    assert!(check_nightly(&zip, &[]).is_err());
    assert_eq!(artifact_name("v52", "20261227"), "MHServerEmu-nightly-20261227-Release-windows-v52");
}
