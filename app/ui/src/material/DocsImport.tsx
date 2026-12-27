import React from 'react';
import { FileText } from 'lucide-react';
import { call, on, toError, type DocsImported } from '../api';
import { Btn, Check2, Dialog } from '../ui/kit';
import { useT } from '../i18n';

export function DocsImport({ draftId, path, at, onDone, onClose }: { draftId: string; path: string; at: number; onDone: (got: DocsImported) => void; onClose: () => void }) {
  const t = useT();
  const [place, setPlace] = React.useState(true);
  const [secs, setSecs] = React.useState('3');
  const [run, setRun] = React.useState<{ done: number; total: number; stop?: boolean } | null>(null);
  const [trouble, setTrouble] = React.useState('');
  React.useEffect(() => on('feature:progress', (p) => { if (p.id === draftId && p.name === 'yunxin.docs-import') setRun((r) => r && { ...r, done: p.done, total: p.total }); }), [draftId]);

  const go = async () => {
    const n = Number(secs);
    if (place && !(n >= 0.5 && n <= 600)) { setTrouble(t('material.docs.secsRange')); return; }
    setTrouble(''); setRun({ done: 0, total: 0 });
    try {
      onDone(await call('docs_import', { id: draftId, path, ...(place ? { at, per_page_secs: n } : {}) }));
    } catch (e) {
      const err = toError(e);
      setRun(null);
      setTrouble(err.code === 'cancelled' ? t('material.docs.cancelled') : err.message);
    }
  };
  const stop = () => { setRun((r) => r && { ...r, stop: true }); void call('feature_cancel', { id: draftId }).catch(() => {}); };

  const perPage = t('material.docs.perPage').split('{input}');
  return (
    <Dialog title={t('material.docs.title')} onClose={() => { if (!run) onClose(); }} className="w-[min(440px,92vw)]">
      <form className="flex flex-col gap-3 p-5" onSubmit={(e) => { e.preventDefault(); if (!run) void go(); }}>
        <p className="m-0 flex items-center gap-2 font-semibold"><FileText size={16} aria-hidden className="shrink-0 text-muted" /><span className="min-w-0 break-all">{path.split('/').pop()}</span></p>
        <p className="m-0 text-cap text-muted">{t('material.docs.hint')}</p>
        <Check2 on={place} onChange={setPlace}><span className="font-normal">{t('material.docs.place')}</span></Check2>
        {place ? (
          <label className="flex items-center gap-2 text-body text-muted">{perPage[0]}
            <input type="number" min={0.5} max={600} step={0.5} value={secs} onChange={(e) => setSecs(e.target.value)} aria-label={t('material.docs.perPageAria')}
              className="h-8 w-20 rounded-md border border-transparent bg-well px-2.5 text-body text-fg outline-none focus-visible:border-accent" />{perPage[1]}
          </label>
        ) : null}
        {trouble ? <p role="alert" className="m-0 text-err-text">{trouble}</p> : null}
        {run ? (
          <div className="flex flex-col gap-2" role="status" aria-live="polite">
            <p className="m-0 font-semibold">{run.total ? t('material.docs.importingN', { done: run.done, total: run.total }) : t('material.docs.importing')}</p>
            <div className="yx-blade" data-part="" style={{ '--yx-part': run.total ? run.done / run.total : 0, height: 4 } as React.CSSProperties} role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={run.total ? Math.round((run.done / run.total) * 100) : 0} aria-label={t('material.docs.progress')} />
            <div className="flex justify-end"><Btn type="button" disabled={run.stop} onClick={stop}>{run.stop ? t('material.docs.stopping') : t('material.docs.stop')}</Btn></div>
          </div>
        ) : (
          <div className="mt-1 flex justify-end gap-2">
            <Btn type="button" onClick={onClose}>{t('material.docs.cancel')}</Btn>
            <Btn tone="primary" type="submit" className="px-5">{t('material.docs.import')}</Btn>
          </div>
        )}
      </form>
    </Dialog>
  );
}
