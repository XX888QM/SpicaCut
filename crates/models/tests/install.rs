
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use yunxin_models::*;

#[derive(Default)]
struct Route {
    data: Vec<u8>,
    cut_first_at: Option<usize>,
    slow_ms: u64,
    status: Option<u16>,
}
struct Server {
    base: String,
    hits: Arc<AtomicUsize>,
    ranges: Arc<Mutex<Vec<Option<u64>>>>,
}
async fn serve(routes: HashMap<&'static str, Route>) -> Server {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let hits = Arc::new(AtomicUsize::new(0));
    let ranges = Arc::new(Mutex::new(vec![]));
    let routes: Arc<HashMap<String, (Route, AtomicUsize)>> = Arc::new(routes.into_iter().map(|(k, v)| (k.to_string(), (v, AtomicUsize::new(0)))).collect());
    let (h, r) = (hits.clone(), ranges.clone());
    tokio::spawn(async move {
        loop {
            let (mut s, _) = l.accept().await.unwrap();
            let (routes, h, r) = (routes.clone(), h.clone(), r.clone());
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let n = s.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                let Some((route, count)) = routes.get(&path) else {
                    let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
                    return;
                };
                h.fetch_add(1, Ordering::SeqCst);
                let first = count.fetch_add(1, Ordering::SeqCst) == 0;
                if let Some(code) = route.status {
                    let _ = s.write_all(format!("HTTP/1.1 {code} X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).await;
                    return;
                }
                let start = req
                    .lines()
                    .find_map(|l| l.to_ascii_lowercase().strip_prefix("range: bytes=").map(|v| v.trim_end_matches('-').parse::<u64>().unwrap()));
                r.lock().unwrap().push(start);
                let body = &route.data[start.unwrap_or(0) as usize..];
                let head = match start {
                    Some(a) => format!("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {a}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", route.data.len() - 1, route.data.len(), body.len()),
                    None => format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()),
                };
                let _ = s.write_all(head.as_bytes()).await;
                let limit = if first { route.cut_first_at.map_or(body.len(), |c| c.saturating_sub(start.unwrap_or(0) as usize)) } else { body.len() };
                for c in body[..limit].chunks(16384) {
                    if s.write_all(c).await.is_err() {
                        return;
                    }
                    if route.slow_ms > 0 {
                        tokio::time::sleep(Duration::from_millis(route.slow_ms)).await;
                    }
                }
                let _ = s.shutdown().await;
            });
        }
    });
    Server { base, hits, ranges }
}

fn noise(n: usize, seed: u64) -> Vec<u8> {
    let mut x = seed | 1;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect()
}
fn sha(b: &[u8]) -> String {
    hex::encode(Sha256::digest(b))
}
fn make_tar_bz2(model: &[u8]) -> Vec<u8> {
    let mut tb = tar::Builder::new(Vec::new());
    for (p, d) in [("top/model.bin", model), ("top/test_wavs/a.wav", b"skip me"), ("top/sub/b.txt", b"hello")] {
        let mut h = tar::Header::new_gnu();
        h.set_size(d.len() as u64);
        h.set_mode(0o644);
        h.set_cksum();
        tb.append_data(&mut h, p, d).unwrap();
    }
    let mut enc = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::fast());
    enc.write_all(&tb.into_inner().unwrap()).unwrap();
    enc.finish().unwrap()
}
fn make_zip() -> Vec<u8> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let o = zip::write::SimpleFileOptions::default();
    z.start_file("dir/f.ttf", o).unwrap();
    z.write_all(b"font").unwrap();
    z.start_file("dir/f.otf", o).unwrap();
    z.write_all(b"other").unwrap();
    z.finish().unwrap().into_inner()
}

fn spec(url: String, data: &[u8], archive: Archive) -> FileSpec {
    FileSpec { url, mirrors: vec![], size: data.len() as u64, sha256: sha(data), archive, strip_prefix: archive != Archive::Plain, dest: String::new(), include: vec![], exclude: vec![], optional: false, unpacked: vec![] }
}
fn catalog(version: &str, files: Vec<FileSpec>, installed_size: u64) -> Catalog {
    Catalog {
        schema: 1,
        mirrors: vec![],
        packs: vec![Pack {
            id: "t".into(),
            name: "测试包".into(),
            description: "测试".into(),
            kind: "model".into(),
            version: version.into(),
            features: vec!["f".into()],
            license: License { spdx: "MIT".into(), url: "x".into(), file: None },
            os: vec![],
            installed_size,
            files,
        }],
    }
}
fn quiet() -> ProgressFn {
    Arc::new(|_| {})
}
fn fast_opts() -> Options {
    Options { retries: 3, backoff: Duration::from_millis(10), stall_timeout: Duration::from_secs(5) }
}
fn new_dl(dir: &std::path::Path, cat: Catalog) -> (Arc<Store>, Downloader) {
    let store = Arc::new(Store::open(dir, cat).unwrap());
    (store.clone(), Downloader::with_options(store, fast_opts()))
}
fn no_leftovers(dir: &std::path::Path) {
    let packs: Vec<_> = std::fs::read_dir(dir.join("packs")).unwrap().flatten().collect();
    assert!(packs.is_empty(), "不该有装好的残留：{packs:?}");
}

