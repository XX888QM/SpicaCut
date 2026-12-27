import { test } from 'node:test';
import assert from 'node:assert/strict';
import { dropOps, clipLen, type DropHit } from '../lib/ops.ts';
import type { Clip, Dragged, Op, Project, Track } from '../api/types.ts';
import { rng, type Rng } from './propsKit.ts';

const S = 1_000_000;
const kinds = ['video', 'audio', 'text', 'sticker'] as const;
function project(r: Rng): Project {
  const tracks: Track[] = [];
  let seq = 0;
  const n = r.int(1, 5);
  for (let i = 0; i < n; i++) {
    const kind = i === 0 ? 'video' : r.pick(kinds);
    const clips: Clip[] = [];
    let at = r.int(0, 3) * S;
    for (let k = r.int(0, 3); k > 0; k--) {
      const len = r.int(1, 5) * S, id = `c${seq++}`;
      clips.push({ id, start: at, src_in: 0, src_out: len, source: kind === 'audio' ? { type: 'audio', path: `a${id}` } : kind === 'text' ? { type: 'text', text: id } : kind === 'sticker' ? { type: 'sticker', name: id } : { type: 'video', path: `v${id}` } } as Clip);
      at += len + (r.chance(0.5) ? r.int(1, 3) * S : 0);
    }
    tracks.push({ id: `t${i}`, kind, ...(i === 0 ? { main: true } : {}), ...(r.chance(i === 0 ? 0.1 : 0.2) ? { locked: true } : {}), clips } as Track);
  }
  return { name: 'x', stage: { width: 1080, height: 1920, fps: { num: 30, den: 1 } }, settings: { magnet: r.chance(0.4), linkage: false }, tracks } as unknown as Project;
}
const media = (r: Rng): Dragged => {
  const kind = r.pick(['video', 'image', 'audio'] as const);
  return { from: 'media', item: { path: `/素材/${r.int(0, 3)}.${kind}`, name: '素材', kind, duration: kind === 'image' ? undefined : r.int(1, 6) * S, hasAudio: true, size: 1, addedAt: 0 } } as unknown as Dragged;
};
let nid = 0;
const newId = () => `new${++nid}`;
type Placed = Op & { op: 'add_clip' | 'insert_clip'; track: string; at: number; clip: { start: number } };
const onFrame = (at: number) => Math.round((Math.round((at * 30) / S) * S) / 30);

const cover = { thrown: 0, replace: 0, placed: 0, fresh: 0 };
test('B086 拖素材到时间线：不管落在哪（轨上空处、片段前后中间、轨的上下边、所有轨的上面下面），要么说人话拒绝（{code,message}），要么放出的片段一定落在「收得下它、没锁、存在」的轨上，新开的轨种类对得上，起点不小于 0', () => {
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed);
    const p = project(r), d = media(r);
    const at = r.int(-2, 20) * S + r.int(0, 33_000);
    const row = r.chance(0.15) ? undefined : r.pick(p.tracks);
    const under = row && row.clips.length && r.chance(0.5) ? r.pick(row.clips) : undefined;
    const hit: DropHit = { track: row?.id ?? null, band: row ? r.pick(['body', 'body', 'above', 'below'] as const) : r.pick(['above', 'below'] as const), ...(under ? { clip: { id: under.id, zone: r.pick(['replace', 'before', 'after'] as const) } } : {}) };
    let out: ReturnType<typeof dropOps>;
    try { out = dropOps(p, d, at, hit, newId); } catch (e) {
      assert.ok(e && typeof e === 'object' && 'code' in e && typeof (e as Record<string, unknown>).message === 'string', `seed ${seed}: 抛出了不是 {code,message} 的东西 ${e}`);
      cover.thrown++;
      continue;
    }
    const ctx = `seed ${seed}: ${JSON.stringify(d.item)} at=${at} hit=${JSON.stringify(hit)}`;
    if ('replace' in out) {
      cover.replace++;
      const target = p.tracks.flatMap((t) => t.clips.map((c) => ({ c, t }))).find((x) => x.c.id === out.replace.clip)!;
      assert.ok(target && !target.t.locked && under?.id === target.c.id && hit.clip!.zone === 'replace', `${ctx}: 换素材压的不是指针下那段、或在锁着的轨上`);
      const picture = ['video', 'image', 'freeze'].includes(target.c.source.type), pic = d.item.kind !== 'audio';
      assert.ok(picture === pic || (target.c.source.type === 'audio' && out.replace.source.type === 'audio'), `${ctx}: 画面跟声音互换`);
      continue;
    }
    const made = new Map<string, Track['kind']>();
    for (const o of out.ops) if (o.op === 'add_track') made.set(o.id as string, o.kind as Track['kind']);
    cover.placed++; if (made.size) cover.fresh++;
    const placed = out.ops.filter((o): o is Placed => o.op === 'add_clip' || o.op === 'insert_clip');
    assert.equal(placed.length, 1, `${ctx}: 应该正好放一个片段 ${JSON.stringify(out.ops)}`);
    for (const o of placed) {
      const real = p.tracks.find((t) => t.id === o.track);
      const kind = real?.kind ?? made.get(o.track);
      assert.ok(kind, `${ctx}: 放进了不存在的轨 ${o.track}`);
      if (real) assert.ok(!real.locked, `${ctx}: 放进了锁着的轨`);
      const ok = d.item.kind === 'audio' ? kind === 'audio' : kind === 'video' || (d.item.kind === 'image' && kind === 'sticker');
      assert.ok(ok, `${ctx}: ${d.item.kind} 放进了 ${kind} 轨`);
      const start = o.op === 'add_clip' ? o.clip.start : o.at;
      assert.ok(start >= 0 && Number.isFinite(start), `${ctx}: 起点 ${start}`);
    }
    const ids = [...made.keys()];
    assert.equal(new Set(ids).size, ids.length, `${ctx}: 新轨编号重复`);
    for (const o of out.ops) if (!('track' in o) || o.op === 'add_track' || o.op === 'remove_track') continue; else assert.ok(p.tracks.some((t) => t.id === o.track) || made.has(o.track as string), `${ctx}: ${o.op} 指向不存在的轨`);
  }
});

