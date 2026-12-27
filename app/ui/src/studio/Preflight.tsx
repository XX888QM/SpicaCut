import { useEffect, useMemo, useRef, useState } from 'react';
import { Captions, ChevronDown, Film, RefreshCw, ScanFace, ScanSearch } from 'lucide-react';
import { call, fileSrc, on, toError, usingMock, type ExportJob } from '../api';
import { timecode } from '../editor/geom';
import { useT, type Key } from '../i18n';
import { readGlossary } from '../talk/glossary';
import { Btn, Check2 } from '../ui/kit';
import { canReviewVideo, glossaryIssues, groupIssues, timelineLength, type Finding, type Kind, type Result } from './preflight';
import { jumpTo, type StudioProps } from './tools';

const overview = [[Film, 'picture'], [Captions, 'words'], [ScanFace, 'personal']] as const;
const groups = ['media', 'text', 'privacy', 'copy', 'manual'] as const;
const globalKinds: Kind[] = ['unavailable', 'noPicture', 'renderWarning', 'glossaryFailed', 'typoAiFailed',
  'noCaptions', 'textUnknown', 'captionCompare', 'sidecarFailed', 'verifyQuote', 'visionSkipped'];

export function Preflight({ draftId, setBusy, job, onReport }: StudioProps & { job?: ExportJob; onReport?: (result: Result | null) => void }) {
  const t = useT();
  const player = useRef<HTMLVideoElement>(null);
  const resuming = useRef<HTMLVideoElement | null>(null);
  const notify = useRef(onReport);
  notify.current = onReport;
  const active = useRef<string | null>(null);
  const stopped = useRef(false);
  const changed = useRef(false);
  const [working, setWorking] = useState(false);
  const [stopping, setStopping] = useState(false);
  const [checkingText, setCheckingText] = useState(false);
  const [percent, setPercent] = useState(0);
  const [aiTypos, setAiTypos] = useState(false);
  const [result, setResult] = useState<Result | null>(null);
  const [message, setMessage] = useState<Key | null>(null);
  const [skipped, setSkipped] = useState(0);
  const [previewFailed, setPreviewFailed] = useState(false);
  const grouped = useMemo(() => groupIssues(result?.issues ?? []), [result]);
  const jobId = job?.job;
  const enabled = !!draftId && (!job || (job.id === draftId && canReviewVideo(job)));

  function report(next: Result | null) {
    setResult(next);
    notify.current?.(next);
  }

  useEffect(() => {
    setResult(null); setMessage(null); setWorking(false); setStopping(false); setCheckingText(false); setAiTypos(false); setSkipped(0);
    const unlisten = on('preflight:progress', (e) => {
      if (active.current === e.run) setPercent(Math.round(e.progress * 100));
    });
    const changes = on('project:changed', (e) => {
      if (jobId || e.id !== draftId) return;
      report(null);
      if (active.current && !changed.current && !stopped.current) {
        changed.current = true;
        void call('preflight_cancel', { run: active.current }).catch(() => {});
      }
    });
    return () => {
      unlisten(); changes();
      if (active.current) {
        void call('preflight_cancel', { run: active.current }).catch(() => {});
        active.current = null;
        setBusy(false);
      }
    };
  }, [draftId, jobId, setBusy]);

  async function verifyPreview(video: HTMLVideoElement) {
    if (!job || player.current !== video) return false;
    try {
      await call('preflight_verify', { id: job.id, job: job.job });
      return player.current === video && !active.current;
    } catch {
      if (player.current === video && !active.current) {
        video.pause();
        report(null);
        setMessage('preflight.outputStale');
      }
      return false;
    }
  }

  useEffect(() => {
    if (!jobId || !result) return;
    const recheck = () => { if (player.current) void verifyPreview(player.current); };
    window.addEventListener('focus', recheck);
    return () => window.removeEventListener('focus', recheck);
  }, [jobId, result]);

  async function play(video: HTMLVideoElement) {
    if (resuming.current === video) { resuming.current = null; return; }
    video.pause();
    if (!await verifyPreview(video)) return;
    resuming.current = video;
    try { await video.play(); }
    catch { if (resuming.current === video) resuming.current = null; }
  }

  async function scan() {
    if (!draftId || !enabled || active.current) return;
    const run = crypto.randomUUID();
    active.current = run;
    stopped.current = false;
    changed.current = false;
    const current = () => active.current === run && !stopped.current && !changed.current;
    setBusy(true); setWorking(true); setStopping(false); setPercent(0); setMessage(null); report(null); setSkipped(0); setPreviewFailed(false);
    try {
      if (job) {
        const output = await call('preflight_output', { id: draftId, job: job.job, run });
        if (current() && !usingMock) await call('preflight_verify', { id: draftId, job: job.job });
        if (current()) report(output);
        return;
      }
      const { project, revision } = await call('project_snapshot', { id: draftId });
      if (!current()) return;
      if (timelineLength(project) <= 0) { setMessage('preflight.empty'); return; }
      let words: Finding[];
      try { words = glossaryIssues(project, readGlossary()); }
      catch { words = [{ kind: 'glossaryFailed', at: 0 }]; }
      const draft = await call('preflight_scan', { id: draftId, run });
      if (!current()) return;
      if (aiTypos) {
        const latest = await call('project_snapshot', { id: draftId });
        if (!current()) return;
        if (latest.revision !== revision) { setMessage('preflight.changed'); return; }
        setCheckingText(true);
        const typos = await askTypos(draftId, run, revision);
        if (!current()) return;
        words.push(...typos.findings);
        setSkipped(typos.skipped);
      }
      const latest = await call('project_snapshot', { id: draftId });
      if (!current()) return;
      if (latest.revision !== revision) { setMessage('preflight.changed'); return; }
      const { num, den } = project.stage.fps;
      setMessage(null);
      report({ ...draft, issues: [...draft.issues, ...words], fps: num / den, aspect: project.stage.width / project.stage.height });
    } catch (error) {
      const code = toError(error).code;
      if (current()) setMessage(code === 'busy' ? 'preflight.busy' : code === 'stale'
        ? job ? 'preflight.outputStale' : 'preflight.changed' : job ? 'preflight.outputFailed' : 'preflight.failed');
    } finally {
      if (active.current === run) {
        if (stopped.current) setMessage('preflight.cancelled');
        else if (changed.current) setMessage('preflight.changed');
        active.current = null;
        setBusy(false); setWorking(false); setStopping(false); setCheckingText(false);
      }
    }
  }

  async function jump(at: number, kind: Kind) {
    if (!job) return jumpTo(draftId!, at, kind === 'captionTail' ? 'caption' : undefined);
    const video = player.current;
    if (!video || !await verifyPreview(video)) return;
    video.pause();
    video.currentTime = at / 1_000_000;
    video.scrollIntoView({ block: 'nearest' });
    video.focus();
  }

  async function cancel() {
    const run = active.current;
    if (!run || stopped.current) return;
    stopped.current = true;
    setStopping(true);
    try { await call('preflight_cancel', { run }); }
    catch {
      if (active.current !== run) return;
      stopped.current = false;
      setStopping(false); setMessage('preflight.cancelFailed');
    }
  }

  const count = (...kinds: Kind[]) => grouped.reduce((n, row) => n + (!kinds.length || kinds.includes(row.kind) ? row.list.length : 0), 0);
  const total = count();
  return (
    <div className="space-y-4 p-5 text-body text-fg">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div role="status" className="min-w-48 flex-1 leading-relaxed">
          {working ? t(stopping ? 'preflight.stopping' : checkingText ? 'preflight.checkingText' : 'preflight.working', { percent })
            : result ? t(total ? 'preflight.report' : 'preflight.none', { n: total }) : t(job ? 'preflight.outputPrepare' : 'preflight.prepare')}
        </div>
        {working
          ? <Btn data-preflight="cancel" disabled={stopping} onClick={cancel}>{t('common.cancel')}</Btn>
          : <Btn data-preflight="scan" tone="primary" disabled={!enabled} onClick={scan}>
              {result ? <RefreshCw size={15} /> : <ScanSearch size={16} />}
              {t(result ? 'preflight.rescan' : 'preflight.scan')}
            </Btn>}
      </div>
      {job ? <p className="break-all text-cap text-muted">{job.output.split(/[\\/]/).pop()}</p>
        : <Check2 on={aiTypos} disabled={working} onChange={setAiTypos}>{t('preflight.ai')}</Check2>}
      {working && <progress aria-label={t('preflight.scan')} className="block h-1.5 w-full accent-accent" value={percent} max={100} />}
      {message && <p role="alert" className={message === 'preflight.cancelled' ? 'text-muted' : 'text-err-text'}>{t(message)}</p>}
      {result ? (
        <div data-preflight="result" className="space-y-3">
          <p className="text-cap leading-relaxed text-muted">{t(job ? 'preflight.outputCoverage' : 'preflight.coverage', { frames: result.samples, vision: result.visionSamples ?? 0 })}</p>
          {job && !usingMock && enabled && (previewFailed
            ? <p role="alert" className="text-cap text-warn">{t('preflight.noPreview')}</p>
            : <video ref={player} src={fileSrc(job.output)} preload="metadata" aria-label={t('preflight.outputPlayer')} playsInline controls
                className="h-48 w-full rounded-md bg-well object-contain"
                onPlay={e => void play(e.currentTarget)} onSeeking={e => void verifyPreview(e.currentTarget)}
                onError={async e => { if (await verifyPreview(e.currentTarget)) setPreviewFailed(true); }} />)}
          {skipped > 0 && <p role="status" data-testid="preflight-typo-skipped" className="text-cap leading-relaxed text-warn">{t('studio.typoSkipped', { n: skipped })}</p>}
          {groups.map((group) => {
            const rows = grouped.filter((item) => item.group === group);
            if (!rows.length && group !== 'copy') return null;
            return <section key={group} className="border-t border-line pt-3">
              <h3 className="mb-1.5 font-semibold">{t(`preflight.${group}`)}</h3>
              {group === 'copy' && <p className="pb-1 text-cap leading-relaxed text-muted">{t(job ? 'preflight.outputCopyHint' : 'preflight.copyHint', {
                titles: count('title'), prices: count('price'), contacts: count('contact', 'phone'),
              })}</p>}
              {rows.map(({ kind, list }) => <FindingRow key={kind} kind={kind} list={list} fps={result.fps} aspect={result.aspect}
                jump={job && (previewFailed || usingMock) ? undefined : (at) => jump(at, kind)} />)}
            </section>;
          })}
        </div>
      ) : <div className="divide-y divide-line">
        {overview.map(([Icon, key]) => <div key={key} className="flex items-start gap-3 py-3">
          <Icon size={18} className="mt-0.5 shrink-0 text-muted" aria-hidden />
          <div><h3 className="font-medium">{t(`preflight.${key}`)}</h3>
            <p className="mt-1 text-cap leading-relaxed text-muted">{t(job ? `preflight.output.${key}` : `preflight.${key}Hint`)}</p>
          </div>
        </div>)}
      </div>}
    </div>
  );
}

