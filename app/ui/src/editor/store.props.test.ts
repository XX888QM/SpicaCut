import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createJiti } from 'jiti';
import type { EditorBackend, Op, Project, ProjectChanged, PreviewState } from './types.ts';
import { allClips, draft, FRAME, randomProject, rng, video } from './propsKit.ts';

const load = createJiti(import.meta.url, { fsCache: false });
const { EditorStore } = await load.import<typeof import('./store.ts')>('./store.ts');
const { commands } = await load.import<typeof import('./commands.ts')>('./commands.ts');
const { projectEnd, findClip, clipEnd } = await load.import<typeof import('./geom.ts')>('./geom.ts');

const del = (ids: string[]): Op[] => [{ op: 'delete', clips: ids, ripple: false }];
function storeWith(over: Record<string, unknown> = {}) {
  const calls = { apply: [] as { ops: Op[]; rev?: number }[], undo: [] as (number | undefined)[], seek: [] as number[], loop: [] as [boolean, [number, number] | undefined][], play: 0, pause: 0 };
  const backend = {
    apply: async (ops: Op[], _g?: string, rev?: number) => { calls.apply.push({ ops, rev }); throw new Error('不真改'); },
    undo: async (rev?: number) => { calls.undo.push(rev); throw new Error('不真撤'); },
    redo: async () => { throw new Error('x'); },
    ...over,
  } as unknown as EditorBackend;
  const store = new EditorStore(backend);
  store.say = () => {};
  return { store, calls, backend };
}
const ev = (project: Project, revision: number, by: ProjectChanged['by'], extra: Partial<ProjectChanged> = {}): ProjectChanged => ({ revision, project, created: [], by, ...extra });

test('B218 状态机：不管 AI 改动、手改、旧事件、跳过、落定怎么交错，落定以后看到的永远是最新接受的那版草稿；排队的动画按先后顺序演', () => {
  for (let seed = 1; seed <= 1500; seed++) {
    const r = rng(seed);
    const { store } = storeWith();
    let rev = 0, latest = randomProject(r);
    store.changed(ev(latest, 0, 'open'));
    const log: string[] = [`open@0`];
    let lastLive = -1;
    const steps = r.int(1, 14);
    for (let i = 0; i < steps; i++) {
      const what = r.pick(['ai', 'ai', 'mcp', 'ui', 'undo', 'stale', 'dup-open', 'skip', 'settle', 'finish', 'finish'] as const);
      log.push(what);
      if (what === 'ai' || what === 'mcp') { const p = randomProject(r); rev++; latest = p; store.changed(ev(p, rev, what, { ops: del(['zz']) })); }
      else if (what === 'ui' || what === 'undo') { const p = randomProject(r); rev++; latest = p; store.changed(ev(p, rev, what)); lastLive = -1; }
      else if (what === 'stale') { store.changed(ev(randomProject(r), r.int(0, rev), 'ai', { ops: del(['zz']) })); if (rev === 0) {  } }
      else if (what === 'dup-open') { const p = randomProject(r); latest = p; store.changed(ev(p, rev, 'open')); lastLive = -1; }
      else if (what === 'skip') { store.skipLive(); lastLive = -1; }
      else if (what === 'settle') { store.settle(); lastLive = -1; }
      else if (store.state.live) {
        const l = store.state.live.revision;
        store.finishLive(l);
        const now = store.state.live?.revision ?? Infinity;
        assert.ok(now > l, `seed ${seed}: 演完 ${l} 以后下一段是 ${now}，顺序乱了 ${log.join(',')}`);
      }
      const lv = store.state.live;
      if (lv) {
        assert.ok(lv.revision >= lastLive, `seed ${seed}: live 修订号倒退 ${lv.revision} <= ${lastLive} ${log.join(',')}`);
        lastLive = lv.revision;
      } else {
        assert.equal(store.state.project, latest, `seed ${seed}: 没有动画在放，却不是最新草稿 ${log.join(',')}`);
      }
    }
    store.settle();
    assert.equal(store.state.live, null, `seed ${seed}: settle 以后 live 还在 ${log.join(',')}`);
    assert.equal(store.state.project, latest, `seed ${seed}: settle 以后不是最新草稿 ${log.join(',')}`);
    store.finishLive(rev);
    assert.equal(store.state.project, latest, `seed ${seed}: 落定后收到演完事件把草稿改了`);
  }
});

