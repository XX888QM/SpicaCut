import test from 'node:test';
import assert from 'node:assert/strict';
import { moveIds, readPins, toggleDraft, visibleDrafts } from './draftList.ts';
import type { Folders, ProjectInfo } from '../api/types.ts';

function rng(seed: number) { let x = (seed | 0) || 1; return () => { x ^= x << 13; x ^= x >>> 17; x ^= x << 5; return (x >>> 0) / 4294967296; }; }
const int = (r: () => number, lo: number, hi: number) => lo + Math.floor(r() * (hi - lo + 1));
const pick = <T,>(r: () => number, xs: readonly T[]): T => xs[Math.floor(r() * xs.length)]!;
const shuffle = <T,>(r: () => number, xs: T[]): T[] => { const a = xs.slice(); for (let i = a.length - 1; i > 0; i--) { const j = int(r, 0, i); [a[i], a[j]] = [a[j]!, a[i]!]; } return a; };

const IDS = Array.from({ length: 10 }, (_, i) => `d${i}`);

test('B092/B093 勾选：结果永远是「看得见的」的子集、保持看得见的顺序、没有重复；看不见的已选草稿一律被丢掉', () => {
  for (let seed = 1; seed <= 20000; seed++) {
    const r = rng(seed * 2654435761);
    const visible = shuffle(r, IDS).slice(0, int(r, 0, 10));
    const selected = [...shuffle(r, IDS).slice(0, int(r, 0, 10)), ...(r() < 0.2 ? ['gone', 'gone'] : [])];
    const id = pick(r, [...IDS, 'gone']);
    const anchor = r() < 0.5 ? undefined : pick(r, [...IDS, 'gone']);
    const got = toggleDraft(visible, selected, id, anchor);
    const ctx = `seed ${seed} visible=${visible} selected=${selected} id=${id} anchor=${anchor} -> ${got}`;
    assert.equal(new Set(got).size, got.length, ctx);
    assert.deepEqual(got, visible.filter((v) => got.includes(v)), `${ctx}：顺序不是看得见的顺序或混进了看不见的`);
    const was = new Set(selected);
    const from = anchor ? visible.indexOf(anchor) : -1, to = visible.indexOf(id);
    if (from >= 0 && to >= 0) {
      const lo = Math.min(from, to), hi = Math.max(from, to);
      for (let k = 0; k < visible.length; k++) assert.equal(got.includes(visible[k]!), (k >= lo && k <= hi) || was.has(visible[k]!), `${ctx}：范围选不对 ${visible[k]}`);
    } else {
      for (const v of visible) assert.equal(got.includes(v), v === id ? !was.has(v) : was.has(v), `${ctx}：单点不对 ${v}`);
    }
  }
});

test('B092 点两下回到原样：没按 shift 点同一张两次，选中不变（对看得见的）', () => {
  for (let seed = 1; seed <= 5000; seed++) {
    const r = rng(seed * 31);
    const visible = shuffle(r, IDS).slice(0, int(r, 1, 10));
    const selected = visible.filter(() => r() < 0.5);
    const id = pick(r, visible);
    assert.deepEqual(toggleDraft(visible, toggleDraft(visible, selected, id), id), selected, `seed ${seed}`);
  }
});

function genFolders(r: () => number, ids: string[]): Folders {
  const folders = Array.from({ length: int(r, 0, 3) }, (_, i) => ({ id: `f${i}`, name: `夹${i}`, createdAt: i }));
  const placed: Record<string, string> = {};
  for (const id of ids) if (r() < 0.6) placed[id] = r() < 0.15 ? 'ghost' : pick(r, folders.length ? folders.map((f) => f.id) : ['ghost']);
  return { folders, placed };
}

