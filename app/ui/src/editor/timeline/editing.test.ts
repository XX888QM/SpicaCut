import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createJiti } from 'jiti';
import type { Clip, EditorBackend, Op, Project, ProjectChanged } from '../types.ts';
import type { Popup } from '../store.ts';
import { actionFor } from './keymap.ts';

const load = createJiti(import.meta.url, { fsCache: false });
const { EditorStore } = await load.import<typeof import('../store.ts')>('../store.ts');
const { commands, maskRisk, MASK_RISK } = await load.import<typeof import('../commands.ts')>('../commands.ts');

const video = (id: string, start: number): Clip => ({ id, start, src_in: 0, src_out: 50, source: { type: 'video', path: id } });
const gap = { track: 'main', from: 50, to: 100 };

function setup() {
  const applied: Op[][] = [];
  const project: Project = {
    version: 1, name: '', stage: { width: 100, height: 100, fps: { num: 30, den: 1 } },
    settings: { magnet: false, linkage: false },
    tracks: [
      { id: 'main', main: true, kind: 'video', clips: [video('v1', 0), video('v2', 100)] },
      { id: 'locked', locked: true, kind: 'video', clips: [video('v3', 0)] },
    ],
  };
  const store = new EditorStore({ apply: async (ops: Op[]) => { applied.push(ops); throw new Error('failed'); } } as EditorBackend);
  store.say = (toast: string) => store.set({ toast });
  store.set({ project });
  return { store, cmd: commands(store), applied, project };
}

test('重新打开写盘失败的同一会话，重试标记必须跟随开稿快照，旧事件不能清除它', () => {
  const { store, project } = setup();
  const snapshot = { project, revision: 4, created: [], by: 'open' as const };
  store.changed({ ...snapshot, unsaved: true });
  assert.equal(store.state.unsaved, true);
  store.changed({ ...snapshot, by: 'ui', revision: 3 });
  store.changed({ ...snapshot, revision: 2 });
  assert.equal(store.state.unsaved, true);
  store.changed(snapshot);
  assert.equal(store.state.unsaved, false);
  store.changed({ ...snapshot, by: 'ui', revision: 5, unsaved: true });
  assert.equal(store.state.unsaved, true);
  store.changed({ ...snapshot, by: 'undo', revision: 6 });
  assert.equal(store.state.unsaved, false);
});

test('空隙和片段互斥，取消选择、换草稿或选中锁轨都不能误合拢空隙', () => {
  const { store, cmd, applied, project } = setup();
  store.set({ gap });
  store.set({ playhead: 75 });
  assert.deepEqual(store.state.gap, gap);
  store.select('v3');
  assert.equal(store.state.gap, null);
  cmd.remove();
  assert.deepEqual(applied, []);
  store.select(null);
  store.set({ gap });
  store.set({ project: structuredClone(project) });
  assert.equal(store.state.gap, null);
  store.set({ gap });
  const esc = actionFor({ code: 'Escape', metaKey: false, ctrlKey: false, altKey: false, shiftKey: false })!;
  esc.action.run({ store, cmd, slot: esc.slot, e: {} as KeyboardEvent, zoom: { fit() {}, zoomIn() {}, zoomOut() {} } });
  assert.equal(store.state.gap, null);
});

test('锁轨可以拷贝，剪切仅取未锁定片段，删除失败保留选区', async () => {
  const { store, cmd, applied } = setup();
  store.select('v3');
  cmd.copy();
  assert.equal(cmd.canPaste(), true);
  await cmd.cutClips();
  assert.deepEqual(applied, []);
  store.select('v1', true);
  await cmd.cutClips();
  assert.deepEqual(applied[0], [{ op: 'delete', clips: ['v1'], ripple: false }]);
  assert.deepEqual(store.state.selection, ['v3', 'v1']);
  await cmd.paste();
  assert.deepEqual(applied[1], [{ op: 'paste', track: 'main', at: 0, clips: [video('v1', 0)] }]);
});

