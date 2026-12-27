import test from 'node:test';
import assert from 'node:assert/strict';
import type { ChatTask } from '../api/types.ts';
import { fold, type Part } from './chatSync.ts';
import { latestTask, planSteps, toolStatus, type Tool } from './taskFlow.ts';

const snapshot = { revision: 2, tracks: 1, clips: 3, duration: 6_000_000, cues: 0 };
const task: ChatTask = {
  id: 'draft', task: 4, seq: 8, step: 1, phase: 'waiting', paused: true, stale: false,
  canUndo: false, undone: false, before: snapshot, after: snapshot, steps: [{ name: 'jianji_timeline', state: 'waiting' }],
};

test('切稿、重连、控制回包乱序时保留当前任务最新状态', () => {
  assert.equal(latestTask('draft', task, { ...task, id: 'other', task: 9 }), task);
  assert.equal(latestTask('draft', task, { ...task, task: 3, seq: 900 }), task);
  assert.equal(latestTask('draft', task, { ...task, seq: 7, paused: false }), task);
  const next = { ...task, task: 5, seq: 1 };
  assert.equal(latestTask('draft', task, next), next);
  const changed = { ...task, seq: 10, stale: true };
  assert.equal(latestTask('draft', task, changed), changed);
});

test('助手报出下一步时只列入计划，当前步骤以实际执行结果为准', () => {
  const active: Tool = { type: 'tool', id: 't1', name: 'jianji_timeline', state: 'running', args: { ops: [{ op: 'split' }] } };
  const pending: Tool = { type: 'tool', id: 't2', name: 'jianji_music', state: 'running' };
  const plan = planSteps(task, [active, { type: 'text', text: 'test' }, pending]);
  assert.deepEqual(plan, [{ ...task.steps[0], args: active.args }, { name: pending.name, state: 'waiting', args: undefined }]);
  assert.equal(toolStatus(active, task, 0), 'waiting');
  assert.equal(toolStatus(pending, task, 1), 'waiting');
  assert.equal(toolStatus(active, { ...task, phase: 'running', steps: [{ name: active.name, state: 'running' }] }, 0), 'running');
  assert.equal(toolStatus({ ...active, state: 'error' }, { ...task, steps: [{ name: active.name, state: 'skipped' }] }, 0), 'skipped');
  assert.equal(toolStatus({ ...active, state: 'error' }, task, 0), 'error');
  assert.equal(toolStatus({ ...active, state: 'done' }, task, 0), 'done');
});

test('看图被拒和同名工具参数无效后，下一步只能展示自己的参数与跳过状态', () => {
  const name = 'jianji_timeline';
  const args = { ops: [{ op: 'split', at: 2_000_000 }] };
  const tools: Tool[] = [
    { type: 'tool', name: 'jianji_look', state: 'error', id: 'look', args: { times: [1] } },
    { type: 'tool', name, state: 'error', id: 'bad', args: null },
    { type: 'tool', name, state: 'error', id: 'skip', args },
  ];
  const view: ChatTask = { ...task, step: 3, steps: [{ name: 'jianji_look', state: 'failed' }, { name, state: 'failed' }, { name, state: 'skipped' }] };
  assert.deepEqual(planSteps(view, tools).map(s => [s.state, s.args]), [
    ['failed', { times: [1] }], ['failed', null], ['skipped', args],
  ]);
  assert.deepEqual(tools.map((p, i) => toolStatus(p, view, i)), ['error', 'error', 'skipped']);
});

test('跨轮复用工具编号时，历史错误或参数不覆盖下一次同名操作', () => {
  const name = 'jianji_timeline', id = 'call_0';
  let parts: Part[] = [];
  for (const op of ['split', 'move']) {
    parts = fold(parts, { type: 'tool_start', name, id });
    parts = fold(parts, { type: 'tool_call', name, id, args: { ops: [{ op }] } });
    if (op === 'split') parts = fold(parts, { type: 'tool_result', name, id, ok: false, text: 'rejected' });
  }
  const view: ChatTask = { ...task, step: 2, steps: [{ name, state: 'failed' }, { name, state: 'waiting' }] };
  assert.deepEqual(planSteps(view, parts).map(s => [s.state, s.args]), [
    ['failed', { ops: [{ op: 'split' }] }], ['waiting', { ops: [{ op: 'move' }] }],
  ]);
  const end = fold(parts, { type: 'tool_result', name, id, ok: true, text: 'applied' });
  assert.deepEqual(end.flatMap(p => p.type === 'tool' ? [p.result] : []), ['rejected', 'applied']);
});
