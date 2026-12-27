import { test } from 'node:test';
import assert from 'node:assert/strict';
import type { AgentEvent, ChatLine, ChatRunning, EventMap } from '../api/types.ts';
import { bindAsyncListen } from '../api/index.ts';
import { buildDraftSendRequest, createChatController, fold, syncDraftChat, toMsg, type Msg, type Off, type SendRequest, type SyncHandle } from './chatSync.ts';

function rng(seed: number) { let x = (Math.imul(seed | 0, 0x9e3779b1) | 0) || 1; const n = () => { x ^= x << 13; x ^= x >>> 17; x ^= x << 5; return (x >>> 0) / 4294967296; }; for (let i = 0; i < 4; i++) n(); return Object.assign(n, { int: (a: number, b: number) => a + Math.floor(n() * (b - a + 1)), pick: <T,>(xs: readonly T[]): T => xs[Math.floor(n() * xs.length)]!, chance: (p: number) => n() < p }); }
type R = ReturnType<typeof rng>;
const settle = () => new Promise<void>((ok) => setImmediate(ok));
function deferred<T = void>() {
  let resolve!: (v: T | PromiseLike<T>) => void; let reject!: (e?: unknown) => void;
  const promise = new Promise<T>((a, b) => { resolve = a; reject = b; });
  return { promise, resolve, reject };
}
type Payload = EventMap['ai:event'];
const WORDS = ['你', '好', 'a', ' ', '😀', '剪'];
const str = (r: R, n = 5) => '字' + Array.from({ length: r.int(0, n) }, () => r.pick(WORDS)).join('');
function randomEvent(r: R): AgentEvent {
  switch (r.int(0, 5)) {
    case 0: case 1: return { type: 'text', text: str(r) };
    case 2: return { type: 'reasoning', text: str(r) };
    case 3: return { type: 'tool_call', id: r.pick(['t1', 't2']), name: 'n', args: {} };
    case 4: return { type: 'done', reason: 'finished', steps: 1 };
    default: return { type: 'error', kind: 'k', message: str(r) };
  }
}

function world() {
  const st = {
    msgs: [] as Msg[], running: false, syncing: false, clearing: false, listenError: null as string | null,
    seqRef: { current: 0 }, sent: [] as { id: string; text: string; clips?: string[] }[], blocked: [] as { reason: string; kind: string }[],
    runningCalls: [] as { id: string; listenerReady: boolean }[], historyCalls: [] as string[], clearCalls: [] as string[],
    errors: [] as unknown[], retryErrors: [] as unknown[], clearErrors: [] as unknown[],
    text: '', chips: [] as { id: string; label: string }[],
  };
  const sessions: { listeners: Set<(p: Payload) => void>; readyD: ReturnType<typeof deferred<void>>; ready: boolean; offCalls: number }[] = [];
  const snaps = new Map<string, ReturnType<typeof deferred<ChatRunning>>[]>();
  const hist = new Map<string, ReturnType<typeof deferred<ChatLine[]>>[]>();
  const sendD: ReturnType<typeof deferred<void>>[] = [];
  const clearD: ReturnType<typeof deferred<void>>[] = [];
  const cfg = { autoSend: true, autoClear: true, autoSnap: false };
  const deps = {
    seqRef: st.seqRef,
    setMsgs: (u: Msg[] | ((p: Msg[]) => Msg[])) => { st.msgs = typeof u === 'function' ? u(st.msgs) : u; },
    setRunning: (r: boolean) => { st.running = r; },
    setSyncing: (s: boolean) => { st.syncing = s; },
    setClearing: (c: boolean) => { st.clearing = c; },
    setListenError: (e: string | null) => { st.listenError = e; },
    onSendBlocked: (reason: string, kind: string) => { st.blocked.push({ reason, kind }); },
    onRetryError: (e: unknown) => { st.retryErrors.push(e); },
    onClearError: (e: unknown) => { st.clearErrors.push(e); },
    callRunning: (id: string) => {
      const cur = sessions.at(-1);
      st.runningCalls.push({ id, listenerReady: !!cur?.ready });
      const d = deferred<ChatRunning>();
      (snaps.get(id) ?? snaps.set(id, []).get(id)!).push(d);
      return d.promise;
    },
    callHistory: (id: string) => {
      st.historyCalls.push(id);
      const d = deferred<ChatLine[]>();
      (hist.get(id) ?? hist.set(id, []).get(id)!).push(d);
      return d.promise;
    },
    callSend: (a: { id: string; text: string; clips?: string[] }) => {
      st.sent.push(a);
      if (cfg.autoSend) return Promise.resolve();
      const d = deferred<void>(); sendD.push(d); return d.promise;
    },
    callClear: (id: string) => {
      st.clearCalls.push(id);
      if (cfg.autoClear) return Promise.resolve();
      const d = deferred<void>(); clearD.push(d); return d.promise;
    },
    onAiEvent: (cb: (p: Payload) => void): Off => {
      const s = { listeners: new Set([cb]), readyD: deferred<void>(), ready: false, offCalls: 0 };
      s.readyD.promise.then(() => { s.ready = true; }, () => {});
      sessions.push(s);
      const off = (() => { s.offCalls += 1; s.listeners.delete(cb); }) as Off;
      off.ready = s.readyD.promise;
      return off;
    },
  };
  const emit = (si: number, p: Payload) => { for (const cb of [...sessions[si]!.listeners]) cb(p); };
  const controller = createChatController(deps);
  const snap = (id: string, i = 0) => snaps.get(id)![i]!;
  return { st, sessions, snaps, hist, sendD, clearD, cfg, deps, emit, controller, snap };
}