test('changed 去重：旧的、同号的（open 除外）一律丢，canUndo/canRedo/unsaved 跟着被接受的那条走', () => {
  for (let seed = 1; seed <= 1500; seed++) {
    const r = rng(seed);
    const { store } = storeWith();
    let rev = -1, accepted: ProjectChanged | null = null;
    for (let i = r.int(1, 14); i > 0; i--) {
      const e = ev(randomProject(r), r.int(-1, 6), r.pick(['open', 'ui', 'undo', 'redo'] as const), { canUndo: r.chance(0.5), canRedo: r.chance(0.5), unsaved: r.chance(0.3) });
      const take = e.revision > rev || (e.revision === rev && e.by === 'open');
      store.changed(e);
      if (take) { rev = e.revision; accepted = e; }
      assert.equal(store.state.project, accepted?.project ?? null, `seed ${seed} step ${i}: rev=${e.revision}/${e.by} 被接受=${take}`);
      if (accepted) {
        assert.equal(store.canUndo, !!accepted.canUndo, `seed ${seed}: canUndo`);
        assert.equal(store.canRedo, !!accepted.canRedo, `seed ${seed}: canRedo`);
        assert.equal(store.state.unsaved, !!accepted.unsaved, `seed ${seed}: unsaved`);
      }
    }
  }
});

test('换草稿以后：选中的片段都还在草稿里、只会变少不会变多，播放头不超过片尾', () => {
  for (let seed = 1; seed <= 2000; seed++) {
    const r = rng(seed);
    const { store } = storeWith();
    const p0 = randomProject(r, { clips: 6 });
    store.changed(ev(p0, 0, 'open'));
    const ids = allClips(p0).map((c) => c.id);
    const sel = ids.filter(() => r.chance(0.5));
    store.set({ selection: sel, playhead: r.int(0, 5_000_000) });
    const before = store.state.selection, ph = store.state.playhead;
    const p1 = randomProject(r, { clips: 6 });
    store.changed(ev(p1, 1, 'ui'));
    const now = store.state.selection;
    assert.ok(now.every((id) => findClip(p1, id)), `seed ${seed}: 选中里有已经不存在的片段 ${now}`);
    assert.ok(now.every((id) => before.includes(id)), `seed ${seed}: 选中凭空多了片段`);
    assert.ok(store.state.playhead <= projectEnd(p1) && store.state.playhead <= ph, `seed ${seed}: 播放头 ${store.state.playhead} 超过片尾 ${projectEnd(p1)}`);
  }
});

test('播放头：seek / scrub / step 的结果永远是 0..片尾 的整数；select 加选两次回到原样、不出现重复', () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const { store } = storeWith();
    const p = randomProject(r);
    store.changed(ev(p, 0, 'open'));
    const end = projectEnd(p);
    const t = r.pick([-5, 0, 1, end - 1, end, end + 1, 1e12, -1e12, r.int(-1000, end + 1000), r.int(0, end) + 0.5]);
    store.seek(t);
    const a = store.state.playhead;
    assert.ok(Number.isInteger(a) && a >= 0 && a <= end, `seed ${seed}: seek(${t}) -> ${a}, end=${end}`);
    store.scrub(t);
    assert.ok(store.state.playhead === a, `seed ${seed}: scrub 和 seek 夹得不一样`);
    store.step(r.int(-200, 200));
    assert.ok(Number.isInteger(store.state.playhead) && store.state.playhead >= 0 && store.state.playhead <= end, `seed ${seed}: step 出界 ${store.state.playhead}`);
    const ids = allClips(p).map((c) => c.id);
    if (ids.length) {
      const id = r.pick(ids);
      store.select(null);
      const base = r.shuffle(ids).slice(0, r.int(0, ids.length)).filter((x) => x !== id);
      store.set({ selection: base });
      store.select(id, true); store.select(id, true);
      assert.deepEqual(store.state.selection, base, `seed ${seed}: 加选两次没回到原样`);
      store.select(id, true);
      assert.equal(new Set(store.state.selection).size, store.state.selection.length, `seed ${seed}: 选中出现重复`);
    }
  }
});

