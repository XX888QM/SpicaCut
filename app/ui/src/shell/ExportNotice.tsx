import React from 'react';
import { CircleAlert, CircleCheck, FolderOpen, X } from 'lucide-react';
import { call, on, toError, type ExportJob } from '../api';
import { useApp } from '../App';
import { openStudio } from '../studio/tools';
import { useT } from '../i18n';
import { PlayBtn } from './ExportDialogParts';
import { Btn } from '../ui/kit';

const dialogs = new Set<string>();
export function exportDialogOpened(id: string): () => void {
  dialogs.add(id);
  return () => { dialogs.delete(id); };
}

export function Warnings({ lines }: { lines?: string[] }) {
  const t = useT();
  if (!lines?.length) return null;
  return (
    <div role="alert" className="rounded-md bg-[color-mix(in_srgb,var(--warn)_14%,transparent)] px-2.5 py-2 text-cap text-warn" data-testid="export-warnings">
      <p className="m-0 font-semibold">{t('shell.notice.warnHead')}</p>
      <ul className="m-0 mt-1 list-disc pl-4">{lines.map((l, i) => <li key={i}>{l}</li>)}</ul>
      <p className="m-0 mt-1">{t('shell.notice.warnFix')}</p>
    </div>
  );
}

export function ExportNotice() {
  const t = useT();
  const { toast } = useApp();
  const [notes, setNotes] = React.useState<ExportJob[]>([]);
  React.useEffect(() => on('export:finished', (j) => {
    if (dialogs.has('*') || dialogs.has(j.id) || (j.state !== 'done' && j.state !== 'failed')) return;
    setNotes((n) => (n.some((x) => x.job === j.job) ? n : [...n.slice(-2), j]));
  }), []);
  if (!notes.length) return null;
  const drop = (job: string) => setNotes((n) => n.filter((x) => x.job !== job));
  return (
    <div className="fixed right-4 bottom-4 z-40 flex max-h-[70vh] w-[min(360px,90vw)] flex-col gap-2 overflow-y-auto" role="status" aria-live="polite">
      {notes.map((j) => (
        <div key={j.job} className="yx-pop flex items-start gap-3 rounded-lg border border-[var(--overlay-line)] bg-overlay p-3 shadow-lg">
          {j.state === 'done' ? <CircleCheck size={18} aria-hidden className="mt-0.5 shrink-0 text-ok" /> : <CircleAlert size={18} aria-hidden className="mt-0.5 shrink-0 text-err" />}
          <div className="min-w-0 flex-1">
            <p className="m-0 font-semibold">{j.state === 'done' ? t('shell.notice.done') : t('shell.notice.failed')}</p>
            <p className="m-0 mt-0.5 break-all text-cap text-muted">{j.state === 'done' ? j.output : j.error ?? t('shell.notice.retryHint')}</p>
            {j.state === 'done' ? <div className="mt-2"><Warnings lines={j.warnings} /></div> : null}
            {j.state === 'done' ? <div className="mt-2 flex gap-2"><PlayBtn path={j.output} job={j.job} /><Btn tone="primary" className="h-7 px-2.5" onClick={() => { void call('app_reveal', { path: j.output }).then(() => drop(j.job), (e) => toast(toError(e).message, true)); }}><FolderOpen size={14} aria-hidden />{t('shell.notice.reveal')}</Btn></div> : <Btn className="mt-2" onClick={() => { drop(j.job); openStudio('jobs'); }}>{t('jobs.center')}</Btn>}
          </div>
          <button type="button" aria-label={t('shell.notice.dismiss')} onClick={() => drop(j.job)} className="grid size-6 place-items-center rounded text-muted hover:bg-hover hover:text-fg"><X size={14} aria-hidden /></button>
        </div>
      ))}
    </div>
  );
}
