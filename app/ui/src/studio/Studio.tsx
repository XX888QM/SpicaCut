import React from 'react';
import { ChevronLeft, ChevronRight, Search } from 'lucide-react';
import { call, toError, type ProjectInfo } from '../api';
import { DraftPoster } from '../home/DraftPoster';
import { newDraft, useApp } from '../App';
import { useStore } from '../editor/store';
import { useT } from '../i18n';
import { usDuration, when } from '../lib/format';
import { Btn, Dialog } from '../ui/kit';
import { Batch } from './Batch.tsx';
import { Brand } from './Brand.tsx';
import { Broll } from './Broll.tsx';
import { Highlights } from './Highlights.tsx';
import { Jobs, type JobDetail } from './Jobs.tsx';
import { Platforms } from './Platforms.tsx';
import { Preflight } from './Preflight.tsx';
import { Publish } from './Publish.tsx';
import { studioTools } from './StudioMenu';
import { bindEditor, bindStudioLeave, leaveStudio, STUDIO_JUMP, STUDIO_OPEN, type StudioProps, type StudioRequest, type StudioTool } from './tools';
import { DraftStatus, keepStudioDraft, readStudioDraft, studioDraftKey, type DraftFailure } from './studioDraft';

const panels = { batch: Batch, brand: Brand, broll: Broll, highlights: Highlights, jobs: Jobs,
  platforms: Platforms, preflight: Preflight, publish: Publish };
const needsDraft = (tool: StudioTool) => tool !== 'brand' && tool !== 'jobs' && tool !== 'batch';

export function StudioBridge({ draftId }: { draftId: string }) {
  const store = useStore();
  React.useLayoutEffect(() => bindEditor(draftId, store), [draftId, store]);
  return null;
}

function DraftPicker({ pick, close }: { pick: (info: ProjectInfo) => void; close: () => void }) {
  const t = useT();
  const { go } = useApp();
  const [items, setItems] = React.useState<ProjectInfo[]>();
  const [query, setQuery] = React.useState('');
  const [problem, setProblem] = React.useState('');
  const [attempt, retry] = React.useState(0);
  const [creating, setCreating] = React.useState(false);
  React.useEffect(() => {
    let live = true;
    setProblem('');
    call('project_list', { covers: false }).then(list => { if (live) setItems(list); }, e => { if (live) setProblem(toError(e).message); });
    return () => { live = false; };
  }, [attempt]);

  const shown = items?.filter(p => p.name.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase()));
  const create = async () => {
    setCreating(true);
    try { const hash = await newDraft(); close(); go(hash); }
    catch (e) { setProblem(toError(e).message); setCreating(false); }
  };
  return <div className="flex min-h-0 flex-col gap-3 p-4">
    <p className="text-body font-semibold">{t('studio.choose')}</p>
    <label className="flex h-9 shrink-0 items-center gap-2 rounded-md bg-well px-3 text-muted focus-within:outline-2 focus-within:outline-accent">
      <Search size={15} aria-hidden />
      <input data-autofocus type="search" value={query} onChange={e => setQuery(e.target.value)}
        onKeyDown={e => { if (e.key === 'Enter' && !e.nativeEvent.isComposing && shown?.length === 1) pick(shown[0]!); }}
        className="h-full min-w-0 flex-1 bg-transparent text-fg outline-none placeholder:text-muted"
        aria-label={t('home.drafts.search')} placeholder={t('home.drafts.search')} />
    </label>
    {problem ? <div role="alert" className="flex items-center justify-between gap-3 text-err-text">{problem}
      <Btn onClick={() => retry(n => n + 1)}>{t('common.retry')}</Btn></div>
    : !shown ? <p role="status" className="p-4 text-center text-muted">{t('common.loading')}</p>
    : !shown.length ? <div className="space-y-4 py-9 text-center text-body text-muted">
      <p>{t(items?.length ? 'studio.noMatch' : 'studio.empty')}</p>
      {!items?.length && <Btn tone="primary" disabled={creating} onClick={create}>{t('home.start.begin')}</Btn>}
    </div>
    : <div className="min-h-0 max-h-[54vh] overflow-y-auto">
      {shown.map(p => <button key={p.id} type="button" data-studio-draft={p.id} onClick={() => pick(p)}
        className="flex w-full items-center gap-3 rounded-md p-2 text-left hover:bg-hover focus-visible:bg-pressed">
        <span className="grid h-10 w-16 shrink-0 place-items-center overflow-hidden rounded bg-well text-muted">
          <DraftPoster key={p.modifiedAt} draft={p} size={17} />
        </span>
        <span className="min-w-0 flex-1">
          <span className="block truncate text-body font-medium" title={p.name}>{p.name}</span>
          <span className="mt-1 flex gap-3 text-cap text-muted tabular-nums">
            <span>{when(p.modifiedAt)}</span>
            <span>{p.duration ? usDuration(p.duration) : t('studio.noMedia')}</span>
          </span>
        </span>
        <ChevronRight size={16} className="text-muted" aria-hidden />
      </button>)}
    </div>}
  </div>;
}