const line = (role: 'user' | 'assistant', text: string): ChatLine => ({ role, text });
const NO_UNHANDLED = (): { seen: unknown[]; stop: () => void } => {
  const seen: unknown[] = []; const f = (e: unknown) => { seen.push(e); }; process.on('unhandledRejection', f);
  return { seen, stop: () => process.off('unhandledRejection', f) };
};

function model(snapshot: ChatRunning | null, evs: Payload[], draft: string) {
  let msgs: Msg[] = [];
  let running = false;
  let cur = 0;
  if (snapshot) {
    cur = snapshot.seq ?? 0;
    msgs = snapshot.history.map(toMsg);
    if (snapshot.user) { msgs.push(toMsg(snapshot.user)); msgs.push({ role: 'assistant', parts: (snapshot.events ?? []).reduce<Msg['parts']>(fold, []) }); }
    running = snapshot.running;
  }
  for (const e of evs) {
    if (e.id !== draft) continue;
    if (typeof e.seq === 'number') { if (e.seq <= cur) continue; cur = e.seq; }
    running = !(e.event.type === 'done' || e.event.type === 'error');
    const last = msgs.at(-1);
    const reply = last?.role === 'assistant' ? last : { role: 'assistant' as const, parts: [] };
    msgs = [...(last === reply ? msgs.slice(0, -1) : msgs), { ...reply, parts: fold(reply.parts, e.event) }];
  }
  return { msgs, running, seq: cur };
}


