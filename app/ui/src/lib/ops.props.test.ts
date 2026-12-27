import test from 'node:test';
import assert from 'node:assert/strict';
import { clipLen, dropOps, firstPictureOps, mainClipAt, opsToAdd, STILL_LEN, TEXT_SPOT, type DropHit } from './ops.ts';
import { TABLES, type Key } from '../i18n/index.ts';
import type { Clip, Dragged, LibraryItem, MediaItem, Op, Project, Track } from '../api/types.ts';

const S = 1_000_000;
function rng(seed: number) { let x = (seed | 0) || 1; return () => { x ^= x << 13; x ^= x >>> 17; x ^= x << 5; return (x >>> 0) / 4294967296; }; }
const int = (r: () => number, lo: number, hi: number) => lo + Math.floor(r() * (hi - lo + 1));
const pick = <T,>(r: () => number, xs: readonly T[]): T => xs[Math.floor(r() * xs.length)]!;

const KINDS: Track['kind'][] = ['video', 'audio', 'text', 'sticker', 'effect', 'caption'];
const SRC: Record<Track['kind'], string[]> = { video: ['video', 'image', 'freeze', 'compound'], audio: ['audio'], text: ['text', 'template'], sticker: ['sticker', 'image'], effect: ['effect'], caption: ['text'] };

let uid = 0;
function genProject(r: () => number): Project {
  const tracks: Track[] = [];
  let main = r() < 0.8;
  for (let i = 0, n = int(r, 0, 6); i < n; i++) {
    const kind = i === 0 && main ? 'video' : pick(r, KINDS);
    const isMain = main && kind === 'video';
    if (isMain) main = false;
    const clips: Clip[] = [];
    let at = pick(r, [0, 0, int(r, 0, 3 * S)]);
    for (let k = int(r, 0, 4); k > 0; k--) {
      const len = int(r, 1, 6 * S);
      const type = pick(r, SRC[kind]);
      const speed = r() < 0.2 ? { constant: pick(r, [0.5, 2, 1, 4]) } : undefined;
      const c: Clip = { id: `c${++uid}`, start: at, src_in: pick(r, [0, 0, S]), src_out: 0, source: { type, path: r() < 0.5 ? pick(r, ['/a.mp4', '/b.mp4', '/空 格/c.mov', '/m1.mp4']) : `/m${uid}.mp4` }, ...(speed ? { speed } : {}) };
      c.src_out = (c.src_in ?? 0) + Math.round(len * (speed?.constant ?? 1));
      if (r() < 0.4) c.len = len;
      clips.push(c);
      at += len + pick(r, [0, 0, int(r, 1, 2 * S)]);
    }
    tracks.push({ id: `t${++uid}`, kind, ...(isMain ? { main: true } : {}), ...(r() < 0.2 ? { locked: true } : {}), clips });
  }
  return { name: 'p', stage: pick(r, [{ width: 1080, height: 1920 }, { width: 1080, height: 1920 }, { width: 1920, height: 1080 }]) as never, tracks, ...(r() < 0.5 ? { settings: { magnet: r() < 0.5 } } : {}) } as unknown as Project;
}
function withFps(r: () => number, p: Project): Project {
  (p.stage as { fps: { num: number; den: number } }).fps = pick(r, [{ num: 30, den: 1 }, { num: 30000, den: 1001 }, { num: 24, den: 1 }, { num: 60, den: 1 }, { num: 25, den: 1 }]);
  return p;
}

function genDrag(r: () => number): Dragged {
  if (r() < 0.45) {
    const kind = pick(r, ['video', 'audio', 'image'] as const);
    const duration = pick(r, [undefined, 0, 1 * S, 5 * S, 12 * S, int(r, 1, 30 * S)]);
    const item: MediaItem = { path: pick(r, ['/a.mp4', '/b.mp4', '/空 格/c.mov', '/m1.mp4']), name: 'm', kind, duration, width: pick(r, [1080, 1920, 3840, 1000, 4000]), height: pick(r, [1920, 1080, 2160, 1000, 100, 7]), hasAudio: true, size: 1, addedAt: 0 };
    const range: [number, number] | undefined = r() < 0.25 ? [int(r, -1, 3 * S), int(r, -1, 8 * S)] : undefined;
    return range ? { from: 'media', item, range } : { from: 'media', item };
  }
  const kind = pick(r, ['audio', 'text', 'sticker', 'effect', 'transition', 'filter', 'animation', 'template'] as const);
  const ref = kind === 'animation' ? pick(r, ['in-fade', 'out-zoom', 'loop-spin', 'bogus']) : kind === 'text' ? pick(r, ['text:12', 'wordart-3']) : pick(r, ['x', '/music.mp3', 'tpl-1']);
  const item: LibraryItem = { id: 'i', group: pick(r, ['标题', '底部条', '别的']), name: 'lib', kind, ref, duration: pick(r, [undefined, 0.2 * S, S, 4 * S, 30 * S]) };
  return { from: 'library', item };
}

