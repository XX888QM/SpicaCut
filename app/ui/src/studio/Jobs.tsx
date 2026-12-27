import React from 'react';
import { CircleAlert, CircleCheck, Clock3, FolderOpen, ListVideo, RefreshCw, RotateCcw, Square } from 'lucide-react';
import { call, on, toError, usingMock, type ExportJob, type ProjectInfo } from '../api';
import { useT } from '../i18n';
import { eta, RESOLUTIONS, usDuration, when, type Resolution } from '../lib/format';
import { PlayBtn } from '../shell/ExportDialogParts';
import { exportDialogOpened } from '../shell/ExportNotice';
import { Btn, Check2, IconBtn } from '../ui/kit';
import { batchOptions, mergeJobs, orderJobs, reviewSummary, type BatchSettings } from './jobsPlan';
import { canReviewVideo, type Result } from './preflight';
import type { StudioProps } from './tools';

const field = 'mt-1 h-8 w-full rounded-md border border-transparent bg-well px-2 text-body text-fg focus-visible:border-accent';

export type JobDetail = {
  tool: 'preflight' | 'publish'; draftId: string; name: string; trigger: HTMLButtonElement;
  job?: ExportJob; copyId?: string; onReport?: (result: Result | null) => void;
};

export function Jobs({ draftIds, setBusy, inspect }: StudioProps & { inspect: (detail: JobDetail) => void }) {
  const t = useT();
  const [ids, setIds] = React.useState(() => [...new Set(draftIds)]);
  const [drafts, setDrafts] = React.useState<ProjectInfo[]>();
  const [settings, setSettings] = React.useState<BatchSettings>({ folder: '', resolution: '1080p', codec: 'h264', quality: 'normal', audio: true });
  const [unavailable, setUnavailable] = React.useState(false);
  const [jobs, setJobs] = React.useState<ExportJob[]>([]);
  const [loading, setLoading] = React.useState(true);
  const [readError, setReadError] = React.useState('');
  const [error, setError] = React.useState('');
  const [busy, setWorking] = React.useState('');
  const [stopping, setStopping] = React.useState('');
  const [progress, setProgress] = React.useState({ n: 0, total: 0 });
  const [showJobs, setShowJobs] = React.useState(false);
  const [limit, setLimit] = React.useState(50);
  const [current, setCurrent] = React.useState('');
  const [reports, setReports] = React.useState(new Map<string, ReturnType<typeof reviewSummary>>());
  const stop = React.useRef(false);
  const pending = React.useRef(false);
  const rejected = React.useRef(new Map<string, { output?: string; from: number; to: number }[]>());
  const patch = (next: Partial<BatchSettings>) => setSettings((prev) => ({ ...prev, ...next }));
  const receive = React.useCallback((j: ExportJob) => setJobs((list) => mergeJobs(list, [j])), []);
  const refresh = React.useCallback(async () => {
    try {
      const all = await call('export_jobs');
      setJobs((list) => mergeJobs(list, all, true));
      setReadError('');
    } catch (e) { setReadError(toError(e).message); }
    finally { setLoading(false); }
  }, []);
  React.useEffect(() => {
    const off = [on('export:progress', receive), on('export:finished', receive), exportDialogOpened('*')];
    void refresh();
    const timer = window.setTimeout(() => void refresh(), 900);
    return () => { off.forEach((f) => f()); window.clearTimeout(timer); };
  }, [receive, refresh]);

  const loadBatch = React.useCallback(async () => {
    setError('');
    try {
      const [projects, app] = await Promise.all([call('project_list', { covers: false }), call('app_info')]);
      setDrafts(projects);
      setUnavailable(!usingMock && app.modules.export !== 'ready');
      setSettings((s) => ({ ...s, folder: s.folder || app.exportsDir }));
    } catch (e) { setError(toError(e).message); }
  }, []);
  React.useEffect(() => { if (draftIds.length) void loadBatch(); }, [draftIds.length, loadBatch]);
  React.useEffect(() => on('project:changed', ({ id }) => {
    setReports((old) => {
      if (!old.has('draft:' + id)) return old;
      const next = new Map(old);
      next.delete('draft:' + id);
      return next;
    });
  }), []);

  const work = async (key: string, action: () => Promise<void>) => {
    if (pending.current) return;
    pending.current = true;
    setWorking(key); setBusy(true); setError('');
    try { await action(); }
    catch (e) { setError(toError(e).message); }
    finally { pending.current = false; setWorking(''); setBusy(false); }
  };
  const byId = React.useMemo(() => new Map(drafts?.map((p) => [p.id, p])), [drafts]);
  const selected = ids.map((id) => byId.get(id)).filter((d): d is ProjectInfo => !!d);
  const missing = drafts ? ids.filter((id) => !byId.has(id)) : [];
  const submit = (items = selected) => work('batch', async () => {
    if (!settings.folder || !items.length || unavailable) return;
    const queued = new Set<string>();
    const errors: string[] = [];
    stop.current = false;
    setProgress({ n: 0, total: items.length });
    for (const [i, draft] of items.entries()) {
      if (stop.current) { errors.push(t('jobs.skipped', { n: items.length - i })); break; }
      const options = batchOptions(draft, settings);
      const from = Date.now();
      try {
        const j = await call('export_start', { id: draft.id, options });
        queued.add(draft.id);
        rejected.current.delete(draft.id);
        setJobs((list) => mergeJobs(list, [j], true));
      } catch (e) {
        const attempts = rejected.current.get(draft.id) ?? [];
        attempts.push({ output: options.output, from, to: Date.now() });
        rejected.current.set(draft.id, attempts);
        errors.push(draft.name + ' · ' + toError(e).message);
      }
      setProgress({ n: i + 1, total: items.length });
    }
    setIds(previous => previous.filter(id => !queued.has(id)));
    setError(errors.join('\n'));
    void refresh();
  });

  const retry = (j: ExportJob) => work(j.job, async () => {
    let next: ExportJob;
    try { next = await call('export_retry', { job: j.job }); }
    catch (e) {
      if (toError(e).code !== 'choose_folder') throw e;
      const folder = await call('dialog_pick_folder');
      if (!folder) return;
      next = await call('export_retry', { job: j.job, folder });
    }
    setJobs((list) => mergeJobs(list, [{ ...j, retryable: false }, next], true));
    const created = j.createdAt;
    if (j.kind === 'video' && created !== undefined && rejected.current.get(j.id)?.some(failed =>
      j.output === failed.output && created >= failed.from && created <= failed.to)) {
      rejected.current.delete(j.id);
      setIds(previous => previous.filter(id => id !== j.id));
    }
    void refresh();
  });
  const cancel = (job: string) => work(job, async () => {
    setStopping(job);
    try { await call('export_cancel', { job }); }
    catch (e) { setStopping(''); throw e; }
    void refresh();
  });
  const ordered = orderJobs(jobs);
  const active = jobs.filter((j) => j.state === 'running').length;
  const done = jobs.filter((j) => j.state === 'done').length;
  const problem = error && <p role="alert" className="m-0 whitespace-pre-wrap break-words text-err-text">{error}</p>;
  function actions(id: string, name: string, job?: ExportJob) {
    const video = job && canReviewVideo(job) ? job : undefined;
    const key = video ? 'video:' + video.job : 'draft:' + id;
    const summary = reports.get(key);
    const check = t(video ? 'jobs.checkVideo' : 'jobs.checkDraft');
    const onReport = (result: Result | null) => setReports((old) => {
      const next = new Map(old);
      if (result) next.set(key, reviewSummary(result));
      else next.delete(key);
      return next;
    });
    const open = (tool: JobDetail['tool'], trigger: HTMLButtonElement) => {
      setCurrent(job ? 'job:' + job.job : 'draft:' + id);
      const detail = { tool, draftId: id, trigger, name };
      if (tool === 'publish') {
        inspect({ ...detail, copyId: job ? JSON.stringify([job.id, job.job, job.createdAt]) : undefined });
      } else if (video) {
        void work(video.job, async () => {
          try { await call('preflight_verify', { id, job: video.job }); }
          catch (e) { onReport(null); throw e; }
          inspect({ ...detail, job: video, onReport });
        });
      } else inspect({ ...detail, onReport });
    };
    return <div className="flex flex-wrap items-center gap-1.5">
      {summary && <span className={summary.count ? 'text-cap text-warn' : 'text-cap text-muted'}>
        {t(summary.manual ? 'jobs.manual' : summary.count ? 'jobs.findings' : 'jobs.checked', { n: summary.count })}
      </span>}
      <Btn data-job-check={id} disabled={!!busy} aria-label={check + ' · ' + name} onClick={(e) => open('preflight', e.currentTarget)}>{check}</Btn>
      <Btn data-job-publish={id} disabled={!!busy} aria-label={t('studio.publish') + ' · ' + name} onClick={(e) => open('publish', e.currentTarget)}>{t('studio.publish')}</Btn>
    </div>;
  }

  if (ids.length && !showJobs) return (
    <div data-testid="jobs-batch" className="flex flex-col gap-4 p-5">
      <div>
        <h3 className="m-0 text-sub font-semibold">{t('jobs.batch', { n: selected.length })}</h3>
        <p className="m-0 mt-1 text-cap text-muted">{t('jobs.batchHint')}</p>
      </div>
      {!drafts ? (error ? <Btn onClick={() => void loadBatch()}>{t('common.retry')}</Btn> : <span role="status">{t('common.loading')}</span>) : <>
        <ul className="m-0 max-h-[32vh] list-none divide-y divide-line overflow-auto rounded-md bg-well p-0">
          {selected.map((d) => <li key={d.id} aria-current={current === 'draft:' + d.id || undefined} className="flex flex-wrap items-center gap-2 px-3 py-2 aria-[current=true]:bg-selected">
            <div className="min-w-0 flex-[1_1_12rem]">
              <div className="truncate font-semibold" title={d.name}>{d.name}</div>
              <span className="text-cap tabular-nums text-muted">{d.width && d.height ? d.width + '×' + d.height + ' · ' : ''}{usDuration(d.duration)}</span>
            </div>
            {actions(d.id, d.name)}
            <Btn data-queue-one={d.id} disabled={!!busy || unavailable || !settings.folder} aria-label={t('jobs.addOne') + ' · ' + d.name}
              onClick={() => void submit([d])}>{t('jobs.addOne')}</Btn>
          </li>)}
        </ul>
        {missing.map((id) => <span key={id} role="alert" className="break-all text-warn">{t('jobs.missing', { id })}</span>)}
        {!!missing.length && <Btn disabled={!!busy} onClick={() => void work('reload', loadBatch)}>{t('common.retry')}</Btn>}
        <fieldset disabled={!!busy} className="m-0 grid min-w-0 grid-cols-2 gap-3 border-0 p-0 md:grid-cols-4">
          <label className="min-w-0 text-cap text-muted">{t('shell.export.fieldRes')}
            <select value={settings.resolution} className={field} onChange={(e) => patch({ resolution: e.target.value as Resolution | '' })}>
              <option value="">{t('shell.export.follow')}</option>
              {Object.keys(RESOLUTIONS).map((r) => <option key={r} value={r}>{r.toUpperCase()}</option>)}
            </select>
          </label>
          <label className="min-w-0 text-cap text-muted">{t('shell.export.fieldFps')}
            <select value={settings.fps ?? ''} className={field} onChange={(e) => patch({ fps: Number(e.target.value) || undefined })}>
              <option value="">{t('shell.export.follow')}</option>
              {[24, 25, 30, 50, 60].map((r) => <option key={r} value={r}>{t('shell.export.fps', { n: r })}</option>)}
            </select>
          </label>
          <label className="min-w-0 text-cap text-muted">{t('shell.export.fieldCodec')}
            <select value={settings.codec} className={field} onChange={(e) => patch({ codec: e.target.value as BatchSettings['codec'] })}>
              <option value="h264">H.264</option><option value="hevc">HEVC</option>
            </select>
          </label>
          <label className="min-w-0 text-cap text-muted">{t('shell.export.fieldBitrate')}
            <select value={settings.quality} className={field} onChange={(e) => patch({ quality: e.target.value as BatchSettings['quality'] })}>
              <option value="normal">{t('shell.export.q.normal')}</option><option value="high">{t('shell.export.q.high')}</option><option value="master">{t('shell.export.q.master')}</option>
            </select>
          </label>
          <div className="col-span-full flex min-w-0 items-center gap-3">
            <span className="shrink-0 text-muted">{t('shell.export.fieldDest')}</span>
            <span className="min-w-0 flex-1 truncate" title={settings.folder}>{settings.folder || t('jobs.pickFolder')}</span>
            <Btn data-testid="jobs-folder" onClick={() => void work('folder', async () => { const folder = await call('dialog_pick_folder'); if (folder) patch({ folder }); })}><FolderOpen size={15} aria-hidden />{t('home.pack.pickFolder')}</Btn>
          </div>
        </fieldset>
        {unavailable && <span role="alert" className="text-err-text">{t('jobs.unavailable')}</span>}
        {usingMock && <span className="text-cap text-muted">{t('jobs.mock')}</span>}
        <div className="flex flex-wrap items-center justify-between gap-2 border-t border-line pt-3">
          <div inert={!!busy}><Check2 on={settings.audio} onChange={(audio) => patch({ audio })}>{t('shell.export.sound')}</Check2></div>
          {!!progress.total && !busy && <Btn onClick={() => setShowJobs(true)}>{t('jobs.center')}</Btn>}
          {busy === 'batch' ? <div className="flex items-center gap-3"><span role="status">{t('jobs.submitting', progress)}</span><Btn onClick={() => { stop.current = true; }}>{t('jobs.skip')}</Btn></div>
            : <Btn data-testid="jobs-submit" tone="primary" disabled={!!busy || unavailable || !selected.length || !settings.folder} onClick={() => void submit()}>{t('jobs.confirm', { n: selected.length })}</Btn>}
        </div>
      </>}
      {problem}
    </div>
  );

  return (
    <div className="flex flex-col gap-3 p-5" data-testid="jobs-center">
      <div className="flex items-center justify-between gap-2">
        <h3 className="m-0 text-body font-semibold tabular-nums">{t('jobs.summary', { active, done, other: jobs.length - active - done })}</h3>
        {!!ids.length && <Btn disabled={!!busy} onClick={() => setShowJobs(false)}>{t('jobs.unqueued', { n: ids.length })}</Btn>}
        <IconBtn icon={RefreshCw} label={t('jobs.refresh')} disabled={loading} onClick={() => void refresh()} />
      </div>
      {problem}
      {readError && <p role="alert" className="m-0 text-err-text">{readError}</p>}
      {loading ? <span role="status">{t('common.loading')}</span> : !ordered.length && !readError ? (
        <div className="flex flex-col items-center gap-2 py-10 text-center">
          <ListVideo size={28} aria-hidden className="text-muted" />
          <strong>{t('jobs.empty')}</strong><span className="text-cap text-muted">{t('jobs.emptyHint')}</span>
        </div>
      ) : null}
      {jobs.some((j) => j.retryable) && <p className="m-0 text-cap text-muted">{t('jobs.retryHint')}</p>}
      <ul className="m-0 list-none divide-y divide-line p-0">
        {ordered.slice(0, limit).map((j, i) => {
          const running = j.state === 'running';
          const label = j.output.split(/[\\/]/).pop() || j.id;
          const pct = Math.round(j.progress * 100);
          const state = j.interrupted ? 'interrupted' : j.queued ? 'queued' : j.state;
          const status = j.interrupted ? t('jobs.interrupt') : j.queued ? t('jobs.waiting', { n: i + (ordered[0]?.queued ? 1 : 0) }) : running ? t('shell.export.runningPct', { pct }) : j.state === 'done' ? t('shell.export.done') : j.state === 'failed' ? t('shell.export.failed') : t('shell.export.cancelled');
          const reveal = (path: string) => void work(j.job, () => call('app_reveal', { path }));
          return (
            <li key={j.job} data-job={j.job} data-state={state} aria-current={current === 'job:' + j.job || undefined} className="flex flex-wrap items-start gap-3 px-2 py-3 aria-[current=true]:bg-selected">
              {running ? <Clock3 aria-hidden size={17} className="mt-1 shrink-0 text-muted" /> : j.state === 'done' ? <CircleCheck aria-hidden size={17} className="mt-1 shrink-0 text-ok" /> : <CircleAlert aria-hidden size={17} className={j.state === 'failed' ? 'mt-1 shrink-0 text-warn' : 'mt-1 shrink-0 text-muted'} />}
              <div className="flex min-w-0 flex-[1_1_14rem] flex-col gap-1.5">
                <span className="truncate font-semibold" title={j.output}>{label}</span>
                <div className="flex flex-wrap gap-x-3 gap-y-1 text-cap tabular-nums text-muted">
                  <span>{status}</span>
                  {running && !j.queued && <span>{j.etaSec == null ? t('jobs.calculating') : t('jobs.eta', { eta: eta(j.etaSec) })}</span>}
                  {j.createdAt && <span>{when(j.createdAt)}</span>}
                </div>
                {running && !j.queued && <div className="yx-blade" data-part="" style={{ '--yx-part': j.progress, height: 4 } as React.CSSProperties} role="progressbar" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={pct} />}
                {j.error && !j.interrupted && <span className="break-all text-cap text-err-text">{j.error}</span>}
                {j.persistenceError && <span role="alert" className="break-all text-cap text-warn">{t('jobs.storage', { reason: j.persistenceError })}</span>}
                {j.id && actions(j.id, label, j)}
                {j.warnings?.map((s, n) => <span key={n} className="break-all text-cap text-warn">{s}</span>)}
                {j.state === 'done' && j.files?.map((path) => <Btn key={path} disabled={!!busy} className="max-w-full self-start" onClick={() => reveal(path)}><FolderOpen size={14} aria-hidden /><span className="truncate">{path.split('/').pop()}</span></Btn>)}
              </div>
              <div className="flex shrink-0 flex-wrap justify-end gap-1.5">
                {running && <Btn data-testid="jobs-stop" disabled={!!busy || stopping === j.job} aria-label={t('shell.export.stopOne', { name: label })} onClick={() => void cancel(j.job)}><Square size={12} aria-hidden />{t(stopping === j.job ? 'shell.export.stopping' : 'shell.export.cancelJob')}</Btn>}
                {j.retryable && !running && <Btn data-testid="jobs-retry" disabled={!!busy} onClick={() => void retry(j)}><RotateCcw size={14} aria-hidden />{j.interrupted ? t('jobs.resume') : t('jobs.retry')}</Btn>}
                {j.state === 'done' && !j.restored && <PlayBtn path={j.output} job={j.job} onError={() => setReports((old) => {
                  const next = new Map(old);
                  next.delete('video:' + j.job);
                  return next;
                })} />}
                {j.state === 'done' && <IconBtn data-testid="jobs-reveal" disabled={!!busy} icon={FolderOpen} label={t('shell.export.revealOne', { name: label })} onClick={() => reveal(j.output)} />}
              </div>
            </li>
          );
        })}
      </ul>
      {ordered.length > limit && <Btn onClick={() => setLimit(limit + 50)}>{t('jobs.more')}</Btn>}
      {!loading && <p className="m-0 text-cap text-muted">{t('jobs.historyLimit')}</p>}
    </div>
  );
}