function StudioPanel({ tool, ...props }: StudioProps & Pick<JobDetail, 'job' | 'onReport' | 'copyId'> & { tool: StudioTool; inspect: (detail: JobDetail) => void }) {
  const t = useT();
  const Panel = panels[tool];
  const key = studioDraftKey(tool, needsDraft(tool) ? props.copyId ?? props.draftId : undefined);
  const [previous] = React.useState(() => ['batch', 'broll', 'publish'].includes(tool)
    ? readStudioDraft<{ instruction: string }>(key, d => typeof d.instruction === 'string')?.instruction : undefined);
  const [instruction, setInstruction] = React.useState(() =>
    props.instruction && previous !== undefined && previous !== props.instruction ? null : props.instruction || previous);
  const [failed, setFailed] = React.useState(false);
  if (instruction === null) return <div className="flex flex-wrap items-center gap-2 p-5">
    <p className="w-full text-body">{t('studio.conflict')}</p>
    <Btn data-testid="studio-resume" tone="primary" onClick={() => setInstruction(previous)}>{t('studio.resume')}</Btn>
    <Btn data-testid="studio-replace" tone="danger" onClick={() => {
      if (keepStudioDraft(key, null)) setInstruction(props.instruction);
      else setFailed(true);
    }}>{t('studio.replace')}</Btn>
    {failed && <p role="alert" className="text-err-text">{t('studio.removeFailed')}</p>}
  </div>;
  return <Panel {...props} instruction={instruction} />;
}

