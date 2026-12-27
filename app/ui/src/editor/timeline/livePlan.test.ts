import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { Clip, Op, Project, Track } from '../types.ts';
import { representatives, script } from './livePlan.ts';

const clip = (id: string, start = 0, len = 100): Clip =>
  ({ id, start, len, src_in: 0, src_out: len, source: { type: 'video', path: id } });
const draft = (...tracks: Track[]): Project => ({
  version: 1, name: '', stage: { width: 640, height: 480, fps: { num: 30, den: 1 } },
  settings: { magnet: false, linkage: false }, tracks,
});
const main = (...clips: Clip[]): Track => ({ id: 'main', kind: 'video', main: true, clips });
const plan = (before: Project, project: Project, ops: Op[], created: string[] = [], notes: string[] = []) =>
  script(before, { project, ops, created, notes, revision: 1, by: 'mcp' });

test('同一批分割、跨轨移动和调音量分别取旧刀口、最终位置和实际片长', () => {
  const audio: Track = { id: 'a', kind: 'audio', clips: [{ ...clip('a1'), source: { type: 'audio', path: 'a' } }] };
  const before = draft(main(clip('v2')), { id: 'x', kind: 'video', clips: [clip('x2')] }, audio);
  const after = draft(main(clip('v2', 0, 40), clip('right', 40, 60)), { id: 'new', kind: 'video', clips: [clip('x2', 120)] }, audio);
  const { steps, origin } = plan(before, after, [
    { op: 'add_track', id: 'new', kind: 'video' }, { op: 'split', clip: 'v2', at: 40 },
    { op: 'move', clip: 'x2', start: 120, track: 'new' }, { op: 'set', clip: 'a1', path: '/audio/volume', value: 0.4 },
  ], ['new', 'right']);
  assert.deepEqual(steps.map(s => [s.task, s.track, s.from, s.to]), [
    ['split', 'main', 40, 40], ['move', 'new', 120, 220], ['volume', 'a', 0, 100],
  ]);
  assert.deepEqual(origin.get('right'), { track: 'main', start: 40 });
});

test('配音和多条字幕同批建轨，创建列表中的轨道不会冒充片段', () => {
  const voice: Clip = { ...clip('c1'), source: { type: 'audio', path: 'a' } };
  const cues = Array.from({ length: 20 }, (_, i) => ({ start: i * 5, end: i * 5 + 5, text: String(i) }));
  const clips: Clip[] = cues.map(q => ({ ...clip('s' + q.text, q.start, 5), source: { type: 'cue', text: q.text } }));
  const after = draft(main(), { id: 'dub1', kind: 'audio', clips: [voice] }, { id: 'dubcap1', kind: 'caption', clips });
  const ops: Op[] = [
    { op: 'add_track', id: 'dub1', kind: 'audio' }, { op: 'add_clip', track: 'dub1', clip: { ...voice, id: '' } },
    { op: 'add_track', id: 'dubcap1', kind: 'caption' },
    ...cues.map(cue => ({ op: 'add_cue' as const, track: 'dubcap1', cue })),
  ];
  const { steps } = plan(draft(main()), after, ops, ['dub1', 'c1', 'dubcap1', ...clips.map(c => c.id)], ops.map(() => 'narration'));
  assert.equal(steps.length, 10);
  assert.ok(steps.every(s => s.kind === 'insert' && s.note === 'narration'));
  assert.ok(steps.some(s => s.task === 'voice' && s.clip === 'c1'));
  assert.deepEqual(steps.filter(s => s.task === 'caption').map(s => s.clip).filter(id => id === 's0' || id === 's19'), ['s0', 's19']);
  const replacement = plan(draft(main()), after, [{ op: 'set_cues', track: 'dubcap1', cues }]).steps;
  assert.equal(replacement.length, 10);
  assert.equal(replacement.at(-1)?.clip, 's19');
  const merged = representatives([...replacement, steps[0]!]);
  assert.equal(merged.length, 10);
  assert.ok(merged.some(s => s.clip === 'c1'));
});

