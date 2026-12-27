
use crate::Emit;
use serde_json::json;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use yunxin_core::Reporter;

type Item = (PathBuf, PathBuf);

struct Queue {
    size: Option<u32>,
    waiting: VecDeque<Item>,
    doing: Option<(Item, Reporter)>,
}

pub struct Proxies {
    emit: Emit,
    q: Mutex<Queue>,
    applying: Mutex<()>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn ready(dir: &Path, file: &Path) -> Option<PathBuf> {
    ready_at(&yunxin_media::Tools::locate(None).ok()?, dir, file, 540)
}

fn ready_at(tools: &yunxin_media::Tools, dir: &Path, file: &Path, size: u32) -> Option<PathBuf> {
    yunxin_engine::proxy::proxy_file_at(dir, file, size).ok().filter(|p| yunxin_media::proxy_ready(tools, p))
}

impl Proxies {
    pub fn new(emit: Emit) -> Arc<Proxies> {
        Arc::new(Proxies {
            emit,
            applying: Mutex::default(),
            q: Mutex::new(Queue {
                size: Some(540),
                waiting: VecDeque::new(),
                doing: None,
            }),
        })
    }

    pub(crate) fn configure(&self, p: &crate::settings::PreviewSettings) -> bool {
        let size = p.proxy_on.then_some(p.proxy_size);
        let mut q = lock(&self.q);
        if q.size == size { return false; }
        q.size = size;
        if let Some((_, r)) = &q.doing { r.cancel(); }
        let dropped = std::mem::take(&mut q.waiting);
        drop(q);
        for (_, path) in dropped { self.say(&path, "cancelled", 0.0, None); }
        true
    }

    pub(crate) fn apply_settings(&self, app: &crate::App) {
        let _guard = lock(&self.applying);
        let p = app.settings.load().preview;
        let changed = self.configure(&p);
        if let Some(pv) = app.preview.get() { pv.set_playback_options(&p); }
        if changed {
            (app.refresh_engine)();
            let current = app.preview.get().and_then(|pv| pv.current()).or_else(|| app.sessions.current());
            if let Some(id) = current.filter(|_| p.proxy_on) {
                crate::cache::reproxy(app, &id);
            }
        }
    }

    fn say(&self, path: &Path, state: &str, progress: f64, error: Option<String>) {
        (self.emit)(
            "media:proxy",
            json!({ "path": path.display().to_string(), "state": state, "progress": progress, "error": error }),
        );
    }

    pub fn want(
        self: &Arc<Self>,
        tools: &yunxin_media::Tools,
        dir: &Path,
        videos: impl IntoIterator<Item = (PathBuf, (u32, u32))>,
    ) {
        let Some(size) = lock(&self.q).size else { return };
        let missing: Vec<_> = videos.into_iter().filter(|(p, (w, h))| (*w).min(*h) > yunxin_engine::proxy::BIG && ready_at(tools, dir, p, size).is_none()).collect();
        let mut q = lock(&self.q);
        if q.size != Some(size) { return; }
        for (p, _) in missing {
            let item = (dir.to_path_buf(), p);
            let queued = q.waiting.contains(&item) || q.doing.as_ref().is_some_and(|d| d.0 == item && !d.1.is_cancelled());
            if !queued {
                q.waiting.push_back(item);
            }
        }
        if q.doing.is_none() && !q.waiting.is_empty() {
            let (me, tools) = (self.clone(), tools.clone());
            q.doing = Some(((PathBuf::new(), PathBuf::new()), Reporter::silent()));
            std::thread::spawn(move || me.work(&tools));
        }
    }

    fn work(self: &Arc<Self>, tools: &yunxin_media::Tools) {
        loop {
            let (me, last) = (self.clone(), Arc::new(Mutex::new(0.0f64)));
            let (item, r, size) = {
                let mut q = lock(&self.q);
                let Some(item) = q.waiting.pop_front() else {
                    q.doing = None;
                    return;
                };
                let (src, l2) = (item.1.clone(), last.clone());
                let r = Reporter::new(move |p: &yunxin_core::Progress| {
                    let f = p.fraction();
                    let mut l = lock(&l2);
                    if f - *l >= 0.05 {
                        *l = f;
                        me.say(&src, "making", f, None);
                    }
                });
                q.doing = Some((item.clone(), r.clone()));
                (item, r, q.size.expect("关闭时已清空队列"))
            };
            self.say(&item.1, "making", 0.0, None);
            let rel = item.1.display().to_string();
            match yunxin_engine::proxy::make_proxies_at(tools, &item.0, &[rel], &r, size) {
                _ if r.is_cancelled() => self.say(&item.1, "cancelled", *lock(&last), None),
                Ok(_) => self.say(&item.1, "done", 1.0, None),
                Err(e) => {
                    crate::diag::line("出错", &format!("代理没做成 {}：{}", item.1.display(), e.message));
                    self.say(&item.1, "failed", *lock(&last), Some(e.message));
                }
            }
        }
    }

    pub fn cancel(&self, path: Option<&Path>) {
        let mut q = lock(&self.q);
        let hit = |p: &Path| path.is_none_or(|w| w == p);
        let dropped: Vec<PathBuf> = q.waiting.iter().filter(|i| hit(&i.1)).map(|i| i.1.clone()).collect();
        q.waiting.retain(|i| !hit(&i.1));
        if let Some((item, r)) = &q.doing {
            if hit(&item.1) {
                r.cancel();
            }
        }
        drop(q);
        for p in dropped {
            self.say(&p, "cancelled", 0.0, None);
        }
    }
}
