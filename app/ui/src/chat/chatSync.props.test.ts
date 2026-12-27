import { test } from 'node:test';
import assert from 'node:assert/strict';
import type { AgentEvent, EventMap } from '../api/types.ts';
import { t } from '../i18n/index.ts';
import { buildDraftSendRequest, consumeSubmittedClips, consumeSubmittedText, fold, safeSendError, syncDraftChat, type Msg, type Off, type Part, type SendClip } from './chatSync.ts';

function rng(seed: number) { let x = (Math.imul(seed | 0, 0x9e3779b1) | 0) || 1; const n = () => { x ^= x << 13; x ^= x >>> 17; x ^= x << 5; return (x >>> 0) / 4294967296; }; for (let i = 0; i < 4; i++) n(); return Object.assign(n, { int: (a: number, b: number) => a + Math.floor(n() * (b - a + 1)), pick: <T,>(xs: readonly T[]): T => xs[Math.floor(n() * xs.length)]!, chance: (p: number) => n() < p }); }
type R = ReturnType<typeof rng>;
const WORDS = ['你', '好', 'a', ' ', '\n', '😀', '', '剪', 'x'];
const str = (r: R, n = 6) => Array.from({ length: r.int(0, n) }, () => r.pick(WORDS)).join('');

function randomEvent(r: R, ids: string[]): AgentEvent {
  const id = r.pick(ids);
  switch (r.int(0, 8)) {
    case 0: case 1: return { type: 'text', text: str(r) };
    case 2: return { type: 'reasoning', text: str(r) };
    case 3: return { type: 'tool_start', id, name: 'n' };
    case 4: return { type: 'tool_call', id, name: 'n', args: { k: r.int(0, 9) } };
    case 5: return { type: 'tool_result', id, name: 'n', ok: r.chance(0.5), text: str(r) };
    case 6: return { type: 'usage', usage: { prompt_tokens: 1, completion_tokens: 2 }, cost_micro: null, guessed: false };
    case 7: return { type: 'done', reason: 'finished', steps: 1 };
    default: return { type: 'error', kind: 'k', message: str(r) };
  }
}

test('fold 对话流：不改传进来的数组；文字、思考按先后一字不丢地接起来；同一个工具编号只出现一次；done 之后没有「还在跑」的工具；找不到的工具结果不凭空造零件', () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const ids = ['t1', 't2', 't3'];
    let parts: Part[] = [];
    let text = '', think = '', sawError = false;
    for (let i = r.int(0, 25); i > 0; i--) {
      const ev = randomEvent(r, ids);
      const before = JSON.stringify(parts);
      const next = fold(parts, ev);
      assert.equal(JSON.stringify(parts), before, `seed ${seed}: 传进来的 parts 被改了`);
      if (ev.type === 'text') text += ev.text;
      if (ev.type === 'error') { text += `\n${ev.message}`; sawError = true; }
      if (ev.type === 'reasoning') think += ev.text;
      if (ev.type === 'tool_result' && !parts.some((p) => p.type === 'tool' && p.id === ev.id)) assert.equal(JSON.stringify(next), before, `seed ${seed}: 凭空多出零件`);
      if (ev.type === 'usage') assert.equal(JSON.stringify(next), before);
      parts = next;
      const toolIds = parts.flatMap((p) => (p.type === 'tool' ? [p.id] : []));
      assert.equal(new Set(toolIds).size, toolIds.length, `seed ${seed}: 工具编号重复 ${toolIds}`);
      if (ev.type === 'done') assert.ok(parts.every((p) => p.type !== 'tool' || p.state !== 'running'), `seed ${seed}: done 以后还有在跑的工具`);
      if (ev.type === 'tool_result') { const p = parts.find((x) => x.type === 'tool' && x.id === ev.id); if (p?.type === 'tool') assert.deepEqual([p.state, p.result], [ev.ok ? 'done' : 'error', ev.text], `seed ${seed}`); }
    }
    assert.equal(parts.flatMap((p) => (p.type === 'text' ? [p.text] : [])).join(''), text, `seed ${seed}: 文字丢了或乱了`);
    assert.equal(parts.flatMap((p) => (p.type === 'think' ? [p.text] : [])).join(''), think, `seed ${seed}: 思考丢了或乱了`);
    if (!sawError) for (let i = 1; i < parts.length; i++) assert.ok(!(parts[i]!.type === 'text' && parts[i - 1]!.type === 'text') && !(parts[i]!.type === 'think' && parts[i - 1]!.type === 'think'), `seed ${seed}: 相邻的同类文字没并起来（没有报错事件时）`);
  }
});