const accepts = (tr: { kind: string }, src: { type: string }) => (SRC[tr.kind as Track['kind']] ?? []).includes(src.type) || (tr.kind === 'video' && src.type === 'template');
const SNAP = JSON.stringify;
function ctxOf(seed: number, p: Project, d: Dragged, at: number, extra = '') { return `seed ${seed} at=${at} ${extra} drag=${SNAP(d)} project=${SNAP(p)}`; }
const NOT_KEY = (m: unknown) => typeof m === 'string' && m.length > 0 && !/^[a-z]+\.[A-Za-z0-9.]+$/.test(m);

function replay(p: Project, ops: Op[], ctx: string, ids: string[], lockedMainOk = false) {
  const known = new Map<string, { kind: string; locked?: boolean; main?: boolean; existing: boolean }>(p.tracks.map((t) => [t.id, { kind: t.kind, locked: t.locked, main: t.main, existing: true }]));
  const opened = new Set<string>();
  for (const o of ops) {
    if (o.op === 'add_track') {
      const id = o.id as string;
      assert.ok(!known.has(id), `${ctx}：新轨 id ${id} 重复`);
      assert.ok(ids.includes(id), `${ctx}：新轨 id 不是 newId 给的`);
      known.set(id, { kind: o.kind as string, existing: false }); opened.add(id);
      if (o.at !== undefined) assert.ok(Number.isInteger(o.at) && (o.at as number) >= 0 && (o.at as number) <= p.tracks.length, `${ctx}：新轨位置 ${o.at} 越界`);
    } else if (o.op === 'add_clip' || o.op === 'insert_clip') {
      const tr = known.get(o.track as string);
      assert.ok(tr, `${ctx}：往不存在的轨 ${o.track} 放`);
      assert.ok(!tr!.locked || (lockedMainOk && tr!.main), `${ctx}：往锁着的轨放`);
      const clip = o.clip as Clip & { start: number };
      assert.ok(accepts(tr!, clip.source), `${ctx}：${tr!.kind} 轨收不了 ${clip.source.type}`);
      assert.ok(Number.isFinite(clip.start) && clip.start >= 0, `${ctx}：起点 ${clip.start}`);
      if (o.op === 'insert_clip') assert.ok(Number.isFinite(o.at as number) && (o.at as number) >= 0, `${ctx}：insert 位置 ${o.at}`);
      if (tr!.existing && o.op === 'add_clip' && !(tr!.main && (p.settings as { magnet?: boolean } | undefined)?.magnet)) {
        const real = p.tracks.find((t) => t.id === o.track)!;
        const len = clipLen(clip);
        for (const c of real.clips) assert.ok(c.start + clipLen(c) <= clip.start || c.start >= clip.start + len, `${ctx}：压在 ${c.id} 上（轨 ${real.id}）`);
      }
    } else if (o.op === 'set') {
      const c = p.tracks.flatMap((t) => t.clips.map((cc) => ({ cc, t }))).find((x) => x.cc.id === o.clip);
      assert.ok(c, `${ctx}：改不存在的片段`);
    }
  }
  for (const id of opened) assert.ok(ops.some((o) => (o.op === 'add_clip' || o.op === 'insert_clip') && o.track === id), `${ctx}：开了新轨 ${id} 却没放东西`);
}

