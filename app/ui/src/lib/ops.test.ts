import { test } from 'node:test';
import assert from 'node:assert/strict';
import { clipLen, mainClipAt, opsToAdd } from './ops.ts';
import type { Project } from '../api/types.ts';

const S = 1_000_000;
const p = (): Project => ({
  name: 'x', stage: { width: 1080, height: 1920, fps: { num: 30, den: 1 } },
  tracks: [
    { id: 't1', kind: 'video', main: true, clips: [
      { id: 'c1', start: 0, src_in: 0, src_out: 4 * S, source: { type: 'video', path: 'a' } },
      { id: 'c2', start: 4 * S, src_in: S, src_out: 5 * S, speed: { constant: 2 }, source: { type: 'video', path: 'a' } },
    ] },
    { id: 't2', kind: 'audio', clips: [{ id: 'c3', start: 0, src_in: 0, src_out: 10 * S, source: { type: 'audio', path: 'm' } }] },
  ],
});
let n = 0;
const id = () => `tn${++n}`;

test('片段长度算倍速', () => {
  assert.equal(clipLen(p().tracks[0]!.clips[1]!), 2 * S);
  assert.equal(mainClipAt(p(), 4 * S)?.id, 'c2', '接缝上算后一段');
  assert.equal(mainClipAt(p(), 9 * S), undefined);
});

test('视频插到主轨播放头', () => {
  const ops = opsToAdd(p(), { from: 'media', item: { path: '/v.mp4', name: '门头', kind: 'video', duration: 5 * S, hasAudio: true, size: 1, addedAt: 0 } }, 2 * S, id);
  assert.deepEqual(ops.map((o) => o.op), ['insert_clip']);
  assert.equal(ops[0]!.track, 't1');
  assert.equal(ops[0]!.at, 2 * S);
});

test('音频轨被占就新开一条', () => {
  const ops = opsToAdd(p(), { from: 'library', item: { id: 'a', group: '音乐', name: '歌', kind: 'audio', ref: '/m.mp3', duration: 3 * S } }, 2 * S, id);
  assert.deepEqual(ops.map((o) => o.op), ['add_track', 'add_clip']);
  assert.equal(ops[0]!.kind, 'audio');
  assert.equal(ops[1]!.track, ops[0]!.id);
  const later = opsToAdd(p(), { from: 'library', item: { id: 'a', group: '音乐', name: '歌', kind: 'audio', ref: '/m.mp3', duration: 3 * S } }, 10 * S, id);
  assert.deepEqual(later.map((o) => o.op), ['add_clip'], '空出来了就用原来那条');
});

test('滤镜给播放头下那段，没有就说人话', () => {
  const f = { from: 'library' as const, item: { id: 'f', group: '人像', name: '清透', kind: 'filter' as const, ref: '清透' } };
  assert.equal(opsToAdd(p(), f, S, id)[0]!.clip, 'c1');
  assert.throws(() => opsToAdd(p(), f, 50 * S, id), (e: { message: string }) => e.message.includes('播放头'));
});

test('转场在第一段上就给第二段', () => {
  const t = { from: 'library' as const, item: { id: 't', group: '基础', name: '叠化', kind: 'transition' as const, ref: '叠化' } };
  assert.equal(opsToAdd(p(), t, S, id)[0]!.clip, 'c2');
});

test('转场时长用素材库的、不超过短的那段；动画加到播放头下那段', () => {
  const t = { from: 'library' as const, item: { id: 't', group: '基础', name: '叠化', kind: 'transition' as const, ref: 'dissolve', duration: 800_000 } };
  assert.equal(opsToAdd(p(), t, S, id)[0]!.duration, 800_000);
  assert.equal(opsToAdd(p(), { ...t, item: { ...t.item, duration: 9 * S } }, S, id)[0]!.duration, 2 * S, '第二段只有 2 秒');
  const a = { from: 'library' as const, item: { id: 'a', group: '入场', name: '渐显', kind: 'animation' as const, ref: 'in-fade', duration: 500_000 } };
  assert.deepEqual(opsToAdd(p(), a, S, id), [{ op: 'set', clip: 'c1', path: '/visual/anim/in', value: { name: 'in-fade', duration: 500_000 } }]);
  assert.throws(() => opsToAdd(p(), { ...a, item: { ...a.item, ref: 'sticker-pop' } }, S, id), (e: { message: string }) => e.message.includes('贴纸'));
});

