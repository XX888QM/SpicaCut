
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

#[cfg(test)]
mod tests {
    use super::*;

    fn e(full: bool) -> Entry {
        Entry { frame: Some(Arc::new(Frame::from_rgba(1, 1, vec![0; 100]))), full }
    }

    #[test]
    fn evicts_farthest_and_keeps_full() {
        let mut c = FrameCache::new(500);
        for f in 0..5 {
            c.insert(f, e(false), 2);
        }
        assert_eq!((c.len(), c.bytes()), (5, 500));
        c.insert(5, e(false), 4);
        assert!(c.get(0).is_none() && c.get(5).is_some());
        c.insert(3, e(true), 3);
        c.insert(3, e(false), 3);
        assert!(c.get(3).unwrap().full);
        c.invalidate(2, 4);
        assert_eq!(c.len(), 2);
        assert_eq!(c.bytes(), 200);
    }

    #[test]
    fn clear_preview_keeps_full_entries_and_updates_bytes() {
        let mut c = FrameCache::new(1000);
        c.insert(0, e(false), 1);
        c.insert(1, e(true), 1);
        c.insert(2, e(false), 1);
        c.insert(3, e(true), 1);
        assert_eq!((c.len(), c.bytes()), (4, 400));
        c.clear_preview();
        assert_eq!((c.len(), c.bytes()), (2, 200));
        assert!(c.get(0).is_none());
        assert!(c.get(1).is_some_and(|x| x.full));
        assert!(c.get(2).is_none());
        assert!(c.get(3).is_some_and(|x| x.full));
    }
}

#[cfg(test)]
mod props_render_text_preview {
    use super::*;
    use std::collections::BTreeSet;

    struct Rng(u64);
    impl Rng {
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
    }

    fn entry(bytes: usize, full: bool) -> Entry {
        Entry { frame: (bytes > 0).then(|| Arc::new(Frame::from_rgba(1, 1, vec![0; bytes]))), full }
    }

    fn audit(c: &FrameCache, keys: &BTreeSet<i64>, tag: &str) {
        let real: BTreeSet<i64> = (-80..=80).filter(|k| c.get(*k).is_some()).collect();
        assert_eq!(&real, keys, "{tag}: 缓存里的帧号和预期不一样");
        let sum: usize = real.iter().map(|k| size(c.get(*k).unwrap())).sum();
        assert_eq!(c.bytes(), sum, "{tag}: bytes 记的数和各项相加不一样");
        assert_eq!(c.len(), real.len(), "{tag}: len 不对");
    }

    #[test]
    fn frame_cache_bookkeeping_and_eviction_hold_under_random_operations() {
        for seed in 1..=2000u64 {
            let mut r = Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1);
            let cap = r.range(0, 1200) as usize;
            let mut c = FrameCache::new(cap);
            let mut keys: BTreeSet<i64> = BTreeSet::new();
            for step in 0..r.range(5, 60) {
                let tag = format!("seed {seed} step {step} cap {cap}");
                match r.range(0, 9) {
                    0..=5 => {
                        let f = r.range(-40, 40);
                        let play = r.range(-40, 40);
                        let e = entry(*[0usize, 50, 100, 400].get(r.range(0, 3) as usize).unwrap(), r.range(0, 1) == 1);
                        let keep_old = c.get(f).filter(|old| old.full && !e.full && old.frame.is_some()).map(|old| (old.full, size(old)));
                        let new_full = e.full;
                        c.insert(f, e, play);
                        if let Some((full, sz)) = keep_old {
                            let now = c.get(f).expect("全分辨率的帧被预览的挤掉了");
                            assert!(now.full == full && size(now) == sz, "{tag}: 预览的帧覆盖了全分辨率的");
                        } else if c.get(f).is_some_and(|x| x.full != new_full) {
                            panic!("{tag}: 刚放进去的帧被换成别的了");
                        }
                        keys = (-80..=80).filter(|k| c.get(*k).is_some()).collect();
                        let near = keys.iter().all(|k| (k - play).abs() <= 2);
                        assert!(c.bytes() <= cap || near, "{tag}: 超了容量 {} > {cap}，却还有离播放头 2 帧以外的帧 {keys:?} playhead {play}", c.bytes());
                    }
                    6 => {
                        let (x, y) = (r.range(-45, 45), r.range(-45, 45));
                        let (a, b) = (x.min(y), x.max(y));
                        c.invalidate(a, b);
                        keys.retain(|k| !(a <= *k && *k <= b));
                    }
                    7 => {
                        let (x, y) = (r.range(-45, 45), r.range(-45, 45));
                        let (lo, hi) = (x.min(y), x.max(y));
                        c.keep_only(lo, hi);
                        keys.retain(|k| lo <= *k && *k <= hi);
                    }
                    8 => {
                        if r.range(0, 4) == 0 {
                            c.clear();
                            keys.clear();
                        }
                    }
                    _ => {}
                }
                audit(&c, &keys, &tag);
            }
        }
    }

    #[test]
    fn frame_cache_evicts_from_the_far_end_and_never_touches_the_playhead_neighbourhood() {
        for seed in 1..=2000u64 {
            let mut r = Rng(seed.wrapping_mul(0x2545F4914F6CDD1D) | 1);
            let n = r.range(6, 30);
            let cap = 100 * r.range(2, 8) as usize;
            let mut c = FrameCache::new(cap);
            let play = r.range(0, n);
            for f in 0..n {
                c.insert(f, entry(100, false), play);
            }
            for f in (play - 2).max(0)..=(play + 2).min(n - 1) {
                assert!(c.get(f).is_some(), "seed {seed}: n={n} cap={cap} 播放头 {play} 附近的第 {f} 帧被扔了");
            }
            let kept: Vec<i64> = (0..n).filter(|f| c.get(*f).is_some()).collect();
            assert!(kept.len() <= (cap / 100).max(5), "seed {seed}: 留得太多 {kept:?}");
        }
    }

    #[test]
    fn frame_cache_invalidate_with_a_reversed_range_does_not_panic() {
        for seed in 1..=200u64 {
            let mut r = Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1);
            let mut c = FrameCache::new(10_000);
            for f in 0..10 {
                c.insert(f, entry(100, false), 0);
            }
            let (a, b) = (r.range(1, 20), r.range(-5, 0));
            c.invalidate(a, b);
            assert_eq!(c.len(), 10, "seed {seed}: 颠倒的范围不该作废任何帧");
        }
    }
}