test('倍速夹在范围里：正放 0.25–4、倒放 −2–−0.5，再夹一次不变', () => {
  const { store } = storeWith();
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const v = r.pick([0, 0.1, 0.25, 1, 4, 5, -0.1, -0.5, -2, -9, -1e9, 1e9]) + (r.chance(0.5) ? r() * 3 - 1.5 : 0);
    store.setRate(v);
    const a = store.state.rate;
    assert.ok(a >= 0.25 && a <= 4 ? v >= 0 : a >= -2 && a <= -0.5, `seed ${seed}: setRate(${v}) -> ${a}`);
    store.setRate(a);
    assert.equal(store.state.rate, a, `seed ${seed}: 再夹一次变了`);
  }
});

test('入出点：setRange 只收 start<end 且夹在片内；setIn / setOut 之后入点不晚于出点、都在片内', () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const { store } = storeWith();
    const p = randomProject(r, { clips: 6 });
    store.changed(ev(p, 0, 'open'));
    const end = projectEnd(p);
    const log: string[] = [];
    for (let i = r.int(1, 8); i > 0; i--) {
      const what = r.pick(['in', 'out', 'range', 'seek', 'clear'] as const);
      const a = r.int(-1000, end + 1000), b = r.int(-1000, end + 1000);
      log.push(`${what}(${a},${b})`);
      if (what === 'in') store.setIn(); else if (what === 'out') store.setOut();
      else if (what === 'range') { const was = store.state.range; store.setRange(a, b); const lo = Math.max(0, Math.min(end, Math.min(a, b))), hi = Math.max(0, Math.min(end, Math.max(a, b))); if (!(hi > lo)) assert.equal(store.state.range, was, `seed ${seed}: 空区间也被收下 ${log}`); }
      else if (what === 'seek') store.seek(a); else store.clearRange();
      const rg = store.state.range;
      if (rg) assert.ok(0 <= rg[0] && rg[0] <= rg[1] && rg[1] <= end, `seed ${seed}: 入出点 ${rg} 出界/倒置 ${log}`);
    }
  }
});

test('入出点不会是一段零长度的空区间（导出框读它只导这一段）', () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const { store } = storeWith();
    const p = randomProject(r, { clips: 6 });
    store.changed(ev(p, 0, 'open'));
    const end = projectEnd(p);
    if (end <= 0) continue;
    store.setRange(0, end);
    store.seek(end);
    store.setIn();
    assert.deepEqual(store.state.range, [0, end]);
    store.seek(0);
    store.setOut();
    assert.deepEqual(store.state.range, [0, end]);
    store.clearRange();
    for (let i = r.int(1, 6); i > 0; i--) {
      store.seek(r.pick([0, end, r.int(0, end)]));
      if (r.chance(0.5)) store.setIn(); else store.setOut();
      const rg = store.state.range;
      if (rg) assert.ok(rg[1] > rg[0], `seed ${seed}: 播放头 ${store.state.playhead}/${end} 按 I/O 后入出点 ${rg} 是空的`);
    }
  }
});