test('模板带上填好的素材和字', () => {
  const t = { from: 'library' as const, item: { id: 'tp', group: '汽车租车', name: '新车到店', kind: 'template' as const, ref: 'road', duration: 12 * S } };
  const fill = { media: [{ path: '/a.mp4', video: true, secs: 4 }], texts: { title: '星河租车' }, theme: 1 };
  const [op] = opsToAdd(p(), t, 0, id, fill);
  assert.equal(op!.op, 'insert_clip');
  const src = (op!.clip as { source: { template: string; params: unknown } }).source;
  assert.equal(src.template, 'road');
  assert.deepEqual(src.params, { fill });
  assert.deepEqual((opsToAdd(p(), t, 0, id)[0]!.clip as { source: { params: unknown } }).source.params, {}, '不填就空着，用模板自带的');
});

test('文字模板放成模板片段，花字还是文字片段', () => {
  const lib = (ref: string) => ({ from: 'library' as const, item: { id: ref, group: '标题', name: '竖条标题', kind: 'text' as const, ref } });
  const [add, ...rest] = opsToAdd(p(), lib('text:rail'), 2 * S, id).slice(-1);
  assert.equal(rest.length, 0);
  const src = (add as { clip: { source: Record<string, unknown>; start: number; src_out: number } }).clip;
  assert.equal(src.source.type, 'template');
  assert.equal(src.source.template, 'text:rail');
  assert.equal(src.start, 2 * S);
  assert.equal(src.src_out, 4 * S);
  const at = (group: string) => (opsToAdd(p(), { from: 'library', item: { id: 'text:x', group, name: 'x', kind: 'text', ref: 'text:x' } }, 0, id).slice(-1)[0] as { clip: { visual?: { transform: { y?: number } } } }).clip.visual?.transform.y;
  assert.equal(at('标题'), -576);
  assert.equal(at('底部条'), 422);
  assert.equal(at('促销'), undefined);
  const art = opsToAdd(p(), lib('gold'), 0, id).slice(-1)[0] as { clip: { source: Record<string, unknown> } };
  assert.equal(art.clip.source.type, 'text');
});

import { dropOps, type DropHit } from './ops.ts';

const q = (magnet = false): Project => ({
  ...p(), settings: { magnet },
  tracks: [
    p().tracks[0]!,
    { id: 'tv', kind: 'video', clips: [{ id: 'p1', start: S, src_in: 0, src_out: 2 * S, source: { type: 'image', path: 'pic.png' } }] },
    p().tracks[1]!,
  ],
});
const vid = { from: 'media' as const, item: { path: '/v.mp4', name: '门头', kind: 'video' as const, duration: 2 * S, hasAudio: true, size: 1, addedAt: 0 } };
const song = { from: 'media' as const, item: { path: '/s.m4a', name: '歌', kind: 'audio' as const, duration: 2 * S, hasAudio: true, size: 1, addedAt: 0 } };
const sticker = { from: 'library' as const, item: { id: 's', group: '圈点', name: '星星', kind: 'sticker' as const, ref: 'star' } };
const body = (track: string, clip?: DropHit['clip']): DropHit => ({ track, band: 'body', ...(clip ? { clip } : {}) });
const ops = (d: ReturnType<typeof dropOps>) => { assert.ok('ops' in d, JSON.stringify(d)); return d.ops; };

test('落在画中画轨的空处：就放在那条轨、落点（不再一律插主轨）', () => {
  const o = ops(dropOps(q(), vid, 5 * S, body('tv'), id));
  assert.deepEqual(o.map((x) => [x.op, x.track, (x.clip as { start: number }).start]), [['add_clip', 'tv', 5 * S]]);
});

