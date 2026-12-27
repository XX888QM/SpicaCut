use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use yunxin_models::*;

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % ((hi - lo + 1) as u64)) as i64
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| (self.next() >> 24) as u8).collect()
    }
}

fn sha(b: &[u8]) -> String {
    hex::encode(Sha256::digest(b))
}

fn spec(data: &[u8], archive: Archive) -> FileSpec {
    FileSpec { url: String::new(), mirrors: vec![], size: data.len() as u64, sha256: sha(data), archive, strip_prefix: false, dest: String::new(), include: vec![], exclude: vec![], optional: false, unpacked: vec![] }
}

fn catalog(version: &str, files: Vec<FileSpec>) -> Catalog {
    Catalog {
        schema: 1,
        mirrors: vec![],
        packs: vec![Pack {
            id: "p".into(),
            name: "测试包".into(),
            description: "测试".into(),
            kind: "model".into(),
            version: version.into(),
            features: vec!["f".into()],
            license: License { spdx: "MIT".into(), url: "x".into(), file: None },
            os: vec![],
            installed_size: 1,
            files,
        }],
    }
}

fn quiet() -> ProgressFn {
    Arc::new(|_| {})
}

fn opened(root: &Path, cat: Catalog) -> (Arc<Store>, Downloader) {
    let store = Arc::new(Store::open(root, cat).unwrap());
    (store.clone(), Downloader::new(store).with_free_space(|_| u64::MAX))
}

fn entries_of(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    v.sort();
    v
}

fn nothing_installed_or_left(root: &Path) {
    let pack_dir = root.join("packs").join("p");
    assert!(entries_of(&pack_dir).is_empty(), "不该有装好的残留：{:?}", entries_of(&pack_dir));
    assert!(entries_of(&root.join(".tmp")).is_empty(), "解压临时目录没清：{:?}", entries_of(&root.join(".tmp")));
}

fn files_under(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(base, &p, out);
            } else {
                out.insert(p.strip_prefix(base).unwrap().to_string_lossy().into_owned(), std::fs::read(&p).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

fn tar_bz2(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut tb = tar::Builder::new(Vec::new());
    for (p, d) in entries {
        let mut h = tar::Header::new_gnu();
        h.set_size(d.len() as u64);
        h.set_mode(0o644);
        h.set_cksum();
        tb.append_data(&mut h, p, *d).unwrap();
    }
    let mut enc = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::fast());
    enc.write_all(&tb.into_inner().unwrap()).unwrap();
    enc.finish().unwrap()
}

fn tar_bz2_raw(name: &[u8], kind: tar::EntryType, data: &[u8], link: Option<&str>) -> Vec<u8> {
    let mut tb = tar::Builder::new(Vec::new());
    let mut h = tar::Header::new_gnu();
    h.set_size(data.len() as u64);
    h.set_mode(0o644);
    h.set_entry_type(kind);
    h.as_old_mut().name[..name.len()].copy_from_slice(name);
    if let Some(l) = link {
        h.set_link_name(l).unwrap();
    }
    h.set_cksum();
    tb.append(&h, data).unwrap();
    let mut enc = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::fast());
    enc.write_all(&tb.into_inner().unwrap()).unwrap();
    enc.finish().unwrap()
}

fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(tempfile::tempfile().unwrap());
    for (p, d) in entries {
        z.start_file(*p, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(d).unwrap();
    }
    let mut f = z.finish().unwrap();
    std::io::Seek::seek(&mut f, std::io::SeekFrom::Start(0)).unwrap();
    let mut out = Vec::new();
    std::io::Read::read_to_end(&mut f, &mut out).unwrap();
    out
}

fn with_catalog(json_dest: &str, json_url: &str, id: &str, version: &str, sha_text: &str, archive: &str) -> String {
    serde_json::json!({
        "schema": 1,
        "packs": [{
            "id": id, "name": "n", "description": "d", "kind": "model", "version": version, "features": [],
            "license": {"spdx": "MIT", "url": "x"}, "installed_size": 1,
            "files": [{"url": json_url, "size": 1, "sha256": sha_text, "archive": archive, "dest": json_dest}]
        }]
    })
    .to_string()
}