test('多选替换使用右键点击的片段，锁轨不触发素材选择', async () => {
  const { store, cmd, applied } = setup();
  store.set({ selection: ['v1', 'v2', 'v3'] });
  let opened = 0;
  store.backend.pickMedia = async () => { opened++; return { path: 'image', kind: 'image' }; };
  await cmd.replace('v3');
  await cmd.replace('v2');
  assert.equal(opened, 1);
  assert.deepEqual(applied, [[{ op: 'replace_source', clip: 'v2', source: { type: 'image', path: 'image' } }]]);
});

test('打过码的片段：换视频提醒旧码作废（手动框单说），换照片拦住；没打码的不提醒', async () => {
  const mp4 = { type: 'video', path: 'b.mp4', duration: 50 } as const, jpg = { type: 'image', path: 'b.jpg' } as const;
  const masked = (m: Clip['face_mask']) => ({ ...video('v', 0), face_mask: m });
  assert.equal(maskRisk(video('v', 0), mp4), null);
  assert.equal(maskRisk(video('v', 0), jpg), null);
  assert.equal(maskRisk(masked({ faces: true }), mp4), 'redo');
  assert.equal(maskRisk(masked({ faces: false, picks: [{}] }), mp4), 'manual');
  assert.equal(maskRisk(masked({ faces: true, picks: [{}] }), mp4), 'manual');
  assert.equal(maskRisk(masked({}), mp4), 'redo');
  for (const m of [{ faces: true }, { faces: false, picks: [{}] }, {}]) assert.equal(maskRisk(masked(m), jpg), 'blocked');
  const { t } = await load.import<typeof import('../../i18n/index.ts')>('../../i18n/index.ts');
  const say = (m: Clip['face_mask']) => t(MASK_RISK[maskRisk(masked(m), mp4)!]);
  assert.equal(say({ faces: true, picks: [{}] }), say({ faces: false, picks: [{}] }));
  assert.match(say({ faces: true, picks: [{}] }), /清除旧打码.*重新画框.*重新扫描/);
  assert.match(say({ faces: true }), /清除旧打码.*重新扫描/);
  assert.doesNotMatch(t('editor.replace.about', { from: 'a', to: 'b' }), /效果/);
  const freeze = (frames: { oval?: boolean }[][]): Clip => ({ ...video('f', 0), source: { type: 'freeze', path: 'a.mp4', at: 7 }, face_mask: { faces: true, frames } });
  assert.equal(maskRisk(freeze([[{ oval: true }, { oval: false }]]), mp4), 'manual');
  assert.equal(maskRisk(freeze([[{ oval: true }]]), mp4), 'redo');
  assert.equal(maskRisk(freeze([]), mp4), 'redo');
});

test('打过码的片段右键「替换素材…」：只选视频不导入，取消、选不了都不进素材栏；确认才导入，用导入后的路径；没打码的照旧直接换', async () => {
  const { store, cmd, applied, project } = setup();
  const p = structuredClone(project);
  p.tracks[0]!.clips[1]!.face_mask = { faces: false, picks: [{}] };
  store.set({ project: p, selection: ['v1', 'v2'] });
  const imported: string[] = [];
  let picked: string | null | Error = null, mediaPicks = 0;
  store.backend.pickMedia = async () => { mediaPicks++; return { path: 'b.mp4', kind: 'video', duration: 50 }; };
  store.backend.pickVideo = async () => { if (picked instanceof Error) throw picked; return picked; };
  store.backend.importMedia = async (path) => { imported.push(path); return { path: 'assets/b.mp4', kind: 'video', duration: 50 }; };
  await cmd.replace('v2', { x: 5, y: 6 });
  assert.equal(store.state.popup, null);
  picked = new Error('这段打过码，只能换成一个视频文件');
  await cmd.replace('v2', { x: 5, y: 6 });
  assert.equal(store.state.toast, picked.message);
  assert.equal(store.state.popup, null);
  picked = '/Users/x/b.mp4';
  await cmd.replace('v2', { x: 5, y: 6 });
  const at = store.state.popup;
  assert.deepEqual(at, { kind: 'replace', clip: 'v2', source: { type: 'video', path: '/Users/x/b.mp4' }, fresh: true, x: 5, y: 6 });
  assert.deepEqual([imported, applied, mediaPicks], [[], [], 0]);
  store.select('v1');
  await cmd.confirmReplace(at as Extract<typeof at, { kind: 'replace' }>);
  assert.equal(store.state.popup, null);
  assert.deepEqual(imported, ['/Users/x/b.mp4']);
  assert.deepEqual(applied, [[{ op: 'replace_source', clip: 'v2', source: { type: 'video', path: 'assets/b.mp4', duration: 50 } }]]);
  store.set({ selection: ['v1'] });
  await cmd.replace('v1', { x: 5, y: 6 });
  assert.equal(store.state.popup, null);
  assert.deepEqual([imported.length, mediaPicks], [1, 1]);
  assert.deepEqual(applied[1], [{ op: 'replace_source', clip: 'v1', source: { type: 'video', path: 'b.mp4', duration: 50 } }]);
});