function ToolDialog({ request, close }: { request: StudioRequest; close: () => void }) {
  const t = useT();
  const [selected, setSelected] = React.useState<ProjectInfo>();
  const [detail, inspect] = React.useState<JobDetail>();
  const [busy, setBusyState] = React.useState(false);
  const [blocked, setBlocked] = React.useState(false);
  const [dirty, setDirtyState] = React.useState(false);
  const [confirmExit, setConfirmExit] = React.useState(false);
  const [failure, setFailure] = React.useState<DraftFailure | null>(null);
  const [discardFailed, setDiscardFailed] = React.useState(false);
  const pendingLeave = React.useRef<(() => void) | null>(null);
  const stateRef = React.useRef({ busy: false, dirty: false, failed: false });
  const report = React.useCallback((next: DraftFailure | null) => {
    stateRef.current.failed = !!next;
    setFailure(next);
  }, []);
  const retry = () => {
    if (failure && !failure.retry()) return false;
    report(null);
    return true;
  };
  const setBusy = React.useCallback((b: boolean) => {
    stateRef.current.busy = b;
    setBusyState(b);
  }, []);
  const setDirty = React.useCallback((d: boolean) => {
    stateRef.current.dirty = d;
    setDirtyState(d);
  }, []);
  const tool = detail?.tool ?? request.tool;
  const draftId = detail?.draftId ?? request.draftId ?? selected?.id;
  const choose = needsDraft(tool) && !draftId;
  const title = detail?.job ? t('jobs.checkVideo') : t(studioTools.find(row => row.id === tool)!.title);
  const back = detail ? () => {
    inspect(undefined);
    requestAnimationFrame(() => detail.trigger.focus());
  } : close;
  React.useEffect(() => bindStudioLeave((proceed) => {
    if (stateRef.current.busy) { setBlocked(true); return false; }
    if (stateRef.current.dirty || stateRef.current.failed) { pendingLeave.current = proceed; setConfirmExit(true); return false; }
    pendingLeave.current = null;
    proceed();
    return true;
  }), []);
  const cancelLeave = () => { pendingLeave.current = null; setConfirmExit(false); setDiscardFailed(false); };
  const leave = (discard: boolean) => {
    if (discard && !discardFailed && !keepStudioDraft(studioDraftKey(tool, needsDraft(tool) ? detail?.copyId ?? draftId : undefined), null)) {
      setDiscardFailed(true);
      return;
    }
    if (!discard && !retry()) return;
    const act = pendingLeave.current ?? close;
    cancelLeave();
    report(null);
    setDirty(false);
    act();
  };
  const dismiss = () => {
    if (confirmExit) cancelLeave();
    else if (busy) setBlocked(true);
    else if (dirty || failure) { pendingLeave.current = back; setConfirmExit(true); }
    else back();
  };
  React.useEffect(() => { if (!busy) setBlocked(false); }, [busy]);
  return (
    <Dialog key={request.draftId ?? selected?.id ?? request.tool} title={title} onClose={dismiss}
      className={choose ? 'w-[min(540px,94vw)]' : 'w-[min(860px,96vw)]'}>
      {blocked && busy && <p role="alert" className="shrink-0 bg-well px-5 py-2 text-body text-fg">
        {t('studio.pending')}
      </p>}
      {(failure || discardFailed) && <div role="alert" data-testid="studio-storage-error" className="flex shrink-0 items-center gap-3 bg-well px-5 py-2 text-err-text">
        {t(failure?.removing || discardFailed ? 'studio.removeFailed' : 'studio.saveFailed')}
        {!confirmExit && <Btn onClick={retry}>{t('common.retry')}</Btn>}
      </div>}
      {confirmExit && <div className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line bg-well px-5 py-3" data-testid="confirm-leave">
        {!failure && !discardFailed && <p className="min-w-48 flex-1 text-body" role="alert">{t(tool === 'batch' ? 'batch.confirmLeave' : 'studio.confirmLeave')}</p>}
        <Btn tone="danger" onClick={() => leave(true)}>{t(discardFailed || failure?.removing ? 'studio.leaveAnyway' : tool === 'batch' ? 'batch.discard' : 'studio.discard')}</Btn>
        <Btn data-testid="keep-later" onClick={() => leave(false)}>{t(failure ? 'studio.retryClose' : 'studio.keepLater')}</Btn>
        <Btn autoFocus onClick={cancelLeave}>{t('batch.continue')}</Btn>
      </div>}
      {choose ? <DraftPicker pick={setSelected} close={close} /> : <>
        {selected && <div className="flex h-10 shrink-0 items-center justify-between gap-4 border-b border-line px-5">
          <span className="truncate font-semibold">{selected.name}</span>
          <Btn tone="quiet" disabled={busy || confirmExit} onClick={() => leaveStudio(() => setSelected(undefined))}>{t('studio.other')}</Btn>
        </div>}
        <DraftStatus.Provider value={report}>
          <div data-studio={request.tool} hidden={!!detail} inert={confirmExit} className="min-h-0 overflow-auto overscroll-contain">
            <StudioPanel tool={request.tool} draftId={request.draftId ?? selected?.id} draftIds={request.draftIds ?? []} store={request.store}
              instruction={request.instruction} close={close} setBusy={setBusy} setDirty={setDirty} inspect={inspect} />
          </div>
          {detail && <>
            <div className="flex shrink-0 items-center gap-3 border-b border-line px-5 py-2">
              <Btn autoFocus data-testid="jobs-back" disabled={busy || confirmExit} onClick={dismiss}><ChevronLeft size={15} aria-hidden />{t('jobs.back')}</Btn>
              <span className="truncate font-semibold" title={detail.name}>{detail.copyId ? t('jobs.copyTarget', { name: detail.name }) : detail.name}</span>
            </div>
            <div data-studio={detail.tool} inert={confirmExit} className="min-h-0 overflow-auto overscroll-contain">
              <StudioPanel tool={detail.tool} draftId={detail.draftId} draftIds={[]} job={detail.job} copyId={detail.copyId} onReport={detail.onReport}
                close={back} setBusy={setBusy} setDirty={setDirty} inspect={inspect} />
            </div>
          </>}
        </DraftStatus.Provider>
      </>}
    </Dialog>
  );
}

export function Studio({ disabled }: { disabled: boolean }) {
  const [request, setRequest] = React.useState<StudioRequest & { sequence: number }>();
  const sequence = React.useRef(0);
  const close = React.useCallback(() => {
    setRequest(undefined);
    dispatchEvent(new Event('yx-projects-changed'));
  }, []);
  React.useEffect(() => {
    if (disabled) return;
    const show = (event: Event) => {
      const args = (event as CustomEvent<StudioRequest>).detail;
      if (!args || !Object.hasOwn(panels, args.tool)) return;
      args.store?.pause();
      setRequest({ ...args, sequence: ++sequence.current });
    };
    addEventListener(STUDIO_OPEN, show);
    addEventListener(STUDIO_JUMP, close);
    return () => { removeEventListener(STUDIO_OPEN, show); removeEventListener(STUDIO_JUMP, close); };
  }, [disabled, close]);
  React.useEffect(() => { if (disabled && request) leaveStudio(close); }, [disabled, request, close]);
  return request ? <ToolDialog key={request.sequence} request={request} close={close} /> : null;
}
