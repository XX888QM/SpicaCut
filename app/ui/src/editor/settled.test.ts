import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createJiti } from 'jiti';
import type { Clip, EditorBackend, Op, Project } from './types.ts';

const load = createJiti(import.meta.url, { fsCache: false });
const { EditorStore } = await load.import<typeof import('./store.ts')>('./store.ts');
const { commands } = await load.import<typeof import('./commands.ts')>('./commands.ts');

const video = (id: string, start: number, len: number): Clip => ({ id, start, src_in: 0, src_out: len, source: { type: 'video', path: id } });
const draft = (clips: Clip[]): Project => ({
  version: 1, name: '', stage: { width: 100, height: 100, fps: { num: 30, den: 1 } }, settings: { magnet: true, linkage: false },
  tracks: [{ id: 'main', main: true, kind: 'video', clips }],
});

test('AI 剪辑动画放着时，快捷键、「剪辑」菜单、工具条、右键菜单动手前先跳到最新草稿；只问不动手的（能不能粘贴…）不跳（#32、总控第 1 条）', () => {
  const sent: Op[][] = [];
  const store = new EditorStore({ apply: async (ops: Op[]) => { sent.push(ops); throw new Error('不用真改'); } } as EditorBackend);
  store.say = () => {};
  store.set({ project: draft([video('v1', 0, 3_000_000), video('v2', 3_000_000, 4_000_000)]), playhead: 1_000_000 });
  const cmd = commands(store);
  const after = draft([video('v2', 0, 4_000_000)]);
  store.changed({ id: 'd', revision: 1, project: after, created: [], by: 'ai', ops: [{ op: 'delete', clips: ['v1'], ripple: true }] });
  assert.ok(store.state.live, '动画应在放');
  assert.notEqual(store.state.project, after);

  cmd.canPaste(); cmd.canCompound(); cmd.hasSelection(); cmd.lookChoices();
  assert.ok(store.state.live, '只问不动手的不该把动画跳掉');

  cmd.splitAt();
  assert.equal(store.state.live, null);
  assert.equal(store.state.project, after);
  assert.deepEqual(sent.at(-1), [{ op: 'split', clip: 'v2', at: 1_000_000 }], '按旧版本会去切已经删掉的 v1');
});
