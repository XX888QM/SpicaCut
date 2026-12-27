import type { AgentEvent, ChatLine, Commands, EventMap } from '../api/types.ts';
import { t as tr } from '../i18n/index.ts';
import { startTool } from './taskFlow.ts';

export type Part =
  | { type: 'text'; text: string }
  | { type: 'think'; text: string }
  | { type: 'tool'; id: string; name: string; args?: unknown; state: 'running' | 'done' | 'error'; result?: string };

export interface FailedSend {
  id: string;
  text: string;
  clips: SendClip[];
}

export interface Msg {
  role: 'user' | 'assistant';
  parts: Part[];
  refs?: string[];
  failed?: FailedSend;
}

export interface SendClip {
  id: string;
  label: string;
}

export interface SendRequest {
  text: string;
  clips?: SendClip[];
  onCommit?: () => void;
  onRollback?: (clips: SendClip[], err: unknown) => boolean | void;
}

export type SendBlockKind = 'listen_failed' | 'clearing';

export interface DraftComposer<C extends { id: string }> {
  text: string;
  clearInput?: boolean;
  clips: C[];
  clipLabel: (clip: C) => string;
  getText: () => string;
  getChips: () => readonly C[];
  setText: (update: (prev: string) => string) => void;
  setChips: (update: (prev: C[]) => C[]) => void;
  onError?: (err: unknown) => void;
}

export function safeBackendMessage(err: unknown) {
  if (err && typeof err === 'object' && !(err instanceof Error)) {
    const code = (err as { code?: unknown }).code;
    const msg = (err as { message?: unknown }).message;
    if (typeof code === 'string' && code.trim() && code.trim() !== 'unknown' && typeof msg === 'string' && msg.trim()) {
      return msg.trim();
    }
  }
}

export function safeSendError(err: unknown): string {
  return safeBackendMessage(err) ?? tr('chat.panel.sendFailedTip');
}

export function consumeSubmittedText(current: string, submitted: string): string {
  if (!submitted) return current;
  if (current === submitted) return '';
  if (current.startsWith(submitted)) return current.slice(submitted.length);
  return current;
}

export function consumeSubmittedClips<T extends { id: string }>(current: T[], submitted: readonly { id: string }[]): T[] {
  if (!submitted.length) return current;
  const sentIds = new Set(submitted.map((c) => c.id));
  return current.filter((c) => !sentIds.has(c.id));
}

export function buildDraftSendRequest<C extends { id: string }>(opt: DraftComposer<C>): SendRequest {
  const { text, clearInput = false, clips, clipLabel, getText, getChips, setText, setChips, onError } = opt;
  const took = [...clips];
  return {
    text,
    clips: took.map((c) => ({ id: c.id, label: clipLabel(c) })),
    onCommit: () => {
      if (clearInput) setText((prev) => consumeSubmittedText(prev, text));
      if (took.length) setChips((prev) => consumeSubmittedClips(prev, took));
    },
    onRollback: (_clips, err) => {
      onError?.(err);
      if (clearInput && !getText().trim() && getChips().length === 0) {
        setText(() => text);
        if (took.length) setChips(() => [...took]);
        return true;
      }
      return false;
    },
  };
}

export type Off = (() => void) & { ready?: Promise<void> };
export type SyncHandle = (() => void) & {
  draftId: string;
  ready: Promise<void>;
  isAlive: () => boolean;
  send: (req: SendRequest) => Promise<boolean>;
  retry: (failedId: string) => Promise<boolean>;
  clear: () => Promise<boolean>;
};

