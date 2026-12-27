
import { CircleAlert, CircleCheck, FolderOpen, Loader, Play, Plus, Square, X } from 'lucide-react';
import { useApp } from '../App';
import { call, toError, type ExportJob, type Settings } from '../api';
import { useT } from '../i18n';
import { eta, usDuration, type Resolution } from '../lib/format';
import { Btn } from '../ui/kit';

import { parseTime, showTime, RANGES_MAX } from './exportValues';

export interface Remembered {
  res?: Resolution | '' | 'draft';
  fps?: number | 'draft';
  frame?: string;
  fill?: 'contain' | 'cover';
  rate?: 'level' | 'bitrate' | 'size';
  mbps?: number;
  mb?: number;
  audio?: boolean;
  loudness?: number | null;
  sidecar?: '' | 'srt' | 'vtt' | 'txt';
  cover?: boolean;
  workers?: number;
  png?: boolean;
  gifLong?: number | '';
  gifFps?: number;
  subFmt?: 'srt' | 'vtt' | 'txt';
  audioFmt?: 'm4a' | 'mp3' | 'wav';
  stems?: boolean;
  render?: boolean;
  collect?: boolean;
  draftFps?: number | '';
  draftStems?: boolean;
  draftTimelines?: boolean;
}

export function remembered(s: Settings | null): Remembered {
  const r = (s?.ui as { export?: unknown } | undefined)?.export;
  return r && typeof r === 'object' ? (r as Remembered) : {};
}

export function remember(r: Remembered): void {
  void call('settings_set', { patch: { ui: { export: r } } }).catch(() => {});
}

export function RangesEditor({ ranges, onChange, inOut, total }: { ranges: [number, number][]; onChange: (r: [number, number][]) => void; inOut: [number, number] | null; total: number }) {
  const t = useT();
  const set = (i: number, k: 0 | 1, v: number | null) => {
    if (v === null) return;
    onChange(ranges.map((r, j) => (j === i ? (k ? [r[0], v] : [v, r[1]]) : r)) as [number, number][]);
  };
  const add = (r: [number, number]) => { if (ranges.length < RANGES_MAX) onChange([...ranges, r]); };
  const last = (ranges.at(-1)?.[1] ?? 0) >= total ? 0 : (ranges.at(-1)?.[1] ?? 0);
  const valid = (e: HTMLInputElement) => e.setCustomValidity(parseTime(e.value) === null ? t('shell.export.rangeInvalid') : '');
  const cell = 'h-7 w-[84px] rounded-md border border-transparent bg-well px-2 text-cap tabular-nums text-fg outline-none focus-visible:border-accent';
  return (
    <div className="flex flex-col gap-1.5" data-testid="ex-ranges">
      {ranges.map((r, i) => (
        <div key={i} data-range={i}>
          <div className="flex items-center gap-2 text-cap text-muted">
          <span className="w-10 shrink-0">{t('shell.export.rangeN', { n: i + 1 })}</span>
          <input aria-label={t('shell.export.rangeFrom', { n: i + 1 })} key={`0-${r[0]}`} defaultValue={showTime(r[0])} onChange={(e) => valid(e.target)} onBlur={(e) => set(i, 0, parseTime(e.target.value))} onKeyDown={(e) => { if (e.key === 'Enter') { e.preventDefault(); e.currentTarget.blur(); } }} className={cell} />
          <span aria-hidden>–</span>
          <input aria-label={t('shell.export.rangeTo', { n: i + 1 })} key={`1-${r[1]}`} defaultValue={showTime(r[1])} onChange={(e) => valid(e.target)} onBlur={(e) => set(i, 1, parseTime(e.target.value))} onKeyDown={(e) => { if (e.key === 'Enter') { e.preventDefault(); e.currentTarget.blur(); } }} className={cell} />
          <span className="min-w-0 flex-1 truncate">{r[1] > r[0] ? t('shell.export.rangeLen', { len: usDuration(r[1] - r[0]) }) : ''}</span>
          <button type="button" aria-label={t('shell.export.rangeDrop', { n: i + 1 })} onClick={() => onChange(ranges.filter((_, j) => j !== i))} className="grid size-6 place-items-center rounded text-muted hover:bg-hover hover:text-fg"><X size={14} aria-hidden /></button>
          </div>
          <div className="relative mx-2 my-1 h-5">
            <div className="absolute inset-x-0 top-2 h-1 rounded-full bg-well">
              <div className="h-full rounded-full bg-accent" style={{ marginLeft: `${100 * r[0] / total}%`, width: `${Math.max(0, 100 * (r[1] - r[0]) / total)}%` }} />
            </div>
            {([0, 1] as const).map((k) => <input key={k} type="range" min={0} max={total} step={1} value={r[k]} aria-label={t(k ? 'shell.export.rangeTo' : 'shell.export.rangeFrom', { n: i + 1 })} aria-valuetext={showTime(r[k])}
              className="pointer-events-none absolute inset-0 m-0 h-5 w-full appearance-none bg-transparent accent-accent [&::-webkit-slider-thumb]:pointer-events-auto [&::-moz-range-thumb]:pointer-events-auto"
              onChange={(e) => set(i, k, k ? Math.max(r[0] + 1, +e.target.value) : Math.min(r[1] - 1, +e.target.value))} />)}
          </div>
        </div>
      ))}
      <div className="flex flex-wrap gap-2">
        <Btn className="h-7 px-2.5" disabled={ranges.length >= RANGES_MAX || total <= 0} onClick={() => add([last, Math.min(total, last + 5e6)])}><Plus size={14} aria-hidden />{t('shell.export.rangeAdd')}</Btn>
        {inOut ? <Btn className="h-7 px-2.5" disabled={ranges.length >= RANGES_MAX} onClick={() => add(inOut)}>{t('shell.export.rangeInOut', { from: usDuration(inOut[0]), to: usDuration(inOut[1]) })}</Btn> : null}
      </div>
    </div>
  );
}