test('轨道高度：永远夹在 20–160、取整；锁着的轨不动；不存盘时不发操作', () => {
  for (let seed = 1; seed <= 2000; seed++) {
    const r = rng(seed);
    const { store, calls } = storeWith();
    const p = randomProject(r, { locks: true });
    store.changed(ev(p, 0, 'open'));
    const tk = r.pick(p.tracks);
    const h = r.pick([null, -50, 0, 19, 20, 20.4, 100.5, 160, 161, 1e9]);
    const save = r.chance(0.5);
    store.setTrackH(tk.id, h, save);
    const got = store.state.trackH[tk.id];
    if (tk.locked) { assert.equal(got, undefined, `seed ${seed}: 锁着的轨高度被改`); assert.equal(calls.apply.length, 0); continue; }
    if (h === null) assert.equal(got, undefined);
    else if (save) { assert.equal(got, undefined, `seed ${seed}: 存盘后界面里不该再留本机高度`); const op = calls.apply.at(-1)?.ops[0] as Extract<Op, { op: 'set_track' }> | undefined; assert.ok(op && typeof op.value === 'number' && Number.isInteger(op.value) && op.value >= 20 && op.value <= 160, `seed ${seed}: 发出的高度 ${JSON.stringify(op)}`); }
    else { assert.ok(got !== undefined && Number.isInteger(got) && got >= 20 && got <= 160, `seed ${seed}: h=${h} -> ${got}`); assert.equal(calls.apply.length, 0, `seed ${seed}: 拖的时候就发操作了`); }
  }
});

test('applyChecked 只把本次确实入栈且仍然最新的版本交给专属撤销', async () => {
  const project = randomProject(rng(68));
  const ok = ev(structuredClone(project), 6, 'ui', { canUndo: true, undoStep: true });
  for (const result of [ok, { ...ok, revision: 5 }, { ...ok, undoStep: undefined }, { ...ok, undoStep: false }, { ...ok, canUndo: false }, { ...ok, unsaved: true }]) {
    const { store, calls } = storeWith({ apply: async () => result });
    store.changed(ev(project, 5, 'open', { canUndo: true }));
    assert.equal(await store.applyChecked(del(['a']), project), result === ok ? 6 : null);
    assert.deepEqual(calls.undo, []);
  }
  const { store } = storeWith({ apply: async () => ok });
  store.changed(ev(project, 5, 'open', { canUndo: true }));
  const pending = store.applyChecked(del(['a']), project);
  store.changed(ev(structuredClone(project), 7, 'ui', { canUndo: true, undoStep: true }));
  assert.equal(await pending, null);
});

test('applyChecked / undoChecked 只在「草稿、版本没变、没有功能在跑、没有动画」时才动手，其余一律不发请求', () => {
  for (let seed = 1; seed <= 1500; seed++) {
    const r = rng(seed);
    const { store, calls } = storeWith();
    const p = randomProject(r);
    store.changed(ev(p, 3, 'open'));
    const asked = r.chance(0.6) ? p : randomProject(r);
    const running = r.chance(0.3), live = r.chance(0.3);
    if (running) store.set({ running: { name: 'x', label: 'x', progress: null } });
    if (live) store.set({ live: ev(randomProject(r), 4, 'ai') });
    const okApply = asked === p && !running && !live;
    return_check: {
      const before = calls.apply.length;
      void store.applyChecked(del(['a']), asked);
      assert.equal(calls.apply.length > before, okApply, `seed ${seed}: applyChecked same=${asked === p} running=${running} live=${live}`);
      if (okApply) assert.equal(calls.apply.at(-1)!.rev, 3, `seed ${seed}: 没带上版本号`);
    }
    const rev = r.pick([2, 3, 4]);
    const bu = calls.undo.length;
    void store.undoChecked(rev);
    assert.equal(calls.undo.length > bu, rev === 3 && !running && !live, `seed ${seed}: undoChecked rev=${rev} running=${running} live=${live}`);
  }
});