test('样机的假 core 换素材照 core 的规则：换上新视频、不够长不换、打过码不能换图，码只留要挡脸的空标志', async () => {
  const { applyOps, demoProject } = await load.import<typeof import('../harness/mock-core.ts')>('../harness/mock-core.ts');
  const p = demoProject();
  const vid = { type: 'video', path: 'media/车辆介绍.mp4', duration: 5_000_000 } as const;
  const get = (q: Project, id: string) => q.tracks.flatMap((t) => t.clips).find((c) => c.id === id)!;
  const r = applyOps(p, [{ op: 'replace_source', clip: 'v2', source: vid }]).project;
  assert.deepEqual([get(r, 'v2').source, get(r, 'v2').src_in, get(r, 'v2').src_out], [vid, 0, 4_200_000]);
  assert.throws(() => applyOps(p, [{ op: 'replace_source', clip: 'v7', source: vid }]), (e: { message: string }) => /不够长/.test(e.message));
  const m = structuredClone(p);
  get(m, 'v4').face_mask = { faces: false, picks: [{}], frames: [[{ oval: false }]] };
  assert.throws(() => applyOps(m, [{ op: 'replace_source', clip: 'v4', source: { type: 'image', path: 'a.png' } }]), (e: { message: string }) => /打过码/.test(e.message));
  assert.equal(get(applyOps(m, [{ op: 'replace_source', clip: 'v4', source: vid }]).project, 'v4').face_mask, undefined);
  get(m, 'v4').face_mask!.faces = true;
  assert.deepEqual(get(applyOps(m, [{ op: 'replace_source', clip: 'v4', source: vid }]).project, 'v4').face_mask, { faces: true, picks: [], frames: [], ok: false, leaks: [] });
});