#[tokio::test]
async fn install_tar_zip_plain_and_status() {
    let model = noise(300_000, 1);
    let tar = make_tar_bz2(&model);
    let zip = make_zip();
    let plain = b"plain-content".to_vec();
    let s = serve(HashMap::from([
        ("/a.tar.bz2", Route { data: tar.clone(), ..Default::default() }),
        ("/b.zip", Route { data: zip.clone(), ..Default::default() }),
        ("/c.txt", Route { data: plain.clone(), ..Default::default() }),
    ]))
    .await;
    let mut a = spec(format!("{}/a.tar.bz2", s.base), &tar, Archive::TarBz2);
    a.exclude = vec!["test_wavs".into()];
    a.dest = "m".into();
    let mut b = spec(format!("{}/b.zip", s.base), &zip, Archive::Zip);
    b.include = vec!["f.ttf".into()];
    b.dest = "z".into();
    let mut c = spec(format!("{}/c.txt", s.base), &plain, Archive::Plain);
    c.dest = "docs/c.txt".into();
    let tmp = tempfile::tempdir().unwrap();
    let (store, dl) = new_dl(tmp.path(), catalog("1", vec![a, b, c], 400_000));
    assert_eq!(store.status("t").unwrap(), PackStatus::Missing);
    assert!(store.path_of("t", "m/model.bin").is_err());

    let events = Arc::new(Mutex::new(vec![]));
    let ev = events.clone();
    let dir = dl.install("t", Arc::new(move |p| ev.lock().unwrap().push(p.clone())), &CancellationToken::new()).await.unwrap();
    assert_eq!(std::fs::read(dir.join("m/model.bin")).unwrap(), model);
    assert_eq!(std::fs::read(dir.join("m/sub/b.txt")).unwrap(), b"hello");
    assert!(!dir.join("m/test_wavs").exists());
    assert_eq!(std::fs::read(dir.join("z/f.ttf")).unwrap(), b"font");
    assert!(!dir.join("z/f.otf").exists());
    assert_eq!(std::fs::read(store.path_of("t", "docs/c.txt").unwrap()).unwrap(), plain);
    assert!(store.path_of("t", "../x").is_err());
    assert_eq!(store.status("t").unwrap(), PackStatus::Installed { version: "1".into() });
    assert!(store.total_size() > 300_000);
    let ev = events.lock().unwrap().clone();
    assert!(ev.windows(2).all(|w| w[0].downloaded <= w[1].downloaded));
    let last = ev.last().unwrap();
    assert_eq!((last.phase, last.downloaded, last.total), (Phase::Done, last.total, (tar.len() + zip.len() + plain.len()) as u64));
    assert!(ev.iter().any(|e| e.phase == Phase::Extracting));
    assert!(!tmp.path().join(".downloads/t-1").exists() && !tmp.path().join(".tmp/t-1").exists());
    let before = s.hits.load(Ordering::SeqCst);
    dl.install("t", quiet(), &CancellationToken::new()).await.unwrap();
    assert_eq!(s.hits.load(Ordering::SeqCst), before);
    store.remove("t").unwrap();
    assert_eq!(store.status("t").unwrap(), PackStatus::Missing);
    assert_eq!(store.total_size(), 0);
}

#[tokio::test]
async fn interrupted_then_resumed_within_one_call() {
    let data = noise(2_000_000, 7);
    let s = serve(HashMap::from([("/f", Route { data: data.clone(), cut_first_at: Some(700_000), ..Default::default() })])).await;
    let tmp = tempfile::tempdir().unwrap();
    let (store, dl) = new_dl(tmp.path(), catalog("1", vec![{ let mut f = spec(format!("{}/f", s.base), &data, Archive::Plain); f.dest = "f.bin".into(); f }], 2_000_000));
    dl.install("t", quiet(), &CancellationToken::new()).await.unwrap();
    assert_eq!(std::fs::read(store.path_of("t", "f.bin").unwrap()).unwrap(), data);
    let r = s.ranges.lock().unwrap().clone();
    assert_eq!(r.len(), 2);
    assert_eq!(r[0], None);
    assert!(r[1].unwrap() > 0, "第二次应带 Range 从断点接着下：{r:?}");
}

