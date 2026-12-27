use std::fs;
use std::path::{Path, PathBuf};
use yunxin_interchange::{Folder, MANIFEST};

fn setup(name: &str) -> (PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(format!("yx-commit-{}-{name}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let dir = root.join("素材");
    fs::write(root.join("a.wav"), b"source").unwrap();
    let mut folder = Folder::open(&dir).unwrap();
    folder.place_copy(&root.join("a.wav")).unwrap();
    draw(&mut folder, "b.mov", "old");
    folder.commit().unwrap();
    (root, dir)
}

fn draw(folder: &mut Folder, name: &str, data: &str) {
    let tmp = folder.place_drawn(name, &folder.dir.join(name)).unwrap();
    fs::write(tmp, data).unwrap();
}

fn snapshot(dir: &Path) -> std::collections::BTreeMap<std::ffi::OsString, Vec<u8>> {
    fs::read_dir(dir).unwrap().filter(|e| e.as_ref().unwrap().path().is_file()).map(|entry| {
        let entry = entry.unwrap();
        (entry.file_name(), fs::read(entry.path()).unwrap())
    }).collect()
}

#[test]
fn replaced_files_and_another_export_are_protected() {
    let (root, dir) = setup("protect");
    let mut folder = Folder::open(&dir).unwrap();
    assert!(Folder::open(&dir).is_err());
    for name in ["a.wav", "b.mov"] {
        fs::write(dir.join(name), b"replaced by user").unwrap();
    }
    let before = snapshot(&dir);
    assert!(folder.place_copy(&root.join("a.wav")).is_err());
    assert!(folder.place_drawn("b.mov", &dir.join("b.mov")).is_err());
    assert!(folder.place_drawn("bad", &root.join("outside.mov")).is_err());
    folder.abort();
    assert_eq!(snapshot(&dir), before);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn missing_second_output_restores_old_files_and_removes_new_ones() {
    let (root, dir) = setup("rollback");
    let before = snapshot(&dir);
    let mut folder = Folder::open(&dir).unwrap();
    fs::write(root.join("a.wav"), b"new source").unwrap();
    folder.place_copy(&root.join("a.wav")).unwrap();
    draw(&mut folder, "c.mov", "new");
    folder.place_drawn("b.mov", &dir.join("b.mov")).unwrap();
    assert!(folder.commit().is_err());
    assert_eq!(snapshot(&dir), before);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn manifest_failure_restores_previous_exports() {
    let (root, dir) = setup("manifest");
    let before = snapshot(&dir);
    let mut folder = Folder::open(&dir).unwrap();
    let tmp = folder.place_drawn("b.mov", &dir.join("b.mov")).unwrap();
    fs::write(&tmp, "new").unwrap();
    fs::create_dir(tmp.parent().unwrap().join(MANIFEST)).unwrap();
    assert!(folder.commit().is_err());
    assert_eq!(snapshot(&dir), before);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn edits_while_rendering_win_over_staged_files() {
    let (root, dir) = setup("late");
    let mut folder = Folder::open(&dir).unwrap();
    draw(&mut folder, "b.mov", "new");
    fs::write(dir.join("b.mov"), "user edit").unwrap();
    assert!(folder.commit().is_err());
    assert_eq!(fs::read(dir.join("b.mov")).unwrap(), b"user edit");
    fs::remove_dir_all(root).unwrap();
}
