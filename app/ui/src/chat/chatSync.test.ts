import { test } from 'node:test';
import assert from 'node:assert/strict';
import type { EventMap } from '../api/types.ts';
import { bindAsyncListen, on } from '../api/index.ts';
import { buildDraftSendRequest, createChatController, safeSendError, syncDraftChat, type Msg, type Off } from './chatSync.ts';

test('切草稿时必须先等 ai:event 监听真正挂好再去读运行态快照，不漏掉紧随其后的 done 事件', async () => {
  let msgs: Msg[] = [];
  let running = false;
  const seqRef = { current: 0 };

  let activeListener: ((p: EventMap['ai:event']) => void) | null = null;
  let resolveListen!: () => void;
  const listenGate = new Promise<void>((r) => { resolveListen = r; });

  const emitBackend = (payload: EventMap['ai:event']) => {
    activeListener?.(payload);
  };

  let runningCalledWhileSubscribed = false;
  const stop = syncDraftChat({
    draftId: 'd1',
    seqRef,
    setMsgs: (u) => { msgs = typeof u === 'function' ? u(msgs) : u; },
    setRunning: (r) => { running = r; },
    callRunning: async () => {
      runningCalledWhileSubscribed = activeListener !== null;
      const snap = {
        running: true,
        seq: 3,
        history: [],
        user: { role: 'user' as const, text: '帮我粗剪' },
        events: [{ type: 'text' as const, text: '剪好了' }],
      };
      queueMicrotask(() => {
        emitBackend({ id: 'd1', seq: 4, event: { type: 'done', reason: 'stop' } });
      });
      return snap;
    },
    callHistory: async () => [],
    onAiEvent: (cb) => {
      const ready = listenGate.then(() => { activeListener = cb; });
      const off = (() => { activeListener = null; }) as Off;
      off.ready = ready;
      return off;
    },
  });

  await new Promise((r) => setTimeout(r, 10));
  resolveListen();
  await new Promise((r) => setTimeout(r, 10));

  assert.equal(runningCalledWhileSubscribed, true, '应在监听挂好之后再拉取快照');
  assert.equal(running, false, '紧随快照之后的 done 事件不能漏掉导致一直显示停止');
  assert.equal(msgs.length, 2);
  stop();
});

test('运行态快照和历史记录读取都失败时，不能让新对话事件永远卡在缓冲区里', async () => {
  let msgs: Msg[] = [];
  let running = false;
  const seqRef = { current: 0 };
  let listener: ((p: EventMap['ai:event']) => void) | null = null;

  const stop = syncDraftChat({
    draftId: 'd2',
    seqRef,
    setMsgs: (u) => { msgs = typeof u === 'function' ? u(msgs) : u; },
    setRunning: (r) => { running = r; },
    callRunning: async () => { throw new Error('command failed'); },
    callHistory: async () => { throw new Error('broken chat.json'); },
    onAiEvent: (cb) => {
      listener = cb;
      const off = (() => { listener = null; }) as Off;
      off.ready = Promise.resolve();
      return off;
    },
  });

  await new Promise((r) => setTimeout(r, 10));

  msgs = [{ role: 'user', parts: [{ type: 'text', text: '加字幕' }] }, { role: 'assistant', parts: [] }];
  running = true;

  listener!({ id: 'd2', seq: 1, event: { type: 'text', text: '字幕已加好' } });
  listener!({ id: 'd2', seq: 2, event: { type: 'done', reason: 'stop' } });

  assert.equal(running, false, '历史读取失败后发新消息也必须能收到 done 退出停止态');
  assert.deepEqual(msgs[1]?.parts, [{ type: 'text', text: '字幕已加好' }]);
  stop();
});

test('切草稿瞬间立即清空上一份草稿消息并在同步完成前标记 syncing，防止抢发被晚到的快照覆盖', async () => {
  let msgs: Msg[] = [{ role: 'user', parts: [{ type: 'text', text: '上一份草稿的旧话' }] }];
  let running = false;
  let syncing = false;
  const seqRef = { current: 9 };
  let resolveSnap!: (v: { running: boolean; seq: number; history: [] }) => void;

  const stop = syncDraftChat({
    draftId: 'd3',
    seqRef,
    setMsgs: (u) => { msgs = typeof u === 'function' ? u(msgs) : u; },
    setRunning: (r) => { running = r; },
    setSyncing: (s) => { syncing = s; },
    callRunning: () => new Promise((r) => { resolveSnap = r; }),
    callHistory: async () => [],
    onAiEvent: () => {
      const off = (() => {}) as Off;
      off.ready = Promise.resolve();
      return off;
    },
  });

  assert.deepEqual(msgs, [], '切草稿瞬间必须清空上一份草稿的对话残留');
  assert.equal(syncing, true, '快照返回前应处于 syncing 禁止抢发');
  await new Promise((r) => setTimeout(r, 5));
  resolveSnap({ running: false, seq: 0, history: [] });
  await new Promise((r) => setTimeout(r, 5));
  assert.equal(syncing, false, '快照同步完成后应解除 syncing');
  assert.equal(running, false);
  stop();
});