test('那儿被占了：挨着那条往上新开一条；落点对齐到帧', () => {
  const o = ops(dropOps(q(), vid, 2 * S + 7, body('tv'), id));
  assert.deepEqual(o.map((x) => x.op), ['add_track', 'add_clip']);
  assert.equal(o[0]!.kind, 'video');
  assert.equal(o[0]!.at, 2, '画中画轨是第 1 层，新的放第 2 层（它上面）');
  assert.equal((o[1]!.clip as { start: number }).start, 2 * S, '对齐到帧');
});

test('主轨：磁吸开着插进最近的接缝（add_clip 交给 core 排）；关着空处放落点、被占在上面新开', () => {
  assert.deepEqual(ops(dropOps(q(true), vid, 3.5 * S, body('t1'), id)).map((x) => [x.op, x.track]), [['add_clip', 't1']]);
  assert.deepEqual(ops(dropOps(q(), vid, 7 * S, body('t1'), id)).map((x) => [x.op, x.track]), [['add_clip', 't1']]);
  const o = ops(dropOps(q(), vid, S, body('t1'), id));
  assert.deepEqual([o[0]!.op, o[0]!.at], ['add_track', 1]);
});

test('压着片段两头：插在它前 / 后；压着中间：换素材（画面换画面、声音换声音），同一个文件、锁着的说人话', () => {
  const before = ops(dropOps(q(), vid, S, body('t1', { id: 'c2', zone: 'before' }), id));
  assert.deepEqual(before.map((x) => [x.op, x.track, x.at]), [['insert_clip', 't1', 4 * S]]);
  const after = ops(dropOps(q(), vid, S, body('t1', { id: 'c1', zone: 'after' }), id));
  assert.equal(after[0]!.at, 4 * S);
  const r = dropOps(q(), vid, S, body('t1', { id: 'c1', zone: 'replace' }), id);
  assert.deepEqual(r, { replace: { clip: 'c1', source: { type: 'video', path: '/v.mp4', duration: 2 * S } } });
  const s = dropOps(q(), song, S, body('t2', { id: 'c3', zone: 'replace' }), id);
  assert.ok('replace' in s && s.replace.clip === 'c3' && s.replace.source.type === 'audio');
  const v2a = dropOps(q(), vid, S, body('t2', { id: 'c3', zone: 'replace' }), id);
  assert.ok('replace' in v2a && v2a.replace.source.type === 'audio', '视频的声音换到音频片段上');
  assert.ok('ops' in dropOps(q(), song, S, body('t1', { id: 'c1', zone: 'replace' }), id), '声音落在画面中间不换，放到声音轨');
  assert.throws(() => dropOps(q(), { ...vid, item: { ...vid.item, path: 'a' } }, S, body('t1', { id: 'c1', zone: 'replace' }), id), (e: { message: string }) => e.message.includes('就是这个素材'));
  const lk = q(); lk.tracks[1]!.locked = true;
  assert.throws(() => dropOps(lk, vid, 5 * S, body('tv'), id), (e: { message: string }) => e.message.includes('锁着'));
});

test('轨道上下边、所有轨道上面下面：在那儿新开一条', () => {
  assert.deepEqual(ops(dropOps(q(), vid, 0, { track: 'tv', band: 'above' }, id)).map((x) => [x.op, x.at]), [['add_track', 2], ['add_clip', undefined]]);
  assert.equal(ops(dropOps(q(), vid, 0, { track: 'tv', band: 'below' }, id))[0]!.at, 1);
  assert.equal(ops(dropOps(q(), song, 0, { track: 't2', band: 'above' }, id))[0]!.at, 2, '声音轨上边 = 排在它前面');
  assert.equal(ops(dropOps(q(), song, 0, { track: 't2', band: 'below' }, id))[0]!.at, 3);
  const top = ops(dropOps(q(), vid, 0, { track: null, band: 'above' }, id));
  assert.deepEqual([top[0]!.op, top[0]!.at], ['add_track', undefined]);
  assert.equal(ops(dropOps(q(), song, 20 * S, { track: null, band: 'below' }, id))[0]!.op, 'add_track');
});