#[tokio::test]
async fn interrupted_then_resumed_in_next_call() {
    let data = noise(2_000_000, 8);
    let s = serve(HashMap::from([("/f", Route { data: data.clone(), cut_first_at: Some(900_000), ..Default::default() })])).await;
    let tmp = tempfile::tempdir().unwrap();
    let cat = catalog("1", vec![{ let mut f = spec(format!("{}/f", s.base), &data, Archive::Plain); f.dest = "f.bin".into(); f }], 2_000_000);
    let store = Arc::new(Store::open(tmp.path(), cat).unwrap());
    let dl = Downloader::with_options(store.clone(), Options { retries: 0, ..fast_opts() });
    assert!(matches!(dl.install("t", quiet(), &CancellationToken::new()).await, Err(Error::Http(_))));
    assert_eq!(store.status("t").unwrap(), PackStatus::Missing);
    no_leftovers(tmp.path());
    let part = std::fs::metadata(tmp.path().join(".downloads/t-1/0.part")).unwrap().len();
    assert!(part > 0 && part < data.len() as u64);
    dl.install("t", quiet(), &CancellationToken::new()).await.unwrap();
    assert_eq!(s.ranges.lock().unwrap().last().unwrap(), &Some(part));
    assert_eq!(std::fs::read(store.path_of("t", "f.bin").unwrap()).unwrap(), data);
}

#[tokio::test]
async fn bad_checksum_leaves_nothing() {
    let data = noise(100_000, 3);
    let s = serve(HashMap::from([("/f", Route { data: data.clone(), ..Default::default() })])).await;
    let mut f = spec(format!("{}/f", s.base), &data, Archive::Plain);
    f.sha256 = sha("别的东西".as_bytes());
    let tmp = tempfile::tempdir().unwrap();
    let (store, dl) = new_dl(tmp.path(), catalog("1", vec![f], 100_000));
    let e = dl.install("t", quiet(), &CancellationToken::new()).await.unwrap_err();
    assert!(matches!(e, Error::ChecksumMismatch { .. }), "{e:?}");
    assert_eq!(store.status("t").unwrap(), PackStatus::Missing);
    no_leftovers(tmp.path());
    assert!(!tmp.path().join(".downloads/t-1/0.part").exists());
}

#[tokio::test]
async fn disk_full_refuses_before_download() {
    let data = noise(100_000, 4);
    let s = serve(HashMap::from([("/f", Route { data: data.clone(), ..Default::default() })])).await;
    let tmp = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(tmp.path(), catalog("1", vec![spec(format!("{}/f", s.base), &data, Archive::Plain)], 100_000)).unwrap());
    let dl = Downloader::with_options(store.clone(), fast_opts()).with_free_space(|_| 50_000);
    let e = dl.install("t", quiet(), &CancellationToken::new()).await.unwrap_err();
    assert!(matches!(e, Error::InsufficientSpace { need: 200_000, free: 50_000 }), "{e:?}");
    assert_eq!(s.hits.load(Ordering::SeqCst), 0);
    assert_eq!(store.status("t").unwrap(), PackStatus::Missing);
    no_leftovers(tmp.path());
}

#[tokio::test]
async fn mirror_fallback() {
    let data = noise(200_000, 5);
    let bad = noise(200_000, 6);
    let s = serve(HashMap::from([
        ("/dead", Route { status: Some(503), ..Default::default() }),
        ("/bad", Route { data: bad, ..Default::default() }),
        ("/good", Route { data: data.clone(), ..Default::default() }),
        ("/rule/good2", Route { data: data.clone(), ..Default::default() }),
    ]))
    .await;
    let mut f = spec(format!("{}/dead", s.base), &data, Archive::Plain);
    f.mirrors = vec![format!("{}/bad", s.base), format!("{}/good", s.base)];
    f.dest = "f".into();
    let tmp = tempfile::tempdir().unwrap();
    let (store, dl) = new_dl(tmp.path(), catalog("1", vec![f], 200_000));
    dl.install("t", quiet(), &CancellationToken::new()).await.unwrap();
    assert_eq!(std::fs::read(store.path_of("t", "f").unwrap()).unwrap(), data);

    let mut f = spec("http://127.0.0.1:1/good2".to_string(), &data, Archive::Plain);
    f.dest = "f".into();
    let mut cat = catalog("1", vec![f], 200_000);
    cat.mirrors = vec![MirrorRule { from: "http://127.0.0.1:1/".into(), to: format!("{}/rule/", s.base) }];
    let tmp2 = tempfile::tempdir().unwrap();
    let (store2, dl2) = new_dl(tmp2.path(), cat);
    dl2.install("t", quiet(), &CancellationToken::new()).await.unwrap();
    assert!(store2.path_of("t", "f").is_ok());
}

