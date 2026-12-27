import React from 'react';
import { ArrowUp, Bot, CircleAlert, CircleCheck, CircleDashed, Clapperboard, History, ListChecks, Loader2, MessageSquareText, PanelRightClose, Plug, Plus, SkipForward, Sparkles, Square, X } from 'lucide-react';
import { call, on, toError, type Settings } from '../api';
import { useApp } from '../App';
import { t as tr, useT } from '../i18n';
import { Dialog, Btn, IconBtn, Menu, MenuItem } from '../ui/kit';
import type { ClipRef } from '../editor';
import { ActivityList, useActivity } from './Activity';
import { TaskPanel, useTask } from './TaskPanel';
import { toolStatus } from './taskFlow';
import { activityTitle } from './activityLog';
import { ExternalAssistant, useFileSession } from './ExternalAssistant';
import { describeTool } from './toolCard';
import { refLabel } from './refs';
import { buildDraftSendRequest, createChatController, safeSendError, type Msg, type Part } from './chatSync';
import { isBatchRequest } from '../studio/batchPlan';
import { openStudio } from '../studio/tools';

const QUICK = ['auto', 'talk', 'captions', 'music', 'template'] as const;

function ToolText({ p, features, state }: { p: Extract<Part, { type: 'tool' }>; features: Record<string, string>; state: ReturnType<typeof toolStatus> }) {
  const card = describeTool(p.name, p.args, (id) => features[id] ?? features[`yunxin.${id}`]);
  const result = p.result && <p className="m-0 whitespace-pre-wrap text-cap text-muted [overflow-wrap:anywhere]">{p.result}</p>;
  return (
    <div data-live-tool={state} className={`flex items-start gap-2 rounded-lg border px-2.5 py-2 ${state === 'running' ? 'border-[color-mix(in_srgb,var(--accent)_45%,transparent)] bg-[var(--accent-soft)]' : 'border-line bg-raised'}`}>
      {state === 'running' ? <Loader2 size={15} aria-hidden className="mt-0.5 shrink-0 motion-safe:animate-spin text-accent" />
        : state === 'waiting' ? <CircleDashed size={15} aria-hidden className="mt-0.5 shrink-0 text-muted" />
        : state === 'skipped' ? <SkipForward size={15} aria-hidden className="mt-0.5 shrink-0 text-muted" />
        : state === 'done' ? <CircleCheck size={15} aria-hidden className="mt-0.5 shrink-0 text-ok" />
          : <CircleAlert size={15} aria-hidden className="mt-0.5 shrink-0 text-err" />}
      <div className="min-w-0">
        <p className="m-0 font-semibold">{card.title}{state === 'running' ? '…' : ''}</p>
        {card.detail ? <p className="m-0 text-cap text-muted">{card.detail}</p> : null}
        {p.name === 'jianji_timeline' && p.state === 'done' && (p.result?.length ?? 0) > 120
          ? <details className="mt-1 text-cap text-muted"><summary className="cursor-pointer hover:text-fg">{tr('chat.panel.editDetails')}</summary>{result}</details>
          : result}
      </div>
    </div>
  );
}

function RefChip({ label, onDrop }: { label: string; onDrop?: () => void }) {
  const t = useT();
  return (
    <span className="inline-flex h-6 max-w-full items-center gap-1 rounded-md bg-field px-1.5 text-cap text-fg" data-ref>
      <Clapperboard size={12} aria-hidden className="shrink-0 text-accent" /><span className="truncate">{label}</span>
      {onDrop ? <button type="button" onClick={onDrop} aria-label={t('chat.ref.remove', { label })} className="grid size-4 shrink-0 place-items-center rounded text-muted hover:text-fg"><X size={11} aria-hidden /></button> : null}
    </span>
  );
}

