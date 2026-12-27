import test from 'node:test';
import assert from 'node:assert/strict';
import { maskedClips } from './maskedClips.ts';
import type { Clip, Track } from '../editor/types.ts';

function rng(seed: number) { let x = (seed | 0) || 1; return () => { x ^= x << 13; x ^= x >>> 17; x ^= x << 5; return (x >>> 0) / 4294967296; }; }
const int = (r: () => number, lo: number, hi: number) => lo + Math.floor(r() * (hi - lo + 1));
const pick = <T,>(r: () => number, xs: readonly T[]): T => xs[Math.floor(r() * xs.length)]!;

let counter = 0;
function genClip(r: () => number, depth: number): Clip {
  const kind = depth < 3 && r() < 0.25 ? 'compound' : pick(r, ['video', 'image', 'audio', 'text']);
  const id = `id${++counter}`;
  const source: Record<string, unknown> = kind === 'compound' ? { type: 'compound', tracks: genTracks(r, depth + 1) }
    : kind === 'text' ? { type: 'text', text: 'x' }
    : { type: kind, path: pick(r, ['/a/b/素材.mp4', '/x.mp4', 'rel/y.mov', '/空 格/z.mp4', '/dir/', '', '/a/b/素材.mp4']) };
  return { id, name: pick(r, ['', '', '片段A', '片段B', '素材.mp4']), source, start: 0, src_out: 1, face_mask: r() < 0.4 ? { regions: [] } : undefined } as unknown as Clip;
}
function genTracks(r: () => number, depth: number): Track[] {
  return Array.from({ length: int(r, 0, 3) }, (_, i) => ({ id: `t${depth}${i}`, kind: 'video', clips: Array.from({ length: int(r, 0, 4) }, () => genClip(r, depth)) } as unknown as Track));
}

function model(tracks: Track[], others: Track[][]): string[] {
  const flat: Clip[] = [];
  const dfs = (ts: Track[]) => { for (const t of ts) for (const c of t.clips) { flat.push(c); if (c.source.type === 'compound') dfs((c.source as unknown as { tracks: Track[] }).tracks); } };
  dfs(tracks); others.forEach(dfs);
  const names: string[] = [];
  for (const c of flat) {
    if (!(c as unknown as { face_mask?: unknown }).face_mask) continue;
    const path = (c.source as { path?: unknown }).path;
    const file = typeof path === 'string' ? path.split('/').pop() : '';
    const name = c.name || file || c.id;
    if (!names.includes(name)) names.push(name);
  }
  return names;
}

test('点名打码片段：跟前序遍历的独立模型一致；不重名；复合片段里面的和别的时间线的也算；不改传进去的东西', () => {
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed * 104729);
    const tracks = genTracks(r, 0), others = Array.from({ length: int(r, 0, 2) }, () => genTracks(r, 0));
    const before = JSON.stringify([tracks, others]);
    const got = maskedClips(tracks, others);
    const ctx = `seed ${seed}`;
    assert.deepEqual(got, model(tracks, others), ctx);
    assert.equal(new Set(got).size, got.length, `${ctx}：有重名`);
    assert.ok(got.every((n) => n.length > 0), `${ctx}：名字是空的`);
    assert.equal(JSON.stringify([tracks, others]), before, `${ctx}：改了传进去的东西`);
    assert.deepEqual(maskedClips(tracks), model(tracks, []), `${ctx}：不带 others 只看眼前这条`);
  }
});

test('点名打码片段：取名顺序是 名字、文件名、id；没打码的不点名', () => {
  const mk = (id: string, name: string, path: string | undefined, mask: boolean): Clip => ({ id, name, source: path === undefined ? { type: 'text' } : { type: 'video', path }, start: 0, src_out: 1, ...(mask ? { face_mask: {} } : {}) } as unknown as Clip);
  const trk = (clips: Clip[]): Track => ({ id: 't', kind: 'video', clips } as unknown as Track);
  assert.deepEqual(maskedClips([trk([mk('1', '甲', '/a/b.mp4', true), mk('2', '', '/a/c.mp4', true), mk('3', '', undefined, true), mk('4', '乙', '/a/d.mp4', false)])]), ['甲', 'c.mp4', '3']);
  assert.deepEqual(maskedClips([]), []);
});