#[tokio::test]
async fn concurrent_same_pack_downloads_once() {
    let data = noise(500_000, 9);
    let s = serve(HashMap::from([("/f", Route { data: data.clone(), slow_ms: 2, ..Default::default() })])).await;
    let tmp = tempfile::tempdir().unwrap();
    let (store, dl) = new_dl(tmp.path(), catalog("1", vec![{ let mut f = spec(format!("{}/f", s.base), &data, Archive::Plain); f.dest = "f".into(); f }], 500_000));
    let dl = Arc::new(dl);
    let tasks: Vec<_> = (0..5)
        .map(|_| {
            let dl = dl.clone();
            tokio::spawn(async move { dl.install("t", Arc::new(|_| {}), &CancellationToken::new()).await })
        })
        .collect();
    for t in tasks {
        t.await.unwrap().unwrap();
    }
    assert_eq!(s.hits.load(Ordering::SeqCst), 1);
    assert!(store.path_of("t", "f").is_ok());
}

#[tokio::test]
async fn cancel_keeps_partial_and_resumes() {
    let data = noise(1_500_000, 10);
    let s = serve(HashMap::from([("/f", Route { data: data.clone(), slow_ms: 5, ..Default::default() })])).await;
    let tmp = tempfile::tempdir().unwrap();
    let (store, dl) = new_dl(tmp.path(), catalog("1", vec![{ let mut f = spec(format!("{}/f", s.base), &data, Archive::Plain); f.dest = "f".into(); f }], 1_500_000));
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    let res = dl
        .install("t", Arc::new(move |p| if p.downloaded > 200_000 { c2.cancel() }), &cancel)
        .await;
    assert!(matches!(res, Err(Error::Cancelled)), "{res:?}");
    assert_eq!(store.status("t").unwrap(), PackStatus::Missing);
    no_leftovers(tmp.path());
    let part = std::fs::metadata(tmp.path().join(".downloads/t-1/0.part")).unwrap().len();
    assert!(part > 0 && part < data.len() as u64);
    dl.install("t", quiet(), &CancellationToken::new()).await.unwrap();
    assert!(s.ranges.lock().unwrap().last().unwrap().is_some());
    assert_eq!(std::fs::read(store.path_of("t", "f").unwrap()).unwrap(), data);
}

#[tokio::test]
async fn outdated_then_upgrade_and_corrupt_archive() {
    let d1 = noise(50_000, 11);
    let d2 = noise(60_000, 12);
    let junk = noise(5_000, 13);
    let s = serve(HashMap::from([
        ("/1", Route { data: d1.clone(), ..Default::default() }),
        ("/2", Route { data: d2.clone(), ..Default::default() }),
        ("/junk", Route { data: junk.clone(), ..Default::default() }),
    ]))
    .await;
    let tmp = tempfile::tempdir().unwrap();
    let mk = |v: &str, p: &str, d: &[u8]| catalog(v, vec![{ let mut f = spec(format!("{}/{p}", s.base), d, Archive::Plain); f.dest = "f".into(); f }], d.len() as u64);
    let (store, dl) = new_dl(tmp.path(), mk("1", "1", &d1));
    dl.install("t", quiet(), &CancellationToken::new()).await.unwrap();
    drop((store, dl));
    let (store, dl) = new_dl(tmp.path(), mk("2", "2", &d2));
    assert_eq!(store.status("t").unwrap(), PackStatus::Outdated { installed: "1".into(), latest: "2".into() });
    assert_eq!(std::fs::read(store.path_of("t", "f").unwrap()).unwrap(), d1);
    dl.install("t", quiet(), &CancellationToken::new()).await.unwrap();
    assert_eq!(store.status("t").unwrap(), PackStatus::Installed { version: "2".into() });
    assert_eq!(std::fs::read(store.path_of("t", "f").unwrap()).unwrap(), d2);
    assert!(!tmp.path().join("packs/t/1").exists());
    assert_eq!(store.missing_for_feature("f"), Vec::<String>::new());

    let tmp2 = tempfile::tempdir().unwrap();
    let (store2, dl2) = new_dl(tmp2.path(), catalog("1", vec![spec(format!("{}/junk", s.base), &junk, Archive::TarBz2)], 5_000));
    assert!(matches!(dl2.install("t", quiet(), &CancellationToken::new()).await, Err(Error::Extract(_))));
    assert_eq!(store2.status("t").unwrap(), PackStatus::Missing);
    no_leftovers(tmp2.path());
    assert!(!tmp2.path().join(".tmp/t-1").exists());
    assert_eq!(store2.missing_for_feature("f"), vec!["t".to_string()]);
}