test('apply：空操作不发请求；发出前一定先落到最新草稿', () => {
  for (let seed = 1; seed <= 800; seed++) {
    const r = rng(seed);
    const { store, calls } = storeWith();
    store.changed(ev(randomProject(r), 0, 'open'));
    void store.apply([]);
    assert.equal(calls.apply.length, 0, `seed ${seed}: 空操作也发了`);
    const p1 = randomProject(r);
    store.changed(ev(p1, 1, 'ai', { ops: del(['zz']) }));
    assert.ok(store.state.live, `seed ${seed}: 动画应在放`);
    void store.apply(del(['q']));
    assert.equal(store.state.live, null, `seed ${seed}: apply 没先落定`);
    assert.equal(store.state.project, p1);
  }
});

function previewBackend(withLoop: boolean) {
  const seeks: number[] = [], loops: [boolean, [number, number] | undefined][] = [];
  const listeners: ((s: PreviewState) => void)[] = [];
  const ok = async () => {};
  const preview = {
    seek: async (t: number) => { seeks.push(t); }, play: ok, pause: ok, toggle: ok, scrub: ok, scrubEnd: ok, rate: ok, peek: ok, peekEnd: ok,
    onState: (cb: (s: PreviewState) => void) => { listeners.push(cb); return () => {}; },
    ...(withLoop ? { loop: async (on: boolean, range?: [number, number]) => { loops.push([on, range]); } } : {}),
  };
  return { seeks, loops, backend: { preview } };
}

test('B027 有原生播放器时：循环由播放器转，界面自己一次都不跳回入点；开关把入出点原样交给 preview_loop', () => {
  for (let seed = 1; seed <= 1500; seed++) {
    const r = rng(seed);
    const pv = previewBackend(true);
    const { store } = storeWith(pv.backend);
    const p = randomProject(r, { clips: 6 });
    store.changed(ev(p, 0, 'open'));
    const end = projectEnd(p);
    if (end < 3 * FRAME) continue;
    store.setRange(r.int(0, end - 2 * FRAME), end);
    const range = store.state.range;
    store.toggleLoop();
    assert.deepEqual(pv.loops.at(-1), [true, range ?? undefined], `seed ${seed}: 开循环交给播放器的入出点不对`);
    for (let i = r.int(1, 12); i > 0; i--) store.set({ playing: r.chance(0.7), playhead: r.int(0, end + FRAME), rate: r.pick([1, 2, 0.5, -1]) });
    assert.deepEqual(pv.seeks, [], `seed ${seed}: 播放器自己循环时界面不该再 seek（会多放一帧）：${pv.seeks}`);
    store.toggleLoop();
    assert.deepEqual(pv.loops.at(-1), [false, undefined], `seed ${seed}: 关循环不该再带入出点`);
  }
});

test('B027 没有原生循环（浏览器、样机）时：正放放到出点就跳回入点，播放头永远不会停在出点之后', () => {
  for (let seed = 1; seed <= 1500; seed++) {
    const r = rng(seed);
    const pv = previewBackend(false);
    const { store } = storeWith(pv.backend);
    const p = randomProject(r, { clips: 6 });
    store.changed(ev(p, 0, 'open'));
    const end = projectEnd(p);
    if (end < 6 * FRAME) continue;
    const a = r.int(0, end - 4 * FRAME), b = r.int(a + 2 * FRAME, end);
    store.setRange(a, b);
    store.toggleLoop();
    store.set({ playing: true });
    const at = r.int(a, end);
    store.set({ playhead: at });
    if (at >= b - FRAME / 2) assert.equal(store.state.playhead, a, `seed ${seed}: 到了出点 ${b} 还停在 ${store.state.playhead}（入点 ${a}）`);
    else assert.equal(store.state.playhead, at, `seed ${seed}: 没到出点就被拉回了`);
  }
});