export function fold(parts: Part[], ev: AgentEvent): Part[] {
  const last = parts.at(-1);
  switch (ev.type) {
    case 'text': return last?.type === 'text' ? [...parts.slice(0, -1), { ...last, text: last.text + ev.text }] : [...parts, { type: 'text', text: ev.text }];
    case 'reasoning': return last?.type === 'think' ? [...parts.slice(0, -1), { ...last, text: last.text + ev.text }] : [...parts, { type: 'think', text: ev.text }];
    case 'tool_start': return startTool(parts, ev.id, ev.name);
    case 'tool_call': return parts.some((p) => p.type === 'tool' && p.id === ev.id)
      ? parts.map((p) => (p.type === 'tool' && p.id === ev.id ? { ...p, args: ev.args } : p))
      : [...parts, { type: 'tool', id: ev.id, name: ev.name, args: ev.args, state: 'running' }];
    case 'tool_result': return parts.map((p) => (p.type === 'tool' && p.id === ev.id ? { ...p, state: ev.ok ? 'done' : 'error', result: ev.text } : p));
    case 'done': return parts.map((p) => (p.type === 'tool' && p.state === 'running' ? { ...p, state: 'error', result: tr('chat.stopped') } : p));
    case 'error': return [...parts, { type: 'text', text: `\n${ev.message}` }];
    default: return parts;
  }
}

export const toMsg = (l: ChatLine): Msg => ({
  role: l.role,
  parts: [{ type: 'text', text: l.text }],
  ...(l.refs?.length ? { refs: l.refs } : {}),
});

export interface SyncDeps {
  draftId: string;
  seqRef: { current: number };
  setMsgs: (update: Msg[] | ((prev: Msg[]) => Msg[])) => void;
  setRunning: (running: boolean) => void;
  setSyncing?: (syncing: boolean) => void;
  setClearing?: (clearing: boolean) => void;
  setListenError?: (error: string | null) => void;
  onPlanError?: (ev: Extract<AgentEvent, { type: 'error' }>) => void;
  onSendBlocked?: (reason: string, kind: SendBlockKind) => void;
  callRunning: (id: string) => Promise<Commands['ai_chat_running'][1]>;
  callHistory: (id: string) => Promise<Commands['ai_chat_history'][1]>;
  callSend?: (args: Commands['ai_chat_send'][0]) => Promise<void>;
  onRetryError?: (err: unknown) => void;
  callClear?: (id: string) => Promise<void>;
  onClearError?: (err: unknown) => void;
  onAiEvent: (cb: (payload: EventMap['ai:event']) => void) => Off;
}

export interface ChatControllerDeps extends Omit<SyncDeps, 'draftId'> {
  callSend: (args: Commands['ai_chat_send'][0]) => Promise<void>;
}

export interface ChatController {
  connect: (draftId: string) => SyncHandle;
  reconnect: () => SyncHandle | null;
  send: (req: SendRequest) => Promise<boolean>;
  retry: (failedId: string) => Promise<boolean>;
  clear: () => Promise<boolean>;
  dispose: () => void;
  current: () => SyncHandle | null;
}