#[test]
fn builtin_catalog_is_sane() {
    let c = Catalog::builtin();
    let local = c.get("asr-local").unwrap();
    assert_eq!(local.files.len(), 1);
    assert!(local.files[0].offline_only() && local.files[0].mirrors.is_empty());
    assert_eq!(local.files[0].size, 878702423);
    assert_eq!(local.files[0].sha256, "393f8a14e2f5fb96746aaab342997a40641001fbd5bf9592a080a8329178ee96");
    for id in ["asr-runtime-macos", "asr-aligner-zh", "asr-vad", "vocal-split-spleeter", "face-yunet", "fonts-cn-1"] {
        let p = c.get(id).unwrap();
        assert!(p.files.iter().all(|f| f.size > 0 && (f.url.starts_with("https://") || f.optional)), "{id}");
        assert!(!p.name.is_empty() && !p.description.is_empty() && p.installed_size > 0);
    }
    let fonts = c.get("fonts-cn-1").unwrap();
    for name in ["SmileySans-Oblique.ttf", "ZCOOLKuaiLe-Regular.ttf"] {
        assert!(fonts.files.iter().any(|f| f.dest == name), "{name}");
    }
    let unpacked: u64 = fonts.files.iter().map(|f| if f.archive == Archive::Plain { f.size } else { f.unpacked.iter().map(|u| u.size).sum() }).sum();
    assert_eq!(fonts.installed_size, unpacked);
    assert_eq!(c.get("vocal-split-spleeter").unwrap().files[0].sha256, "d54561979bd2e08a51e7dbd99ac36bb47564e089eefd403636dbca93e811bba2");
    assert_eq!(c.packs_for_feature("asr").len(), 4);
}

#[tokio::test]
#[ignore]
async fn real_archives_extract_per_catalog() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let files = [
        ("asr-runtime-macos", "语音识别/下载/sherpa-onnx-v2.0.4-osx-universal2-shared-no-tts.tar.bz2", "bin/sherpa-onnx-offline"),
        ("asr-aligner-zh", "语音识别/下载/zh-aishell3-pinyin.tar.bz2", "final.alimdl"),
        ("vocal-split-spleeter", "人声分离下载/spleeter.tar.bz2", "vocals.fp16.onnx"),
    ];
    let mut cat = Catalog::builtin();
    let mut routes = HashMap::new();
    let names: Vec<&'static str> = vec!["/0", "/1", "/2"];
    for ((id, rel, _), name) in files.iter().zip(&names) {
        routes.insert(*name, Route { data: std::fs::read(base.join(rel)).unwrap(), ..Default::default() });
        let p = cat.packs.iter_mut().find(|p| p.id == *id).unwrap();
        p.files[0].url = format!("PLACEHOLDER{name}");
    }
    let s = serve(routes).await;
    for p in &mut cat.packs {
        for f in &mut p.files {
            if let Some(n) = f.url.strip_prefix("PLACEHOLDER") {
                f.url = format!("{}{n}", s.base);
            }
        }
    }
    let tmp = tempfile::tempdir().unwrap();
    let (store, dl) = new_dl(tmp.path(), cat);
    for (id, _, probe) in files {
        dl.install(id, quiet(), &CancellationToken::new()).await.unwrap();
        let p = store.path_of(id, probe).unwrap();
        println!("{id}: {}", p.display());
    }
    assert!(store.path_of("asr-aligner-zh", "zh.wav").is_err());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert!(std::fs::metadata(store.path_of("asr-runtime-macos", "bin/sherpa-onnx-offline").unwrap()).unwrap().permissions().mode() & 0o111 != 0);
    }
    assert!(store.path_of("asr-runtime-macos", "include").is_err());
}

#[tokio::test]
async fn os_filter_and_cross_process_lock() {
    let data = noise(10_000, 14);
    let s = serve(HashMap::from([("/f", Route { data: data.clone(), ..Default::default() })])).await;
    let mut cat = catalog("1", vec![{ let mut f = spec(format!("{}/f", s.base), &data, Archive::Plain); f.dest = "f".into(); f }], 10_000);
    cat.packs[0].os = vec!["no-such-os".into()];
    let tmp = tempfile::tempdir().unwrap();
    let (_, dl) = new_dl(tmp.path(), cat.clone());
    assert!(matches!(dl.install("t", quiet(), &CancellationToken::new()).await, Err(Error::Catalog(_))));
    assert!(cat.packs_for_feature("f").is_empty());
    cat.packs[0].os = vec![];
    let (_, dl) = new_dl(tmp.path(), cat);
    std::fs::create_dir_all(tmp.path().join(".locks")).unwrap();
    let held = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(tmp.path().join(".locks/t.lock")).unwrap();
    held.lock().unwrap();
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    tokio::spawn(async move { tokio::time::sleep(Duration::from_millis(300)).await; c2.cancel() });
    assert!(matches!(dl.install("t", quiet(), &cancel).await, Err(Error::Cancelled)));
    assert_eq!(s.hits.load(Ordering::SeqCst), 0);
    drop(held);
    dl.install("t", quiet(), &CancellationToken::new()).await.unwrap();
}

