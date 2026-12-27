import React from 'react';
import { Check, FilePlus2, History, House, Loader2, Redo2, Search, Settings, SlidersHorizontal, Sparkles, Undo2, Upload } from 'lucide-react';
import { call, on, toError, usingMock, type RunningJob } from '../api';
import { useApp } from '../App';
import { Properties, useEd, useStore } from '../editor';
import { hint } from '../editor/timeline/keymap';
import { useKeymap } from '../editor/timeline/keys';
import { useT } from '../i18n';
import { StudioMenu } from '../studio/StudioMenu';
import { Btn, Dialog, IconBtn } from '../ui/kit';
import { HistoryPanel } from './HistoryPanel';
import { DraftTabs } from './DraftTabs';

export function TopBar({ id, name, temporary, onRename, chatOpen, onChat, onExport, workspace }: { workspace: React.ReactNode; id: string; name: string; temporary?: boolean; onRename: (n: string) => void; chatOpen: boolean; onChat: () => void; onExport: () => void }) {
  const t = useT();
  const { openSettings, toast } = useApp();
  const store = useStore();
  const unsaved = useEd(s => s.unsaved);
  const [saving, setSaving] = React.useState(false);
  const retry = async () => {
    const before = store.state.project;
    setSaving(true);
    try {
      await call('project_retry_save', { id });
      if (before === store.state.project) store.set({ unsaved: false });
    }
    catch (e) { toast(toError(e).message, true); }
    finally { setSaving(false); }
  };
  const project = useEd((s) => s.project);
  useKeymap();
  const shortcut = (action: 'undo' | 'redo') => {
    const label = t(`shell.top.${action}`);
    const key = hint('undo-redo', action === 'undo' ? 0 : 1);
    return key ? t('shell.top.shortcut', { label, key }) : label;
  };
  const [editing, setEditing] = React.useState(false);
  const [history, setHistory] = React.useState(false);
  const [settings, setSettings] = React.useState(false);
  const closeSettings = () => {
    if (document.activeElement instanceof HTMLInputElement) document.activeElement.blur();
    setSettings(false);
  };
  return (
    <>
    <header data-tauri-drag-region="" onKeyDown={(e) => { if (e.key === ' ') e.stopPropagation(); }}
      className="yx-topbar flex h-[var(--topbar)] shrink-0 items-center gap-1 pr-2.5 pl-[80px]">
      <IconBtn icon={House} label={t('shell.top.home')} onClick={() => { location.hash = '#/home'; }} />
      <IconBtn icon={Search} label={t('shell.search.title')} onClick={() => dispatchEvent(new Event('yx-open-search'))} />
      <span className="mx-1.5 h-4 w-px shrink-0 bg-line-strong" aria-hidden />

      <div data-tauri-drag-region="" className="flex h-full min-w-16 flex-1 items-center gap-1 pr-3 min-[1100px]:pr-12">
        {editing ? (
          <input autoFocus defaultValue={name} aria-label={t('shell.top.nameLabel')} maxLength={60}
            onBlur={(e) => { setEditing(false); const v = e.target.value.trim(); if (v && v !== name) onRename(v); }}
            onKeyDown={(e) => { if (e.nativeEvent.isComposing) return; if (e.key === 'Enter') e.currentTarget.blur(); if (e.key === 'Escape') { e.currentTarget.value = name; e.currentTarget.blur(); } }}
            className="h-7 w-64 min-w-0 rounded-md bg-well px-2 text-body font-semibold text-fg outline-1 outline-accent" />
        ) : (
          <button type="button" onClick={() => setEditing(true)} title={name + ' · ' + t('shell.top.renameHint')}
            className="h-7 min-w-0 max-w-[32vw] truncate rounded-md px-2 text-body font-semibold hover:bg-hover">{name || '\u3000'}</button>
        )}
        {unsaved ? <button type="button" disabled={saving} onClick={retry} className="h-7 shrink-0 rounded-md px-2 text-cap text-err-text hover:bg-hover">
          {t('studio.retrySave')}
        </button> : project && <span className="yx-save flex min-w-0 items-center gap-1 text-cap text-muted" data-temporary={!!temporary} role="status"
          aria-label={t(temporary ? 'studio.newNote' : 'shell.top.saved')} title={t(temporary ? 'studio.newNote' : 'shell.top.saved')}>
          {temporary ? <FilePlus2 size={14} className="shrink-0" aria-hidden /> : <Check size={14} aria-hidden />}
          <span className="truncate">{t(temporary ? 'studio.newNote' : 'shell.top.saved')}</span>
        </span>}
        <OtherJob id={id} />
      </div>

      <div className="flex shrink-0 items-center gap-0.5">
        <IconBtn icon={Undo2} label={shortcut('undo')} disabled={!store.canUndo} onClick={() => void store.undo()} />
        <IconBtn icon={Redo2} label={shortcut('redo')} disabled={!store.canRedo} onClick={() => void store.redo()} />
        {usingMock ? null : <IconBtn icon={History} label={t('shell.top.history')} active={history} onClick={() => setHistory(true)} />}
        <span className="mx-1.5 h-4 w-px bg-line-strong" aria-hidden />
        {workspace}
        <IconBtn icon={Sparkles} label={chatOpen ? t('shell.top.chatHide') : t('shell.top.chatShow')} active={chatOpen} onClick={onChat} />
        <IconBtn icon={Settings} label={t('shell.top.settings')} onClick={() => openSettings()} />
        <span className="mx-1.5 h-4 w-px bg-line-strong" aria-hidden />
        <button type="button" data-testid="project-settings" aria-haspopup="dialog" disabled={!project} onClick={() => setSettings(true)}
          className="flex h-8 shrink-0 items-center gap-1.5 rounded-md px-2.5 text-body whitespace-nowrap text-fg enabled:hover:bg-hover disabled:opacity-50">
          <SlidersHorizontal size={16} strokeWidth={1.75} aria-hidden />{t('shell.top.projectSettings')}
        </button>
        <StudioMenu draftId={id} store={store} />
        <button type="button" onClick={onExport} className="ml-1.5 flex h-8 items-center gap-1.5 rounded-md bg-primary px-3.5 text-body font-semibold text-on-primary hover:bg-primary-hover">
          <Upload size={14} strokeWidth={2} aria-hidden />{t('shell.top.export')}
        </button>
      </div>
      {history ? <HistoryPanel id={id} onClose={() => setHistory(false)} /> : null}
    </header>
    <DraftTabs id={id} name={name} />
    {settings && <Dialog title={t('shell.top.projectSettings')} onClose={closeSettings} className="w-[440px]">
      <Properties projectSettings />
      <div className="flex shrink-0 items-center justify-between gap-3 border-t border-line px-4 py-2.5">
        {unsaved ? <Btn tone="quiet" disabled={saving} onClick={retry} className="text-err-text">{t('studio.retrySave')}</Btn>
          : <span className="text-cap text-muted">{t('shell.top.projectAutoSave')}</span>}
        <Btn onClick={closeSettings}>{t('common.close')}</Btn>
      </div>
    </Dialog>}
    </>
  );
}