test('连上一份草稿：切过去立刻清空旧消息、重置序号并标「同步中」；先等监听挂好才读快照；监听前后到的事件一个不丢（含紧跟快照的 done）；快照和历史都读不出来也放开缓冲；对话和在不在跑 = 快照 + 被接受的事件', async () => {
  for (let seed = 1; seed <= 300; seed++) {
    const r = rng(seed);
    const w = world();
    w.st.msgs = [{ role: 'user', parts: [{ type: 'text', text: '旧草稿的话' }] }]; w.st.running = true; w.st.seqRef.current = 77;
    const handle = w.controller.connect('d1');
    const ctx = `seed ${seed}`;
    assert.deepEqual(w.st.msgs, [], `${ctx}: 切过去瞬间没清掉旧消息`);
    assert.equal(w.st.running, false, `${ctx}: 旧的「在跑」没复位`);
    assert.equal(w.st.syncing, true, `${ctx}: 没标同步中`);
    assert.equal(w.st.seqRef.current, 0, `${ctx}: 序号没重置，旧序号会让新草稿的事件被当成重复丢掉`);
    const S: ChatRunning = { running: r.chance(0.4), seq: r.int(0, 4), history: Array.from({ length: r.int(0, 2) }, (_, i) => line(i % 2 ? 'assistant' : 'user', str(r))), ...(r.chance(0.4) ? { user: line('user', str(r)), events: [randomEvent(r)] } : {}) };
    const evs: Payload[] = []; let seq = S.seq;
    for (let i = r.int(0, 9); i > 0; i--) { const roll = r(); const s = roll < 0.2 ? seq : roll < 0.3 ? Math.max(0, seq - 1) : (seq += 1); evs.push({ id: r.chance(0.1) ? 'other' : 'd1', ...(r.chance(0.9) ? { seq: s } : {}), event: randomEvent(r) }); }
    const a = r.int(0, evs.length), b = r.int(a, evs.length);
    const readyFails = r.chance(0.2);
    const mode = r.pick(['ok', 'hist', 'none'] as const);
    for (const e of evs.slice(0, a)) w.emit(0, e);
    await settle();
    assert.equal(w.st.runningCalls.length, 0, `${ctx}: 监听还没挂好就去读快照了`);
    if (readyFails) w.sessions[0]!.readyD.reject(new Error('listen failed')); else w.sessions[0]!.readyD.resolve();
    await settle();
    if (readyFails) {
      assert.equal(w.st.runningCalls.length + w.st.historyCalls.length, 0, `${ctx}: 监听没挂上还去读了快照/历史`);
      assert.equal(w.st.syncing, false, `${ctx}`); assert.ok(w.st.listenError, `${ctx}: 没给出可恢复的错误提示`); assert.equal(w.st.running, false, `${ctx}`);
      for (const e of evs.slice(a)) w.emit(0, e);
      assert.deepEqual(w.st.msgs, [], `${ctx}: 监听失败后还在收事件`);
      const sent: SendRequest = { text: '你好' };
      assert.equal(await handle.send(sent), false, `${ctx}`);
      assert.deepEqual(w.st.sent, [], `${ctx}: 监听失败还把话发出去了`);
      assert.deepEqual(w.st.blocked.map((x) => x.kind), ['listen_failed'], `${ctx}`);
      handle();
      continue;
    }
    assert.deepEqual(w.st.runningCalls, [{ id: 'd1', listenerReady: true }], `${ctx}: 要在监听挂好之后读一次快照`);
    for (const e of evs.slice(a, b)) w.emit(0, e);
    if (mode === 'ok') w.snap('d1').resolve(S);
    else { w.snap('d1').reject(new Error('x')); await settle(); if (mode === 'hist') { w.hist.get('d1')![0]!.resolve(S.history); } else w.hist.get('d1')![0]!.reject(new Error('y')); }
    await settle();
    assert.equal(w.st.syncing, false, `${ctx}: 同步完没解除「同步中」(${mode})`);
    for (const e of evs.slice(b)) w.emit(0, e);
    const wantM = mode === 'ok' ? model(S, evs, 'd1') : mode === 'hist' ? model({ running: false, seq: 0, history: S.history }, evs, 'd1') : model({ running: false, seq: 0, history: [] }, evs, 'd1');
    assert.deepEqual(w.st.msgs, wantM.msgs, `${ctx} (${mode}): 事件切在 ${a}/${b} 共 ${evs.length}`);
    assert.equal(w.st.running, wantM.running, `${ctx} (${mode}): 在不在跑`);
    handle();
  }
});