#[tokio::test]
async fn install_from_local_files() {
    let model = noise(100_000, 15);
    let tar = make_tar_bz2(&model);
    let plain = b"plain-content".to_vec();
    let mut a = spec("http://unused.invalid/a".into(), &tar, Archive::TarBz2);
    a.dest = "m".into();
    let mut b = spec("http://unused.invalid/b".into(), &plain, Archive::Plain);
    b.dest = "b.txt".into();
    let src = tempfile::tempdir().unwrap();
    let (pa, pb, pbad) = (src.path().join("x1"), src.path().join("x2"), src.path().join("x3"));
    std::fs::write(&pa, &tar).unwrap();
    std::fs::write(&pb, &plain).unwrap();
    std::fs::write(&pbad, noise(10, 1)).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let (store, dl) = new_dl(tmp.path(), catalog("1", vec![a, b], 200_000));
    let c = CancellationToken::new();
    assert!(matches!(dl.install_from_file("t", &[pbad, pa.clone()], quiet(), &c).await, Err(Error::UnexpectedFile { .. })));
    assert!(matches!(dl.install_from_file("t", std::slice::from_ref(&pa), quiet(), &c).await, Err(Error::Catalog(_))));
    no_leftovers(tmp.path());
    dl.install_from_file("t", &[pb.clone(), pa.clone()], quiet(), &c).await.unwrap();
    assert_eq!(std::fs::read(store.path_of("t", "m/model.bin").unwrap()).unwrap(), model);
    assert_eq!(std::fs::read(store.path_of("t", "b.txt").unwrap()).unwrap(), plain);
    assert!(pa.exists() && pb.exists());
    assert_eq!(store.status("t").unwrap(), PackStatus::Installed { version: "1".into() });
}

#[tokio::test]
async fn optional_file_without_url() {
    let data = noise(300_000, 16);
    let extra = b"optional-font".to_vec();
    let s = serve(HashMap::from([("/f", Route { data: data.clone(), cut_first_at: Some(100_000), ..Default::default() })])).await;
    let mut o = spec(String::new(), &extra, Archive::Plain);
    o.optional = true;
    o.dest = "opt.ttf".into();
    let mut f = spec(format!("{}/f", s.base), &data, Archive::Plain);
    f.dest = "f.bin".into();
    let tmp = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(tmp.path(), catalog("1", vec![o, f], 300_000)).unwrap());
    assert_eq!(store.list()[0].download_size, data.len() as u64);
    let dl = Downloader::with_options(store.clone(), Options { retries: 0, ..fast_opts() });
    assert!(matches!(dl.install("t", quiet(), &CancellationToken::new()).await, Err(Error::Http(_))));
    assert!(tmp.path().join(".downloads/t-1/1.part").is_file() && !tmp.path().join(".downloads/t-1/0.part").exists());
    let events = Arc::new(Mutex::new(vec![]));
    let ev = events.clone();
    dl.install("t", Arc::new(move |p| ev.lock().unwrap().push(p.clone())), &CancellationToken::new()).await.unwrap();
    let last = events.lock().unwrap().last().unwrap().clone();
    assert_eq!((last.phase, last.downloaded, last.total), (Phase::Done, data.len() as u64, data.len() as u64));
    assert_eq!(std::fs::read(store.path_of("t", "f.bin").unwrap()).unwrap(), data);
    assert!(store.path_of("t", "opt.ttf").is_err());

    let src = tempfile::tempdir().unwrap();
    let (pf, po) = (src.path().join("a"), src.path().join("b"));
    std::fs::write(&pf, &data).unwrap();
    std::fs::write(&po, &extra).unwrap();
    let c = CancellationToken::new();
    store.remove("t").unwrap();
    dl.install_from_file("t", &[po, pf.clone()], quiet(), &c).await.unwrap();
    assert_eq!(std::fs::read(store.path_of("t", "opt.ttf").unwrap()).unwrap(), extra);
    store.remove("t").unwrap();
    dl.install_from_file("t", &[pf], quiet(), &c).await.unwrap();
    assert_eq!(store.status("t").unwrap(), PackStatus::Installed { version: "1".into() });
    assert!(store.path_of("t", "f.bin").is_ok() && store.path_of("t", "opt.ttf").is_err());
}