test('提交后只清这次提交的输入：现在的输入 = 提交的 + 之后又敲的，就只剩之后敲的；不是以它开头的原样不动；结果永远是现在输入的尾巴', () => {
  for (let seed = 1; seed <= 5000; seed++) {
    const r = rng(seed);
    const sent = str(r, 8), extra = str(r, 8), other = str(r, 8);
    assert.equal(consumeSubmittedText(sent + extra, sent), sent ? extra : sent + extra, `seed ${seed}`);
    assert.equal(consumeSubmittedText(sent, sent), '');
    const cur = r.chance(0.5) ? sent + extra : other;
    const got = consumeSubmittedText(cur, sent);
    assert.ok(cur.endsWith(got) && got.length <= cur.length, `seed ${seed}: ${JSON.stringify([cur, sent, got])}`);
    if (!cur.startsWith(sent) || !sent) assert.equal(got, cur);
  }
});

test('提交后只拿掉这次带上的片段：别的原样、顺序不变、不会多出来；再拿一遍不变', () => {
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed);
    const cur = Array.from({ length: r.int(0, 8) }, (_, i) => ({ id: `c${r.int(0, 9)}`, n: i }));
    const sent = Array.from({ length: r.int(0, 5) }, () => ({ id: `c${r.int(0, 9)}` }));
    const out = consumeSubmittedClips(cur, sent);
    assert.deepEqual(out, cur.filter((c) => !sent.some((s) => s.id === c.id)), `seed ${seed}`);
    assert.deepEqual(consumeSubmittedClips(out, sent), out);
  }
});

test('发送请求的提交 / 回滚：失败且输入框空着、没引用时把原话和引用一模一样放回去并返回 true；否则一点不动并返回 false；回滚前提交过也不丢之后新敲的', () => {
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed);
    const clipsAll: SendClip[] = Array.from({ length: r.int(0, 4) }, (_, i) => ({ id: `c${i}`, label: `片段${i}` }));
    let text = str(r, 6) + 'x', chips = [...clipsAll];
    const submitted = text;
    const clearInput = r.chance(0.7);
    const errs: unknown[] = [];
    const req = buildDraftSendRequest<SendClip>({ text: submitted, clearInput, clips: chips, clipLabel: (c) => c.label, getText: () => text, getChips: () => chips, setText: (u) => { text = u(text); }, setChips: (u) => { chips = u(chips); }, onError: (e) => errs.push(e) });
    assert.deepEqual(req.clips, clipsAll.map((c) => ({ id: c.id, label: c.label })));
    req.onCommit!();
    assert.equal(text, clearInput ? '' : submitted, `seed ${seed}: 提交后输入框`);
    assert.deepEqual(chips, [], `seed ${seed}: 提交后引用没清`);
    const typedAfter = r.chance(0.4) ? str(r, 4) + 'y' : '', chipAfter = r.chance(0.3) ? [{ id: 'new', label: '新' }] : [];
    text += typedAfter; chips = [...chips, ...chipAfter];
    const snapText = text, snapChips = [...chips];
    const back = req.onRollback!([], new Error('boom'));
    assert.equal(errs.length, 1);
    const restorable = clearInput && !snapText.trim() && snapChips.length === 0;
    assert.equal(back === true, restorable, `seed ${seed}: 能不能放回`);
    if (restorable) { assert.equal(text, submitted); assert.deepEqual(chips, clipsAll, `seed ${seed}: 引用没原样放回`); }
    else { assert.equal(text, snapText, `seed ${seed}: 不该放回时动了输入框`); assert.deepEqual(chips, snapChips); }
  }
});