test('排队中的发送：切到别的草稿或卸载后立刻失效（不发、不提交、旧快照不复活）；快照回来之后才发的，发出去的任务切走也不被取消，迟到的失败不污染新草稿', async () => {
  for (let seed = 1; seed <= 200; seed++) {
    const r = rng(seed ^ 0x51);
    const w = world();
    const ctx = `seed ${seed}`;
    const a = w.controller.connect('A');
    await settle(); w.sessions[0]!.readyD.resolve(); await settle();
    let committed = 0;
    const tA = `甲${str(r)}`;
    const pending = a.send({ text: tA, clips: [{ id: 'c1', label: '片段' }], onCommit: () => { committed += 1; } });
    await settle();
    assert.deepEqual(w.st.sent, [], `${ctx}: 快照没回来就抢发`);
    const order = r.pick(['switch-then-snap', 'snap-then-switch', 'unmount-then-snap'] as const);
    let lateReject: (() => void) | null = null;
    if (order === 'snap-then-switch') {
      w.cfg.autoSend = false;
      w.snap('A').resolve({ running: false, seq: 0, history: [line('user', 'A的旧话')] });
      await settle();
      assert.equal(w.st.sent.length, 1, `${ctx}: 快照回来后排队的话应该发出去`);
      assert.deepEqual(w.st.sent[0], { id: 'A', text: tA.trim(), clips: ['c1'] }, `${ctx}`);
      assert.equal(committed, 1, `${ctx}`);
      lateReject = () => w.sendD[0]!.reject(new Error('late fail'));
      const cancelCalls = w.st.clearCalls.length;
      const b = w.controller.connect('B');
      assert.equal(w.st.clearCalls.length, cancelCalls, `${ctx}: 切走时动了别的（取消了已经发出去的任务）`);
      await settle(); w.sessions[1]!.readyD.resolve(); await settle();
      const before = JSON.stringify([w.st.msgs, w.st.running, w.st.syncing, w.st.listenError]);
      lateReject!();
      assert.equal(await pending, false, `${ctx}: 旧草稿迟到的失败应是 false`);
      assert.equal(JSON.stringify([w.st.msgs, w.st.running, w.st.syncing, w.st.listenError]), before, `${ctx}: 旧草稿迟到的失败改了新草稿的界面状态`);
      w.snap('B').resolve({ running: false, seq: 0, history: [line('user', 'B的话')] });
      await settle();
      assert.deepEqual(w.st.msgs.map((m) => (m.parts[0] as { text: string }).text), ['B的话'], `${ctx}`);
      b();
      continue;
    }
    if (order === 'switch-then-snap') {
      const b = w.controller.connect('B');
      assert.equal(await pending, false, `${ctx}: 切走后排队的发送必须失效`);
      await settle(); w.sessions[1]!.readyD.resolve(); await settle();
      w.snap('A').resolve({ running: true, seq: 5, history: [line('user', 'A的旧话')], user: line('user', 'A正在做'), events: [{ type: 'text', text: 'A在回话' }] });
      await settle();
      assert.deepEqual(w.st.msgs, [], `${ctx}: 旧草稿的快照晚到后「复活」了`);
      assert.equal(w.st.running, false, `${ctx}`);
      assert.equal(w.st.seqRef.current, 0, `${ctx}: 旧快照的序号覆盖了新草稿`);
      w.snap('B').resolve({ running: false, seq: 2, history: [line('user', 'B的话'), line('assistant', 'B答')] });
      await settle();
      assert.deepEqual((w.st.msgs as Msg[]).map((m) => (m.parts[0] as { text: string }).text), ['B的话', 'B答'], `${ctx}`);
      assert.equal(await b.send({ text: ' 新话 ' }), true, `${ctx}: 新草稿应该能发`);
      assert.deepEqual(w.st.sent, [{ id: 'B', text: '新话' }], `${ctx}: 只该有新草稿的这一条，且 id 是新草稿`);
      b();
    } else {
      w.controller.dispose();
      assert.equal(await pending, false, `${ctx}: 卸载后排队的发送必须失效`);
      w.snap('A').resolve({ running: false, seq: 1, history: [line('user', '不该出现')] });
      await settle();
      assert.deepEqual(w.st.msgs, [], `${ctx}: 卸载后旧快照还写了界面`);
      assert.equal(w.sessions[0]!.offCalls, 1, `${ctx}: 卸载要退订监听`);
    }
    assert.deepEqual(w.st.sent, order === 'switch-then-snap' ? [{ id: 'B', text: '新话' }] : [], `${ctx}`);
    assert.equal(committed, 0, `${ctx}: 失效的发送不该提交（不该清掉用户的输入）`);
    assert.equal(a.isAlive(), false, `${ctx}`);
  }
});