#[tokio::test]
async fn archive_satisfied_by_its_unpacked_files() {
    let zip = make_zip();
    let plain = b"plain-content".to_vec();
    let mut z = spec("http://unused.invalid/z".into(), &zip, Archive::Zip);
    z.dest = "z".into();
    z.unpacked = vec![Unpacked { path: "f.ttf".into(), size: 4, sha256: sha(b"font") }, Unpacked { path: "f.otf".into(), size: 5, sha256: sha(b"other") }];
    let mut b = spec("http://unused.invalid/b".into(), &plain, Archive::Plain);
    b.dest = "b.txt".into();
    let src = tempfile::tempdir().unwrap();
    let (pt, po, pb, pz) = (src.path().join("1"), src.path().join("2"), src.path().join("3"), src.path().join("4"));
    std::fs::write(&pt, b"font").unwrap();
    std::fs::write(&po, b"other").unwrap();
    std::fs::write(&pb, &plain).unwrap();
    std::fs::write(&pz, &zip).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let (store, dl) = new_dl(tmp.path(), catalog("1", vec![z.clone(), b.clone()], 100));
    let c = CancellationToken::new();
    let e = dl.install_from_file("t", &[pb.clone(), pt.clone()], quiet(), &c).await.unwrap_err();
    assert!(matches!(&e, Error::Catalog(m) if m.contains("z/f.otf") && !m.contains("z/f.ttf")), "{e:?}");
    no_leftovers(tmp.path());
    dl.install_from_file("t", &[po.clone(), pb.clone(), pt.clone()], quiet(), &c).await.unwrap();
    assert_eq!(std::fs::read(store.path_of("t", "z/f.ttf").unwrap()).unwrap(), b"font");
    assert_eq!(std::fs::read(store.path_of("t", "z/f.otf").unwrap()).unwrap(), b"other");
    assert!(pt.exists() && po.exists());
    store.remove("t").unwrap();
    dl.install_from_file("t", &[pz, pb.clone()], quiet(), &c).await.unwrap();
    assert_eq!(std::fs::read(store.path_of("t", "z/f.otf").unwrap()).unwrap(), b"other");

    z.unpacked[1].path = "../x".into();
    let tmp2 = tempfile::tempdir().unwrap();
    let (_, dl2) = new_dl(tmp2.path(), catalog("1", vec![z.clone(), b], 100));
    assert!(matches!(dl2.install_from_file("t", &[po, pb, pt], quiet(), &c).await, Err(Error::Extract(_))));
    no_leftovers(tmp2.path());
    assert!(!tmp2.path().join(".tmp/t-1").exists() && !tmp2.path().join("x").exists());
    z.unpacked[1].sha256 = "xyz".into();
    assert!(matches!(Catalog::from_json(&serde_json::to_string(&catalog("1", vec![z], 100)).unwrap()), Err(Error::Catalog(_))));
}