test('种类不对放它自己那类轨：声音落在画面上进声音轨（空的用空的），贴纸落在主轨上不切主轨', () => {
  assert.deepEqual(ops(dropOps(q(), song, 20 * S, body('t1'), id)).map((x) => [x.op, x.track]), [['add_clip', 't2']]);
  assert.deepEqual(ops(dropOps(q(), song, S, body('tv'), id)).map((x) => x.op), ['add_track', 'add_clip'], '声音轨那儿被占，新开');
  const st = ops(dropOps(q(), sticker, S, body('t1'), id));
  assert.deepEqual([st[0]!.op, st[0]!.kind], ['add_track', 'sticker']);
});

test('滤镜、动画给指针下那段画面，转场给指针附近的接缝（不看播放头）', () => {
  const f = { from: 'library' as const, item: { id: 'f', group: '人像', name: '清透', kind: 'filter' as const, ref: '清透' } };
  assert.deepEqual(ops(dropOps(q(), f, 50 * S, body('tv', { id: 'p1', zone: 'replace' }), id)), [{ op: 'set', clip: 'p1', path: '/visual/filter', value: { name: '清透', intensity: 1 } }]);
  assert.throws(() => dropOps(q(), f, S, body('t2', { id: 'c3', zone: 'replace' }), id), (e: { message: string }) => e.message.includes('画面'));
  assert.throws(() => dropOps(q(), f, S, body('tv'), id));
  const a = { from: 'library' as const, item: { id: 'a', group: '入场', name: '渐显', kind: 'animation' as const, ref: 'in-fade', duration: 9 * S } };
  assert.deepEqual(ops(dropOps(q(), a, 0, body('tv', { id: 'p1', zone: 'before' }), id))[0]!.value, { name: 'in-fade', duration: 2 * S });
  const tr = { from: 'library' as const, item: { id: 't', group: '基础', name: '叠化', kind: 'transition' as const, ref: 'dissolve', duration: 800_000 } };
  assert.deepEqual(ops(dropOps(q(), tr, 0, { track: 't1', band: 'body', cut: 'c2' }, id)), [{ op: 'add_transition', clip: 'c2', kind: 'dissolve', duration: 800_000 }]);
  assert.throws(() => dropOps(q(), tr, 0, body('t1'), id), (e: { message: string }) => e.message.includes('接缝'));
});

test('源监视器拖入只放选中的素材区间，越界和已被删除的目标轨不写入', () => {
  const range: [number, number] = [S / 4, S];
  for (const d of [vid, song]) {
    const result = ops(dropOps(q(), { ...d, range }, 10 * S, body(d === vid ? 'tv' : 't2'), id));
    const c = result.at(-1)?.clip as { start: number; src_in: number; src_out: number };
    assert.deepEqual([c.start, c.src_in, c.src_out], [10 * S, ...range]);
    assert.throws(() => dropOps(q(), { ...d, range: [0, 3 * S] }, S, body('tv'), id));
    assert.throws(() => dropOps(q(), d, S, body('removed'), id));
  }
});

test('曲线慢放后拖到片段末端，按 Rust 回传的 8 秒插入，不从素材第 4 秒切开', () => {
  const draft = q(), main = draft.tracks[0]!;
  main.clips = [{ id: 'slow', source: { type: 'video', path: 'a' }, start: 0, src_in: 0, src_out: 4 * S, speed: { curve: [[0, 0.5], [1, 0.5]] }, len: 8 * S }];
  const op = ops(dropOps(draft, vid, 8 * S - 1, body(main.id, { id: 'slow', zone: 'after' }), id))[0]!;
  assert.deepEqual([op.op, op.track, op.at], ['insert_clip', main.id, 8 * S]);
  assert.equal(ops(dropOps(draft, vid, 6 * S, body(main.id), id))[0]!.op, 'add_track');
});
