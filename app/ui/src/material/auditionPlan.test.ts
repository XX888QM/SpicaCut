import { test } from 'node:test';
import assert from 'node:assert/strict';
import type { LibraryItem, Project } from '../api/types.ts';
import { auditionPlan } from './auditionPlan.ts';

const p = {
  stage: { width: 640, height: 360, fps: { num: 30, den: 1 } },
  tracks: [{ id: 'v', main: true, kind: 'video', clips: [
    { id: 'a', start: 0, src_out: 10e6, len: 5e6, source: { type: 'video', path: '/a.mp4' } },
    { id: 'b', start: 5e6, src_out: 1e6, source: { type: 'image', path: '/b.jpg' } },
  ] }],
} as unknown as Project;
const filter = { kind: 'filter', ref: 'ink' } as LibraryItem;
const effect = { kind: 'effect', ref: 'shake', name: 'shake' } as LibraryItem;

test('动态试用取当前画面、遵守变速剪口，写操作仅交给应用按钮', () => {
  const saved = structuredClone(p);
  const trial = auditionPlan(p, filter, 4_700_000, false);
  assert.deepEqual(trial.times, [4_700_000, 4_800_000, 4_900_000]);
  assert.equal(trial.ops[0]!.clip, 'a');
  assert.equal(auditionPlan(p, filter, 5e6, true).ops[0]!.clip, 'b');
  assert.deepEqual(auditionPlan(p, effect, 5_999_999, true).times, [5_999_999]);
  assert.equal(auditionPlan(p, filter, 0, false).times.length, 16);
  const fx = auditionPlan(p, effect, 123, true);
  assert.equal(fx.times.length, 8);
  assert.equal(fx.ops[0]!.id, fx.ops[1]!.track);
  assert.equal((fx.ops[1]!.clip as { start: number }).start, 123);
  assert.deepEqual(p, saved);
});

test('没有可见素材或落在片尾不试用，旧转场仍对准接缝', () => {
  for (const it of [filter, effect]) {
    assert.throws(() => auditionPlan(p, it, 6e6, true));
    assert.throws(() => auditionPlan({ ...p, tracks: [] }, it, 0, false));
    assert.throws(() => auditionPlan({ ...p, tracks: [{ ...p.tracks[0]!, hidden: true }] }, it, 0, false));
    const off = structuredClone(p);
    off.tracks[0]!.clips[0]!.disabled = true;
    assert.throws(() => auditionPlan(off, it, 0, false));
  }
  const transition = auditionPlan(p, { kind: 'transition', ref: 'dissolve' } as LibraryItem, 123, false);
  assert.equal(transition.dynamic, false);
  assert.deepEqual(transition.times, [5e6]);
});

test('试用后操作排队或后台先修改时拒绝旧版本，只有同一份草稿的匹配版本才写入', async () => {
  const { createJiti } = await import('jiti');
  const load = createJiti(import.meta.url, { fsCache: false });
  const { EditorStore } = await load.import<typeof import('../editor/store.ts')>('../editor/store.ts');
  const { applyAudition } = await import('./auditionPlan.ts');
  let revision = 4, writes = 0;
  const sent: (number | undefined)[] = [];
  const project = structuredClone(p) as unknown as import('../editor/types.ts').Project;
  const store = new EditorStore({
    draftId: () => 'one',
    apply: async (_ops, _group, expected) => {
      sent.push(expected);
      await Promise.resolve();
      if (expected !== revision) throw { code: 'stale', message: 'stale' };
      writes++;
      return { project: structuredClone(project), created: [], by: 'ui', revision: ++revision, canUndo: true, undoStep: true };
    },
  } as import('../editor/types.ts').EditorBackend);
  store.say = (toast: string) => store.set({ toast });
  store.changed({ project, revision, by: 'open', created: [] });
  const plan = auditionPlan(p, filter, 0, false);
  const start = { project, id: 'one' };
  store.set({ running: { name: 'edit', label: 'edit', progress: null } });
  assert.ok(await applyAudition(store, start, plan));
  store.set({ running: null });
  assert.ok(await applyAudition(store, { ...start, id: 'other' }, plan));
  assert.deepEqual(sent, []);
  const pending = applyAudition(store, start, plan);
  ++revision;
  assert.ok(await pending);
  assert.equal(writes, 0);
  assert.deepEqual(sent, [4]);
  const updated = structuredClone(project);
  store.changed({ project: updated, revision, by: 'ui', created: [] });
  assert.ok(await applyAudition(store, start, plan));
  assert.equal(await applyAudition(store, { ...start, project: updated }, plan), null);
  assert.deepEqual(sent, [4, 5]);
  assert.equal(writes, 1);
});