test('分割后立即删右半段仍能在旧稿标红，后续剪切能换算回原来的时间', () => {
  const before = draft(main(clip('v')));
  const { steps, origin } = plan(before, draft(main(clip('v', 0, 60))), [
    { op: 'split', clip: 'v', at: 60 }, { op: 'delete', clips: ['right'] },
  ], ['right']);
  assert.deepEqual(steps.map(s => [s.task, s.from, s.to]), [['split', 60, 60], ['delete', 60, 100]]);
  assert.equal(origin.size, 0);
  const cuts = plan(before, draft(main()), [
    { op: 'cut_range', start: 10, end: 30 }, { op: 'cut_range', start: 40, end: 50 },
  ]);
  assert.deepEqual(cuts.steps.map(s => [s.from, s.to]), [[10, 30], [60, 70]]);
});

test('口播逆序剪切只标记相交且没锁的轨道，理由跟操作对应', () => {
  const before = draft(main(clip('v')), { id: 'x', kind: 'video', clips: [clip('x1', 20, 20)] },
    { id: 'y', kind: 'video', locked: true, clips: [clip('y1')] });
  const { steps } = plan(before, draft(main()), [
    { op: 'cut_range', start: 40, end: 70 }, { op: 'cut_range', start: 10, end: 30 },
  ], [], ['pause', 'repeat']);
  assert.deepEqual(steps.map(s => [s.track, s.from, s.to, s.note]), [
    ['main', 40, 70, 'pause'], ['main', 10, 30, 'repeat'], ['x', 20, 30, 'repeat'],
  ]);
});

test('在本机确认连续口播剪切时，按合拢后的实际接缝落点，不高亮留下的画面', () => {
  const before = draft(main(clip('spoken')));
  const after = draft(main(clip('spoken', 0, 10), clip('second', 10, 10), clip('end', 20, 30)));
  const { steps } = script(before, { revision: 2, project: after, by: 'ui', created: ['end', 'second'],
    ops: [{ op: 'cut_range', start: 40, end: 70 }, { op: 'cut_range', start: 10, end: 30 }] });
  assert.deepEqual(steps.map(s => [s.kind, s.from, s.to]), [['cut', 20, 20], ['cut', 10, 10]]);
});

test('合拢后再裁头和分割仍对应旧画面，空理由交给界面本地化', () => {
  const before = draft(main(clip('a'), clip('b', 100)));
  before.settings.magnet = true;
  const after = draft(main(clip('b', 0, 30), clip('c', 30, 50)));
  const { steps, origin } = plan(before, after, [
    { op: 'delete', clips: ['a'] }, { op: 'trim', clip: 'b', edge: 'start', to: 20 },
    { op: 'split', clip: 'b', at: 30 },
  ], ['c'], ['', 'head']);
  assert.deepEqual(steps.map(s => [s.kind, s.from, s.to, s.note]), [
    ['strike', 0, 100, undefined], ['strike', 100, 120, 'head'], ['cut', 150, 150, undefined],
  ]);
  assert.deepEqual(origin.get('c'), { track: 'main', start: 150 });
});

test('只改项目设置、空快照和找不到的片段都不造落点', () => {
  const p = draft(main());
  assert.deepEqual(plan(p, p, []).steps, []);
  assert.deepEqual(plan(p, p, [{ op: 'set_project', path: '/name', value: 'x' }, { op: 'move', clip: 'gone', start: 10 }]).steps, []);
});

test('顺剪和倒剪的跨刀右半段都从原轨原画面合拢，锁轨和仅裁头的片段不产生来源', () => {
  const locked: Track = { id: 'lock', kind: 'video', locked: true, clips: [clip('frozen')] };
  const before = draft(main(clip('v')), { id: 'b', kind: 'video', clips: [clip('b1', 20, 80)] }, locked);
  const after = draft(main(clip('v', 0, 10), clip('mid', 10, 10), clip('tail', 20, 30)),
    { id: 'b', kind: 'video', clips: [clip('b1', 10, 10), clip('b2', 20, 30)] }, locked);
  const first = { op: 'cut_range' as const, start: 10, end: 30 };
  const forward = plan(before, after, [first, { op: 'cut_range', start: 20, end: 50 }], ['mid', 'tail', 'b2']);
  const reverse = plan(before, after, [{ op: 'cut_range', start: 40, end: 70 }, first], ['tail', 'b2', 'mid']);
  const expected = new Map([
    ['mid', { track: 'main', start: 30 }], ['tail', { track: 'main', start: 70 }], ['b2', { track: 'b', start: 70 }],
  ]);
  assert.deepEqual(forward.origin, expected);
  assert.deepEqual(reverse.origin, expected);
});

