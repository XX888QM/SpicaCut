import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mock } from '../../api/mock.ts';
import { correctText, readGlossary, saveGlossary } from '../../talk/glossary.ts';
import { replacementPlan, scopeOf, stylePlan } from './captionPlan.ts';
import type { CaptionStyle, Clip, Track } from '../types.ts';

const cue = (id: string): Clip => ({
  id, start: 0, src_in: 0, src_out: 900,
  source: { type: 'cue', text: 'A😀', second: 'AA', words: [{ text: 'A', start: 0, end: 500 }, { text: '😀', start: 500, end: 900 }] },
});
const look = (size: number) => ({ text: { size } } as CaptionStyle);
const tracks: Track[] = [
  { id: 't1', kind: 'caption', clips: [cue('a'), { ...cue('b'), caption_style: look(56) }], caption_style: look(40) },
  { id: 't2', kind: 'caption', clips: [cue('c')], locked: true },
  { id: 't3', kind: 'caption', clips: [cue('d')] },
  { id: 'v', kind: 'video', clips: [] },
];

test('词典逐字匹配特殊符号、优先长词、不级联，不能覆盖损坏或已更新的本地词典', () => {
  const entries = [{ from: 'a', to: 'b' }, { from: 'a[+]', to: '$&' }, { from: 'b', to: 'c' }];
  assert.equal(correctText('a[+] ab A', entries), '$& bc A');
  let data: string | null = null;
  const old = Object.getOwnPropertyDescriptor(globalThis, 'localStorage');
  Object.defineProperty(globalThis, 'localStorage', { configurable: true, value: {
    getItem: () => data, setItem: (_: string, value: string) => { data = value; },
  } });
  try {
    saveGlossary([], entries);
    assert.deepEqual(readGlossary(), entries);
    assert.throws(() => saveGlossary([], []));
    assert.throws(() => saveGlossary(entries, [...entries, entries[1]!]));
    saveGlossary(entries, []);
    assert.deepEqual(readGlossary(), []);
    data = '{';
    assert.throws(() => saveGlossary([], entries));
    assert.equal(data, '{');
  } finally {
    if (old) Object.defineProperty(globalThis, 'localStorage', old);
    else Reflect.deleteProperty(globalThis, 'localStorage');
  }
});

test('替换只改预览中选中、未锁的句子。等长保留逐字时间，译文修改不影响原文，禁止清空主字幕', () => {
  const selected = scopeOf(tracks, 't1', ['b', 'c'], 'selected');
  const pair = [{ from: 'A', to: '$' }];
  const main = replacementPlan(selected, pair, 'main');
  assert.deepEqual(main.rows.map((r) => r.op), [{ op: 'edit_cue', clip: 'b', text: '$😀',
    words: [{ text: '$', start: 0, end: 500 }, { text: '😀', start: 500, end: 900 }] }]);
  assert.deepEqual(replacementPlan(selected, pair, 'second').rows[0]!.op, { op: 'edit_cue', clip: 'b', second: '$$' });
  assert.equal(replacementPlan(selected, [{ from: 'A😀', to: '' }], 'both').blank, 1);
  assert.equal(replacementPlan(selected, [{ from: 'A', to: '123' }], 'both').reset, 1);
  assert.equal(replacementPlan(scopeOf(tracks, 't1', [], 'track'), pair, 'both').rows.length, 2);
  assert.equal(replacementPlan(scopeOf(tracks, 't1', [], 'all'), pair, 'both').rows.length, 3);
  assert.deepEqual(scopeOf(tracks, 't1', [], 'selected'), []);
});

test('样式批量应用区分整轨继承、独立样式和选中单句，排除锁定轨', () => {
  const style = look(40);
  const all = stylePlan(scopeOf(tracks, 't1', [], 'all'), style, 'all');
  assert.equal(all.count, 2);
  assert.deepEqual(all.ops, [
    { op: 'set', clip: 'b', path: '/caption_style', value: style },
    { op: 'set_track', track: 't3', path: '/caption_style', value: style },
  ]);
  const selected = scopeOf(tracks, 't1', ['a', 'c'], 'selected');
  assert.deepEqual(stylePlan(selected, look(60), 'selected').ops, [{ op: 'set', clip: 'a', path: '/caption_style', value: look(60) }]);
});

test('批量替换和样式都以草稿版本为准，过期拒绝，多行修改一步撤销', async () => {
  const id = 'd1';
  const original = await mock.call('project_open', { id });
  const tracks = scopeOf(original.project.tracks as Track[], 't4', [], 'track');
  const { rows } = replacementPlan(tracks, [{ from: '大家', to: '各位' }], 'main');
  assert.ok(rows.length >= 2);
  const ops = rows.map((r) => r.op);
  const request = { id, ops, expectedRevision: original.revision };
  const after = await mock.call('edit_apply', request);
  assert.notDeepEqual(after.project, original.project);
  await assert.rejects(mock.call('edit_apply', request), { code: 'stale' });
  assert.deepEqual((await mock.call('edit_undo', { id, expectedRevision: after.revision })).project, original.project);
  const styles = stylePlan(tracks, look(70), 'track');
  const styled = await mock.call('edit_apply', { id, ops: styles.ops });
  assert.deepEqual(styled.project.tracks.find((t) => t.id === 't4')?.caption_style, look(70));
  await assert.rejects(mock.call('edit_undo', { id, expectedRevision: after.revision }), { code: 'stale' });
  assert.deepEqual((await mock.call('project_open', { id })).project, styled.project);
  assert.deepEqual((await mock.call('edit_undo', { id, expectedRevision: styled.revision })).project, original.project);
});