test('留在原草稿恢复连接期间发话：快照回来后正常发出（带去掉空白的话和片段 id）；恢复中的重复发送、空话、在跑时的发送一律不发', async () => {
  for (let seed = 1; seed <= 200; seed++) {
    const r = rng(seed ^ 0x52);
    const w = world();
    const h = w.controller.connect('D');
    await settle(); w.sessions[0]!.readyD.resolve(); await settle();
    const ctx = `seed ${seed}`;
    const text = ` ${str(r)}\n`;
    const clips = Array.from({ length: r.int(0, 3) }, (_, i) => ({ id: `c${i}`, label: `片${i}` }));
    let c1 = 0, c2 = 0;
    const p1 = h.send({ text, clips, onCommit: () => { c1 += 1; } });
    const p2 = h.send({ text: '第二句', onCommit: () => { c2 += 1; } });
    const p3 = h.send({ text: '   ', onCommit: () => { c2 += 1; } });
    assert.equal(await p2, false, `${ctx}: 恢复中再发一句不该进来`);
    assert.equal(await p3, false, `${ctx}: 空话不发`);
    w.snap('D').resolve({ running: false, seq: 0, history: [] });
    assert.equal(await p1, true, `${ctx}`);
    assert.deepEqual(w.st.sent, [{ id: 'D', text: text.trim(), ...(clips.length ? { clips: clips.map((c) => c.id) } : {}) }], `${ctx}`);
    assert.deepEqual([c1, c2], [1, 0], `${ctx}: 只该提交真正发出去的那一次`);
    assert.equal(w.st.running, true, `${ctx}`);
    assert.equal(await h.send({ text: '在跑时再发' }), false, `${ctx}: 在跑时不能再发`);
    assert.equal(w.st.sent.length, 1, `${ctx}`);
    h();
  }
});