#[tokio::test]
async fn required_file_without_url_is_offline_only() {
    let data = noise(20_000, 17);
    let lic = b"license-text".to_vec();
    let s = serve(HashMap::from([("/f", Route { data: data.clone(), ..Default::default() })])).await;
    let mut f = spec(format!("{}/f", s.base), &data, Archive::Plain);
    f.dest = "f.bin".into();
    let mut l = spec(String::new(), &lic, Archive::Plain);
    l.dest = "LICENSE.txt".into();
    let tmp = tempfile::tempdir().unwrap();
    let (store, dl) = new_dl(tmp.path(), catalog("1", vec![f, l], 30_000));
    let e = dl.install("t", quiet(), &CancellationToken::new()).await.unwrap_err();
    assert!(matches!(e, Error::OfflineOnly), "{e:?}");
    assert_eq!(e.to_string(), "该模型暂不支持在线下载，请用「从文件装」导入离线文件");
    assert_eq!(s.hits.load(Ordering::SeqCst), 0);
    assert!(!tmp.path().join(".downloads/t-1").exists());
    no_leftovers(tmp.path());
    let src = tempfile::tempdir().unwrap();
    let (pf, pl) = (src.path().join("a"), src.path().join("b"));
    std::fs::write(&pf, &data).unwrap();
    std::fs::write(&pl, &lic).unwrap();
    dl.install_from_file("t", &[pl, pf], quiet(), &CancellationToken::new()).await.unwrap();
    assert_eq!(std::fs::read(store.path_of("t", "LICENSE.txt").unwrap()).unwrap(), lic);
    assert_eq!(dl.install("t", quiet(), &CancellationToken::new()).await.unwrap(), store.pack_dir("t").unwrap());
    assert_eq!(s.hits.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn bad_done_file_is_downloaded_again() {
    let data = noise(80_000, 18);
    let s = serve(HashMap::from([("/f", Route { data: data.clone(), ..Default::default() })])).await;
    let mut f = spec(format!("{}/f", s.base), &data, Archive::Plain);
    f.dest = "f.bin".into();
    let tmp = tempfile::tempdir().unwrap();
    let (store, dl) = new_dl(tmp.path(), catalog("1", vec![f], 80_000));
    let dl_dir = tmp.path().join(".downloads/t-1");
    std::fs::create_dir_all(&dl_dir).unwrap();
    std::fs::write(dl_dir.join("0.done"), noise(80_000, 21)).unwrap();
    let events = Arc::new(Mutex::new(vec![]));
    let ev = events.clone();
    dl.install("t", Arc::new(move |p| ev.lock().unwrap().push(p.clone())), &CancellationToken::new()).await.unwrap();
    assert_eq!(std::fs::read(store.path_of("t", "f.bin").unwrap()).unwrap(), data);
    assert_eq!(s.hits.load(Ordering::SeqCst), 1);
    let last = events.lock().unwrap().last().unwrap().clone();
    assert_eq!((last.phase, last.downloaded, last.total), (Phase::Done, data.len() as u64, data.len() as u64));
    store.remove("t").unwrap();
    std::fs::create_dir_all(&dl_dir).unwrap();
    std::fs::write(dl_dir.join("0.done"), b"short").unwrap();
    dl.install("t", quiet(), &CancellationToken::new()).await.unwrap();
    assert_eq!(std::fs::read(store.path_of("t", "f.bin").unwrap()).unwrap(), data);
    assert_eq!(s.hits.load(Ordering::SeqCst), 2);
    store.remove("t").unwrap();
    std::fs::create_dir_all(&dl_dir).unwrap();
    std::fs::write(dl_dir.join("0.done"), &data).unwrap();
    dl.install("t", quiet(), &CancellationToken::new()).await.unwrap();
    assert_eq!(std::fs::read(store.path_of("t", "f.bin").unwrap()).unwrap(), data);
    assert_eq!(s.hits.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn unsafe_dest_is_rejected() {
    let plain = b"plain-content".to_vec();
    let zip = make_zip();
    let json = |dest: &str, archive: Archive| {
        let data: &[u8] = if archive == Archive::Zip { &zip } else { &plain };
        let mut f = spec("https://example.invalid/f".into(), data, archive);
        f.dest = dest.into();
        serde_json::to_string(&catalog("1", vec![f], 100)).unwrap()
    };
    for dest in ["../x", "a/../../x", "/etc/x", "\\x", "..\\x", "C:/x", "C:x"] {
        for archive in [Archive::Plain, Archive::Zip] {
            let e = Catalog::from_json(&json(dest, archive)).unwrap_err();
            assert!(matches!(&e, Error::Catalog(m) if m.contains("目标路径不合法")), "{dest}: {e:?}");
        }
    }
    for dest in ["", "m", "docs/c.txt", "./a.txt", "a..b.txt"] {
        assert!(Catalog::from_json(&json(dest, Archive::Zip)).is_ok(), "{dest}");
    }
    assert!(Catalog::from_json(&json("docs/c.txt", Archive::Plain)).is_ok());
    let mut f = spec("https://example.invalid/dir/".into(), &plain, Archive::Plain);
    f.dest = String::new();
    assert!(matches!(Catalog::from_json(&serde_json::to_string(&catalog("1", vec![f], 100)).unwrap()), Err(Error::Catalog(_))));

    let src = tempfile::tempdir().unwrap();
    let pz = src.path().join("z");
    std::fs::write(&pz, &zip).unwrap();
    let mut z = spec("http://unused.invalid/z".into(), &zip, Archive::Zip);
    z.dest = "../../evil".into();
    let tmp = tempfile::tempdir().unwrap();
    let (store, dl) = new_dl(&tmp.path().join("root"), catalog("1", vec![z], 100));
    let e = dl.install_from_file("t", &[pz], quiet(), &CancellationToken::new()).await.unwrap_err();
    assert!(matches!(e, Error::Extract(_)), "{e:?}");
    assert_eq!(store.status("t").unwrap(), PackStatus::Missing);
    assert!(!tmp.path().join("evil").exists() && !tmp.path().join("root/evil").exists());
}

#[tokio::test]
async fn remove_refuses_while_installing() {
    let data = noise(600_000, 20);
    let s = serve(HashMap::from([("/f", Route { data: data.clone(), slow_ms: 20, ..Default::default() })])).await;
    let tmp = tempfile::tempdir().unwrap();
    let (store, dl) = new_dl(tmp.path(), catalog("1", vec![{ let mut f = spec(format!("{}/f", s.base), &data, Archive::Plain); f.dest = "f".into(); f }], 600_000));
    let dl = Arc::new(dl);
    let started = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (d2, st) = (dl.clone(), started.clone());
    let task = tokio::spawn(async move {
        d2.install("t", Arc::new(move |p| if p.downloaded > 0 { st.store(true, Ordering::SeqCst) }), &CancellationToken::new()).await
    });
    while !started.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let e = store.remove("t").unwrap_err();
    assert!(matches!(e, Error::Busy), "{e:?}");
    assert_eq!(e.to_string(), "正在安装，稍后再删");
    assert!(tmp.path().join(".downloads/t-1").exists());
    task.await.unwrap().unwrap();
    assert_eq!(std::fs::read(store.path_of("t", "f").unwrap()).unwrap(), data);

    let held = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(tmp.path().join(".locks/t.lock")).unwrap();
    held.lock().unwrap();
    assert!(matches!(store.remove("t"), Err(Error::Busy)));
    assert_eq!(store.status("t").unwrap(), PackStatus::Installed { version: "1".into() });
    drop(held);
    store.remove("t").unwrap();
    assert_eq!(store.status("t").unwrap(), PackStatus::Missing);
}