fn expected_dest_ok(s: &str) -> bool {
    !(s.starts_with('/') || s.starts_with('\\') || s.contains(':') || s.split(['/', '\\']).any(|seg| seg == ".."))
}

#[test]
fn catalog_accepts_a_target_path_only_when_it_stays_inside_the_pack_folder() {
    let atoms = ["a", "..", ".", "/", "\\", ":", "", "b.bin", "C:"];
    let good_sha = "a".repeat(64);
    let mut count = 0;
    let mut stack: Vec<Vec<&str>> = vec![vec![]];
    while let Some(parts) = stack.pop() {
        let dest: String = parts.concat();
        let got = Catalog::from_json(&with_catalog(&dest, "https://x/y/z.bin", "p", "1", &good_sha, "tar_bz2"));
        assert_eq!(got.is_ok(), expected_dest_ok(&dest), "dest={dest:?} 收放结果不对：{:?}", got.err());
        count += 1;
        if parts.len() < 4 {
            for a in atoms {
                let mut next = parts.clone();
                next.push(a);
                stack.push(next);
            }
        }
    }
    assert!(count > 7000, "穷举的组合数 {count}");
}

#[test]
fn catalog_rejects_bad_ids_versions_hashes_and_unusable_plain_file_names() {
    let good_sha = "A1".repeat(32);
    let builtin = Catalog::builtin();
    assert!(!builtin.packs.is_empty());
    let cases = [("p", "1", true), ("", "1", false), ("a/b", "1", false), ("a\\b", "1", false), (".hidden", "1", false), ("p", "1/2", false), ("p", ".1", false), ("p", "a\\b", false), ("p", "", true)];
    for (id, version, ok) in cases.into_iter().chain(builtin.packs.iter().map(|pack| (pack.id.as_str(), "2023mar", true))) {
        let got = Catalog::from_json(&with_catalog("x.bin", "https://x/y.bin", id, version, &good_sha, "plain"));
        assert_eq!(got.is_ok(), ok, "id={id:?} version={version:?} -> {:?}", got.err());
    }
    for (sha_text, ok) in [(good_sha.clone(), true), ("a".repeat(63), false), ("a".repeat(65), false), (format!("{}g", "a".repeat(63)), false), (String::new(), false), (" ".repeat(64), false)] {
        let got = Catalog::from_json(&with_catalog("x.bin", "https://x/y.bin", "p", "1", &sha_text, "plain"));
        assert_eq!(got.is_ok(), ok, "sha={sha_text:?}");
    }
    for (url, ok) in [("https://x/y/model.onnx", true), ("https://x/y/", false), ("https://x/y/..", false), ("https://x/y/.", false), ("", true)] {
        let got = Catalog::from_json(&with_catalog("", url, "p", "1", &good_sha, "plain"));
        assert_eq!(got.is_ok(), ok, "原样文件没写 dest、网址 {url:?}");
    }
    let dup = serde_json::json!({"schema": 1, "packs": [
        {"id": "p", "name": "n", "description": "d", "kind": "model", "version": "1", "features": [], "license": {"spdx": "MIT", "url": "x"}, "installed_size": 1, "files": [{"url": "u", "size": 1, "sha256": good_sha, "archive": "plain", "dest": "a"}]},
        {"id": "p", "name": "n", "description": "d", "kind": "model", "version": "2", "features": [], "license": {"spdx": "MIT", "url": "x"}, "installed_size": 1, "files": [{"url": "u", "size": 1, "sha256": good_sha, "archive": "plain", "dest": "a"}]}
    ]});
    assert!(Catalog::from_json(&dup.to_string()).is_err(), "编号重复应报错");
    assert!(Catalog::from_json("{").is_err() && Catalog::from_json("").is_err());
}