const ASKS = ['canPaste', 'canCompound', 'hasSelection', 'lookChoices', 'canFill', 'hasLook'];
test('B218 命令表里每一个会动手的命令（不是「只问不动手」的）一调用就先把正在放的 AI 动画落定；只问不动手的不落定', async () => {
  const names = Object.keys(commands(storeWith().store));
  assert.ok(names.length > 30, '命令表怎么变这么短');
  for (const name of names) {
    for (let seed = 1; seed <= 6; seed++) {
      const r = rng(seed);
      const { store } = storeWith({ pickMedia: async () => null, pickVideo: async () => null });
      const p0 = randomProject(r, { clips: 4 }), p1 = randomProject(r, { clips: 4 });
      store.changed(ev(p0, 0, 'open'));
      store.changed(ev(p1, 1, 'ai', { ops: del(['zz']) }));
      assert.ok(store.state.live, `${name}: 动画应在放`);
      const cmd = commands(store) as unknown as Record<string, (...a: unknown[]) => unknown>;
      try { await cmd[name]!(); } catch {  }
      if (ASKS.includes(name) || /^(can|has)[A-Z]|^lookChoices$/.test(name)) assert.ok(store.state.live, `${name}: 只问不动手，不该把动画跳掉`);
      else assert.equal(store.state.live, null, `${name}: 动手前没先落到最新草稿`);
    }
  }
});

test('B218 按 S 分割：切的永远是「最新草稿」里压着播放头的主轨片段，不是旧版本里的', async () => {
  for (let seed = 1; seed <= 1500; seed++) {
    const r = rng(seed);
    const { store, calls } = storeWith();
    const lens = Array.from({ length: r.int(2, 5) }, () => r.int(2, 9) * 1_000_000);
    let at = 0;
    const clips = lens.map((l, i) => { const c = video(`v${i}`, at, l); at += l; return c; });
    const before = draft([{ id: 'main', main: true, kind: 'video', clips }]);
    const gone = clips.filter(() => r.chance(0.4)).map((c) => c.id);
    let t = 0;
    const kept = clips.filter((c) => !gone.includes(c.id)).map((c) => { const n = { ...c, start: t }; t += c.src_out; return n; });
    const after = draft([{ id: 'main', main: true, kind: 'video', clips: kept }]);
    store.changed(ev(before, 0, 'open'));
    store.set({ playhead: r.int(0, at) });
    store.changed(ev(after, 1, 'ai', { ops: del(gone) }));
    const ph = store.state.playhead;
    const want = kept.filter((c) => c.start < ph && clipEnd(c) > ph).map((c) => c.id);
    await commands(store).splitAt();
    const sent = calls.apply.at(-1)?.ops;
    if (!want.length) { assert.equal(sent, undefined, `seed ${seed}: 最新草稿里没东西可切却发了 ${JSON.stringify(sent)}`); continue; }
    assert.deepEqual(sent, want.map((clip) => ({ op: 'split', clip, at: ph })), `seed ${seed}: 播放头 ${ph}，最新草稿 ${kept.map((c) => `${c.id}[${c.start},${clipEnd(c)})`)}`);
  }
});

