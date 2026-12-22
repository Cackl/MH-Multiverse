use super::*;
use std::{fs, process::Command};

/// A file and a folder with a file in it.
fn make(dir: &Path) {
    fs::write(dir.join("mhm-test.txt"), b"x").unwrap();
    fs::create_dir(dir.join("mhm-test-folder")).unwrap();
    fs::write(dir.join("mhm-test-folder/inner.txt"), b"x").unwrap();
}

#[test]
#[ignore = "puts a file and a folder in the real Recycle Bin"]
fn files_and_folders_go_to_the_bin() {
    let dir = tempfile::tempdir().unwrap();
    make(dir.path());
    to_bin(&dir.path().join("mhm-test.txt")).unwrap();
    to_bin(&dir.path().join("mhm-test-folder")).unwrap();
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    assert!(to_bin(&dir.path().join("mhm-test.txt")).is_err());
}

#[test]
#[ignore = "maps a temporary drive letter with subst"]
fn nothing_is_deleted_on_a_drive_with_no_bin() {
    let dir = tempfile::tempdir().unwrap();
    make(dir.path());
    let drive = ('M'..='Y').map(|c| format!("{c}:")).find(|d| !Path::new(&format!("{d}\\")).exists()).unwrap();
    assert!(Command::new("subst").arg(&drive).arg(dir.path()).status().unwrap().success());
    let file = to_bin(Path::new(&format!("{drive}\\mhm-test.txt")));
    let folder = to_bin(Path::new(&format!("{drive}/mhm-test-folder")));
    Command::new("subst").args([&drive, "/d"]).status().unwrap();
    assert!(file.is_err() && folder.is_err(), "{file:?} {folder:?}");
    assert!(dir.path().join("mhm-test.txt").is_file());
    assert!(dir.path().join("mhm-test-folder/inner.txt").is_file());
}