#[tokio::test]
async fn offline_install_accepts_the_files_in_any_order_and_refuses_missing_extra_wrong_or_repeated_ones() {
    for seed in 1..=25u64 {
        let mut r = Rng::new(seed);
        let k = r.range(1, 4) as usize;
        let blobs: Vec<Vec<u8>> = (0..k).map(|i| {
            let n = r.range(1, 3000) as usize + i;
            r.bytes(n)
        }).collect();
        let specs: Vec<FileSpec> = blobs.iter().enumerate().map(|(i, b)| FileSpec { dest: format!("d{i}/f{i}.bin"), ..spec(b, Archive::Plain) }).collect();
        let tmp = tempfile::tempdir().unwrap();
        let src: Vec<PathBuf> = blobs.iter().enumerate().map(|(i, b)| {
            let p = tmp.path().join(format!("给的文件 {i}.dat"));
            std::fs::write(&p, b).unwrap();
            p
        }).collect();
        let root = tmp.path().join("root");
        let (store, dl) = opened(&root, catalog("1", specs.clone()));
        let c = tokio_util::sync::CancellationToken::new();
        let mut order: Vec<usize> = (0..k).collect();
        for i in (1..k).rev() {
            order.swap(i, (r.next() % (i as u64 + 1)) as usize);
        }
        let given = |idx: &[usize]| idx.iter().map(|&i| src[i].clone()).collect::<Vec<_>>();

        if k > 1 {
            let e = dl.install_from_file("p", &given(&order[1..]), quiet(), &c).await.unwrap_err();
            assert!(matches!(e, Error::Catalog(_)), "seed {seed}: 少给一个文件应报缺文件，得 {e:?}");
            assert_eq!(store.status("p").unwrap(), PackStatus::Missing, "seed {seed}");
            nothing_installed_or_left(&root);
        }
        let mut dup = given(&order);
        dup.push(src[order[0]].clone());
        assert!(matches!(dl.install_from_file("p", &dup, quiet(), &c).await.unwrap_err(), Error::UnexpectedFile { .. }), "seed {seed}: 同一个文件给两遍应报多给");
        nothing_installed_or_left(&root);
        let stranger = tmp.path().join("stranger.dat");
        std::fs::write(&stranger, r.bytes(77)).unwrap();
        let mut extra = given(&order);
        extra.push(stranger);
        assert!(matches!(dl.install_from_file("p", &extra, quiet(), &c).await.unwrap_err(), Error::UnexpectedFile { .. }), "seed {seed}: 多给不认识的文件应报错");
        nothing_installed_or_left(&root);
        let flipped = tmp.path().join("flipped.dat");
        let mut bad = blobs[order[0]].clone();
        let at = r.range(0, bad.len() as i64 - 1) as usize;
        bad[at] ^= 0x55;
        std::fs::write(&flipped, &bad).unwrap();
        let mut wrong = given(&order);
        wrong[0] = flipped;
        assert!(dl.install_from_file("p", &wrong, quiet(), &c).await.is_err(), "seed {seed}: 内容被改了一个字节也该被拒");
        nothing_installed_or_left(&root);
        assert_eq!(store.status("p").unwrap(), PackStatus::Missing);

        let dir = dl.install_from_file("p", &given(&order), quiet(), &c).await.unwrap();
        assert_eq!(store.status("p").unwrap(), PackStatus::Installed { version: "1".into() }, "seed {seed}");
        let mut want: BTreeMap<String, Vec<u8>> = blobs.iter().enumerate().map(|(i, b)| (format!("d{i}/f{i}.bin"), b.clone())).collect();
        let mut got = files_under(&dir);
        let marker = got.remove(".installed.json").expect("装好的标记");
        assert!(!marker.is_empty());
        assert_eq!(got, std::mem::take(&mut want), "seed {seed}: 装出来的文件跟给的不一致");
        for (i, b) in blobs.iter().enumerate() {
            assert_eq!(&std::fs::read(&src[i]).unwrap(), b, "seed {seed}: 给的原文件被动了");
        }
        assert_eq!(entries_of(&root.join("packs").join("p")), vec!["1".to_string()], "seed {seed}: 只该有一个版本目录");
        assert_eq!(dl.install_from_file("p", &[], quiet(), &c).await.unwrap(), dir, "seed {seed}: 已装好最新版再装应直接返回");
    }
}

