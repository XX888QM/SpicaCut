use crate::cache::{cache_path, file_key, part_path};
use crate::frames::{write_jpeg, FrameOpts, Source};
use crate::{MediaError, Result, Tools};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct Filmstrip {
    pub path: PathBuf,
    pub thumb_w: u32,
    pub thumb_h: u32,
    pub times: Vec<f64>,
}

pub fn filmstrip(tools: &Tools, path: &Path, n: u32, max_w: u32, max_h: u32, cache_dir: &Path) -> Result<Filmstrip> {
    if n == 0 || max_w < 2 || max_h < 2 {
        return Err(MediaError::Parse("缩略图张数、尺寸不对".into()));
    }
    let src = Source::open(tools, path)?;
    let (w, h) = src.info().video.as_ref().expect("video").fit_within(max_w, max_h);
    let dur = src.info().duration;
    let times: Vec<f64> = (0..n).map(|i| dur * (f64::from(i) + 0.5) / f64::from(n)).collect();
    let dst = cache_path(cache_dir, "thumbs", &format!("{}_{n}_{w}x{h}.jpg", file_key(path)?))?;
    let strip = Filmstrip { path: dst.clone(), thumb_w: w, thumb_h: h, times: times.clone() };
    if dst.is_file() {
        return Ok(strip);
    }
    let opts = FrameOpts::rgba(w, h);
    let workers = (n as usize).min(8);
    let shots: Vec<Result<Vec<u8>>> = std::thread::scope(|s| {
        let jobs: Vec<_> = (0..workers)
            .map(|k| {
                let (src, times) = (&src, &times);
                s.spawn(move || times.iter().enumerate().filter(|(i, _)| i % workers == k).map(|(i, &t)| (i, src.frame_at(t, &opts).map(|f| f.data))).collect::<Vec<_>>())
            })
            .collect();
        let mut all: Vec<_> = jobs.into_iter().flat_map(|j| j.join().expect("thumb thread")).collect();
        all.sort_by_key(|(i, _)| *i);
        all.into_iter().map(|(_, r)| r).collect()
    });
    let (row, tw) = (w as usize * 4, (w * n) as usize * 4);
    let mut sheet = vec![0u8; tw * h as usize];
    for (i, shot) in shots.into_iter().enumerate() {
        let shot = shot?;
        for y in 0..h as usize {
            sheet[y * tw + i * row..][..row].copy_from_slice(&shot[y * row..][..row]);
        }
    }
    let part = part_path(&dst);
    let r = write_jpeg(tools, &sheet, w * n, h, &part).and_then(|_| Ok(std::fs::rename(&part, &dst)?));
    if r.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    r.map(|_| strip)
}