test('B093 首页可见草稿：对着逐条写的规则对拍（目录范围、搜索、置顶在前、计数）；置顶的相对顺序和排序一致', () => {
  for (let seed = 1; seed <= 6000; seed++) {
    const r = rng(seed * 6700417);
    const list: ProjectInfo[] = IDS.slice(0, int(r, 0, 10)).map((id, i) => ({ id, name: pick(r, ['Video', 'video 2', '春季', 'Spring', '']) + i, dir: id, createdAt: int(r, 0, 9), modifiedAt: int(r, 0, 9) }));
    const fs = genFolders(r, IDS);
    const inside = pick(r, [null, 'f0', 'f1', 'ghost']);
    const search = pick(r, ['', ' ', 'video', ' VIDEO ', '春', 'zz']);
    const sort = pick(r, ['updated', 'created', 'name'] as const);
    const pinned = new Set(IDS.filter(() => r() < 0.3));
    const got = visibleDrafts(list, fs, inside, search, sort, pinned);
    const ctx = `seed ${seed} inside=${inside} search=${JSON.stringify(search)} sort=${sort}`;
    const known = new Set(fs.folders.map((f) => f.id));
    const q = search.trim();
    const where = (d: ProjectInfo) => (known.has(fs.placed[d.id] ?? '') ? fs.placed[d.id]! : null);
    const hereId = inside && known.has(inside) ? inside : null;
    const want = list.filter((d) => (q ? d.name.toLowerCase().includes(q.toLowerCase()) : where(d) === hereId));
    assert.deepEqual(got.shown.map((d) => d.id).sort(), want.map((d) => d.id).sort(), `${ctx}：看得见的不对`);
    const flags = got.shown.map((d) => pinned.has(d.id));
    assert.deepEqual(flags, [...flags].sort((a, b) => Number(b) - Number(a)), `${ctx}：置顶没排前`);
    const counts = new Map<string, number>();
    for (const d of list) { const f = fs.placed[d.id]; if (f) counts.set(f, (counts.get(f) ?? 0) + 1); }
    assert.deepEqual([...got.counts].sort(), [...counts].sort(), `${ctx}：计数不对`);
    assert.equal(got.here, hereId === null ? undefined : fs.folders.find((f) => f.id === hereId), ctx);
    const sel = toggleDraft(got.shown.map((d) => d.id), IDS, got.shown[0]?.id ?? 'x');
    assert.ok(sel.every((id) => got.shown.some((d) => d.id === id)), `${ctx}：选中里有看不见的`);
  }
});

test('批量移动：只留真的会变的；移完再移是空；失效的文件夹当最外层；不改传进来的东西', () => {
  for (let seed = 1; seed <= 10000; seed++) {
    const r = rng(seed * 2531);
    const fs = genFolders(r, IDS);
    const ids = shuffle(r, IDS).slice(0, int(r, 0, 10));
    const target = pick(r, [null, ...fs.folders.map((f) => f.id)]);
    const before = JSON.stringify(fs);
    const got = moveIds(ids, fs, target);
    const known = new Set(fs.folders.map((f) => f.id));
    const cur = (id: string) => (known.has(fs.placed[id] ?? '') ? fs.placed[id]! : null);
    const ctx = `seed ${seed} target=${target} ids=${ids}`;
    assert.deepEqual(got, ids.filter((id) => cur(id) !== target), ctx);
    assert.equal(JSON.stringify(fs), before, `${ctx}：改了 fs`);
    const placed = { ...fs.placed };
    for (const id of got) { if (target) placed[id] = target; else delete placed[id]; }
    assert.deepEqual(moveIds(ids, { ...fs, placed }, target), [], `${ctx}：移完再移不是空`);
  }
});

test('读置顶：什么垃圾进去都不抛，只留非空字符串、去重', () => {
  const r = rng(4);
  const junk: unknown[] = [null, undefined, 0, 1, '', 'a', 'b', ' ', {}, [], ['x'], true, NaN, Symbol.iterator.toString()];
  for (let i = 0; i < 5000; i++) {
    const v = r() < 0.3 ? pick(r, junk) : Array.from({ length: int(r, 0, 8) }, () => pick(r, junk));
    const got = readPins(v);
    assert.ok([...got].every((x) => typeof x === 'string' && x !== ''), JSON.stringify(v));
    if (Array.isArray(v)) assert.deepEqual([...got], [...new Set(v.filter((x): x is string => typeof x === 'string' && x !== ''))]);
    else assert.equal(got.size, 0);
  }
});