test('片段长度 clipLen：有合法 len 就用它；没有按倍速算且是整数；倍速越快越短', () => {
  const r = rng(1);
  for (let i = 0; i < 30000; i++) {
    const a = int(r, 0, 1e7), b = a + int(r, 1, 2e7), rate = pick(r, [0.1, 0.5, 1, 1.5, 2, 4, 100]);
    const c = { id: 'c', start: 0, src_in: a, src_out: b, source: { type: 'video' }, speed: { constant: rate } } as Clip;
    const want = Math.round((b - a) / rate);
    assert.equal(clipLen(c), want, JSON.stringify(c));
    assert.ok(Number.isInteger(clipLen(c)));
    const len = int(r, 1, 1e9);
    assert.equal(clipLen({ ...c, len }), len);
    for (const bad of [0, -5, 1.5, NaN, Infinity, undefined, '3' as unknown as number]) assert.equal(clipLen({ ...c, len: bad } as Clip), want, `len=${String(bad)} 不合法该回头按倍速算`);
    assert.ok(clipLen({ ...c, speed: { constant: rate * 2 } }) <= clipLen(c));
  }
  assert.equal(clipLen({ id: 'c', start: 0, src_out: 3 * S, source: { type: 'image' } } as Clip), 3 * S, '没 src_in 当 0');
  assert.equal(STILL_LEN, 3 * S);
});

test('主轨播放头压着的那段：接缝上算后一段；永远是 [start, start+len) 里的；没有就是 undefined', () => {
  const r = rng(2);
  for (let seed = 1; seed <= 4000; seed++) {
    const p = genProject(rng(seed * 13));
    const at = int(r, 0, 25 * S);
    const got = mainClipAt(p, at);
    const main = p.tracks.find((t) => t.main);
    const hits = (main?.clips ?? []).filter((c) => c.start <= at && at < c.start + clipLen(c));
    assert.equal(got, hits[0], `seed ${seed} at=${at}`);
    for (const c of main?.clips ?? []) for (const b of [c.start, c.start + clipLen(c), c.start + clipLen(c) - 1]) {
      const want = (main?.clips ?? []).find((x) => x.start <= b && b < x.start + clipLen(x));
      assert.equal(mainClipAt(p, b), want, `seed ${seed} 接缝 at=${b}`);
    }
  }
});

test('放素材 opsToAdd：操作讲得通（轨存在、没碰锁、没压住别的、起点对）；不改草稿；图片文字贴纸特效默认 3 秒；新轨 id 都是 newId 给的并且都用上', () => {
  let made = 0;
  for (let seed = 1; seed <= 12000; seed++) {
    const r = rng(seed * 7);
    const p = withFps(r, genProject(r));
    const d = genDrag(r);
    const at = int(r, 0, 20 * S);
    const before = SNAP(p);
    const ids: string[] = [];
    const newId = () => { const id = `new${seed}_${ids.length}`; ids.push(id); return id; };
    let ops: Op[];
    try { ops = opsToAdd(p, d, at, newId); } catch (e) {
      const x = e as { code?: string; message?: unknown };
      assert.equal(x.code, 'invalid', ctxOf(seed, p, d, at, `抛了 ${SNAP(e)}`));
      assert.ok(NOT_KEY(x.message), `${ctxOf(seed, p, d, at)} 报错话是字典里没有的键：${x.message}`);
      assert.equal(SNAP(p), before);
      continue;
    }
    made++;
    const ctx = ctxOf(seed, p, d, at);
    assert.equal(SNAP(p), before, `${ctx}：改了草稿`);
    assert.ok(ops.length >= 1, ctx);
    const placed = ops.filter((o) => o.op === 'add_clip' || o.op === 'insert_clip');
    for (const o of placed) {
      const c = o.clip as Clip;
      assert.ok(c.src_out > (c.src_in ?? 0), `${ctx}：片段长度不是正数`);
      if (o.op === 'add_clip' || o.op === 'insert_clip') assert.equal(c.start, at, `${ctx}：起点没放在 at`);
      if (d.from === 'media' && d.item.kind === 'image') assert.equal(clipLen(c), STILL_LEN, `${ctx}：图片默认长度`);
      if (d.from === 'library' && ['sticker', 'effect'].includes(d.item.kind)) assert.equal(clipLen(c), STILL_LEN, ctx);
    }
    if (d.from === 'media' && d.item.kind !== 'audio' && p.tracks.some((t) => t.main)) assert.equal(placed.at(-1)!.op, 'insert_clip', ctx);
    if ((d.from === 'media' && d.item.kind === 'audio') || (d.from === 'library' && d.item.kind === 'audio')) for (const o of placed) assert.equal((o.clip as Clip).source.type, 'audio', ctx);
    replay(p, ops, ctx, ids, true);
    assert.equal(ops.filter((o) => o.op === 'add_track').length, ids.length, `${ctx}：newId 叫的次数和开的轨数不一样`);
  }
  assert.ok(made > 6000, `能放的太少 ${made}`);
});

