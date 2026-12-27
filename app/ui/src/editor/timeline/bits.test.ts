import { test } from 'node:test';
import assert from 'node:assert/strict';
import { beatOps, gapsOf, moveInto, rateOf, savedClip, wordTicks } from './bits.ts';

const S = 1_000_000;
const c = (id: string, start: number, secs: number, speed = 1) => ({ id, start, src_in: 0, src_out: secs * S * speed, ...(speed !== 1 ? { speed: { constant: speed } } : {}), source: { type: 'video' as const, path: 'a' } });

test('空隙：片段之间空着的，第一段前面不算；乱序、叠着的、变速的都对', () => {
  assert.deepEqual(gapsOf({ clips: [c('b', 5 * S, 1), c('a', S, 2)] }), [[3 * S, 5 * S]]);
  assert.deepEqual(gapsOf({ clips: [c('a', 0, 4), c('b', 2 * S, 1), c('c', 6 * S, 1)] }), [[4 * S, 6 * S]], '叠着的按最远的尾巴');
  assert.deepEqual(gapsOf({ clips: [c('a', 0, 2, 2), c('b', 3 * S, 1)] }), [[2 * S, 3 * S]], '2 倍速 4 秒素材占 2 秒');
  assert.deepEqual(gapsOf({ clips: [c('a', 0, 2), c('b', 2 * S, 1)] }), [], '挨着的没有空隙');
  assert.deepEqual(gapsOf({ clips: [] }), []);
});

test('整片变速填的倍数：1.1、110%、x1.25、1.25倍；乱写的认不出', () => {
  assert.equal(rateOf('1.1'), 1.1);
  assert.equal(rateOf('110%'), 1.1);
  assert.equal(rateOf(' x1.25 '), 1.25);
  assert.equal(rateOf('1.25倍'), 1.25);
  assert.equal(rateOf('50 %'), 0.5);
  for (const bad of ['', 'abc', '-1', '0', '1.2.3', '%']) assert.equal(rateOf(bad), null, bad);
});

test('手动节拍在素材时间记账，按段增删，不动别的文件或用户标记', () => {
  const song = { ...c('song', 2 * S, 2, 2), src_in: S, src_out: 5 * S, reverse: true };
  const project = { markers: [{ id: 'beat-b', label: '节拍', at: 3 * S }, { id: 'user', label: '节拍', at: 3 * S }], meta: { beats: JSON.stringify({ marks: [{ id: 'beat-b', at: 1, src: 'b' }] }) } } as import('../types.ts').Project;
  const [op, save] = beatOps(project, song, 'add', 2.5 * S);
  assert.ok(op?.op === 'add_marker' && save?.op === 'set_project' && op.id);
  const marks = JSON.parse(String(save.value)).marks;
  assert.deepEqual(marks[1], { id: op.id, at: 4 * S, src: 'a' });
  project.markers!.push({ id: op.id, at: op.at, label: op.label });
  project.meta!.beats = String(save.value);
  assert.deepEqual(beatOps(project, song, 'add', 2.5 * S), []);
  const removed = beatOps(project, song, 'clear', 0);
  assert.deepEqual(removed[0], { op: 'remove_marker', marker: op.id });
  assert.ok(removed[1]?.op === 'set_project' && JSON.parse(String(removed[1].value)).marks.length === 1);
  assert.deepEqual(beatOps(project, song, 'remove', 3 * S), removed);
});

test('覆盖/插入只改目标区间，保留原 id 和编组，不用会连带删除其他片段的 delete，锁轨拒绝', () => {
  const a = { ...c('v', S, 2), link: 'group' }, from = { kind: 'video' as const, id: 'from', clips: [a] };
  const to = { kind: 'video' as const, id: 'to', clips: [c('neighbor', S, 5)] };
  for (const insert of [true, false]) {
    const ops = moveInto(a, from, to, 2 * S, insert);
    assert.deepEqual(ops.map((o) => o.op), ['add_track', 'move', 'remove_track', insert ? 'insert_clip' : 'overwrite_clip']);
    assert.deepEqual(ops.at(-1), { op: insert ? 'insert_clip' : 'overwrite_clip', track: 'to', at: 2 * S, clip: a });
    assert.deepEqual(moveInto(a, from, { ...to, locked: true }, 2 * S, insert), []);
  }
  assert.deepEqual(moveInto(a, from, to, 7 * S, false), [{ op: 'move', clip: 'v', track: 'to', start: 7 * S }]);
});

test('逐字时间按素材入点和倍速画，超出窗口或贴得太近不画', () => {
  const a = { ...c('v', 9 * S, 1, 2), src_in: S, src_out: 3 * S };
  const words = [0, S, S + 40_000, S + 100_000, 3 * S].map((start, i) => ({ start, text: String(i) }));
  assert.deepEqual(wordTicks(a, words, 100), [{ x: 0, text: '1' }, { x: 5, text: '3' }]);
});

test('收藏字幕固定源轨的字号和位置，单条自定义样式优先，跨草稿插入后不继承目标轨', () => {
  const style = (size: number, y: number) => ({ text: { size }, transform: { y } } as import('../types.ts').CaptionStyle);
  const track = { caption_style: style(78, 120) }, target = { caption_style: style(42, -380) };
  const cue = { ...c('sub', S, 2), source: { type: 'cue' as const, text: '店铺开门了' }, caption_style: null };
  const saved = savedClip(cue, track);
  track.caption_style.text.size = 99;
  const restored = JSON.parse(JSON.stringify(saved));
  assert.deepEqual(restored.caption_style ?? target.caption_style, style(78, 120));
  assert.equal(cue.caption_style, null);
  assert.deepEqual(savedClip({ ...cue, caption_style: style(50, 300) }, track).caption_style, style(50, 300));
  assert.equal(savedClip(c('v', S, 2), track).caption_style, undefined);
});