function OtherJob({ id }: { id: string }) {
  const t = useT();
  const { toast } = useApp();
  const mine = useEd((s) => s.running);
  const [job, setJob] = React.useState<RunningJob | null>(null);
  const [pct, setPct] = React.useState<number | null>(null);
  const [stopping, setStopping] = React.useState(false);
  React.useEffect(() => {
    if (usingMock) return;
    let live = true;
    const ask = () => call('feature_running', { id }).then((j) => {
      if (!live) return;
      const on2 = j && j.secs >= 2 ? j : null;
      setJob(on2);
      if (!on2) { setPct(null); setStopping(false); }
    }, () => {});
    void ask();
    const timer = setInterval(() => void ask(), 1000);
    const off = on('feature:progress', (p) => { if (p.id === id) setPct(p.total > 0 ? Math.round((p.done / p.total) * 100) : null); });
    return () => { live = false; clearInterval(timer); off(); };
  }, [id]);
  if (!job || mine) return null;
  return (
    <span role="status" data-testid="other-job" className="ml-1 flex h-7 min-w-24 items-center gap-1.5 rounded-md bg-[color-mix(in_srgb,var(--warn)_16%,transparent)] pr-1 pl-2 text-cap text-warn">
      <Loader2 size={13} aria-hidden className="motion-safe:animate-spin" />
      <span className="max-w-[20vw] truncate" title={job.title}>{t(job.by === 'mcp' ? 'shell.top.busyAi' : 'shell.top.busy', { title: job.title })}{pct !== null ? ` ${pct}%` : ''}</span>
      <button type="button" disabled={stopping} onClick={() => { setStopping(true); void call('feature_cancel', { id }).catch((e: { message: string }) => { setStopping(false); toast(e.message, true); }); }}
        className="h-6 shrink-0 rounded px-1.5 font-semibold text-fg hover:bg-hover disabled:opacity-60">{stopping ? t('shell.top.stopping') : t('shell.top.stop')}</button>
    </span>
  );
}