async function askTypos(id: string, run: string, revision: number): Promise<{ findings: Finding[]; skipped: number }> {
  try {
    const notes = new Map<number, string[]>();
    const { errors, skipped } = await call('ai_find_typos', { id, run, revision });
    for (const { at, wrong, right } of errors) notes.set(at, [...notes.get(at) ?? [], `${wrong}→${right}`]);
    return { findings: [...notes].map(([at, list]) => ({ kind: 'typoAi', at, note: list.join(', ') })), skipped };
  } catch (error) {
    if (toError(error).code === 'stale') throw error;
    return { findings: [{ kind: 'typoAiFailed', at: 0 }], skipped: 0 };
  }
}

function FindingRow({ kind, list, fps, aspect, jump }: { kind: Kind; list: Finding[]; fps: number; aspect: number; jump?: (at: number) => void }) {
  const t = useT();
  const [limit, setLimit] = useState(5);
  return <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 py-1.5">
    <span className="min-w-44 flex-1 leading-relaxed">{t(`preflight.kind.${kind}`)}</span>
    {!globalKinds.includes(kind) && <div className="flex max-w-full flex-wrap items-center gap-1">
      {list.slice(0, limit).map(({ at, end, boxes, note }) => {
        const time = timecode(at, fps) + (end ? ' – ' + timecode(end, fps) : '');
        const label = t(boxes?.length ? 'preflight.position' : 'preflight.jump', { time }) + (note ? ` · ${note}` : '');
        return <button type="button" key={at} data-preflight-kind={kind} disabled={!jump} onClick={() => jump?.(at)}
          title={jump ? label : time} aria-label={jump ? label : time}
          className="inline-flex min-h-7 max-w-full items-center gap-1.5 rounded-md bg-field px-2 text-cap font-medium tabular-nums transition-colors enabled:hover:bg-pressed enabled:hover:text-accent">
          {boxes?.length ? <svg aria-hidden className="rounded-sm border border-line-strong bg-well text-warn" width={Math.min(36, 20 * aspect)}
            height={Math.min(20, 36 / aspect)} viewBox="0 0 1 1" preserveAspectRatio="none">
            {boxes.map(([x, y, w, h], i) => <rect key={i} x={x} y={y} width={w} height={h} fill="none"
              stroke="currentColor" strokeWidth={1.5} vectorEffect="non-scaling-stroke" />)}
          </svg> : null}
          {time}{note && <span className="min-w-0 break-all text-warn">{note}</span>}
        </button>;
      })}
      {list.length > limit && <Btn tone="quiet" onClick={() => setLimit(limit + 20)}>
        <ChevronDown size={14} />{t('preflight.more', { n: Math.min(20, list.length - limit) })}
      </Btn>}
    </div>}
  </div>;
}