const PLAYABLE = /\.(mp4|mov|webm|m4a|mp3|wav|gif)$/i;

export function JobList({ jobs, onClose, onAgain }: { jobs: ExportJob[]; onClose: () => void; onAgain: () => void }) {
  const t = useT();
  const { toast } = useApp();
  const left = jobs.filter((j) => j.state === 'running').length;
  return (
    <div className="flex flex-col gap-3" data-testid="ex-queue">
      <p className="m-0 text-sub font-semibold">{left ? t('shell.export.queueLeft', { n: left, total: jobs.length }) : t('shell.export.queueDone', { n: jobs.length })}</p>
      <ul className="m-0 flex max-h-[320px] list-none flex-col gap-2 overflow-y-auto p-0">
        {jobs.map((j) => (
          <li key={j.job || j.output} data-job={j.job} data-state={j.queued ? 'queued' : j.state} className="flex items-center gap-2 rounded-md bg-well px-2.5 py-2">
            {j.state === 'done' ? <CircleCheck size={16} aria-hidden className="shrink-0 text-ok" /> : j.state === 'running' ? <Loader size={16} aria-hidden className="shrink-0 text-muted" /> : <CircleAlert size={16} aria-hidden className={`shrink-0 ${j.state === 'failed' ? 'text-err' : 'text-muted'}`} />}
            <div className="min-w-0 flex-1">
              <p className="m-0 truncate text-cap" title={j.output}>{j.output.split('/').pop()}</p>
              <p className="m-0 text-cap text-muted">{j.queued ? t('shell.export.queued') : j.state === 'running' ? t('shell.export.runningPct', { pct: Math.round(j.progress * 100) }) : j.state === 'done' ? t('shell.export.done') : j.state === 'failed' ? `${t('shell.export.failed')}${j.error ? ` · ${j.error}` : ''}` : t('shell.export.cancelled')}</p>
              {j.state === 'running' && !j.queued && j.etaSec != null && <span className="text-cap text-muted">{t('jobs.eta', { eta: eta(j.etaSec) })}</span>}
              {j.persistenceError && <p role="alert" className="m-0 break-all text-cap text-warn">{t('jobs.storage', { reason: j.persistenceError })}</p>}
              {j.warnings?.map((warning) => <p key={warning} className="m-0 text-cap text-warn">{warning}</p>)}
              {j.state === 'done' && j.files?.map((path) => <Btn key={path} className="h-6 max-w-full px-1" onClick={() => void call('app_reveal', { path }).catch((e) => toast(toError(e).message, true))}><span className="truncate">{path.split('/').pop()}</span></Btn>)}
            </div>
            {j.state === 'running' ? <Btn className="h-7 px-2" aria-label={t('shell.export.stopOne', { name: j.output.split('/').pop() ?? '' })} onClick={() => void call('export_cancel', { job: j.job }).catch((e) => toast(toError(e).message, true))}><Square size={12} aria-hidden />{t('shell.export.stop')}</Btn> : null}
            {j.state === 'done' && <PlayBtn path={j.output} job={j.job} />}
            {j.state === 'done' ? <Btn className="h-7 px-2" aria-label={t('shell.export.revealOne', { name: j.output.split('/').pop() ?? '' })} onClick={() => void call('app_reveal', { path: j.output }).catch((e) => toast(toError(e).message, true))}><FolderOpen size={14} aria-hidden /></Btn> : null}
          </li>
        ))}
      </ul>
      <div className="flex gap-2">
        <Btn tone="primary" onClick={onAgain}>{t('shell.export.again')}</Btn>
        <Btn onClick={onClose}>{left ? t('shell.export.minimize') : t('shell.export.close')}</Btn>
      </div>
    </div>
  );
}

export function PlayBtn({ path, job, onError }: { path: string; job?: string; onError?: () => void }) {
  const t = useT();
  const { toast } = useApp();
  if (!PLAYABLE.test(path)) return null;
  return <Btn onClick={() => void call('app_play', { path, job }).catch((e) => { onError?.(); toast(toError(e).message, true); })}><Play size={14} aria-hidden />{t('shell.export.play')}</Btn>;
}