test('放素材：动画时长不超过那一段，转场时长不超过相邻两段里短的那段；滤镜动画落在播放头下那段', () => {
  let anim = 0, trans = 0;
  for (let seed = 1; seed <= 15000; seed++) {
    const r = rng(seed * 17);
    const p = withFps(r, genProject(r));
    const at = int(r, 0, 20 * S);
    const item: LibraryItem = { id: 'i', group: 'g', name: 'n', kind: pick(r, ['animation', 'transition', 'filter'] as const), ref: pick(r, ['in-a', 'out-b', 'loop-c', 'bad', 'f1']), duration: pick(r, [undefined, 1, 0.3 * S, 2 * S, 50 * S]) };
    let ops: Op[];
    try { ops = opsToAdd(p, { from: 'library', item }, at, () => 'x'); } catch { continue; }
    const hit = mainClipAt(p, at);
    const ctx = `seed ${seed} at=${at} ${SNAP(item)} ${SNAP(p)}`;
    assert.equal(ops.length, 1, ctx);
    const o = ops[0]!;
    if (o.op === 'set') {
      anim++;
      assert.equal(o.clip, hit!.id, ctx);
      if (item.kind === 'animation') {
        const v = o.value as { duration: number; name: string };
        assert.ok(v.duration <= clipLen(hit!) && v.duration >= 0, `${ctx}：动画 ${v.duration} 长过片段 ${clipLen(hit!)}`);
        assert.equal(o.path, `/visual/anim/${/^(in|out|loop)-/.exec(item.ref)![1]}`, ctx);
      } else assert.equal(o.path, '/visual/filter', ctx);
    } else {
      trans++;
      assert.equal(o.op, 'add_transition', ctx);
      const clips = p.tracks.find((t) => t.main)!.clips;
      const i = clips.findIndex((c) => c.id === o.clip);
      assert.ok(i >= 1, `${ctx}：转场挂在第一段上`);
      assert.ok((o.duration as number) <= Math.min(clipLen(clips[i]!), clipLen(clips[i - 1]!)) && Number.isInteger(o.duration), `${ctx}：转场时长 ${o.duration} 超过相邻两段短的那段`);
    }
  }
  assert.ok(anim > 500 && trans > 500, `${anim} ${trans}`);
});

test('B007 外的老问题：文字模板按分类的位置——标题偏上、底部条偏下、别的居中，偏移按画面高度算整数', () => {
  for (const h of [1, 2, 360, 1080, 1920, 4096]) for (const group of ['标题', '底部条', '别的', '']) {
    const p = { name: 'p', stage: { width: 1080, height: h, fps: { num: 30, den: 1 } }, tracks: [] } as unknown as Project;
    const [, add] = opsToAdd(p, { from: 'library', item: { id: 'i', group, name: 'n', kind: 'text', ref: 'text:1' } }, 0, () => 'T');
    const y = ((add!.clip as { visual?: { transform: { y: number } } }).visual?.transform.y) ?? 0;
    assert.equal(y, Math.round((TEXT_SPOT[group] ?? 0) * h) || 0, `${group} h=${h}`);
    assert.ok(Number.isInteger(y));
    assert.ok(group === '标题' ? y <= 0 : group === '底部条' ? y >= 0 : y === 0);
  }
});