function deferred<T = void>() {
  let resolve!: (value: T | PromiseLike<T>) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

type TestClip = { id: string; label: string };
type RunningSnap = {
  running: boolean;
  seq: number;
  history: { role: 'user' | 'assistant'; text: string }[];
  user?: { role: 'user'; text: string };
  events?: EventMap['ai:event']['event'][];
};

function createHarness(opt: {
  callRunning?: (id: string) => Promise<RunningSnap>;
  callHistory?: (id: string) => Promise<{ role: 'user' | 'assistant'; text: string }[]>;
  callSend?: (args: { id: string; text: string; clips?: string[] }) => Promise<void>;
  callClear?: (id: string) => Promise<void>;
  onAiEvent?: (cb: (payload: EventMap['ai:event']) => void) => Off;
} = {}) {
  const listeners = new Set<(p: EventMap['ai:event']) => void>();
  const state = {
    msgs: [] as Msg[],
    running: false,
    syncing: false,
    clearing: false,
    listenError: null as string | null,
    text: '',
    chips: [] as TestClip[],
    seqRef: { current: 0 },
    sent: [] as { id: string; text: string; clips?: string[] }[],
    blocked: [] as { reason: string; kind: string }[],
    errors: [] as unknown[],
    retryErrors: [] as unknown[],
    clearErrors: [] as unknown[],
    emit: (payload: EventMap['ai:event']) => { for (const cb of [...listeners]) cb(payload); },
    msgTexts: () => state.msgs.map((m) => (m.parts[0] as { text: string }).text),
    makeReq: (say: string, clearInput = false) => buildDraftSendRequest({
      text: say,
      clearInput,
      clips: state.chips,
      clipLabel: (c) => c.label,
      getText: () => state.text,
      getChips: () => state.chips,
      setText: (u) => { state.text = u(state.text); },
      setChips: (u) => { state.chips = u(state.chips); },
      onError: (err) => { state.errors.push(err); },
    }),
  };
  const controller = createChatController({
    seqRef: state.seqRef,
    setMsgs: (u) => { state.msgs = typeof u === 'function' ? u(state.msgs) : u; },
    setRunning: (r) => { state.running = r; },
    setSyncing: (s) => { state.syncing = s; },
    setClearing: (c) => { state.clearing = c; },
    setListenError: (e) => { state.listenError = e; },
    onSendBlocked: (reason, kind) => { state.blocked.push({ reason, kind }); },
    onRetryError: (err) => { state.retryErrors.push(err); },
    onClearError: (err) => { state.clearErrors.push(err); },
    callRunning: opt.callRunning ?? (async () => ({ running: false, seq: 0, history: [] })),
    callHistory: opt.callHistory ?? (async () => []),
    callSend: async (args) => {
      state.sent.push(args);
      await opt.callSend?.(args);
    },
    callClear: opt.callClear,
    onAiEvent: opt.onAiEvent ?? ((cb) => {
      listeners.add(cb);
      const off = (() => { listeners.delete(cb); }) as Off;
      off.ready = Promise.resolve();
      return off;
    }),
  });
  return { ...state, controller, get msgs() { return state.msgs; }, get running() { return state.running; }, get syncing() { return state.syncing; }, get clearing() { return state.clearing; }, get listenError() { return state.listenError; }, get text() { return state.text; }, set text(v: string) { state.text = v; }, get chips() { return state.chips; }, set chips(v: TestClip[]) { state.chips = v; } };
}

test('延迟加载快照期间排队发送，在切草稿或卸载后必须失效且旧快照不复活', async () => {
  let backendCurrentDraft = 'draft-a';
  let committed = 0;
  const snapA = deferred<RunningSnap>();
  const snapB = deferred<RunningSnap>();
  const h = createHarness({
    callRunning: (id) => (id === 'draft-a' ? snapA.promise : snapB.promise),
    callSend: async ({ id }) => { backendCurrentDraft = id; },
  });

  h.controller.connect('draft-a');
  assert.equal(h.syncing, true);

  const queuedSend = h.controller.send({
    text: '帮我加字幕',
    clips: [{ id: 'c1', label: '视频「开场」0.00s–3.00s' }],
    onCommit: () => { committed += 1; },
  });
  await new Promise((r) => setTimeout(r, 5));
  assert.deepEqual(h.sent, [], '快照未就绪前不能抢发');

  backendCurrentDraft = 'draft-b';
  h.controller.connect('draft-b');
  assert.equal(await queuedSend, false, '切到草稿 B 后，草稿 A 尚未提交的排队发送必须失效');
  assert.equal(committed, 0);
  assert.deepEqual(h.sent, [], '切到草稿 B 后绝不能再向旧草稿 A 提交 ai_chat_send');
  assert.equal(backendCurrentDraft, 'draft-b', '后台当前草稿不得被旧草稿 A 的排队发送改回 A');

  snapB.resolve({ running: false, seq: 2, history: [{ role: 'user', text: '草稿 B 原本的话' }] });
  await h.controller.current()!.ready;
  assert.equal(h.syncing, false);
  assert.equal(h.running, false);
  assert.equal(h.listenError, null);
  assert.deepEqual(h.msgTexts(), ['草稿 B 原本的话']);

  snapA.resolve({
    running: true,
    seq: 9,
    history: [{ role: 'user', text: '旧草稿 A 历史' }],
    user: { role: 'user', text: '旧草稿 A 进行中' },
  });
  h.emit({ id: 'draft-a', seq: 10, event: { type: 'text', text: '旧草稿 A 流式字' } });
  await new Promise((r) => setTimeout(r, 10));

  assert.deepEqual(h.sent, [], '旧快照返回后也不得触发已失效的发送');
  assert.equal(h.running, false, '旧快照不得把草稿 B 改回 running');
  assert.equal(h.seqRef.current, 2, '旧快照不得覆盖草稿 B 的 seq');
  assert.deepEqual(h.msgTexts(), ['草稿 B 原本的话']);

  const snapA2 = deferred<RunningSnap>();
  const unmountH = createHarness({ callRunning: () => snapA2.promise });
  unmountH.controller.connect('draft-unmount');
  const unmountSend = unmountH.controller.send({ text: '开工' });
  unmountH.controller.dispose();
  snapA2.resolve({ running: false, seq: 0, history: [] });
  assert.equal(await unmountSend, false, '卸载销毁旧会话后排队发送必须失效');
  assert.deepEqual(unmountH.sent, [], '卸载后不得向旧草稿发起 ai_chat_send');

  h.controller.dispose();
});

test('恢复中留在原草稿可正常开工，已发出的任务切走不被取消，旧发送失败不污染新草稿', async () => {
  let committed = 0;
  let rollbacks = 0;
  let taskRunningOnA = false;
  const snapA = deferred<RunningSnap>();
  const sendGate = deferred<void>();
  const h = createHarness({
    callRunning: async (id) => {
      if (id === 'draft-a') {
        if (taskRunningOnA) {
          return {
            running: true,
            seq: 3,
            history: [],
            user: { role: 'user', text: '已正常发出的任务' },
            events: [{ type: 'text', text: '正在后台执行' }],
          };
        }
        return snapA.promise;
      }
      return { running: false, seq: 1, history: [{ role: 'user', text: '草稿 B' }] };
    },
    callSend: async (args) => {
      if (args.text === '已正常发出的任务') taskRunningOnA = true;
      if (args.text === '发完就切走') await sendGate.promise;
    },
  });

  h.controller.connect('draft-a');
  const startSend = h.controller.send({
    text: '开工剪片',
    clips: [{ id: 'clip-1', label: '视频「口播」0.00s–5.00s' }],
    onCommit: () => { committed += 1; },
  });
  snapA.resolve({ running: false, seq: 0, history: [] });
  assert.equal(await startSend, true, '留在原草稿时恢复完成应正常开工');
  assert.equal(committed, 1);
  assert.deepEqual(h.sent, [{ id: 'draft-a', text: '开工剪片', clips: ['clip-1'] }]);
  assert.equal(h.running, true);
  h.emit({ id: 'draft-a', seq: 1, event: { type: 'text', text: '已完成' } });
  h.emit({ id: 'draft-a', seq: 2, event: { type: 'done', reason: 'finished', steps: 1 } });
  assert.equal(h.running, false);

  assert.equal(await h.controller.send({ text: '已正常发出的任务' }), true);
  assert.equal(taskRunningOnA, true);
  h.controller.connect('draft-b');
  await h.controller.current()!.ready;
  assert.equal(taskRunningOnA, true, '切换到草稿 B 不得取消原草稿 A 已正常发出的任务');
  assert.equal(h.running, false);
  assert.deepEqual(h.msgTexts(), ['草稿 B']);

  h.controller.connect('draft-a');
  const duplicateDuringRunning = h.controller.send({ text: '运行中误排队' });
  await h.controller.current()!.ready;
  assert.equal(await duplicateDuringRunning, false, '快照显示已在运行中时，排队发送不得重复提交');
  assert.equal(h.running, true, '切回草稿 A 应看到原任务仍在运行');
  h.emit({ id: 'draft-a', seq: 4, event: { type: 'done', reason: 'finished', steps: 1 } });
  taskRunningOnA = false;
  assert.equal(h.running, false);

  const inFlightSend = h.controller.send({
    text: '发完就切走',
    onRollback: () => { rollbacks += 1; },
  });
  h.controller.connect('draft-b');
  await h.controller.current()!.ready;
  assert.deepEqual(h.msgTexts(), ['草稿 B']);

  sendGate.reject(new Error('late send failure on A'));
  assert.equal(await inFlightSend, false);
  assert.equal(rollbacks, 0, '旧会话已失效时不得执行回滚回调');
  assert.equal(h.running, false);
  assert.deepEqual(h.msgTexts(), ['草稿 B']);

  h.controller.dispose();
});

test('切回草稿恢复到校验中的旧回合时，校验失败结束该回合，迟到的旧响应不影响重发', async () => {
  const first = deferred<void>();
  const snapshot = deferred<RunningSnap>();
  let pending = false;
  const h = createHarness({
    callRunning: async (id) => id === 'a' && pending ? snapshot.promise : { running: false, seq: 5, history: [] },
    callSend: ({ text }) => text === '第一句' ? first.promise : Promise.resolve(),
  });
  await h.controller.connect('a').ready;
  const sent = h.controller.send(h.makeReq('第一句', true));
  pending = true;
  await h.controller.connect('b').ready;
  const restored = h.controller.connect('a');
  const error = { id: 'a', seq: 6, event: { type: 'error', kind: 'send_rejected', message: '消息没发出去' } } as const;
  h.emit({ ...error, seq: 7, event: { ...error.event, message: '另一轮' } });
  h.emit(error);
  snapshot.resolve({ running: true, seq: 5, history: [], user: { role: 'user', text: '第一句' } });
  await restored.ready;
  assert.equal(h.running, false);
  assert.equal(h.seqRef.current, 6);
  assert.deepEqual(h.msgTexts(), ['第一句', '\n消息没发出去']);
  assert.equal(await h.controller.send({ text: '第二句' }), true);
  first.reject({ code: 'invalid', message: '旧片段已删除' });
  assert.equal(await sent, false);
  h.emit(error);
  assert.equal(h.running, true);
  assert.equal(h.msgs.length, 4);
  assert.equal(h.errors.length, 0);
  assert.equal(await h.controller.send({ text: '重复' }), false);
  h.controller.dispose();
});

test('本页发话校验失败时只回滚一次，先到的终止事件不放行重入，后到的也不误停下一句', async () => {
  for (const early of [true, false]) {
    const first = deferred<void>();
    const h = createHarness({ callSend: ({ text }) => text === '第一句' ? first.promise : Promise.resolve() });
    await h.controller.connect('a').ready;
    h.text = '第一句';
    h.chips = [{ id: 'c1', label: '开场' }];
    const sent = h.controller.send(h.makeReq(h.text, true));
    const rejected = { id: 'a', seq: 1, event: { type: 'error', kind: 'send_rejected', message: '消息没发出去' } } as const;
    if (early) h.emit(rejected);
    assert.equal(await h.controller.send({ text: '重复' }), false);
    first.reject({ code: 'invalid', message: '旧片段已删除' });
    assert.equal(await sent, false);
    assert.equal(h.text, '第一句');
    assert.deepEqual(h.chips, [{ id: 'c1', label: '开场' }]);
    assert.deepEqual(h.msgs, []);
    assert.equal(h.errors.length, 1);
    assert.equal(await h.controller.send({ text: '第二句' }), true);
    if (!early) h.emit(rejected);
    assert.equal(h.running, true);
    assert.equal(h.msgs.length, 2);
    h.controller.dispose();
  }
});

test('通用异步 listen 包装：失败可被 .ready 捕获且未观察 .ready 的调用方不触发未处理拒绝', async () => {
  const unhandled: unknown[] = [];
  const onUnhandled = (reason: unknown) => { unhandled.push(reason); };
  process.on('unhandledRejection', onUnhandled);
  try {
    const ignored = bindAsyncListen<string>(() => Promise.reject(new Error('ignored listen error')), () => {});
    await new Promise((r) => setTimeout(r, 15));
    ignored();
    assert.deepEqual(unhandled, [], '忽略 .ready 的通用调用方不能产生未处理拒绝');

    const observed = bindAsyncListen<string>(() => Promise.reject(new Error('observed listen error')), () => {});
    await assert.rejects(() => observed.ready!, /observed listen error/);

    let unsubscribed = false;
    let delivered = 0;
    const gate = deferred<() => void>();
    let emitLate: ((p: string) => void) | null = null;
    const earlyOff = bindAsyncListen<string>(
      (handler) => { emitLate = handler; return gate.promise; },
      () => { delivered += 1; },
    );
    earlyOff();
    emitLate?.('should-drop');
    gate.resolve(() => { unsubscribed = true; });
    await earlyOff.ready;
    assert.equal(unsubscribed, true, '提前退订时，异步 listen 完成后必须立刻执行 unlisten');
    assert.equal(delivered, 0, '退订后的迟到事件不得投递给回调');

    const mockOff = on('ai:event', () => {});
    await mockOff.ready;
    mockOff();

    await new Promise((r) => setTimeout(r, 15));
    assert.deepEqual(unhandled, [], '整个过程不得产生任何未处理拒绝');
  } finally {
    process.off('unhandledRejection', onUnhandled);
  }
});

test('监听注册被拒时给出可恢复错误并阻止读取快照和发送，重新连接成功后先挂监听再读快照并恢复发送', async () => {
  let runningCalls = 0;
  let historyCalls = 0;
  let attempt = 0;
  let activeHandler: ((p: EventMap['ai:event']) => void) | null = null;
  let runningCalledAfterListen = false;
  const retryListenGate = deferred<() => void>();

  const h = createHarness({
    callRunning: async () => {
      runningCalls += 1;
      runningCalledAfterListen = activeHandler !== null;
      return { running: false, seq: 3, history: [{ role: 'user', text: '重连前已有记录' }] };
    },
    callHistory: async () => { historyCalls += 1; return []; },
    onAiEvent: (cb) => bindAsyncListen<EventMap['ai:event']>((handler) => {
      attempt += 1;
      if (attempt === 1) return Promise.reject(new Error('ipc listen rejected at /Users/private/secret.sock'));
      return retryListenGate.promise.then((un) => {
        activeHandler = handler;
        return () => { if (activeHandler === handler) activeHandler = null; un(); };
      });
    }, cb),
  });

  h.controller.connect('draft-r');
  const duringFailSend = h.controller.send({ text: '连接失败期间尝试发' });
  await h.controller.current()!.ready;

  assert.equal(await duringFailSend, false, '监听被拒时排队发送必须被拦截');
  assert.equal(runningCalls, 0, '监听失败时不能继续读取运行态快照');
  assert.equal(historyCalls, 0, '监听失败时不能降级读取历史并伪装就绪');
  assert.equal(h.syncing, false, '监听失败后应退出 syncing 并暴露错误状态');
  assert.equal(h.running, false, '监听失败后不能停留在运行态');
  assert.equal(h.listenError, '暂时无法连接剪辑助手，请重新连接后再发送。', '应展示简洁自然的界面中文提示');
  assert.ok(!h.listenError.includes('ipc listen rejected') && !h.listenError.includes('/Users/'), '不得暴露内部原始错误或本机路径');

  assert.equal(await h.controller.send({ text: '无监听时再发一句' }), false);
  assert.deepEqual(h.sent, [], '无监听时绝不能发出 ai_chat_send');
  assert.equal(h.blocked.length, 2);

  const retried = h.controller.reconnect();
  assert.ok(retried, '应允许在当前草稿发起重新连接');
  assert.equal(h.listenError, null, '重连开始时应清空旧错误');
  assert.equal(h.syncing, true, '重连期间应处于 syncing');
  await new Promise((r) => setTimeout(r, 10));
  assert.equal(runningCalls, 0, '重连的监听尚未挂好前不得提前读快照');

  retryListenGate.resolve(() => {});
  await retried!.ready;

  assert.equal(runningCalls, 1, '重连监听成功后应读取一次快照');
  assert.equal(runningCalledAfterListen, true, '必须在监听挂好之后再读快照');
  assert.equal(h.syncing, false);
  assert.equal(h.listenError, null);
  assert.deepEqual(h.msgTexts(), ['重连前已有记录']);

  assert.equal(await h.controller.send({ text: '重连后加字幕' }), true);
  assert.deepEqual(h.sent, [{ id: 'draft-r', text: '重连后加字幕' }]);
  assert.equal(h.running, true);
  activeHandler!({ id: 'draft-r', seq: 4, event: { type: 'text', text: '已加好' } });
  activeHandler!({ id: 'draft-r', seq: 5, event: { type: 'done', reason: 'finished', steps: 1 } });
  assert.equal(h.running, false, '重连恢复后收到 done 应正常退出停止态');
  assert.deepEqual(h.msgs.at(-1)?.parts, [{ type: 'text', text: '已加好' }]);

  h.controller.dispose();
});

test('监听成功后快照与历史双读取失败仍可继续发送并正常接收事件', async () => {
  let activeHandler: ((p: EventMap['ai:event']) => void) | null = null;
  const h = createHarness({
    callRunning: async () => { throw new Error('running failed'); },
    callHistory: async () => { throw new Error('history failed'); },
    onAiEvent: (cb) => bindAsyncListen<EventMap['ai:event']>(async (handler) => {
      activeHandler = handler;
      return () => { if (activeHandler === handler) activeHandler = null; };
    }, cb),
  });

  h.controller.connect('draft-both-fail');
  await h.controller.current()!.ready;
  assert.equal(h.syncing, false);
  assert.equal(h.listenError, null, '监听本身成功时不应误报监听失败');
  assert.equal(h.running, false);

  assert.equal(await h.controller.send({ text: '继续剪片' }), true);
  assert.deepEqual(h.sent.map((x) => x.text), ['继续剪片']);
  assert.equal(h.running, true);
  activeHandler!({ id: 'draft-both-fail', seq: 1, event: { type: 'text', text: '好的' } });
  activeHandler!({ id: 'draft-both-fail', seq: 2, event: { type: 'done', reason: 'finished', steps: 1 } });
  assert.equal(h.running, false);
  assert.deepEqual(h.msgs.at(-1)?.parts, [{ type: 'text', text: '好的' }]);

  h.controller.dispose();
});

test('旧草稿异步 listen 晚到被拒时，不得污染已切换的新草稿状态', async () => {
  const staleListenGate = deferred<() => void>();
  let attempt = 0;
  const h = createHarness({
    callRunning: async () => ({ running: false, seq: 1, history: [{ role: 'user', text: '新草稿正常' }] }),
    onAiEvent: (cb) => bindAsyncListen<EventMap['ai:event']>(() => {
      attempt += 1;
      return attempt === 1 ? staleListenGate.promise : Promise.resolve(() => {});
    }, cb),
  });

  h.controller.connect('draft-old');
  h.controller.connect('draft-new');
  await h.controller.current()!.ready;

  staleListenGate.reject(new Error('stale draft listen failed'));
  await new Promise((r) => setTimeout(r, 15));

  assert.equal(h.listenError, null, '旧草稿晚到的 listen 拒绝不得污染新草稿的错误提示');
  assert.equal(h.syncing, false);
  assert.equal(h.running, false);
  assert.deepEqual(h.msgTexts(), ['新草稿正常']);

  h.controller.dispose();
});

test('恢复中回车甲再打乙与加引用只清该次提交，快捷指令不清输入，失败时分离保留并支持独立重试', async () => {
  let sendBehavior: 'ok' | 'reject' | 'defer-reject' = 'ok';
  let deferredSend = deferred<void>();
  const snap = deferred<RunningSnap>();
  const h = createHarness({
    callRunning: () => snap.promise,
    callSend: async () => {
      if (sendBehavior === 'reject') throw new Error('send denied');
      if (sendBehavior === 'defer-reject') await deferredSend.promise;
    },
  });

  h.text = '甲';
  h.chips = [{ id: 'c1', label: '视频「片段1」0.00s–2.00s' }];
  h.controller.connect('draft-edit');
  const queued = h.controller.send(h.makeReq(h.text, true));
  h.text = '甲乙';
  h.chips = [...h.chips, { id: 'c2', label: '视频「片段2」2.00s–4.00s' }];
  snap.resolve({
    running: false,
    seq: 1,
    history: [
      { role: 'user', text: '旧问题' },
      { role: 'assistant', text: '旧回答' },
    ],
  });
  assert.equal(await queued, true);
  assert.deepEqual(h.sent, [{ id: 'draft-edit', text: '甲', clips: ['c1'] }]);
  assert.equal(h.text, '乙', '只应清掉本次提交对应的甲，保留随后键入的乙');
  assert.deepEqual(h.chips.map((c) => c.id), ['c2'], '只应清掉本次提交携带的 c1，保留后加的 c2');
  h.emit({ id: 'draft-edit', seq: 2, event: { type: 'done', reason: 'finished', steps: 1 } });
  assert.equal(h.running, false);

  const snap2 = deferred<RunningSnap>();
  const h2 = createHarness({ callRunning: () => snap2.promise });
  h2.text = '甲';
  h2.controller.connect('draft-replace');
  const queued2 = h2.controller.send(h2.makeReq(h2.text, true));
  h2.text = '乙';
  snap2.resolve({ running: false, seq: 0, history: [] });
  assert.equal(await queued2, true);
  assert.equal(h2.text, '乙', '改写为新内容乙后，甲提交完成不得清空乙');
  h2.controller.dispose();

  h.text = '还没发完的草稿';
  h.chips = [];
  assert.equal(await h.controller.send(h.makeReq('给片子配上字幕', false)), true);
  assert.equal(h.text, '还没发完的草稿', '快捷指令不得清空用户正在输入的文字');
  h.emit({ id: 'draft-edit', seq: 3, event: { type: 'done', reason: 'finished', steps: 1 } });
  assert.equal(h.running, false);

  const beforeRejectLen = h.msgs.length;
  h.text = '需要重试的话';
  h.chips = [{ id: 'c3', label: '视频「片段3」4.00s–6.00s' }];
  sendBehavior = 'reject';
  assert.equal(await h.controller.send(h.makeReq(h.text, true)), false);
  assert.equal(h.running, false);
  assert.equal(h.msgs.length, beforeRejectLen, '空输入恢复回框时不得残留重复失败消息，也不得误删已有消息');
  assert.equal(h.text, '需要重试的话', '提交被拒且无新输入时应保留可重试文字');
  assert.deepEqual(h.chips.map((c) => c.id), ['c3'], '提交被拒时应恢复未发出的引用片段');
  assert.equal(h.errors.length, 1);

  h.text = '甲重发';
  h.chips = [{ id: 'c4', label: '视频「片段4」6.00s–8.00s' }];
  sendBehavior = 'defer-reject';
  deferredSend = deferred<void>();
  const failing = h.controller.send(h.makeReq(h.text, true));
  h.text = '乙';
  h.chips = [{ id: 'c5', label: '视频「片段5」8.00s–10.00s' }];
  deferredSend.reject(new Error('late send rejected at /Users/private/secret.sock'));
  assert.equal(await failing, false);
  assert.equal(h.text, '乙', '回滚不得覆盖用户新输入乙');
  assert.deepEqual(h.chips.map((c) => c.id), ['c5'], '甲的片段 c4 不得合并到乙的片段 c5');
  assert.equal(h.msgs.length, beforeRejectLen + 1, '应保留独立的未发送失败项，且无空助手消息');
  const failedMsg = h.msgs.at(-1);
  assert.equal(failedMsg?.role, 'user');
  assert.ok(failedMsg?.failed, '未发出内容必须明确标为失败项，不能冒充已送达');
  assert.equal(failedMsg?.failed?.text, '甲重发');
  assert.deepEqual(failedMsg?.failed?.clips.map((c) => c.id), ['c4']);
  assert.deepEqual(failedMsg?.refs, ['视频「片段4」6.00s–8.00s']);
  assert.equal(h.errors.length, 2);

  const sentBeforeRetry = h.sent.length;
  sendBehavior = 'defer-reject';
  deferredSend = deferred<void>();
  const retryFail = h.controller.retry(failedMsg!.failed!.id);
  assert.equal(await h.controller.retry(failedMsg!.failed!.id), false, '重试发送中不得重复提交');
  assert.equal(h.sent.length, sentBeforeRetry + 1);
  assert.deepEqual(h.sent.at(-1), { id: 'draft-edit', text: '甲重发', clips: ['c4'] });
  assert.equal(h.text, '乙');
  assert.deepEqual(h.chips.map((c) => c.id), ['c5']);
  deferredSend.reject(new Error('retry denied'));
  assert.equal(await retryFail, false);
  assert.equal(h.retryErrors.length, 1);
  assert.equal(h.msgs.at(-1)?.failed?.id, failedMsg!.failed!.id, '重试再失败仍应保留独立失败项');

  sendBehavior = 'ok';
  assert.equal(await h.controller.retry(failedMsg!.failed!.id), true);
  assert.deepEqual(h.sent.at(-1), { id: 'draft-edit', text: '甲重发', clips: ['c4'] });
  assert.equal(h.msgs.at(-2)?.failed, undefined, '重试成功后应为正常已发消息');
  assert.equal(h.text, '乙');
  assert.deepEqual(h.chips.map((c) => c.id), ['c5']);
  h.emit({ id: 'draft-edit', seq: 4, event: { type: 'done', reason: 'finished', steps: 1 } });
  assert.equal(h.running, false);

  h.text = '甲仅保片段';
  h.chips = [{ id: 'c6', label: '视频「片段6」10.00s–12.00s' }];
  sendBehavior = 'defer-reject';
  deferredSend = deferred<void>();
  const failingClipsOnly = h.controller.send(h.makeReq(h.text, true));
  h.chips = [{ id: 'c7', label: '视频「片段7」12.00s–14.00s' }];
  deferredSend.reject(new Error('ipc error /Users/secret/path'));
  assert.equal(await failingClipsOnly, false);
  assert.equal(h.text, '');
  assert.deepEqual(h.chips.map((c) => c.id), ['c7'], '输入框已有新片段时不得把旧片段合并进去');
  const failedForClear = h.msgs.at(-1)?.failed;
  assert.ok(failedForClear, '应保留独立失败项');
  assert.equal(safeSendError(new Error('ipc error /Users/secret/path')), '消息没发出去，请稍后重试。');
  assert.equal(safeSendError({ code: 'busy', message: '上一句还没说完' }), '上一句还没说完');

  h.controller.connect('draft-other');
  assert.equal(await h.controller.retry(failedForClear!.id), false, '切草稿后不得跨草稿重试旧草稿失败项');

  h.controller.dispose();
});

test('清空在途期间暂停所有发送与重试入口并保留用户输入，清空成功后清理失败状态，正确处理失败与切草稿卸载', async () => {
  let clearCalls = 0;
  let failNextSend = false;
  const snapA = deferred<RunningSnap>();
  let clearGate = deferred<void>();

  const h = createHarness({
    callRunning: async (id) => (id === 'draft-a' ? snapA.promise : { running: false, seq: 1, history: [{ role: 'user', text: '草稿 B 历史' }] }),
    callSend: async () => {
      if (failNextSend) {
        failNextSend = false;
        throw new Error('send failed before clear');
      }
    },
    callClear: async () => {
      clearCalls += 1;
      await clearGate.promise;
    },
  });

  h.controller.connect('draft-a');
  const queuedBeforeClear = h.controller.send(h.makeReq('恢复中开工', false));
  assert.equal(await h.controller.clear(), false, '恢复或有排队命令时不得启动清空');
  assert.equal(clearCalls, 0);
  snapA.resolve({
    running: false,
    seq: 1,
    history: [
      { role: 'user', text: '历史一' },
      { role: 'assistant', text: '回答一' },
    ],
  });
  assert.equal(await queuedBeforeClear, true, '排队的开工命令不得被吞');
  h.emit({ id: 'draft-a', seq: 2, event: { type: 'done', reason: 'finished', steps: 1 } });
  assert.equal(h.running, false);

  h.text = '失败旧话';
  h.chips = [{ id: 'c0', label: '视频「片段0」0.00s–1.00s' }];
  failNextSend = true;
  assert.equal(await h.controller.send(h.makeReq('快捷失败', false)), false);
  const failedId = h.msgs.at(-1)?.failed?.id;
  assert.ok(failedId, '应先存在一个待重试失败项');

  h.text = '丙';
  h.chips = [{ id: 'c1', label: '视频「片段1」0.00s–2.00s' }];
  clearGate = deferred<void>();
  const clearInFlight = h.controller.clear();
  assert.equal(h.clearing, true, '清空未返回前应暴露 clearing 状态');
  assert.equal(await h.controller.send(h.makeReq(h.text, true)), false, '清空期间回车发送必须暂停');
  assert.equal(await h.controller.send(h.makeReq('快捷指令', false)), false, '清空期间快捷指令/开工也必须暂停');
  assert.equal(await h.controller.retry(failedId!), false, '清空期间重试也必须暂停');
  assert.equal(h.sent.length, 2, '清空期间不得发出丙、快捷指令或重试');
  assert.equal(h.text, '丙', '清空期间暂停发送必须保留用户输入丙');
  assert.deepEqual(h.chips.map((c) => c.id), ['c1'], '清空期间必须保留用户已选片段');
  assert.deepEqual(h.blocked.map((b) => b.kind), ['clearing', 'clearing', 'clearing']);

  clearGate.resolve();
  assert.equal(await clearInFlight, true);
  assert.equal(h.clearing, false, '清空完成后应解除 clearing 状态');
  assert.deepEqual(h.msgs, [], '清空成功后应清掉原有历史与失败项');
  assert.equal(await h.controller.retry(failedId!), false, '清空成功后旧失败状态已清理，不可再重试');
  assert.equal(h.text, '丙', '清空成功后保留的输入丙仍在');

  assert.equal(await h.controller.send(h.makeReq(h.text, true)), true, '清空完成后丙应正常发送');
  assert.equal(h.text, '');
  assert.deepEqual(h.msgs.map((m) => m.role), ['user', 'assistant']);
  assert.equal((h.msgs[0]?.parts[0] as { text: string }).text, '丙');
  h.emit({ id: 'draft-a', seq: 3, event: { type: 'done', reason: 'finished', steps: 1 } });
  assert.equal(h.running, false);

  clearGate = deferred<void>();
  const failedClear = h.controller.clear();
  assert.equal(h.clearing, true);
  clearGate.reject(new Error('clear failed'));
  assert.equal(await failedClear, false);
  assert.equal(h.clearing, false, '清空失败后必须解除禁用状态');
  assert.equal(h.clearErrors.length, 1);
  assert.equal(h.msgs.length, 2, '清空失败不得擦除现有对话');

  clearGate = deferred<void>();
  const staleClear = h.controller.clear();
  assert.equal(h.clearing, true);
  h.controller.connect('draft-b');
  await h.controller.current()!.ready;
  assert.equal(h.clearing, false, '切到草稿 B 后必须立刻重置清空状态');
  clearGate.resolve();
  assert.equal(await staleClear, false);
  assert.deepEqual(h.msgTexts(), ['草稿 B 历史']);

  clearGate = deferred<void>();
  const unmountClear = h.controller.clear();
  assert.equal(h.clearing, true);
  h.controller.dispose();
  clearGate.reject(new Error('late clear error after unmount'));
  assert.equal(await unmountClear, false);
  assert.equal(h.clearErrors.length, 1, '卸载后迟到的清空失败不得再上报错误');
});

