use std::path::PathBuf;
use yunxin_engine::{Config, Session};

fn draft(dir: &std::path::Path, name: &str) -> Session {
    Session::create(dir, name, Config { speech_dir: None, library_dir: None, face_model: None, proxies: false, ..Config::from_env() }).unwrap()
}

fn setup(name: &str) -> (Session, PathBuf) {
    let d = std::env::temp_dir().join(format!("yx-import-copy-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let s = draft(&d.join("草稿"), name);
    (s, d)
}

fn picture(path: &std::path::Path, shade: u8) -> Vec<u8> {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    yunxin_render::harness::write_png(path, 16, 16, &[shade; 16 * 16 * 4]).unwrap();
    std::fs::read(path).unwrap()
}

fn names(s: &Session) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(s.dir.join("assets")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

#[test]
fn 导入不覆盖同名旧文件_也不留临时文件() {
    let (mut s, d) = setup("keep");
    let old = picture(&s.dir.join("assets/图.png"), 40);
    let new = picture(&d.join("外面/图.png"), 200);
    let got = s.import(&[d.join("外面/图.png")], true).unwrap();
    assert_eq!(got, ["assets/图-2.png"]);
    assert_eq!(std::fs::read(s.dir.join("assets/图.png")).unwrap(), old);
    assert_eq!(std::fs::read(s.dir.join("assets/图-2.png")).unwrap(), new);
    assert_eq!(names(&s), ["图-2.png", "图.png"]);
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn 连续导入三个同名文件各得各的名字() {
    let (mut s, d) = setup("three");
    let mut got = Vec::new();
    let mut bytes = Vec::new();
    for (i, shade) in [10, 120, 230].into_iter().enumerate() {
        let src = d.join(format!("卡{i}/图.png"));
        bytes.push(picture(&src, shade));
        got.extend(s.import(&[src], true).unwrap());
    }
    assert_eq!(got, ["assets/图.png", "assets/图-2.png", "assets/图-3.png"]);
    for (rel, b) in got.iter().zip(&bytes) {
        assert_eq!(&std::fs::read(s.dir.join(rel)).unwrap(), b);
    }
    assert_eq!(s.import(&[d.join("卡1/图.png")], true).unwrap(), ["assets/图-2.png"]);
    assert_eq!(names(&s), ["图-2.png", "图-3.png", "图.png"]);
    std::fs::remove_dir_all(&d).unwrap();
}

#[cfg(target_os = "macos")]
fn chflags(args: &[&str], path: &std::path::Path) {
    assert!(std::process::Command::new("chflags").args(args).arg(path).status().unwrap().success(), "chflags {args:?}");
}

#[cfg(target_os = "macos")]
#[test]
fn 锁定的源文件照样导入_不留临时文件() {
    let (mut s, d) = setup("locked");
    let src = d.join("外面/图.png");
    let bytes = picture(&src, 90);
    let stamp = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_577_836_800);
    std::fs::File::options().write(true).open(&src).unwrap().set_modified(stamp).unwrap();
    chflags(&["uchg"], &src);
    let got = s.import(&[src], true);
    let left = names(&s);
    let read = std::fs::read(s.dir.join("assets/图.png"));
    let modified = std::fs::metadata(s.dir.join("assets/图.png")).and_then(|m| m.modified());
    let removed = std::fs::remove_file(s.dir.join("assets/图.png"));
    chflags(&["-R", "nouchg"], &d);
    std::fs::remove_dir_all(&d).unwrap();
    assert_eq!(left, ["图.png"], "{got:?}");
    assert_eq!(got.unwrap(), ["assets/图.png"]);
    assert_eq!(read.unwrap(), bytes);
    removed.unwrap();
    let gap = modified.unwrap().duration_since(stamp).unwrap_or_else(|e| e.duration());
    assert!(gap <= std::time::Duration::from_secs(2), "修改时间差了 {gap:?}");
}

#[cfg(target_os = "macos")]
fn run(command: &mut std::process::Command) -> Result<(), String> {
    match command.output() {
        Ok(out) if out.status.success() => Ok(()),
        out => Err(format!("{command:?} {out:?}")),
    }
}

#[cfg(target_os = "macos")]
#[test]
fn 另一块盘上禁止删除的源文件照样导入_不留临时文件() {
    use std::process::Command;
    let (mut s, d) = setup("volume");
    let (image, disk) = (d.join("盘.dmg"), d.join("盘"));
    let src = disk.join("图.png");
    let mounted = run(Command::new("hdiutil").args(["create", "-size", "8m", "-fs", "HFS+", "-volname", "yx-import-copy"]).arg(&image))
        .and_then(|()| run(Command::new("hdiutil").args(["attach", "-nobrowse", "-mountpoint"]).arg(&disk).arg(&image)));
    let bytes = picture(&src, 150);
    let denied = run(Command::new("chmod").args(["+a", "everyone deny delete"]).arg(&src));
    let got = s.import(&[src.clone()], true);
    let left = names(&s);
    let read = std::fs::read(s.dir.join("assets/图.png"));
    let removed = std::fs::remove_file(s.dir.join("assets/图.png"));
    let allowed = run(Command::new("chmod").args(["-R", "-N"]).arg(&src).arg(&s.dir));
    let ejected = run(Command::new("hdiutil").args(["detach", "-force"]).arg(&disk));
    let cleared = std::fs::remove_dir_all(&d);
    mounted.and(denied).and(allowed).and(ejected).unwrap();
    cleared.unwrap();
    assert_eq!(left, ["图.png"], "{got:?}");
    assert_eq!(got.unwrap(), ["assets/图.png"]);
    assert_eq!(read.unwrap(), bytes);
    removed.unwrap();
}

#[cfg(target_os = "macos")]
#[test]
fn 同一块不能克隆的盘上禁止删除的源文件照样导入_不留临时文件() {
    use std::process::Command;
    let d = std::env::temp_dir().join(format!("yx-import-copy-same-volume-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let (image, disk) = (d.join("盘.dmg"), d.join("盘"));
    let src = disk.join("图.png");
    let mounted = run(Command::new("hdiutil").args(["create", "-size", "8m", "-fs", "HFS+", "-volname", "yx-import-same-volume"]).arg(&image))
        .and_then(|()| run(Command::new("hdiutil").args(["attach", "-nobrowse", "-mountpoint"]).arg(&disk).arg(&image)));
    let mut s = draft(&disk.join("草稿"), "same-volume");
    let bytes = picture(&src, 150);
    let denied = run(Command::new("chmod").args(["+a", "everyone deny delete"]).arg(&src));
    let got = s.import(&[src.clone()], true);
    let left = names(&s);
    let read = std::fs::read(s.dir.join("assets/图.png"));
    let removed = std::fs::remove_file(s.dir.join("assets/图.png"));
    let allowed = run(Command::new("chmod").args(["-R", "-N"]).arg(&src).arg(&s.dir));
    let ejected = run(Command::new("hdiutil").args(["detach", "-force"]).arg(&disk));
    let cleared = std::fs::remove_dir_all(&d);
    mounted.and(denied).and(allowed).and(ejected).unwrap();
    cleared.unwrap();
    assert_eq!(left, ["图.png"], "{got:?}");
    assert_eq!(got.unwrap(), ["assets/图.png"]);
    assert_eq!(read.unwrap(), bytes);
    removed.unwrap();
}