test('换素材按点下去时那版草稿换：选文件、导入期间同一片段新加了手动码就不直接换，重弹确认框说明；正忙不换；带版本号、出错要说', async () => {
  const { t } = await load.import<typeof import('../../i18n/index.ts')>('../../i18n/index.ts');
  const { project } = setup();
  const applied: Op[][] = [], revs: unknown[] = [];
  const store = new EditorStore({ apply: async (ops: Op[], _g?: string, rev?: number) => { applied.push(ops); revs.push(rev); throw new Error('failed'); } } as EditorBackend);
  store.say = (toast: string) => store.set({ toast });
  const cmd = commands(store);
  const open = (p: Project, revision: number, by: ProjectChanged['by'] = 'ui') => store.changed({ project: p, revision, created: [], by } as ProjectChanged);
  const v2 = () => store.state.project!.tracks[0]!.clips[1]!;
  open(project, 4, 'open');
  store.set({ selection: ['v2'] });
  const boxed = structuredClone(project);
  boxed.tracks[0]!.clips[1]!.face_mask = { faces: false, picks: [{}] };
  const b = { type: 'video', path: 'assets/b.mp4', duration: 50 } as const;
  store.backend.pickMedia = async () => { open(boxed, 5); return { path: b.path, kind: 'video', duration: 50 }; };
  await cmd.replace('v2', { x: 1, y: 2 });
  assert.deepEqual(applied, []);
  assert.equal(store.state.toast, t('editor.replace.changed'));
  assert.deepEqual(store.state.popup, { kind: 'replace', clip: 'v2', source: b, x: 1, y: 2 });
  assert.equal(maskRisk(v2(), b), 'manual');
  const more = structuredClone(boxed);
  more.tracks[0]!.clips[1]!.face_mask = { faces: false, picks: [{}, {}] };
  store.backend.importMedia = async () => { open(more, 6); return { path: 'assets/c.mp4', kind: 'video', duration: 50 }; };
  const c = { type: 'video', path: 'assets/c.mp4', duration: 50 } as const;
  const fresh = { kind: 'replace', clip: 'v2', source: { type: 'video', path: '/Users/x/c.mp4' }, fresh: true, x: 1, y: 2 } as const;
  await cmd.confirmReplace(fresh);
  assert.deepEqual(applied, []);
  assert.equal(store.state.toast, t('editor.replace.changed'));
  assert.deepEqual(store.state.popup, { kind: 'replace', clip: 'v2', source: c, x: 1, y: 2 });
  store.backend.importMedia = async () => { store.set({ popup: { kind: 'keys', x: 3, y: 4 } }); open(structuredClone(more), 7); return { path: 'assets/c.mp4', kind: 'video', duration: 50 }; };
  store.set({ toast: null });
  await cmd.confirmReplace(fresh);
  assert.deepEqual([applied, store.state.toast, store.state.popup], [[], t('editor.replace.changed'), { kind: 'keys', x: 3, y: 4 }]);
  store.set({ popup: { kind: 'replace', clip: 'v2', source: c, x: 1, y: 2 } });
  store.set({ running: { name: 'yunxin.pic-mask', label: '打码', progress: null } });
  await cmd.confirmReplace(store.state.popup as Extract<Popup, { kind: 'replace' }>);
  assert.deepEqual(applied, []);
  assert.equal(store.state.toast, t('editor.replace.busy', { label: '打码' }));
  assert.deepEqual(store.state.popup, { kind: 'replace', clip: 'v2', source: c, x: 1, y: 2 });
  store.set({ running: null });
  await cmd.confirmReplace(store.state.popup as Extract<Popup, { kind: 'replace' }>);
  assert.deepEqual(applied, [[{ op: 'replace_source', clip: 'v2', source: c }]]);
  assert.deepEqual(revs, [7]);
  assert.equal(store.state.toast, 'failed');
});

test('确认换素材：导入期间片段没了就不换，导入出来不是视频不换', async () => {
  const { store, cmd, applied, project } = setup();
  const p = structuredClone(project);
  p.tracks[0]!.clips[1]!.face_mask = { faces: true };
  store.set({ project: p });
  const at = { kind: 'replace', clip: 'v2', source: { type: 'video', path: '/Users/x/b.mp4' }, fresh: true, x: 0, y: 0 } as const;
  store.backend.importMedia = async () => { store.set({ project: { ...project, tracks: [] } }); return { path: 'assets/b.mp4', kind: 'video', duration: 50 }; };
  await cmd.confirmReplace(at);
  const { t } = await load.import<typeof import('../../i18n/index.ts')>('../../i18n/index.ts');
  assert.deepEqual([store.state.toast, store.state.popup], [t('editor.replace.changed'), null]);
  store.set({ project: p });
  store.backend.importMedia = async () => ({ path: 'assets/b.png', kind: 'image' });
  await cmd.confirmReplace(at);
  assert.deepEqual(applied, []);
  let n = 0;
  store.backend.importMedia = async () => { n++; return { path: 'x', kind: 'video' }; };
  await cmd.confirmReplace({ ...at, fresh: undefined, source: { type: 'video', path: 'media/c.mp4', duration: 50 } });
  assert.equal(n, 0);
  assert.deepEqual(applied, [[{ op: 'replace_source', clip: 'v2', source: { type: 'video', path: 'media/c.mp4', duration: 50 } }]]);
});