test('runFeature：成功、被停、忙、缺模型、别的错——结束后「正在跑」一定清掉、结果一定写进 notes、失败返回 null；已经有功能在跑时不发第二个、不动正在跑的那个', async () => {
  const { judgeMask } = await load.import<typeof import('./store.ts')>('./store.ts');
  for (let seed = 1; seed <= 600; seed++) {
    const r = rng(seed);
    const outcome = r.pick(['ok', 'cancelled', 'busy', 'models', 'other', 'okWarn'] as const);
    let ran = 0, offs = 0;
    const feature = {
      run: async () => {
        ran++;
        if (outcome === 'ok') return { lines: ['做好了'], data: { ok: true } };
        if (outcome === 'okWarn') return { lines: ['还露脸：片段 v1 第 2 秒', '别的'], data: { ok: false } };
        if (outcome === 'cancelled') throw { code: 'cancelled', message: '已停' };
        if (outcome === 'busy') throw { code: 'busy', message: '草稿忙' };
        if (outcome === 'models') throw { code: 'invalid', message: '还没装人脸模型，先到设置下载' };
        throw new Error('炸了');
      },
      cancel: async () => {}, list: async () => [],
      onProgress: () => () => { offs++; },
    };
    const { store } = storeWith({ feature });
    store.changed(ev(randomProject(r), 0, 'open'));
    let opened = 0;
    store.onAction = () => { opened++; };
    const key = `k${seed}`;
    if (r.chance(0.2)) {
      store.set({ running: { name: 'other', label: '别的功能', progress: null } });
      const got = await store.runFeature('x', {}, '干活', key);
      assert.equal(got, null); assert.equal(ran, 0, `seed ${seed}: 忙着还发了第二个`);
      assert.equal(store.state.running?.name, 'other', `seed ${seed}: 动了正在跑的那个`);
      continue;
    }
    const got = await store.runFeature('x', { clip: 'v1' }, '干活', key, outcome === 'okWarn' || outcome === 'ok' ? judgeMask : undefined);
    assert.equal(store.state.running, null, `seed ${seed}: ${outcome} 以后「正在跑」没放下`);
    assert.equal(offs, 1, `seed ${seed}: 进度监听没取消`);
    const note = store.state.notes[key];
    assert.ok(note && note.lines.length + (note.warn ? 1 : 0) > 0, `seed ${seed}: ${outcome} 没留下结果`);
    if (outcome === 'ok' || outcome === 'okWarn') assert.ok(got); else assert.equal(got, null);
    assert.equal(note.tone, { ok: 'ok', okWarn: 'warn', cancelled: 'warn', busy: 'warn', models: 'error', other: 'error' }[outcome], `seed ${seed}: ${outcome} 的语气`);
    if (outcome === 'okWarn') assert.ok(note.warn && !note.lines.some((l) => /打好了/.test(l)), `seed ${seed}: 没打干净却没显眼地说`);
    assert.equal(opened, outcome === 'models' ? 1 : 0, `seed ${seed}: 缺模型才请外面打开下载`);
  }
});

test('快捷键表里每个动作的每一位，在随机草稿上按一下都不抛错、播放头始终是有限的非负数', async () => {
  const keymap = await load.import<typeof import('./timeline/keymap.ts')>('./timeline/keymap.ts');
  const g = globalThis as Record<string, unknown>;
  g.window ??= globalThis; g.requestAnimationFrame ??= () => 0; g.cancelAnimationFrame ??= () => {}; g.dispatchEvent ??= () => true; g.innerWidth ??= 1200; g.innerHeight ??= 800;
  for (const a of keymap.ACTIONS) for (let slot = 0; slot < a.keys.length; slot++) for (let seed = 1; seed <= 25; seed++) {
    const r = rng(seed * 31 + slot);
    const { store } = storeWith({ preview: undefined });
    const p0 = randomProject(r, { clips: 4 });
    store.changed(ev(p0, 0, 'open'));
    store.set({ selection: allClips(p0).filter(() => r.chance(0.5)).map((c) => c.id), playhead: r.int(0, 8_000_000) });
    const cmd = commands(store);
    const zoom = { zoomIn() {}, zoomOut() {}, fit() {} };
    try { await a.run({ store, cmd, zoom, e: { repeat: false, code: 'x' } as KeyboardEvent, slot }); }
    catch (e) { assert.fail(`${a.id}#${slot} seed ${seed}: 抛错 ${e}`); }
    if (store.state.project) assert.ok(Number.isFinite(store.state.playhead) && store.state.playhead >= 0, `${a.id}#${slot}: 播放头 ${store.state.playhead}`);
  }
});
