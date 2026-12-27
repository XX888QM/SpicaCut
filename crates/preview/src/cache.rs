
use crate::Frame;
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone)]
pub(crate) struct Entry {
    pub frame: Option<Arc<Frame>>,
    pub full: bool,
}

pub(crate) struct FrameCache {
    map: BTreeMap<i64, Entry>,
    bytes: usize,
    cap: usize,
}

fn size(e: &Entry) -> usize {
    e.frame.as_ref().map_or(0, |f| if f.texture.is_some() { f.width as usize * f.height as usize * 4 } else { f.rgba.len() })
}

impl FrameCache {
    pub fn new(cap_bytes: usize) -> Self {
        FrameCache { map: BTreeMap::new(), bytes: 0, cap: cap_bytes }
    }

    pub fn get(&self, f: i64) -> Option<&Entry> {
        self.map.get(&f)
    }

    pub fn insert(&mut self, f: i64, e: Entry, playhead: i64) {
        if self.map.get(&f).is_some_and(|old| old.full && !e.full && old.frame.is_some()) {
            return;
        }
        self.bytes += size(&e);
        if let Some(old) = self.map.insert(f, e) {
            self.bytes -= size(&old);
        }
        while self.bytes > self.cap {
            let (a, b) = (self.map.first_key_value().map(|x| *x.0), self.map.last_key_value().map(|x| *x.0));
            let (Some(a), Some(b)) = (a, b) else { break };
            let far = if (playhead - a).abs() >= (b - playhead).abs() { a } else { b };
            if (far - playhead).abs() <= 2 {
                break;
            }
            self.remove(far);
        }
    }

    fn remove(&mut self, f: i64) {
        if let Some(e) = self.map.remove(&f) {
            self.bytes -= size(&e);
        }
    }

    pub fn invalidate(&mut self, a: i64, b: i64) {
        if a > b {
            return;
        }
        let keys: Vec<i64> = self.map.range(a..=b).map(|x| *x.0).collect();
        keys.into_iter().for_each(|k| self.remove(k));
    }

    pub fn keep_only(&mut self, lo: i64, hi: i64) {
        let keys: Vec<i64> = self.map.keys().copied().filter(|k| *k < lo || *k > hi).collect();
        keys.into_iter().for_each(|k| self.remove(k));
    }

    pub fn clear_preview(&mut self) {
        let keys: Vec<i64> = self.map.iter().filter(|(_, e)| !e.full).map(|(k, _)| *k).collect();
        keys.into_iter().for_each(|k| self.remove(k));
    }

    pub fn clear(&mut self) {
        self.map.clear();
        self.bytes = 0;
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }
}