#[tokio::test]
async fn archives_unpack_to_exactly_the_files_the_strip_include_exclude_rules_select() {
    let pool: &[(&str, usize)] = &[("top/model.bin", 1), ("top/sub/b.txt", 2), ("top/sub/deep/c.txt", 3), ("top/test_wavs/a.wav", 4), ("top/m/n/o.onnx", 5), ("top/m/x.cfg", 6), ("top/subx/z.txt", 7), ("other/z.txt", 8), ("lonely.txt", 9)];
    let (mut tar_cases, mut zip_cases) = (0, 0);
    for seed in 1..=24u64 {
        let mut r = Rng::new(seed);
        let chosen: Vec<(&str, Vec<u8>)> = pool.iter().filter(|_| r.chance(75)).map(|(p, n)| (*p, vec![*n as u8; 20 + *n * 7])).collect();
        if chosen.is_empty() {
            continue;
        }
        let is_tar = seed % 2 == 0;
        let strip = r.chance(70);
        let include: Vec<String> = ["sub", "m", "m/n", "model.bin"].iter().filter(|_| r.chance(30)).map(|s| s.to_string()).collect();
        let exclude: Vec<String> = ["test_wavs", "sub/deep"].iter().filter(|_| r.chance(40)).map(|s| s.to_string()).collect();
        let dest = if r.chance(50) { String::new() } else { "inner/dir".to_string() };
        let refs: Vec<(&str, &[u8])> = chosen.iter().map(|(p, d)| (*p, d.as_slice())).collect();
        let bytes = if is_tar { tar_bz2(&refs) } else { zip_of(&refs) };
        let archive = if is_tar { Archive::TarBz2 } else { Archive::Zip };
        let mut f = FileSpec { strip_prefix: strip, include: include.clone(), exclude: exclude.clone(), dest: dest.clone(), ..spec(&bytes, archive) };
        f.url = "https://example.invalid/pack".into();

        let mut want: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for (p, d) in &chosen {
            let mut parts: Vec<&str> = p.split('/').collect();
            if strip {
                parts.remove(0);
            }
            if parts.is_empty() {
                continue;
            }
            let rel = PathBuf::from(parts.join("/"));
            if !include.is_empty() && !include.iter().any(|i| rel.starts_with(i)) {
                continue;
            }
            if exclude.iter().any(|e| rel.starts_with(e)) {
                continue;
            }
            want.insert(Path::new(&dest).join(&rel).to_string_lossy().into_owned(), d.clone());
        }
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("archive.bin");
        std::fs::write(&file, &bytes).unwrap();
        let (_, dl) = opened(&tmp.path().join("root"), catalog("1", vec![f]));
        let dir = dl.install_from_file("p", &[file], quiet(), &tokio_util::sync::CancellationToken::new()).await.unwrap();
        let mut got = files_under(&dir);
        got.remove(".installed.json");
        assert_eq!(got, want, "seed {seed}: {} strip={strip} include={include:?} exclude={exclude:?} dest={dest:?} 条目={:?}", if is_tar { "tar.bz2" } else { "zip" }, chosen.iter().map(|c| c.0).collect::<Vec<_>>());
        if is_tar { tar_cases += 1 } else { zip_cases += 1 }
    }
    assert!(tar_cases >= 8 && zip_cases >= 8, "tar {tar_cases} zip {zip_cases}");
}

#[tokio::test]
async fn hostile_archives_are_refused_and_nothing_is_written_outside_or_left_behind() {
    let ok: &[u8] = b"fine";
    let mut cases: Vec<(String, Archive, Vec<u8>)> = vec![];
    for name in ["../evil.txt", "top/../../evil.txt", "top/sub/../../../evil.txt", "/abs/evil.txt", "./../evil.txt"] {
        cases.push((format!("tar {name}"), Archive::TarBz2, tar_bz2_raw(name.as_bytes(), tar::EntryType::Regular, ok, None)));
    }
    cases.push(("tar 符号链接".into(), Archive::TarBz2, tar_bz2_raw(b"top/link", tar::EntryType::Symlink, b"", Some("/etc"))));
    cases.push(("tar 硬链接".into(), Archive::TarBz2, tar_bz2_raw(b"top/hard", tar::EntryType::Link, b"", Some("top/other"))));
    for name in ["../evil.txt", "top/../../evil.txt", "/abs/evil.txt"] {
        cases.push((format!("zip {name}"), Archive::Zip, zip_of(&[("top/fine.txt", ok), (name, ok)])));
    }
    for (name, archive, bytes) in cases {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().join("base");
        std::fs::create_dir_all(&base).unwrap();
        let file = tmp.path().join("pack.bin");
        std::fs::write(&file, &bytes).unwrap();
        let root = base.join("root");
        let f = FileSpec { strip_prefix: true, ..spec(&bytes, archive) };
        let (store, dl) = opened(&root, catalog("1", vec![f]));
        let e = dl.install_from_file("p", &[file], quiet(), &tokio_util::sync::CancellationToken::new()).await;
        assert!(e.is_err(), "{name}：危险的压缩包没被拒绝");
        assert_eq!(store.status("p").unwrap(), PackStatus::Missing, "{name}");
        nothing_installed_or_left(&root);
        assert_eq!(entries_of(&base), vec!["root".to_string()], "{name}：压缩包外面多出了文件 {:?}", entries_of(&base));
        assert!(!tmp.path().join("evil.txt").exists() && !Path::new("/abs/evil.txt").exists(), "{name}：写到了包目录外面");
    }
}

