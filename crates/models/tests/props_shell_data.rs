
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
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
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

type Routes = Arc<Mutex<HashMap<String, Vec<u8>>>>;

async fn serve() -> (String, Routes, Arc<AtomicUsize>) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let routes: Routes = Arc::default();
    let hits = Arc::new(AtomicUsize::new(0));
    let (r2, h2) = (routes.clone(), hits.clone());
    tokio::spawn(async move {
        loop {
            let (mut s, _) = l.accept().await.unwrap();
            let (routes, hits) = (r2.clone(), h2.clone());
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let n = s.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                hits.fetch_add(1, Ordering::SeqCst);
                let body = routes.lock().unwrap().get(&path).cloned();
                match body {
                    Some(b) => {
                        let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len());
                        let _ = s.write_all(head.as_bytes()).await;
                        let _ = s.write_all(&b).await;
                    }
                    None => {
                        let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
                    }
                }
                let _ = s.shutdown().await;
            });
        }
    });
    (base, routes, hits)
}

fn noise(n: usize, r: &mut Rng) -> Vec<u8> {
    (0..n).map(|_| (r.next() >> 24) as u8).collect()
}

fn spec(url: String, data: &[u8], optional: bool, dest: String) -> FileSpec {
    FileSpec {
        url, mirrors: vec![], size: data.len() as u64, sha256: hex::encode(Sha256::digest(data)), archive: Archive::Plain, strip_prefix: false,
        dest, include: vec![], exclude: vec![], optional, unpacked: vec![],
    }
}

fn catalog(files: Vec<FileSpec>) -> Catalog {
    Catalog {
        schema: 1,
        mirrors: vec![],
        packs: vec![Pack {
            id: "t".into(), name: "测试包".into(), description: "测试".into(), kind: "model".into(), version: "1".into(),
            features: vec!["f".into()], license: License { spdx: "MIT".into(), url: "x".into(), file: None }, os: vec![],
            installed_size: 10_000, files,
        }],
    }
}

fn quiet() -> ProgressFn {
    Arc::new(|_| {})
}

fn downloader(dir: &Path, cat: Catalog) -> (Arc<Store>, Downloader) {
    let store = Arc::new(Store::open(dir, cat).unwrap());
    let opts = Options { retries: 1, backoff: Duration::from_millis(10), stall_timeout: Duration::from_secs(5) };
    (store.clone(), Downloader::with_options(store, opts))
}

fn installed(dir: &Path) -> usize {
    std::fs::read_dir(dir.join("packs")).map_or(0, |r| r.count())
}

