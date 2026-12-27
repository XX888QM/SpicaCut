import React from 'react';
import { History, RotateCcw, Save } from 'lucide-react';
import { call, fileSrc, type HistoryItem } from '../api';
import { useApp } from '../App';
import { t, useT } from '../i18n';
import { fmtDate } from '../i18n/format';
import { Btn, Dialog } from '../ui/kit';

const DAY = 86_400_000;

export function when(at: number, now = Date.now()): string {
  const d = new Date(at);
  const hm = `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
  const same = (a: number, b: number) => new Date(a).toDateString() === new Date(b).toDateString();
  if (same(at, now)) return t('shell.history.today', { time: hm });
  if (same(at, now - DAY)) return t('shell.history.yesterday', { time: hm });
  return t('shell.history.date', { date: fmtDate(at, 'month-day'), time: hm });
}

const msg = (e: unknown) => (e as { message?: string })?.message ?? t('shell.history.error');

export function HistoryPanel({ id, onClose, onRecovered }: { id: string; onClose: () => void; onRecovered?: () => void }) {
  const t = useT();
  const { toast } = useApp();
  const [items, setItems] = React.useState<HistoryItem[] | null>(null);
  const [err, setErr] = React.useState('');
  const [posters, setPosters] = React.useState<Record<string, string | null>>({});
  const asked = React.useRef(new Set<string>());
  const [ask, setAsk] = React.useState<HistoryItem | null>(null);
  const [busy, setBusy] = React.useState(false);
  const bar = React.useRef<HTMLDivElement>(null);

  const load = React.useCallback(() => call('history_list', { id }).then((v) => { setItems(v); setErr(''); }, (e) => setErr(msg(e))), [id]);
  React.useEffect(() => { void load(); }, [load]);
  React.useEffect(() => { if (ask) bar.current?.querySelector<HTMLButtonElement>('[data-yes]')?.focus(); }, [ask]);

  React.useEffect(() => {
    if (!items) return;
    let stop = false;
    void (async () => {
      for (const it of items) {
        if (stop) return;
        if (asked.current.has(it.snap)) continue;
        asked.current.add(it.snap);
        const poster = await call('history_peek', { id, snap: it.snap }).then((p) => p.poster, () => null);
        setPosters((m) => ({ ...m, [it.snap]: poster }));
      }
    })();
    return () => { stop = true; };
  }, [id, items]);

  const save = async () => {
    setBusy(true);
    try {
      const snap = await call('history_snapshot', { id });
      toast(snap ? t('shell.history.saved') : t('shell.history.same'));
      await load();
    } catch (e) { toast(msg(e), true); }
    setBusy(false);
  };

  const restore = async (it: HistoryItem) => {
    setBusy(true);
    try {
      if (onRecovered) {
        const copy = await call('history_recover', { id, snap: it.snap });
        toast([t('home.drafts.recovered', { name: copy.name }), copy.warning].filter(Boolean).join(' '), !!copy.warning);
        onRecovered();
      } else {
        await call('history_restore', { id, snap: it.snap });
        toast(t('shell.history.restored', { time: when(it.at) }));
      }
      onClose();
    } catch (e) {
      toast(msg(e), true);
      setAsk(null);
      setBusy(false);
      void load();
    }
  };

  return (
    <Dialog title={t(onRecovered ? 'home.drafts.recover' : 'shell.history.title')} onClose={() => { if (!busy) onClose(); }} className="h-[min(680px,90vh)] w-[min(620px,94vw)]">
      <div className="flex shrink-0 items-center gap-3 border-b border-line px-4 py-3">
        <p className="m-0 min-w-0 flex-1 text-cap text-muted">{t(onRecovered ? 'home.drafts.recoverIntro' : 'shell.history.intro')}</p>
        {!onRecovered && <Btn tone="primary" onClick={() => void save()} disabled={busy}><Save size={14} aria-hidden />{t('shell.history.save')}</Btn>}
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto" aria-busy={!items && !err}>
        {err ? <p role="alert" className="m-0 p-6 text-center text-err-text">{err}</p>
          : !items ? <p className="m-0 p-6 text-center text-muted">{t('shell.history.loading')}</p>
          : !items.length ? <p className="m-0 p-6 text-center text-muted">{t(onRecovered ? 'home.drafts.recoverEmpty' : 'shell.history.empty')}</p>
          : (
            <ul className="m-0 list-none p-0" aria-label={t('shell.history.list')}>
              {items.map((it) => {
                const now = it.summary === '跟现在一样';
                return (
                  <li key={it.snap} data-snap={it.snap} className="flex items-center gap-3 border-b border-line px-4 py-2.5">
                    <div className="grid h-20 w-14 shrink-0 place-items-center overflow-hidden rounded-md bg-well">
                      {posters[it.snap] ? <img src={fileSrc(posters[it.snap])} alt="" className="size-full object-contain" />
                        : <History size={16} className="text-faint" aria-hidden />}
                    </div>
                    <div className="min-w-0 flex-1">
                      <div className="text-body">
                        <span className="font-semibold">{when(it.at)}</span>
                        <span className="ml-2 text-muted">{it.reason}</span>
                      </div>
                      <div className="mt-0.5 text-cap text-muted" data-summary="">{it.summary}</div>
                    </div>
                    {now && !onRecovered ? <span className="shrink-0 text-cap text-faint">{t('shell.history.current')}</span> : (
                      <Btn data-restore="" disabled={busy} onClick={() => setAsk(it)} aria-label={t(onRecovered ? 'home.drafts.recoverAria' : 'shell.history.restoreAria', { time: when(it.at) })}>
                        <RotateCcw size={14} aria-hidden />{t(onRecovered ? 'home.drafts.recoverCopy' : 'shell.history.restore')}
                      </Btn>
                    )}
                  </li>
                );
              })}
            </ul>
          )}
      </div>

      {ask ? (
        <div ref={bar} role="group" aria-label={t('shell.history.confirmGroup')} data-confirm="" className="flex shrink-0 flex-wrap items-center gap-3 border-t border-line bg-overlay px-4 py-3">
          <p className="m-0 min-w-0 flex-1 text-body">
            {t(onRecovered ? 'home.drafts.recoverConfirm' : 'shell.history.confirmText', { time: when(ask.at), reason: ask.reason })}
          </p>
          <Btn tone="quiet" onClick={() => setAsk(null)} disabled={busy}>{t('shell.history.cancel')}</Btn>
          <Btn data-yes="" tone="primary" onClick={() => void restore(ask)} disabled={busy}>{t(onRecovered ? 'home.drafts.recoverCopy' : 'shell.history.confirmYes')}</Btn>
        </div>
      ) : null}
    </Dialog>
  );
}