#[tokio::test]
async fn path_of_never_leaves_the_pack_folder_and_a_newer_catalog_keeps_the_old_version_usable_until_upgraded() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("root");
    let (v1, v2) = (vec![1u8; 100], vec![2u8; 200]);
    let mk = |data: &[u8], ver: &str| catalog(ver, vec![FileSpec { dest: "m/model.bin".into(), ..spec(data, Archive::Plain) }]);
    let (store, dl) = opened(&root, mk(&v1, "1"));
    let c = tokio_util::sync::CancellationToken::new();
    let f1 = tmp.path().join("v1.bin");
    std::fs::write(&f1, &v1).unwrap();
    let dir = dl.install_from_file("p", &[f1], quiet(), &c).await.unwrap();
    let atoms = ["m", "model.bin", "..", ".", "/", "", "x", "m/model.bin", "../1/m/model.bin"];
    let mut stack: Vec<Vec<&str>> = vec![vec![]];
    let canon_dir = dir.canonicalize().unwrap();
    while let Some(parts) = stack.pop() {
        let rel = parts.join("/");
        let got = store.path_of("p", &rel);
        if let Ok(p) = &got {
            assert!(p.canonicalize().unwrap().starts_with(&canon_dir), "{rel:?} 跳出了包目录：{p:?}");
            assert!(!rel.split('/').any(|s| s == ".."), "{rel:?} 带 .. 却放行了");
        }
        if rel.split('/').any(|s| s == "..") || rel.starts_with('/') {
            assert!(got.is_err(), "{rel:?} 应当被拒");
        }
        if parts.len() < 4 {
            for a in atoms {
                let mut n = parts.clone();
                n.push(a);
                stack.push(n);
            }
        }
    }
    assert!(store.path_of("p", "m/model.bin").is_ok());
    assert!(store.path_of("nope", "m/model.bin").is_err());

    let store2 = Arc::new(Store::open(&root, mk(&v2, "2")).unwrap());
    assert_eq!(store2.status("p").unwrap(), PackStatus::Outdated { installed: "1".into(), latest: "2".into() });
    assert_eq!(std::fs::read(store2.path_of("p", "m/model.bin").unwrap()).unwrap(), v1, "旧版本在升级前应仍可用");
    assert_eq!(store2.missing_for_feature("f"), vec!["p".to_string()], "旧版算还缺");
    let dl2 = Downloader::new(store2.clone()).with_free_space(|_| u64::MAX);
    let f2 = tmp.path().join("v2.bin");
    std::fs::write(&f2, &v2).unwrap();
    dl2.install_from_file("p", &[f2], quiet(), &c).await.unwrap();
    assert_eq!(store2.status("p").unwrap(), PackStatus::Installed { version: "2".into() });
    assert_eq!(entries_of(&root.join("packs").join("p")), vec!["2".to_string()], "升级后旧版本目录没清掉");
    assert_eq!(std::fs::read(store2.path_of("p", "m/model.bin").unwrap()).unwrap(), v2);
    assert!(store2.missing_for_feature("f").is_empty());
    store2.remove("p").unwrap();
    assert_eq!(store2.status("p").unwrap(), PackStatus::Missing);
    assert!(entries_of(&root.join("packs")).is_empty() && entries_of(&root.join(".tmp")).is_empty() && entries_of(&root.join(".downloads")).is_empty(), "删除后留下了残余");
    store2.remove("p").unwrap();
}