test('safeSendError：只透出后端整理好的话（{code, message} 且 code 不是 unknown、话非空）；普通 Error、字符串、乱七八糟的一律给固定提示，原始报错不外漏', () => {
  const tip = safeSendError(new Error('/Users/老板/密钥/key.txt 读不了'));
  assert.ok(tip && !tip.includes('密钥'));
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed);
    const msg = r.pick(['  内容太长  ', '', '   ', '剪辑失败', 3 as unknown, null as unknown]), code = r.pick(['invalid', 'unknown', '', 5 as unknown, undefined as unknown, 'busy']);
    const e = r.pick<unknown>([{ code, message: msg }, Object.assign(new Error('秘密路径 /Users/x'), { code, message: msg }), new Error('秘密路径 /Users/x'), '秘密路径 /Users/x', null, undefined, 42, { message: '没有 code' }]);
    const got = safeSendError(e);
    const o = e as { code?: unknown; message?: unknown };
    const ok = e && typeof e === 'object' && !(e instanceof Error) && typeof o.code === 'string' && o.code && o.code !== 'unknown' && typeof o.message === 'string' && o.message.trim();
    assert.equal(got, ok ? (o.message as string).trim() : tip, `seed ${seed}: ${JSON.stringify(e)}`);
    assert.ok(!String(got).includes('/Users/x'), `seed ${seed}: 秘密路径外漏`);
  }
});

function foldModel(parts: Part[], ev: AgentEvent): Part[] {
  const out: Part[] = structuredClone(parts);
  const last = out.at(-1);
  const tool = (id: string) => out.find((p): p is Extract<Part, { type: 'tool' }> => p.type === 'tool' && p.id === id);
  if (ev.type === 'text') { if (last?.type === 'text') last.text += ev.text; else out.push({ type: 'text', text: ev.text }); }
  else if (ev.type === 'reasoning') { if (last?.type === 'think') last.text += ev.text; else out.push({ type: 'think', text: ev.text }); }
  else if (ev.type === 'tool_start') {
    const prev = tool(ev.id);
    if (prev?.state === 'running') return out;
    if (prev) {
      let key = ev.id + '#' + out.length;
      while (tool(key)) key += '#';
      prev.id = key;
    }
    out.push({ type: 'tool', id: ev.id, name: ev.name, state: 'running' });
  }
  else if (ev.type === 'tool_call') { const had = tool(ev.id); if (had) had.args = ev.args; else out.push({ type: 'tool', id: ev.id, name: ev.name, args: ev.args, state: 'running' }); }
  else if (ev.type === 'tool_result') { const had = tool(ev.id); if (had) { had.state = ev.ok ? 'done' : 'error'; had.result = ev.text; } }
  else if (ev.type === 'done') { for (const p of out) if (p.type === 'tool' && p.state === 'running') { p.state = 'error'; p.result = t('chat.stopped'); } }
  else if (ev.type === 'error') out.push({ type: 'text', text: '\n' + ev.message });
  return out;
}

test('fold 跟一个逐条照规矩写的模型对拍（随机事件流，工具名和参数每次都不同）：工具卡的名字是开工时报的、参数是最后一次报的、结果和成败照回报的写、收工时还没回报的标成出错并写「停了」；每一步结果一模一样', () => {
  assert.ok(t('chat.stopped') && t('chat.stopped') !== 'chat.stopped');
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed * 7 + 3);
    let parts: Part[] = [];
    for (let i = r.int(0, 30); i > 0; i--) {
      const base = randomEvent(r, ['t1', 't2', 't3', 't4']);
      const ev: AgentEvent = base.type === 'tool_start' ? { ...base, name: `工具${r.int(0, 99)}` } : base.type === 'tool_call' ? { ...base, name: `工具${r.int(0, 99)}`, args: { k: r.int(0, 999), s: str(r) } } : base;
      const want = foldModel(parts, ev);
      const got = fold(parts, ev);
      assert.deepEqual(got, want, `seed ${seed}: 事件 ${JSON.stringify(ev)} 接到 ${JSON.stringify(parts)} 上`);
      parts = got;
    }
  }
});

