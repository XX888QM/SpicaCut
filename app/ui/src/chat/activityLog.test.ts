import test from 'node:test';
import assert from 'node:assert/strict';
import type { Changed, McpActivity } from '../api/types.ts';
import { activityRows, activityTitle, archiveEdits, mergeActivity, recordEdit } from './activityLog.ts';

const running: McpActivity = { id: 'a1', project: 'p', action: 'apply', at: 10, state: 'running' };
const done: McpActivity = { ...running, at: 20, state: 'done', revision: 2, count: 1, ops: ['add_cue'] };
const change: Changed = {
  id: 'p', revision: 2, by: 'mcp', canUndo: true, undoStep: true, canRedo: false, created: ['subtitles', 'caption'],
  project: {
    name: 'unlisted', stage: { width: 720, height: 1280, fps: { num: 30, den: 1 } },
    tracks: [{ id: 'subtitles', kind: 'caption', clips: [{ id: 'caption', start: 0, src_out: 1e6, source: { type: 'cue', text: 'unlisted' } }] }],
  },
  ops: [{ op: 'add_cue', cue: { text: 'unlisted' } }],
};

test('活动快照与实时回报倒序到达也只保留最终状态，跨草稿和全局动作不串入', () => {
  const initial = mergeActivity([], [{ ...running, state: 'failed' }, { ...running, id: 'new', project: null }]);
  const loaded = mergeActivity(initial, [running, { ...running, project: 'q', id: 'other' }, { ...running, id: 'new', action: 'create', state: 'done' }]);
  const rows = activityRows('p', loaded, []);
  assert.deepEqual(rows.map(row => row.state).sort(), ['done', 'failed']);
  assert.equal(activityRows('q', loaded, []).length, 1);
  assert.equal(activityRows('missing', loaded, []).length, 0);
  assert.equal(mergeActivity(loaded, Array.from({ length: 120 }, (_, at) => ({ ...running, id: String(at), at })))[0]?.at, 119);
  assert.equal(mergeActivity([], Array.from({ length: 120 }, (_, at) => ({ ...running, id: String(at), at }))).length, 100);
});

test('真实工程事件与同版本外部调用合为一行，定位字幕，快照不授予撤销', () => {
  const edits = recordEdit([], change, 11);
  const fetched = mergeActivity([running], [{ ...done, archived: true }]);
  const rows = activityRows('p', fetched, edits);
  assert.equal(rows.length, 1);
  const fileRows = activityRows('p', [{ ...done, id: 'mep-1', source: 'mep' }], edits);
  assert.equal(fileRows.length, 1);
  assert.equal(fileRows[0]?.source, 'mep');
  assert.equal(fileRows[0]?.undoable, true);
  assert.equal(rows[0]?.clip, 'caption');
  assert.equal(rows[0]?.undoable, true);
  assert.equal(activityTitle(rows[0]!, {}), '加字幕');
  assert.ok(!JSON.stringify(rows).includes('unlisted'));
  assert.ok(!activityRows('p', [done], [])[0]?.undoable);
  assert.equal(activityRows('p', [done], recordEdit([], { ...change, by: 'ai' }, 11)).length, 2);
});

test('手动操作、撤销或无操作详情时绝不沿用前一步权限，其他草稿不受影响', () => {
  const rows = recordEdit(recordEdit([], { ...change, id: 'q' }, 10), change, 11);
  for (const by of ['ui', 'undo', 'redo', 'mcp', 'ai'] as const) {
    const next = recordEdit(rows, { ...change, by, revision: 3, ops: [] }, 13);
    assert.ok(!activityRows('p', [], next)[0]?.undoable, by);
    assert.ok(activityRows('q', [], next)[0]?.undoable);
  }
  for (const extra of [{ unsaved: true }, { canUndo: false }]) {
    assert.ok(!recordEdit([], { ...change, ...extra }, 10)[0]?.undoable);
  }
  const newer = recordEdit(rows, { ...change, by: 'ai', revision: 3 }, 12);
  assert.deepEqual(activityRows('p', [], newer).map(row => row.undoable), [true, false]);
});

test('剪掉的起止时间与字幕条数来自实际操作，未知名称不透出', () => {
  const ops = [
    { op: 'cut_range', start: 62_500_000, end: 63_650_000 },
    { op: 'cut_range', start: 200_000, end: 300_000 },
    { op: 'set_cues', cues: [{}, {}, {}] },
  ];
  const row = recordEdit([], { ...change, ops }, 1)[0]!;
  const title = activityTitle(row, {})!;
  assert.match(title, /1:02.50–1:03.65/);
  assert.match(title, /3 条字幕/);
  assert.match(title, /剪掉一段 ×2/);
  assert.equal(activityTitle({ ...row, action: 'run', feature: 'unlisted' }, {}), '调用剪辑功能');
  assert.equal(activityTitle({ ...row, action: 'run', feature: 'known' }, { known: '配乐' }), '配乐');
});

test('手动修改后助手重复设置相同属性，没有独立撤销步骤就不提供撤销', () => {
  const ops = [{ op: 'set', clip: 'caption', path: '/visual/opacity', value: 1 }];
  const manual = recordEdit([], { ...change, by: 'ui', ops }, 1);
  for (const by of ['ai', 'mcp'] as const) {
    for (const undoStep of [false, undefined]) {
      const edits = recordEdit(manual, { ...change, ops, by, undoStep }, 2);
      const fetched = mergeActivity([running], [{ ...done, archived: true }]);
  const rows = activityRows('p', fetched, edits);
      assert.ok(!rows.some(r => r.undoable));
    }
  }
});

test('重新进入同一工程保留可读历史，复用版本号时只有新事件可以撤销', () => {
  const edits = archiveEdits(recordEdit([], change, 11));
  const historical = { ...done, archived: true };
  assert.ok(!activityRows('p', [historical], edits)[0]?.undoable);
  const reopened = recordEdit(edits, change, 100);
  const newest = { ...done, id: 'a2', at: 101 };
  const pending = activityRows('p', [historical], reopened);
  assert.equal(pending.find(r => r.id === historical.id)?.undoable, false);
  const rows = activityRows('p', [newest, historical], reopened);
  assert.deepEqual(rows.map(row => [row.id, row.undoable]), [['a2', true], ['a1', false]]);
  const reset = recordEdit(edits, { ...change, by: 'ai', revision: 1 }, 100);
  assert.deepEqual(activityRows('p', [historical], reset).map(row => row.undoable), [true, false]);
});