export function ChatPanel({ draftId, open, onOpen, ask, refer, showActivity }: { draftId: string; showActivity?: boolean; open: boolean; onOpen: (open: boolean) => void; ask: { text: string; n: number } | null; refer?: { clips: ClipRef[]; n: number } | null }) {
  const t = useT();
  const { toast, openSettings, initialChatText } = useApp();
  const [activity, setActivity] = React.useState(!!showActivity);
  const feed = useActivity(draftId);
  const external = feed.rows.find(row => row.source !== 'ai' && row.state === 'running');
  const recent = external ?? (feed.rows[0]?.source !== 'ai' ? feed.rows[0] : undefined);
  const [connections, setConnections] = React.useState(false);
  const file = useFileSession(draftId);
  const connect = (event: React.MouseEvent<HTMLButtonElement>) => {
    event.currentTarget.focus({ preventScroll: true });
    setConnections(true);
    void file.session.current?.refresh();
  };
  const [msgs, setMsgs] = React.useState<Msg[]>([]);
  const [running, setRunning] = React.useState(false);
  const task = useTask(draftId, running, msgs.length > 0);
  const [syncing, setSyncing] = React.useState(true);
  const [clearingChat, setClearingChat] = React.useState(false);
  const [listenError, setListenError] = React.useState<string | null>(null);
  const [reconnecting, setReconnecting] = React.useState(false);
  const [text, setText] = React.useState(initialChatText ?? '');
  const [chips, setChips] = React.useState<ClipRef[]>([]);
  const [settings, setSettings] = React.useState<Settings | null>(null);
  const [confirmClear, setConfirmClear] = React.useState(false);
  const seqRef = React.useRef(0);
  const textRef = React.useRef(text);
  const chipsRef = React.useRef(chips);
  const updateText = React.useCallback((next: string | ((prev: string) => string)) => {
    const value = typeof next === 'function' ? next(textRef.current) : next;
    textRef.current = value;
    setText(value);
  }, []);
  const updateChips = React.useCallback((next: ClipRef[] | ((prev: ClipRef[]) => ClipRef[])) => {
    const value = typeof next === 'function' ? next(chipsRef.current) : next;
    chipsRef.current = value;
    setChips(value);
  }, []);
  const toastRef = React.useRef(toast);
  toastRef.current = toast;
  const [features, setFeatures] = React.useState<Record<string, string>>({});
  const list = React.useRef<HTMLDivElement>(null);
  const box = React.useRef<HTMLTextAreaElement>(null);
  const [controller] = React.useState(() => createChatController({
    seqRef,
    setMsgs,
    setRunning,
    setSyncing: (s) => {
      setSyncing(s);
      if (!s) setReconnecting(false);
    },
    setClearing: setClearingChat,
    setListenError,
    onSendBlocked: (reason, kind) => toastRef.current(reason, kind !== 'clearing'),
    onRetryError: (e) => toastRef.current(safeSendError(e), true),
    onClearError: (e) => toastRef.current(toError(e).message, true),
    callRunning: (id) => call('ai_chat_running', { id }),
    callHistory: (id) => call('ai_chat_history', { id }),
    callSend: (args) => call('ai_chat_send', args),
    callClear: (id) => call('ai_chat_clear', { id }),
    onAiEvent: (cb) => on('ai:event', cb),
  }));

  React.useEffect(() => {
    let alive = true;
    updateChips([]);
    setConfirmClear(false);
    setReconnecting(false);
    controller.connect(draftId);
    call('settings_get').then((s) => { if (alive) setSettings(s); }, () => {});
    call('feature_list').then((all) => { if (alive) setFeatures(Object.fromEntries(all.map((f) => [f.id, f.title]))); }, () => {});
    const offSettings = on('settings:changed', setSettings);
    return () => { alive = false; controller.dispose(); offSettings(); };
  }, [controller, draftId, updateChips]);

  React.useEffect(() => {
    const el = list.current;
    if (el && el.scrollHeight - el.scrollTop - el.clientHeight < 120) el.scrollTop = el.scrollHeight;
  }, [msgs]);

  const noKey = !!settings && !settings.ai.keys?.custom;
  const send = React.useCallback(async (say: string, clearInput = false) => {
    if (noKey) { openSettings('ai'); return; }
    const session = controller.current();
    if (!session || session.draftId !== draftId) return;
    await session.send(buildDraftSendRequest({
      text: say,
      clearInput,
      clips: chipsRef.current,
      clipLabel: refLabel,
      getText: () => textRef.current,
      getChips: () => chipsRef.current,
      setText: updateText,
      setChips: updateChips,
      onError: (err) => toastRef.current(safeSendError(err), true),
    }));
  }, [controller, draftId, updateText, updateChips, noKey, openSettings]);

  const reconnect = () => {
    setReconnecting(true);
    controller.reconnect();
  };

  React.useEffect(() => { if (ask) { onOpen(true); void send(ask.text); } }, [ask]); // eslint-disable-line react-hooks/exhaustive-deps
  React.useEffect(() => {
    if (!refer) return;
    onOpen(true);
    updateChips((c) => [...c, ...refer.clips.filter((r) => !c.some((x) => x.id === r.id))]);
    requestAnimationFrame(() => box.current?.focus());
  }, [refer]); // eslint-disable-line react-hooks/exhaustive-deps

  React.useEffect(() => {
    if (ask || refer) setActivity(false);
  }, [ask, refer]);

  const focusActivity = React.useEffectEvent((id: string) => {
    if (id !== draftId || connections || running || text || chips.length || (box.current && box.current === document.activeElement)) return;
    setActivity(true);
    if (!open) onOpen(true);
  });
  React.useEffect(() => on('project:focus', ({ id }) => focusActivity(id)), []);

  const stop = () => void call('ai_chat_stop', { id: draftId }).catch(() => toast(t('chat.activity.stopFailed'), true));
  const asked = msgs.map((m, i) => ({ m, i })).filter((x) => x.m.role === 'user' && !x.m.failed);

  if (!open) return (
    <aside data-live-source="rail" aria-label={t('chat.panel.collapsed')} className="yx-card flex w-11 flex-1 flex-col items-center gap-2 rounded-card bg-panel py-2">
      <IconBtn icon={Sparkles} label={t('chat.panel.open')} active onClick={() => { setActivity(false); onOpen(true); }} />
      <IconBtn data-testid="assistant-activity" icon={external ? Loader2 : ListChecks} label={t('editor.steps.title')}
        active={!!external || file.active} className={external ? '[&>svg]:motion-safe:animate-spin' : ''} onClick={() => { setActivity(true); onOpen(true); }} />
      {running ? <Loader2 size={14} aria-label={t('chat.panel.working')} className="animate-spin text-accent" /> : null}
      {listenError ? <CircleAlert size={14} aria-label={t('chat.panel.listenFailedTip')} className="text-err" /> : null}
    </aside>
  );

  const fileLabel = file.view.message === 'stopError' ? t('chat.file.unknown') : file.active ? t('chat.file.active') : t('chat.activity.connect');
  return (
    <aside data-live-source="panel" aria-label={t('chat.panel.title')} className="yx-card flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden rounded-card bg-panel">
      <header className="flex h-[var(--card-head)] shrink-0 items-center gap-1 border-b border-[var(--dock-line)] pr-1 pl-3">
        <Sparkles size={15} aria-hidden className="text-accent" />
        <h2 className="m-0 mr-auto text-body font-semibold">{t('chat.panel.title')}</h2>
        {!activity && <Btn tone="quiet" data-testid="activity-connect" aria-haspopup="dialog"
          aria-label={t('chat.activity.connect')} title={t('chat.activity.connect')} className="shrink-0 gap-1! px-1! text-cap!" onClick={connect}>
          <Plug size={14} aria-hidden className={file.active ? 'text-accent' : ''} />{t('chat.panel.external')}
        </Btn>}
        {!activity && <Menu align="right" button={({ open: o, toggle, ref }) => (
          <IconBtn icon={History} label={t('chat.panel.history')} ref={ref} onClick={toggle} aria-haspopup="menu" aria-expanded={o} disabled={!asked.length} />
        )}>
          {(close) => asked.slice(-12).reverse().map(({ m, i }) => (
            <MenuItem key={i} onClick={() => { close(); list.current?.querySelector(`[data-msg="${i}"]`)?.scrollIntoView({ block: 'start' }); }}>
              <span className="block max-w-56 truncate">{(m.parts[0] as { text: string }).text}</span>
            </MenuItem>
          ))}
        </Menu>}
        {!activity && <IconBtn icon={Plus} label={t('chat.panel.newChat')} onClick={() => setConfirmClear(true)} disabled={!msgs.length || running || syncing || clearingChat} />}
        {activity && running && <Btn className="h-7 px-2 text-cap" onClick={stop}><Square size={11} fill="currentColor" aria-hidden />{t('chat.activity.stopChat')}</Btn>}
        <IconBtn icon={PanelRightClose} label={t('chat.panel.collapse')} onClick={() => onOpen(false)} />
      </header>

      <div className="mx-2 mt-2 flex shrink-0 gap-0.5 rounded-lg bg-field p-0.5">
        <button type="button" data-testid="assistant-chat" aria-pressed={!activity} onClick={() => setActivity(false)}
          className="flex h-8 flex-1 items-center justify-center gap-1.5 rounded-md text-body text-muted hover:text-fg aria-pressed:bg-panel aria-pressed:font-semibold aria-pressed:text-fg">
          {running ? <Loader2 size={14} className="text-accent motion-safe:animate-spin" aria-hidden /> : <MessageSquareText size={14} aria-hidden />}{t('chat.activity.chat')}
        </button>
        <button type="button" data-testid="assistant-activity" aria-pressed={activity} onClick={() => setActivity(true)}
          className="flex h-8 flex-1 items-center justify-center gap-1.5 rounded-md text-body text-muted hover:text-fg aria-pressed:bg-panel aria-pressed:font-semibold aria-pressed:text-fg">
          {external ? <Loader2 size={14} className="text-accent motion-safe:animate-spin" aria-hidden /> : <ListChecks size={14} aria-hidden />}{t('editor.steps.title')}
        </button>
      </div>
      {task && <TaskPanel key={task.task} task={task} blocked={!!external || running || syncing} features={features} parts={msgs.at(-1)?.parts ?? []} />}
      {!activity && recent && <button type="button" onClick={() => setActivity(true)}
        className="mx-2 mt-1 flex h-8 shrink-0 items-center gap-1.5 rounded-md px-2 text-left text-cap text-muted hover:bg-hover hover:text-fg">
        <span className="shrink-0">{t(recent.source === 'mep' ? 'chat.file.title' : 'chat.activity.external')}</span>
        <span className="min-w-0 flex-1 truncate">{activityTitle(recent, features)}</span>
        <span className={recent.unsaved || recent.state === 'failed' ? 'shrink-0 text-err-text' : 'shrink-0'}>{recent.unsaved ? t('chat.activity.unsaved') : t(`chat.activity.${recent.state}`)}</span>
      </button>}
      {activity && <ActivityList feed={feed} busy={running || !!external} features={features} />}
      {(activity || file.active) && <div className="flex shrink-0 items-center gap-1 border-t border-line p-2">
        {activity ? <Btn tone="quiet" data-testid="activity-connect" aria-haspopup="dialog" className="min-w-0 flex-1" onClick={connect}>
          <Plug size={15} aria-hidden className={file.active ? 'text-accent' : ''} />
          {fileLabel}
        </Btn> : <span role="status" className="min-w-0 flex-1 px-2 text-body text-muted">{fileLabel}</span>}
        {file.active && <Btn data-testid="mep-stop-inline" disabled={!!file.view.busy} onClick={() => void file.session.current?.stop()}>
          {t('chat.file.stop')}
        </Btn>}
      </div>}
      {connections && <ExternalAssistant file={file} close={() => setConnections(false)} />}
      <div hidden={activity} className="flex min-h-0 flex-1 flex-col">
      <div ref={list} className="min-h-0 flex-1 overflow-y-auto px-3 py-3 [overflow-wrap:anywhere]" aria-live="polite" aria-busy={running}>
        {!msgs.length ? (
          <div className="flex min-h-full flex-col justify-end gap-2 pb-2">
            <p className="m-0 mb-1 flex items-center gap-1.5 text-sub font-semibold"><Sparkles size={16} aria-hidden className="text-accent" />{t('chat.panel.greeting')}</p>
            <p className="m-0 mb-2 text-cap leading-relaxed text-muted">{t('chat.activity.tip')}</p>
            <div className="flex flex-wrap gap-1.5">
              {QUICK.map((q) => (
                <button key={q} type="button" disabled={!!listenError || clearingChat || syncing || running} onClick={() => void send(t(`chat.say.${q}`))} className="h-8 w-fit rounded-md bg-field px-3 text-left text-body text-fg enabled:hover:bg-pressed disabled:opacity-50">{t(`chat.quick.${q}`)}</button>
              ))}
            </div>
          </div>
        ) : msgs.map((m, i) => (
          <div key={i} data-msg={i} data-failed={m.failed ? 'true' : undefined} className={`mb-3 flex ${m.role === 'user' ? 'justify-end' : ''}`}>
            {m.role === 'user' ? (
              <div className="flex max-w-[85%] flex-col items-end gap-1">
                {m.refs?.length ? <div className="flex flex-wrap justify-end gap-1" aria-label={t('chat.panel.attached')}>{m.refs.map((r) => <RefChip key={r} label={r} />)}</div> : null}
                <p className={`m-0 rounded-xl rounded-br-sm px-3 py-2 whitespace-pre-wrap select-text ${m.failed ? 'border border-[color-mix(in_srgb,var(--err)_35%,transparent)] bg-[color-mix(in_srgb,var(--err)_12%,transparent)] text-fg' : 'bg-pill'}`}>{(m.parts[0] as { text: string }).text}</p>
                {m.failed ? (
                  <div className="flex items-center gap-2 text-cap text-err-text">
                    <span className="inline-flex items-center gap-1">
                      <CircleAlert size={13} aria-hidden className="shrink-0 text-err" />
                      {t('chat.panel.sendFailed')}
                    </span>
                    <Btn tone="plain" data-testid="chat-retry-send" className="h-6 px-2 text-cap"
                      disabled={running || syncing || clearingChat || !!listenError}
                      onClick={() => void controller.retry(m.failed!.id)}>{t('chat.panel.retrySend')}</Btn>
                  </div>
                ) : null}
              </div>
            ) : (
              <div className="flex min-w-0 flex-1 flex-col gap-2">
                {m.parts.map((p, j) => p.type === 'text' ? (
                  <p key={j} className={`m-0 whitespace-pre-wrap select-text ${running && i === msgs.length - 1 && j === m.parts.length - 1 ? 'yx-caret' : ''}`}>{p.text.trim()}</p>
                ) : p.type === 'think' ? (
                  <details key={j} className="text-cap text-faint"><summary className="cursor-default">{t('chat.panel.thought')}</summary><p className="m-0 mt-1 whitespace-pre-wrap">{p.text}</p></details>
                ) : <ToolText key={j} p={p} features={features}
                  state={toolStatus(p, i === msgs.length - 1 ? task : null, m.parts.slice(0, j).filter(x => x.type === 'tool').length)} />)}
                {running && i === msgs.length - 1 && !m.parts.length ? <p className="m-0 flex items-center gap-1.5 text-muted"><Loader2 size={14} aria-hidden className="animate-spin" />{t('chat.panel.thinking')}</p> : null}
              </div>
            )}
          </div>
        ))}
      </div>

      {listenError ? (
        <div role="alert" data-testid="chat-listen-error" className="mx-2 mb-2 flex items-start gap-2 rounded-lg border border-[color-mix(in_srgb,var(--err)_35%,transparent)] bg-[color-mix(in_srgb,var(--err)_12%,transparent)] px-2.5 py-2 text-cap text-err-text">
          <CircleAlert size={15} aria-hidden className="mt-0.5 shrink-0 text-err" />
          <div className="min-w-0 flex-1">
            <p className="m-0 leading-snug">{t('chat.panel.listenFailed')}</p>
            <div className="mt-1.5">
              <Btn tone="plain" className="h-7 px-2.5 text-cap" onClick={reconnect}>{t('chat.panel.reconnect')}</Btn>
            </div>
          </div>
        </div>
      ) : clearingChat ? (
        <p role="status" data-testid="chat-clearing" className="mx-2 mb-2 flex items-center gap-1.5 px-1 text-cap text-muted">
          <Loader2 size={13} aria-hidden className="animate-spin" />
          {t('chat.panel.clearing')}
        </p>
      ) : syncing && reconnecting ? (
        <p role="status" className="mx-2 mb-2 flex items-center gap-1.5 px-1 text-cap text-muted">
          <Loader2 size={13} aria-hidden className="animate-spin" />
          {t('chat.panel.reconnecting')}
        </p>
      ) : null}

      {noKey ? (
        <div role="alert" data-testid="chat-no-key" className="mx-2 mb-2 flex items-center gap-2 rounded-lg border border-line bg-raised px-2.5 py-2 text-cap">
          <CircleAlert size={15} aria-hidden className="shrink-0 text-warn" />
          <p className="m-0 min-w-0 flex-1 leading-snug">{t('chat.panel.noKeyTip')}</p>
          <Btn tone="plain" className="h-7 shrink-0 px-2.5 text-cap" onClick={() => openSettings('ai')}>{t('chat.panel.fillKey')}</Btn>
        </div>
      ) : null}

      <form className="m-2 mt-0 rounded-xl border border-line bg-raised p-2 focus-within:border-line-strong" onSubmit={(e) => { e.preventDefault(); void send(text, true); }}>
        {!running && !chips.length && isBatchRequest(text) && (
          <Btn type="button" data-testid="local-batch" className="mb-2 w-full text-cap" onClick={() => openStudio('batch', { instruction: text.trim() })}>
            <Clapperboard size={15} aria-hidden />{t('batch.fromPrompt')}
          </Btn>
        )}
        {chips.length ? (
          <div className="mb-1 flex flex-wrap gap-1" aria-label={t('chat.panel.toAttach')} data-testid="chat-refs">
            {chips.map((c) => <RefChip key={c.id} label={refLabel(c)} onDrop={() => updateChips((x) => x.filter((y) => y.id !== c.id))} />)}
          </div>
        ) : null}
        <textarea ref={box} rows={2} value={text} onChange={(e) => updateText(e.target.value)} placeholder={chips.length ? t('chat.panel.placeholderClips') : t('chat.panel.placeholder')}
          aria-label={t('chat.panel.input')} className="block max-h-40 w-full resize-none bg-transparent px-1 text-body text-fg outline-none [field-sizing:content] placeholder:text-faint"
          onKeyDown={(e) => { if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); void send(text, true); } }} />
        <div className="mt-1 flex items-center gap-1">
          <Btn tone="quiet" aria-label={t('chat.panel.setKey')} className="h-7 px-1.5! text-cap!" onClick={() => openSettings('ai')}>
            <Bot size={14} aria-hidden />{t('chat.provider.custom')}
          </Btn>
          {running ? (
            <button type="button" onClick={stop} aria-label={t('chat.panel.stop')} title={t('chat.panel.stop')}
              className="ml-auto grid size-7 place-items-center rounded-full bg-fg text-on-fg"><Square size={11} fill="currentColor" aria-hidden /></button>
          ) : (
            <button type="submit" disabled={syncing || clearingChat || !!listenError || !text.trim()} aria-label={t('chat.panel.send')} title={clearingChat ? t('chat.panel.clearing') : t('chat.panel.sendTip')}
              className="ml-auto grid size-7 place-items-center rounded-full bg-primary text-on-primary disabled:bg-pill disabled:text-faint disabled:opacity-100"><ArrowUp size={15} strokeWidth={2.25} aria-hidden /></button>
          )}
        </div>
      </form>
      </div>

      {confirmClear ? (
        <Dialog title={t('chat.panel.newTitle')} onClose={() => setConfirmClear(false)} className="w-[380px]">
          <p className="m-0 p-4 text-muted">{t('chat.panel.newBody')}</p>
          <div className="flex justify-end gap-2 px-4 pb-4">
            <Btn onClick={() => setConfirmClear(false)}>{t('chat.panel.cancel')}</Btn>
            <Btn tone="primary" disabled={running || syncing || clearingChat} onClick={() => { setConfirmClear(false); void controller.clear(); }}>{t('chat.panel.clear')}</Btn>
          </div>
        </Dialog>
      ) : null}
    </aside>
  );
}