test('恢复中回车甲、再打乙、再加引用：提交时只清甲和甲带的引用（乙和后加的引用留着）；失败了乙不被覆盖、甲留成独立的失败项，可以单独重试', async () => {
  for (let seed = 1; seed <= 250; seed++) {
    const r = rng(seed ^ 0x61);
    const w = world();
    const h = w.controller.connect('D');
    await settle(); w.sessions[0]!.readyD.resolve(); await settle();
    const ctx = `seed ${seed}`;
    const a = (str(r) + 'x').trim(), later = r.chance(0.7) ? str(r) : '';
    w.st.text = a; w.st.chips = [{ id: 'q1', label: '引用一' }];
    const req = buildDraftSendRequest({
      text: w.st.text, clearInput: true, clips: w.st.chips, clipLabel: (c) => c.label, getText: () => w.st.text, getChips: () => w.st.chips,
      setText: (u) => { w.st.text = u(w.st.text); }, setChips: (u) => { w.st.chips = u(w.st.chips); }, onError: (e) => { w.st.errors.push(e); },
    });
    const p = h.send(req);
    await settle();
    w.st.text += later; w.st.chips = [...w.st.chips, { id: 'q2', label: '引用二' }];
    const fail = r.chance(0.5);
    w.cfg.autoSend = false;
    w.snap('D').resolve({ running: false, seq: 0, history: [] });
    await settle();
    assert.equal(w.st.sent.length, 1, `${ctx}`);
    assert.equal(w.st.text, later, `${ctx}: 提交只该清掉甲，剩 ${JSON.stringify(w.st.text)} 应是 ${JSON.stringify(later)}`);
    assert.deepEqual(w.st.chips.map((c) => c.id), ['q2'], `${ctx}: 后加的引用要留着，甲带的要拿掉`);
    if (!fail) { w.sendD[0]!.resolve(); assert.equal(await p, true, `${ctx}`); w.st.running = false; h(); continue; }
    w.sendD[0]!.reject({ code: 'x', message: '失败了' });
    assert.equal(await p, false, `${ctx}`);
    const failedMsgs = w.st.msgs.filter((m) => m.failed);
    assert.equal(failedMsgs.length, 1, `${ctx}: 失败的甲应留成一条独立的失败项`);
    assert.equal(w.st.text, later, `${ctx}: 失败回滚不能覆盖后来打的字`);
    assert.equal(w.st.errors.length, 1, `${ctx}`);
    w.cfg.autoSend = true;
    assert.equal(await h.retry(failedMsgs[0]!.failed!.id), true, `${ctx}`);
    assert.deepEqual(w.st.sent[1], { id: 'D', text: a, clips: ['q1'] }, `${ctx}: 重试发的是原来那句和原来的引用`);
    assert.equal(w.st.msgs.filter((m) => m.failed).length, 0, `${ctx}`);
    h();
  }
});

test('发送失败的项各自独立：任意先后地发送、重试，失败项的个数、编号、重试发出去的内容始终和「失败过且还没重试成功」的集合一致', async () => {
  for (let seed = 1; seed <= 250; seed++) {
    const r = rng(seed ^ 0x62);
    const w = world();
    const h: SyncHandle = w.controller.connect('D');
    await settle(); w.sessions[0]!.readyD.resolve(); await settle(); w.snap('D').resolve({ running: false, seq: 0, history: [] }); await settle();
    const failed = new Map<string, string>();
    let seq = 0, n = 0;
    for (let step = 0; step < 14; step++) {
      const ctx = `seed ${seed} step ${step}`;
      w.cfg.autoSend = false;
      const sentBefore = w.st.sent.length, ids = [...failed.keys()];
      let p: Promise<boolean>; let text = ''; let retryId = '';
      if (ids.length && r.chance(0.5)) { retryId = r.pick(ids); text = failed.get(retryId)!; p = h.retry(retryId); } else { text = `话${++n}`; p = h.send({ text }); }
      await settle();
      assert.equal(w.st.sent.length, sentBefore + 1, `${ctx}`);
      assert.equal(w.st.sent.at(-1)!.text, text, `${ctx}: 发出去的不是该发的那句`);
      if (r.chance(0.5)) {
        w.sendD.at(-1)!.resolve(); assert.equal(await p, true, `${ctx}`);
        failed.delete(retryId);
        seq += 1; w.emit(0, { id: 'D', seq, event: { type: 'done', reason: 'finished', steps: 0 } }); await settle();
      } else {
        w.sendD.at(-1)!.reject(new Error('nope')); assert.equal(await p, false, `${ctx}`);
        if (!retryId) { const m = w.st.msgs.filter((x) => x.failed).at(-1)!; failed.set(m.failed!.id, text); }
      }
      const shown = new Map(w.st.msgs.filter((m) => m.failed).map((m) => [m.failed!.id, (m.parts[0] as { text: string }).text]));
      assert.deepEqual([...shown].sort(), [...failed].sort(), `${ctx}: 界面上的失败项和该有的不一致`);
      assert.equal(new Set(shown.keys()).size, shown.size, `${ctx}`);
      assert.equal(w.st.running, false, `${ctx}: 失败后不该一直显示在跑`);
    }
    h();
  }
});