test('新草稿的第一段画面：只有空草稿、默认 1080×1920、不是声音时才改画布；改出来的宽高是偶数、长边 1920、比例跟素材差不到 1%（常见比例吸附）', () => {
  let changed = 0;
  for (let seed = 1; seed <= 30000; seed++) {
    const r = rng(seed * 5);
    const width = int(r, 1, 8000), height = int(r, 1, 8000);
    const empty = r() < 0.7;
    const stage = r() < 0.8 ? { width: 1080, height: 1920 } : { width: 1920, height: 1080 };
    const p = { name: 'p', stage: { ...stage, fps: { num: 30, den: 1 } }, tracks: empty ? [{ id: 't', kind: 'video', main: true, clips: [] }] : [{ id: 't', kind: 'video', clips: [{ id: 'c', start: 0, src_out: 1, source: { type: 'video' } }] }] } as unknown as Project;
    const kind = pick(r, ['video', 'image', 'audio'] as const);
    const d: Dragged = { from: 'media', item: { path: '/a', name: 'a', kind, width, height, hasAudio: false, size: 1, addedAt: 0 } };
    const ops = firstPictureOps(p, d);
    const ctx = `${width}x${height} ${kind} empty=${empty} stage=${SNAP(stage)} -> ${SNAP(ops)}`;
    const ratio = width / height;
    if (!empty || kind === 'audio' || stage.width !== 1080 || stage.height !== 1920 || !(ratio >= 0.25 && ratio <= 4)) { assert.deepEqual(ops, [], ctx); continue; }
    if (!ops.length) continue;
    changed++;
    assert.equal(ops.length, 2, ctx);
    const w = ops[0]!.value as number, h = ops[1]!.value as number;
    assert.deepEqual([ops[0]!.path, ops[1]!.path], ['/stage/width', '/stage/height'], ctx);
    assert.ok(w % 2 === 0 && h % 2 === 0 && w >= 2 && h >= 2, ctx);
    assert.equal(Math.max(w, h), 1920, ctx);
    assert.ok(!(w === 1080 && h === 1920), `${ctx}：没变化不该发操作`);
    assert.ok(Math.abs(w / h - ratio) / ratio <= Math.max(0.011, 2.2 / Math.min(w, h)), `${ctx}：比例 ${w / h} 对不上素材 ${ratio}`);
  }
  assert.ok(changed > 3000);
});

function genHit(r: () => number, p: Project): DropHit {
  const row = r() < 0.15 ? null : pick(r, p.tracks.concat(r() < 0.1 ? [{ id: 'ghost', kind: 'video', clips: [] } as unknown as Track] : []));
  const sameRowClips = row?.clips ?? [];
  const anyClip = p.tracks.flatMap((t) => t.clips);
  const clipPool = r() < 0.85 ? sameRowClips : anyClip;
  const clip = clipPool.length && r() < 0.6 ? { id: pick(r, clipPool).id, zone: pick(r, ['replace', 'before', 'after'] as const) } : undefined;
  const cutPool = anyClip;
  return { track: row ? row.id : null, band: pick(r, ['above', 'below', 'body', 'body', 'body'] as const), ...(clip ? { clip } : {}), ...(cutPool.length && r() < 0.4 ? { cut: pick(r, cutPool).id } : {}) };
}

test('拖到时间线 dropOps：不改草稿；操作讲得通（轨存在、没碰锁、不叠在别的片段上、种类对得上）；换素材不指向锁着的轨、不是同一个文件；起点对齐到帧', () => {
  let ok = 0, replaced = 0, thrown = 0;
  for (let seed = 1; seed <= 25000; seed++) {
    const r = rng(seed * 11);
    const p = withFps(r, genProject(r));
    const d = genDrag(r);
    const at = int(r, -S, 20 * S);
    const hit = genHit(r, p);
    const before = SNAP(p);
    const ids: string[] = [];
    const newId = () => { const id = `new${seed}_${ids.length}`; ids.push(id); return id; };
    const ctx = ctxOf(seed, p, d, at, `hit=${SNAP(hit)}`);
    let got;
    try { got = dropOps(p, d, at, hit, newId); } catch (e) {
      thrown++;
      const x = e as { code?: string; message?: unknown };
      assert.equal(x.code, 'invalid', `${ctx}：抛了 ${SNAP(e)} ${(e as Error)?.stack ?? ''}`);
      assert.ok(NOT_KEY(x.message), `${ctx}：报错话是字典里没有的键：${x.message}`);
      assert.equal(SNAP(p), before, `${ctx}：抛错前改了草稿`);
      continue;
    }
    assert.equal(SNAP(p), before, `${ctx}：改了草稿`);
    if ('replace' in got) {
      replaced++;
      const tgt = p.tracks.flatMap((t) => t.clips.map((c) => ({ c, t }))).find((x) => x.c.id === got.replace.clip);
      assert.ok(tgt && !tgt.t.locked, `${ctx}：换到不存在或锁着的轨的片段上`);
      assert.notEqual((got.replace.source as { path?: string }).path, (tgt!.c.source as { path?: string }).path, `${ctx}：换成了同一个文件`);
      continue;
    }
    ok++;
    assert.ok(got.ops.length >= 1, ctx);
    replay(p, got.ops, ctx, ids);
    assert.equal(ops_new(got.ops), ids.length, `${ctx}：newId 叫的次数和开的轨数不一样`);
    const fr = p.stage.fps;
    for (const o of got.ops) if (o.op === 'add_clip') {
      const s = (o.clip as { start: number }).start, k = Math.round((s * fr.num) / (fr.den * S));
      if (!hit.clip || true) assert.ok(s >= 0, `${ctx}：起点为负`);
      const tidy = Math.abs(s - Math.round((k * fr.den * S) / fr.num)) <= 1;
      assert.ok(tidy, `${ctx}：起点 ${s} 不在帧上`);
    }
  }
  assert.ok(ok > 5000 && replaced > 100 && thrown > 1000, `覆盖不够 ok=${ok} replaced=${replaced} thrown=${thrown}`);
});
const ops_new = (ops: Op[]) => ops.filter((o) => o.op === 'add_track').length;