test('同轨连续分割和合拢，删除任意半段都保留下一刀的来源', () => {
  const before = draft(main(clip('v')));
  before.settings.magnet = true;
  const split = { op: 'split' as const, clip: 'v', at: 60 };
  const left = plan(before, draft(main(clip('v', 0, 30), clip('kept', 30, 30))), [
    split, { op: 'delete', clips: ['gone'] }, { op: 'split', clip: 'v', at: 30 },
  ], ['gone', 'kept']);
  assert.deepEqual(left.steps.map(s => [s.kind, s.from, s.to]), [['cut', 60, 60], ['strike', 60, 100], ['cut', 30, 30]]);
  assert.deepEqual(left.origin.get('kept'), { track: 'main', start: 30 });
  const right = plan(before, draft(main(clip('r', 0, 20), clip('kept', 20, 20))), [
    split, { op: 'delete', clips: ['v'] }, { op: 'split', clip: 'r', at: 20 },
  ], ['r', 'kept']);
  assert.deepEqual(right.steps.map(s => [s.kind, s.from, s.to]), [['cut', 60, 60], ['strike', 0, 60], ['cut', 80, 80]]);
  assert.deepEqual(right.origin.get('kept'), { track: 'main', start: 80 });
});

test('光标只取十处，未抽到的刀口也要合拢', () => {
  const clips = Array.from({ length: 24 }, (_, i) => clip('v' + i, i * 3, 3));
  const after = clips.flatMap((c, i) => [clip(c.id, i * 2, 1), clip('r' + i, i * 2 + 1, 1)]);
  const ops = clips.map((_, i) => ({ op: 'cut_range' as const, start: i * 2 + 1, end: i * 2 + 2 }));
  const { steps, origin } = plan(draft(main(...clips)), draft(main(...after)), ops, clips.map((_, i) => 'r' + i));
  assert.equal(steps.length, 10);
  assert.equal(origin.size, clips.length);
  clips.forEach((c, i) => assert.equal(origin.get('r' + i)?.start, c.start + 2));
});

test('本机按拍子排画面指向最终裁剪边界，不圈删除前的区间', () => {
  const before = draft(main(clip('v'), clip('old', 100)));
  before.settings.magnet = true;
  const { steps } = script(before, { by: 'ui', revision: 2, created: [], project: draft(main(clip('v', 0, 40))),
    ops: [{ op: 'trim', edge: 'end', clip: 'v', to: 40, ripple: true }, { op: 'delete', clips: ['old'] }] });
  assert.deepEqual(steps.map(s => [s.kind, s.task, s.from, s.to]), [['cut', 'trim', 40, 40]]);
});

test('两刀之后才删除第一刀的右段，红条仍只标在被删区间', () => {
  const { steps, origin } = plan(draft(main(clip('a'))), draft(main(clip('a', 0, 30), clip('c', 30, 30))), [
    { op: 'split', clip: 'a', at: 60 }, { op: 'split', clip: 'a', at: 30 }, { op: 'delete', clips: ['b'] },
  ], ['b', 'c']);
  assert.deepEqual(steps.map(s => [s.kind, s.from, s.to]), [['cut', 60, 60], ['cut', 30, 30], ['strike', 60, 100]]);
  assert.deepEqual(origin.get('c'), { track: 'main', start: 30 });
});

test('裁短左段再切右段，刀口加回同源片段合拢的长度', () => {
  const { steps, origin } = plan(draft(main(clip('a'))), draft(main(clip('a',0,40), clip('b',40,10), clip('c',50,30))), [
    { op: 'split', clip: 'a', at: 60 }, { op: 'trim', clip: 'a', edge: 'end', to: 40, ripple: true },
    { op: 'split', clip: 'b', at: 50 },
  ], ['b', 'c']);
  assert.equal(steps.at(-1)?.from, 70);
  assert.equal(origin.get('c')?.start, 70);
});

test('剪切接缝处再插入新素材，原右段合拢且新素材自己落位', () => {
  const { steps, origin } = plan(draft(main(clip('a'))), draft(main(clip('a',0,20), clip('x',20,10), clip('b',30,60))), [
    { op: 'cut_range', start: 20, end: 40 }, { op: 'insert_clip', track: 'main', at: 20, clip: clip('', 0, 10) },
  ], ['b', 'x']);
  assert.deepEqual([...origin], [['b', { track: 'main', start: 40 }]]);
  assert.deepEqual(steps.filter(s => s.kind === 'insert').map(s => s.clip), ['x']);
});