test('清空在途期间：发送和重试一律不发（提示「清空中」）、输入保留；清空成功后对话和失败项清空；清空失败后恢复可发；在跑、排队时不让清空', async () => {
  for (let seed = 1; seed <= 200; seed++) {
    const r = rng(seed ^ 0x71);
    const w = world();
    const h = w.controller.connect('D');
    await settle(); w.sessions[0]!.readyD.resolve(); await settle(); w.snap('D').resolve({ running: false, seq: 0, history: [line('user', '旧')] }); await settle();
    const ctx = `seed ${seed}`;
    w.cfg.autoSend = false;
    const p0 = h.send({ text: '先失败' }); await settle(); w.sendD[0]!.reject(new Error('x')); await p0;
    const failedId = w.st.msgs.find((m) => m.failed)!.failed!.id;
    w.cfg.autoSend = true; w.cfg.autoClear = false;
    const sent0 = w.st.sent.length;
    const clearing = h.clear();
    await settle();
    assert.equal(w.st.clearing, true, `${ctx}`);
    let committed = 0;
    for (let i = r.int(1, 5); i > 0; i--) {
      const ok = r.chance(0.5) ? await h.send({ text: `新${i}`, onCommit: () => { committed += 1; } }) : await h.retry(failedId);
      assert.equal(ok, false, `${ctx}: 清空途中还能发/重试`);
    }
    assert.equal(w.st.sent.length, sent0, `${ctx}: 清空途中有话发了出去`);
    assert.equal(committed, 0, `${ctx}: 清空途中提交了输入`);
    assert.ok(w.st.blocked.length > 0 && w.st.blocked.every((b) => b.kind === 'clearing'), `${ctx}`);
    assert.equal(await h.clear(), false, `${ctx}: 清空中不能再清空`);
    assert.equal(w.st.clearCalls.length, 1, `${ctx}`);
    if (r.chance(0.5)) {
      w.clearD[0]!.resolve(); assert.equal(await clearing, true, `${ctx}`);
      assert.deepEqual(w.st.msgs, [], `${ctx}`); assert.equal(w.st.clearing, false, `${ctx}`);
      assert.equal(await h.retry(failedId), false, `${ctx}: 清空后旧的失败项不能再重试`);
    } else {
      w.clearD[0]!.reject(new Error('清不掉')); assert.equal(await clearing, false, `${ctx}`);
      assert.equal(w.st.clearing, false, `${ctx}: 清空失败要解除「清空中」`); assert.equal(w.st.clearErrors.length, 1, `${ctx}`);
      assert.equal(await h.send({ text: '清空失败后可发' }), true, `${ctx}`);
    }
    if (w.st.running) assert.equal(await h.clear(), false, `${ctx}: 在跑时不能清空`);
    h();
  }
});


test('旧草稿的监听晚到被拒：不污染已经连上的新草稿（不显示监听失败、不动在跑、不动对话）；没人看 .ready 也不产生未处理的拒绝', async () => {
  const guard = NO_UNHANDLED();
  try {
    for (let seed = 1; seed <= 150; seed++) {
      const r = rng(seed ^ 0x81);
      const w = world();
      const ctx = `seed ${seed}`;
      w.controller.connect('A');
      if (r.chance(0.5)) { w.sessions[0]!.readyD.resolve(); await settle(); }
      w.controller.connect('B');
      await settle(); w.sessions[1]!.readyD.resolve(); await settle();
      w.snap('B').resolve({ running: r.chance(0.5), seq: 1, history: [line('user', 'B的话')] });
      await settle();
      const before = JSON.stringify([w.st.msgs, w.st.running, w.st.syncing, w.st.listenError, w.st.seqRef.current]);
      w.sessions[0]!.readyD.reject(new Error('A 的监听晚到被拒'));
      await settle();
      assert.equal(JSON.stringify([w.st.msgs, w.st.running, w.st.syncing, w.st.listenError, w.st.seqRef.current]), before, `${ctx}: 旧草稿的监听失败改了新草稿的状态`);
      assert.equal(w.st.listenError, null, `${ctx}`);
      w.controller.dispose();
    }
    const w = world();
    const h = syncDraftChat({ ...w.deps, draftId: 'X', onAiEvent: () => { throw new Error('listen threw'); } });
    await settle();
    assert.ok(w.st.listenError, '同步抛错也要给可恢复的错误提示');
    assert.equal(w.st.syncing, false);
    assert.equal(w.st.runningCalls.length, 0);
    h();
    await settle();
    assert.deepEqual(guard.seen, [], '整个过程出现了未处理的 Promise 拒绝');
  } finally { guard.stop(); }
});

