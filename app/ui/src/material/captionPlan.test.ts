import { test } from 'node:test';
import assert from 'node:assert/strict';
import type { EditorStore } from '../editor/store.ts';
import type { Project } from '../editor/types.ts';
import { captionInput, captionTargets, currentCaptionPlan, type CaptionPlan } from './captionPlan.ts';

const project = { tracks: [
  { main: true, clips: [
    { id: 'a', source: { type: 'video', path: 'a.mp4' } },
    { id: 'b', source: { type: 'image', path: 'b.png' } },
    { id: 'c', source: { type: 'video', path: 'a.mp4' } },
  ] },
  { clips: [{ id: 'd', source: { type: 'text' } }, { id: 'e', source: { type: 'audio', path: 'e.wav' } }] },
] } as unknown as Project;

test('只选图片、文字、已删除的片段或全部跳过时，不能扩大到整轨', () => {
  for (const selection of [['b'], ['d'], ['b', 'd'], ['gone']]) {
    assert.deepEqual(captionTargets(project, selection), []);
    assert.equal(captionInput(selection, []), null);
  }
  assert.equal(captionInput(['a', 'c'], []), null);
  assert.deepEqual(captionTargets(project, []), [{ listen: 'a.mp4', clips: [] }]);
  assert.deepEqual(captionInput([], []), {});
});

test('同素材只听一次，多选一次提交，只写成功听到的片段', () => {
  const selection = ['c', 'b', 'a', 'd', 'e', 'c'];
  const targets = captionTargets(project, selection);
  assert.deepEqual(targets, [{ listen: 'a', clips: ['a', 'c'] }, { listen: 'e', clips: ['e'] }]);
  assert.deepEqual(captionInput(selection, targets.flatMap(t => t.clips)), { clips: ['a', 'c', 'e'] });
  assert.deepEqual(captionInput(selection, targets[1]!.clips), { clip: 'e' });
});

test('改稿、切换选区、切换时间线、工程有新版本或页面关闭后，迟到的试配不能写入', () => {
  const plan: CaptionPlan = { project, draft: 'one', selection: ['a'], lang: 'zh', script: '你好' };
  let draft = 'one';
  const store = { state: { project, selection: plan.selection }, backend: { draftId: () => draft } } as EditorStore;
  assert.ok(currentCaptionPlan(store, plan, plan));
  for (const active of [null, { ...plan, script: '改过' }, { ...plan, lang: 'zh-en' as const }, { ...plan }]) {
    assert.equal(currentCaptionPlan(store, plan, active), false);
  }
  store.state.selection = ['c'];
  assert.equal(currentCaptionPlan(store, plan, plan), false);
  store.state.selection = plan.selection;
  store.state.project = structuredClone(project);
  assert.equal(currentCaptionPlan(store, plan, plan), false);
  store.state.project = project;
  draft = 'two';
  assert.equal(currentCaptionPlan(store, plan, plan), false);
  draft = 'one';
  store.state.live = { revision: 4, project, created: [], by: 'mcp' };
  assert.equal(currentCaptionPlan(store, plan, plan), false);
});