#[tokio::test]
async fn b076_files_without_urls_are_offline_only_and_install_from_any_order() {
    let seed = 76;
    let mut r = Rng::new(seed);
    let (base, routes, hits) = serve().await;
    let (mut offline_cases, mut online_cases, mut file_ok, mut file_err) = (0, 0, 0, 0);
    for case in 0..250 {
        let n = 1 + r.below(4) as usize;
        let mut datas: Vec<Vec<u8>> = Vec::new();
        let mut files = Vec::new();
        for i in 0..n {
            let mut data = noise(1 + r.below(3000) as usize, &mut r);
            data.extend_from_slice(format!("#{i}").as_bytes());
            let url = if r.chance(65) {
                let path = format!("/c{case}/f{i}");
                routes.lock().unwrap().insert(path.clone(), data.clone());
                format!("{base}{path}")
            } else {
                String::new()
            };
            files.push(spec(url, &data, r.chance(30), format!("f{i}.bin")));
            datas.push(data);
        }
        let offline = files.iter().any(|f| !f.optional && f.url.is_empty());
        let input = format!("种子 {seed} 第 {case} 组：{:?}", files.iter().map(|f| (!f.url.is_empty(), f.optional)).collect::<Vec<_>>());

        let tmp = tempfile::tempdir().unwrap();
        let (store, dl) = downloader(tmp.path(), catalog(files.clone()));
        let before = hits.load(Ordering::SeqCst);
        let got = dl.install("t", quiet(), &CancellationToken::new()).await;
        if offline {
            offline_cases += 1;
            assert!(matches!(got, Err(Error::OfflineOnly)), "{input}：{got:?}");
            assert_eq!(hits.load(Ordering::SeqCst), before, "{input}：只能离线装却发了请求");
            assert!(!tmp.path().join(".downloads/t-1").exists(), "{input}：留了下载目录");
            assert_eq!(installed(tmp.path()), 0, "{input}：留了半截包");
        } else {
            online_cases += 1;
            got.unwrap_or_else(|e| panic!("{input}：{e:?}"));
            assert_eq!(hits.load(Ordering::SeqCst) - before, files.iter().filter(|f| !f.url.is_empty()).count(), "{input}");
            for (f, d) in files.iter().zip(&datas) {
                let p = store.path_of("t", &f.dest).ok().filter(|p| p.is_file());
                match f.url.is_empty() {
                    false => assert_eq!(std::fs::read(p.unwrap()).unwrap(), *d, "{input}"),
                    true => assert!(p.is_none(), "{input}：没地址的可选文件也装了"),
                }
            }
        }

        let tmp = tempfile::tempdir().unwrap();
        let (store, dl) = downloader(&tmp.path().join("lib"), catalog(files.clone()));
        let src = tmp.path().join("src");
        std::fs::create_dir_all(&src).unwrap();
        let mut give: Vec<usize> = Vec::new();
        for i in 0..n {
            if (!files[i].optional || r.chance(50)) && r.chance(85) {
                give.push(i);
            }
        }
        for i in (1..give.len()).rev() {
            give.swap(i, r.below(i as u64 + 1) as usize);
        }
        let mut paths: Vec<std::path::PathBuf> = give.iter().map(|&i| {
            let p = src.join(format!("下载的{i}"));
            std::fs::write(&p, &datas[i]).unwrap();
            p
        }).collect();
        let stranger = r.chance(15);
        if stranger {
            let p = src.join("不相干.bin");
            std::fs::write(&p, b"stranger-bytes-not-in-any-pack").unwrap();
            paths.insert(r.below(paths.len() as u64 + 1) as usize, p);
        }
        let given: Vec<Vec<u8>> = paths.iter().map(|p| std::fs::read(p).unwrap()).collect();
        let have = |d: &Vec<u8>, count: usize| given.iter().filter(|g| *g == d).count() >= count;
        let missing: Vec<usize> = (0..n).filter(|&i| !files[i].optional).filter(|&i| {
            let same_before = (0..i).filter(|j| datas[*j] == datas[i] && !files[*j].optional).count();
            !have(&datas[i], same_before + 1)
        }).collect();
        let complete = missing.is_empty();
        let input = format!("{input}；从文件装给了 {give:?}，混了不相干的 {stranger}");
        let got = dl.install_from_file("t", &paths, quiet(), &CancellationToken::new()).await;
        if complete && !stranger {
            file_ok += 1;
            got.unwrap_or_else(|e| panic!("{input}：{e:?}"));
            for (f, d) in files.iter().zip(&datas) {
                if let Some(p) = store.path_of("t", &f.dest).ok().filter(|p| p.is_file()) {
                    assert_eq!(std::fs::read(p).unwrap(), *d, "{input}：{} 装错了内容", f.dest);
                } else {
                    assert!(f.optional, "{input}：必要文件 {} 没装上", f.dest);
                }
            }
        } else {
            file_err += 1;
            let e = got.expect_err(&input);
            assert_eq!(installed(&tmp.path().join("lib")), 0, "{input}：报错了却装了");
            if !stranger {
                let text = e.to_string();
                let named = missing.iter().any(|&i| text.contains(&files[i].sha256));
                assert!(named, "{input}：报错没点名缺的文件：{text}");
            }
        }
        for (p, g) in paths.iter().zip(&given) {
            assert_eq!(&std::fs::read(p).unwrap(), g, "{input}：原文件被动了");
        }
    }
    assert!(offline_cases >= 10 && online_cases >= 10 && file_ok >= 10 && file_err >= 10, "四种情况都要覆盖到：{offline_cases} {online_cases} {file_ok} {file_err}");
}