export function syncDraftChat(deps: SyncDeps): SyncHandle {
  const {
    draftId,
    seqRef,
    setMsgs,
    setRunning,
    setSyncing,
    setClearing,
    setListenError,
    onPlanError,
    onSendBlocked,
    callRunning,
    callHistory,
    callSend,
    onRetryError,
    callClear,
    onClearError,
    onAiEvent,
  } = deps;
  let alive = true;
  let isRunning = false;
  let restoredSendSeq: number | undefined;
  let synced = false;
  let listenFailed = false;
  let queuing = false;
  let isClearing = false;
  let failedSeq = 0;
  const failedSends = new Map<string, FailedSend>();
  const updateRunning = (r: boolean) => {
    isRunning = r;
    setRunning(r);
  };
  seqRef.current = 0;
  setMsgs([]);
  updateRunning(false);
  setClearing?.(false);
  setListenError?.(null);
  setSyncing?.(true);
  const buffered: { event: AgentEvent; seq?: number }[] = [];
  const applyEvent = (event: AgentEvent, seq?: number) => {
    if (!alive) return;
    if (event.type === 'error' && event.kind === 'send_rejected' && (seq === undefined || seq !== restoredSendSeq)) return;
    if (typeof seq === 'number') {
      if (seq <= seqRef.current) return;
      seqRef.current = seq;
    }
    restoredSendSeq = undefined;
    if (event.type === 'done' || event.type === 'error') updateRunning(false);
    else updateRunning(true);
    if (event.type === 'error') onPlanError?.(event);
    setMsgs((m) => {
      const last = m.at(-1);
      const reply = last?.role === 'assistant' ? last : { role: 'assistant' as const, parts: [] };
      return [...(last === reply ? m.slice(0, -1) : m), { ...reply, parts: fold(reply.parts, event) }];
    });
  };
  const flush = () => {
    if (!alive) return;
    synced = true;
    setSyncing?.(false);
    for (const b of buffered.splice(0)) applyEvent(b.event, b.seq);
  };
  let resolveDisposed!: () => void;
  const disposed = new Promise<void>((r) => { resolveDisposed = r; });

  let off: Off;
  try {
    off = onAiEvent(({ id, event, seq }) => {
      if (!alive || listenFailed || id !== draftId) return;
      if (!synced) { buffered.push({ event, seq }); return; }
      applyEvent(event, seq);
    });
  } catch (err) {
    off = (() => {}) as Off;
    off.ready = Promise.reject(err);
    off.ready.catch(() => {});
  }

  const syncTask = (async () => {
    try {
      await off.ready;
    } catch {
      if (!alive) return;
      off();
      listenFailed = true;
      buffered.length = 0;
      updateRunning(false);
      setSyncing?.(false);
      setListenError?.(tr('chat.panel.listenFailed'));
      return;
    }
    if (!alive) return;
    try {
      const st = await callRunning(draftId);
      if (!alive) return;
      seqRef.current = st.seq ?? 0;
      const next = st.history.map(toMsg);
      if (st.user) {
        if (st.running && !st.events?.length) restoredSendSeq = seqRef.current + 1;
        next.push(toMsg(st.user));
        next.push({ role: 'assistant', parts: (st.events ?? []).reduce<Part[]>(fold, []) });
      }
      setMsgs(next);
      updateRunning(st.running);
      flush();
    } catch {
      if (!alive) return;
      try {
        const lines = await callHistory(draftId);
        if (!alive) return;
        setMsgs(lines.map(toMsg));
      } catch {
        if (!alive) return;
        setMsgs([]);
        updateRunning(false);
      }
      flush();
    }
  })();

  const ready = Promise.race([syncTask, disposed]);

  const send = async (req: SendRequest): Promise<boolean> => {
    const text = req.text.trim();
    if (!text || !alive || isRunning || queuing) return false;
    if (isClearing) {
      onSendBlocked?.(tr('chat.panel.clearing'), 'clearing');
      return false;
    }
    if (listenFailed) {
      onSendBlocked?.(tr('chat.panel.listenFailed'), 'listen_failed');
      return false;
    }
    if (!synced) {
      queuing = true;
      try {
        await ready;
      } finally {
        queuing = false;
      }
      if (!alive || isRunning) return false;
      if (isClearing) {
        onSendBlocked?.(tr('chat.panel.clearing'), 'clearing');
        return false;
      }
      if (listenFailed) {
        onSendBlocked?.(tr('chat.panel.listenFailed'), 'listen_failed');
        return false;
      }
      if (!synced) return false;
    }
    if (!callSend) return false;
    const clips = req.clips ?? [];
    const refs = clips.map((c) => c.label);
    const userMsg: Msg = { role: 'user', parts: [{ type: 'text', text }], ...(refs.length ? { refs } : {}) };
    const assistantMsg: Msg = { role: 'assistant', parts: [] };
    req.onCommit?.();
    setMsgs((m) => [...m, userMsg, assistantMsg]);
    updateRunning(true);
    try {
      await callSend({ id: draftId, text, ...(clips.length ? { clips: clips.map((c) => c.id) } : {}) });
      return true;
    } catch (err) {
      if (!alive) return false;
      updateRunning(false);
      if (req.onRollback?.(clips, err) === true) {
        setMsgs((m) => m.filter((item) => item !== userMsg && item !== assistantMsg));
      } else {
        const failed: FailedSend = { id: `${draftId}:failed:${++failedSeq}`, text, clips };
        failedSends.set(failed.id, failed);
        setMsgs((m) => m.flatMap((item) => {
          if (item === assistantMsg) return [];
          if (item === userMsg) return [{ ...userMsg, failed }];
          return [item];
        }));
      }
      return false;
    }
  };

  const retry = async (failedId: string): Promise<boolean> => {
    if (!alive || isRunning || queuing) return false;
    if (isClearing) {
      onSendBlocked?.(tr('chat.panel.clearing'), 'clearing');
      return false;
    }
    if (listenFailed) {
      onSendBlocked?.(tr('chat.panel.listenFailed'), 'listen_failed');
      return false;
    }
    if (!synced || !callSend) return false;
    const entry = failedSends.get(failedId);
    if (!entry) return false;
    failedSends.delete(failedId);
    const refs = entry.clips.map((c) => c.label);
    const userMsg: Msg = { role: 'user', parts: [{ type: 'text', text: entry.text }], ...(refs.length ? { refs } : {}) };
    const assistantMsg: Msg = { role: 'assistant', parts: [] };
    setMsgs((m) => [...m.filter((item) => item.failed?.id !== failedId), userMsg, assistantMsg]);
    updateRunning(true);
    try {
      await callSend({ id: draftId, text: entry.text, ...(entry.clips.length ? { clips: entry.clips.map((c) => c.id) } : {}) });
      return true;
    } catch (err) {
      if (!alive) return false;
      updateRunning(false);
      failedSends.set(entry.id, entry);
      setMsgs((m) => m.flatMap((item) => {
        if (item === assistantMsg) return [];
        if (item === userMsg) return [{ ...userMsg, failed: entry }];
        return [item];
      }));
      onRetryError?.(err);
      return false;
    }
  };

  const clear = async (): Promise<boolean> => {
    if (!alive || !synced || isRunning || queuing || isClearing || !callClear) return false;
    isClearing = true;
    setClearing?.(true);
    try {
      await callClear(draftId);
      if (!alive) return false;
      isClearing = false;
      failedSends.clear();
      setClearing?.(false);
      setMsgs([]);
      return true;
    } catch (err) {
      if (!alive) return false;
      isClearing = false;
      setClearing?.(false);
      onClearError?.(err);
      return false;
    }
  };

  const handle = (() => {
    if (!alive) return;
    alive = false;
    isClearing = false;
    failedSends.clear();
    buffered.length = 0;
    off();
    resolveDisposed();
  }) as SyncHandle;
  handle.draftId = draftId;
  handle.ready = ready;
  handle.isAlive = () => alive;
  handle.send = send;
  handle.retry = retry;
  handle.clear = clear;
  return handle;
}

export function createChatController(deps: ChatControllerDeps): ChatController {
  let active: SyncHandle | null = null;

  const dispose = () => {
    const prev = active;
    active = null;
    prev?.();
  };

  const connect = (draftId: string): SyncHandle => {
    dispose();
    const session = syncDraftChat({ ...deps, draftId });
    active = session;
    return session;
  };

  const reconnect = (): SyncHandle | null => {
    if (!active) return null;
    return connect(active.draftId);
  };

  const send = (req: SendRequest): Promise<boolean> => {
    const session = active;
    if (!session) return Promise.resolve(false);
    return session.send(req);
  };

  const retry = (failedId: string): Promise<boolean> => {
    const session = active;
    if (!session) return Promise.resolve(false);
    return session.retry(failedId);
  };

  const clear = (): Promise<boolean> => {
    const session = active;
    if (!session) return Promise.resolve(false);
    return session.clear();
  };

  return {
    connect,
    reconnect,
    send,
    retry,
    clear,
    dispose,
    current: () => active,
  };
}