test('B086 上一条的覆盖：各种结果都真的出现过', () => {
  assert.ok(cover.placed > 800 && cover.fresh > 100 && cover.replace > 20 && cover.thrown > 50, JSON.stringify(cover));
});

test('B086 落在画中画轨的空处就放在那条轨的落点（对齐到帧），不再一律插进主轨；落点被占才在旁边新开一条', () => {
  let hits = 0;
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed);
    const p = project(r);
    p.settings = { magnet: false, linkage: false } as never;
    const d = media(r);
    if (d.from !== 'media' || d.item.kind === 'audio') continue;
    const row = p.tracks.find((t, i) => i > 0 && t.kind === 'video' && !t.locked);
    if (!row) continue;
    const at = r.int(0, 20) * S + r.int(0, 33_000);
    const len = (d.item as { kind: string; duration?: number }).kind === 'image' ? 3 * S : (d.item as { duration: number }).duration;
    const a = Math.max(0, onFrame(at));
    const free = row.clips.every((c) => c.start + clipLen(c) <= a || c.start >= a + len);
    const out = dropOps(p, d, at, { track: row.id, band: 'body' }, newId);
    assert.ok('ops' in out, `seed ${seed}`);
    const ops = (out as { ops: Op[] }).ops.filter((o) => o.op !== 'set_project');
    hits++;
    if (free) {
      assert.deepEqual(ops.map((o) => [o.op, (o as { track?: string }).track]), [['add_clip', row.id]], `seed ${seed}: 空处没放在画中画轨 ${row.id}：${JSON.stringify(ops)}`);
      assert.equal((ops[0] as Placed).clip.start, a, `seed ${seed}: 落点没对齐到帧`);
    } else {
      assert.deepEqual(ops.map((o) => o.op), ['add_track', 'add_clip'], `seed ${seed}: 被占了应在旁边新开一条`);
      assert.notEqual(ops[1]!.track, row.id);
    }
  }
  assert.ok(hits > 300, `生成的画中画轨场景太少 ${hits}`);
});

test('B086 压在片段两头：插在它前面（起点）或后面（终点）；压在中间：同种类换素材，同一个文件不换；锁着的轨一律拒绝', () => {
  let n = 0;
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed);
    const p = project(r);
    const row = p.tracks.find((t, i) => i > 0 && t.kind === 'video' && t.clips.length);
    if (!row) continue;
    const under = r.pick(row.clips);
    const d = media(r);
    if (d.from !== 'media' || d.item.kind === 'audio') continue;
    const zone = r.pick(['before', 'after', 'replace'] as const);
    const at = under.start + S / 2;
    let out: ReturnType<typeof dropOps> | undefined, err: { code: string } | undefined;
    try { out = dropOps(p, d, at, { track: row.id, band: 'body', clip: { id: under.id, zone } }, newId); } catch (e) { err = e as { code: string }; }
    n++;
    if (row.locked) { assert.equal(err?.code, 'invalid', `seed ${seed}: 锁着的轨没拒绝`); continue; }
    assert.ok(out, `seed ${seed}: 不该拒绝 ${JSON.stringify(err)}`);
    if (zone === 'replace') { if ('replace' in out!) assert.equal(out.replace.clip, under.id); else assert.fail(`seed ${seed}: 压中间应是换素材`); }
    else {
      const ins = (out as { ops: Op[] }).ops.find((o) => o.op === 'insert_clip') as Placed | undefined;
      assert.ok(ins && ins.track === row.id, `seed ${seed}: 压两头应插在这条轨 ${JSON.stringify(out)}`);
      assert.equal(ins!.at, zone === 'before' ? under.start : under.start + clipLen(under), `seed ${seed}: 插入点`);
    }
  }
  assert.ok(n > 300);
});

test('B086 落在锁着的主轨（开磁吸、空处、片段中间）一律拒绝，不往里放', () => {
  for (let seed = 1; seed <= 1500; seed++) {
    const r = rng(seed);
    const p = project(r);
    const main = p.tracks[0]!;
    main.locked = true;
    (p.settings as { magnet?: boolean }).magnet = r.chance(0.7);
    const d = media(r);
    if (d.from === 'media' && d.item.kind === 'audio') continue;
    const at = r.int(0, 20) * S + r.int(0, 33_000);
    const hit: DropHit = { track: main.id, band: 'body' };
    let out: ReturnType<typeof dropOps> | undefined, err: unknown;
    try { out = dropOps(p, d, at, hit, newId); } catch (e) { err = e; }
    const ctx = `seed ${seed}: ${JSON.stringify(d.item)} at=${at} magnet=${(p.settings as { magnet?: boolean }).magnet}`;
    if (err) { assert.ok(typeof err === 'object' && err && 'code' in err, `${ctx}: 抛的不是 {code,message}`); continue; }
    const into = out && 'ops' in out ? out.ops.filter((o) => o.track === main.id && (o.op === 'add_clip' || o.op === 'insert_clip')) : [];
    assert.equal(into.length, 0, `${ctx}: 往锁着的主轨里放了 ${JSON.stringify(into)}`);
  }
});