test('拖进来的素材范围：范围不合法（负数、倒过来、超出素材长度、非整数）一律拒绝；合法的片段长度正好是 b-a', () => {
  for (let seed = 1; seed <= 20000; seed++) {
    const r = rng(seed * 3);
    const p = { name: 'p', stage: { width: 1080, height: 1920, fps: { num: 30, den: 1 } }, tracks: [{ id: 'm', kind: 'video', main: true, clips: [] }, { id: 'a', kind: 'audio', clips: [] }] } as unknown as Project;
    const dur = pick(r, [undefined, 10 * S, 3 * S]);
    const kind = pick(r, ['video', 'audio'] as const);
    const a = pick(r, [-1, 0, 5, S, 2 * S, 1.5, int(r, 0, 12 * S)]), b = pick(r, [0, 5, S, 2 * S, 9 * S, 11 * S, a + 1, a - 1, int(r, 0, 12 * S)]);
    const d: Dragged = { from: 'media', item: { path: '/v', name: 'v', kind, duration: dur, hasAudio: true, size: 1, addedAt: 0 }, range: [a, b] };
    const valid = Number.isSafeInteger(a) && Number.isSafeInteger(b) && a >= 0 && b > a && !(dur != null && b > dur);
    const hit: DropHit = { track: null, band: 'body' };
    let got;
    try { got = dropOps(p, d, 0, hit, () => 'N'); } catch { assert.ok(!valid, `合法范围被拒绝 ${a}..${b} dur=${dur} kind=${kind}`); continue; }
    assert.ok(valid, `不合法的范围被放行了 ${a}..${b} dur=${dur} kind=${kind}`);
    const clip = ('ops' in got ? got.ops : []).find((o) => o.op === 'add_clip' || o.op === 'insert_clip')!.clip as Clip;
    assert.equal(clip.src_out - (clip.src_in ?? 0), b - a);
    assert.equal(clipLen(clip), b - a);
  }
});

test('素材时长为 0 的视频拖进来：不该放出零长度片段', () => {
  const p = { name: 'p', stage: { width: 1080, height: 1920, fps: { num: 30, den: 1 } }, tracks: [{ id: 'm', kind: 'video', main: true, clips: [] }] } as unknown as Project;
  const d: Dragged = { from: 'media', item: { path: '/v.mp4', name: 'v', kind: 'video', duration: 0, hasAudio: false, size: 1, addedAt: 0 } };
  const ops = opsToAdd(p, d, 0, () => 'N');
  const c = ops.find((o) => o.op === 'insert_clip')!.clip as Clip;
  assert.ok(c.src_out > (c.src_in ?? 0), `长度 ${c.src_out - (c.src_in ?? 0)}`);
  assert.equal(c.src_out, STILL_LEN);
  assert.equal(c.source.duration, undefined);
  const drop = dropOps(p, d, 0, { track: 'm', band: 'body' }, () => 'N');
  assert.ok('ops' in drop);
  assert.deepEqual(drop.ops.find((o) => o.op === 'add_clip')!.clip, c);
});

test('报错话都在字典里：ops 用到的键中英都有', () => {
  for (const k of ['common.ops.defaultText', 'common.ops.noPictureFilter', 'common.ops.stickerAnim', 'common.ops.noPictureAnim', 'common.ops.needTwo', 'common.ops.locked', 'common.ops.dropOnPicture', 'common.ops.dropOnCut', 'common.ops.sameFile', 'editor.tl.cantDrop'] as Key[]) {
    assert.ok((TABLES.zh as Record<string, string>)[k], `缺中文 ${k}`);
    assert.ok((TABLES.en as Record<string, string | undefined>)[k]?.trim(), `缺英文 ${k}`);
  }
});