test('通用异步监听包装：退订早于挂好也要在挂好后立刻退订、且只退订一次；退订后迟到的事件不投递；挂失败 .ready 才拒绝；不看 .ready 不产生未处理拒绝', async () => {
  const guard = NO_UNHANDLED();
  try {
    for (let seed = 1; seed <= 400; seed++) {
      const r = rng(seed ^ 0x91);
      const ctx = `seed ${seed}`;
      const d = deferred<() => void>();
      let handler!: (p: number) => void; let unlistened = 0; let delivered = 0; let state = 'pending' as 'pending' | 'resolved';
      const mode = r.pick(['resolve', 'reject', 'throw'] as const);
      const off = bindAsyncListen<number>((hd) => { handler = hd; if (mode === 'throw') throw new Error('sync boom'); return d.promise; }, () => { delivered += 1; });
      const stopAt = r.pick(['before', 'after', 'never'] as const);
      let stopped = 0;
      const stop = () => { stopped += 1; off(); };
      if (stopAt === 'before') stop();
      handler(1);
      if (mode === 'resolve') { d.resolve(() => { unlistened += 1; assert.equal(state, 'resolved', `${ctx}: 挂好之前就退订了`); }); state = 'resolved'; }
      if (mode === 'reject') d.reject(new Error('listen rejected'));
      await settle();
      if (stopAt === 'after') stop();
      handler(2);
      assert.equal(delivered, { before: 0, after: 1, never: 2 }[stopAt], `${ctx}: 退订前收到的该投递、退订后的不该投递`);
      if (stopAt === 'after') stop();
      await settle();
      assert.equal(unlistened, mode === 'resolve' && stopAt !== 'never' ? 1 : 0, `${ctx}: 退订函数调了 ${unlistened} 次（退订 ${stopped} 次）`);
      if (mode === 'resolve') await off.ready; else await assert.rejects(() => off.ready!, `${ctx}`);
    }
    await settle();
    assert.deepEqual(guard.seen, [], '包装函数留下了未处理的 Promise 拒绝');
  } finally { guard.stop(); }
});

test('监听还没挂好就切走或卸载：旧草稿的监听晚晚挂好后，不再去读它的快照和历史（不白打后台）', async () => {
  for (let seed = 1; seed <= 100; seed++) {
    const r = rng(seed ^ 0xa7);
    const w = world();
    const ctx = `seed ${seed}`;
    w.controller.connect('A');
    await settle();
    if (r.chance(0.5)) { w.controller.connect('B'); } else { w.controller.dispose(); }
    if (r.chance(0.3)) w.sessions[0]!.readyD.reject(new Error('late fail')); else w.sessions[0]!.readyD.resolve();
    await settle();
    assert.deepEqual(w.st.runningCalls.filter((c) => c.id === 'A'), [], `${ctx}: 切走后旧草稿还去读了快照`);
    assert.deepEqual(w.st.historyCalls.filter((c) => c === 'A'), [], `${ctx}: 切走后旧草稿还去读了历史`);
    w.controller.dispose();
  }
});