test('syncDraftChat 事件流：监听挂好前到的先缓冲、挂好后按原先后放出；序号 ≤ 已见过的一律丢（重复、乱序回头）；别的草稿的事件不收；最后的对话 = 对被接受的事件顺序折叠；在跑与否看最后一个被接受的事件', async () => {
  for (let seed = 1; seed <= 400; seed++) {
    const r = rng(seed);
    let msgs: Msg[] = [];
    let running = false;
    const seqRef = { current: 0 };
    let cb!: (p: EventMap['ai:event']) => void;
    let open!: () => void;
    const gate = new Promise<void>((ok) => { open = ok; });
    const S0 = r.int(0, 5);
    const planErrors: AgentEvent[] = [];
    const stop = syncDraftChat({
      draftId: 'd1', seqRef, onPlanError: (e) => { planErrors.push(e); },
      setMsgs: (u) => { msgs = typeof u === 'function' ? u(msgs) : u; }, setRunning: (v) => { running = v; },
      callRunning: async () => ({ running: false, seq: S0, history: [] }),
      callHistory: async () => [],
      onAiEvent: (f) => { cb = f; const off = (() => {}) as Off; off.ready = gate; return off; },
    });
    const evs: { id: string; seq?: number; event: AgentEvent }[] = [];
    let seq = S0;
    for (let i = r.int(0, 14); i > 0; i--) {
      const roll = r();
      const s = roll < 0.15 ? seq : roll < 0.3 ? Math.max(0, seq - r.int(1, 3)) : (seq += 1);
      evs.push({ id: r.chance(0.1) ? 'other' : 'd1', ...(r.chance(0.9) ? { seq: s } : {}), event: randomEvent(r, ['t1', 't2']) });
    }
    const cut = r.int(0, evs.length);
    for (const e of evs.slice(0, cut)) cb(e);
    assert.deepEqual(msgs, [], `seed ${seed}: 同步完成前对话里就出现了内容`);
    open();
    await new Promise((ok) => setTimeout(ok, 0));
    for (const e of evs.slice(cut)) cb(e);
    let cur = S0, parts: Part[] = [], any = false, run = false;
    const wantErrors: AgentEvent[] = [];
    for (const e of evs) {
      if (e.id !== 'd1') continue;
      if (typeof e.seq === 'number') { if (e.seq <= cur) continue; cur = e.seq; }
      parts = foldModel(parts, e.event); any = true; run = !(e.event.type === 'done' || e.event.type === 'error');
      if (e.event.type === 'error') wantErrors.push(e.event);
    }
    assert.deepEqual(msgs, any ? [{ role: 'assistant', parts }] : [], `seed ${seed}: 事件 ${JSON.stringify(evs.map((e) => [e.id, e.seq, e.event.type]))} 切在 ${cut}`);
    assert.deepEqual(planErrors, wantErrors, `seed ${seed}: 被接受的报错事件要原样、按先后各报一次给界面（被丢掉的重复事件、别的草稿的不报）`);
    assert.equal(running, any ? run : false, `seed ${seed}: 在跑状态`);
    assert.ok(seqRef.current >= S0 && seqRef.current === cur, `seed ${seed}: 序号 ${seqRef.current} 应是 ${cur}`);
    stop();
    const frozen = JSON.stringify(msgs);
    cb({ id: 'd1', seq: 9999, event: { type: 'text', text: '销毁后' } });
    assert.equal(JSON.stringify(msgs), frozen, `seed ${seed}: 销毁以后还在收事件`);
  }
});
