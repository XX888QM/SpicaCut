
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use yunxin_core::{Project, Reporter};
use yunxin_interchange::{export_with, free_path, media_dir, Extras, Format};

fn scratch() -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-interchange-stale-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("proj/media")).unwrap();
    d
}

fn project() -> Project {
    Project::from_json(
        r#"{"version":1,"name":"换素材","stage":{"width":320,"height":568,"fps":{"num":30,"den":1}},"tracks":[
        {"id":"t1","kind":"video","main":true,"clips":[{"id":"a","start":0,"src_in":0,"src_out":1000000,"source":{"type":"image","path":"media/门头.png"}}]}]}"#,
    )
    .unwrap()
}

fn export(root: &Path) -> PathBuf {
    let collect = Extras { collect: true, ..Default::default() };
    let out = free_path(&root.join("out"), "换素材", Format::Premiere);
    std::fs::create_dir_all(root.join("out")).unwrap();
    export_with(Format::Premiere, &project(), &root.join("proj"), &out, None, &collect, &Reporter::silent()).unwrap();
    std::fs::remove_file(&out).unwrap();
    media_dir(&out).join("门头.png")
}

fn set_mtime(p: &Path, t: SystemTime) {
    std::fs::File::options().write(true).open(p).unwrap().set_modified(t).unwrap();
}

#[test]
fn changed_media_is_copied_again() {
    let root = scratch();
    let src = root.join("proj/media/门头.png");
    std::fs::write(&src, b"first version").unwrap();
    let copy = export(&root);
    assert_eq!(std::fs::read(&copy).unwrap(), b"first version");
    let first = std::fs::metadata(&copy).unwrap().modified().unwrap();

    std::thread::sleep(Duration::from_millis(20));
    let again = export(&root);
    assert_eq!(again, copy);
    assert_eq!(std::fs::metadata(&copy).unwrap().modified().unwrap(), first, "素材没变不再拷");

    std::fs::write(&src, b"second version, longer").unwrap();
    export(&root);
    assert_eq!(std::fs::read(&copy).unwrap(), b"second version, longer", "素材大小变了要重拷");

    std::fs::write(&src, b"third  version, longer").unwrap();
    set_mtime(&src, SystemTime::now() + Duration::from_secs(5));
    export(&root);
    assert_eq!(std::fs::read(&copy).unwrap(), b"third  version, longer", "大小一样、改动时间变了也要重拷");
    let _ = std::fs::remove_dir_all(&root);
}
