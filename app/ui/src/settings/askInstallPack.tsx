import React from 'react';
import { call, on, type ModelPack, type ModelProgress } from '../api';
import { bytes, eta } from '../lib/format';
import { packQueries } from '../lib/pick';
import { Btn, Dialog } from '../ui/kit';
import { useT } from '../i18n';
import { useFromFile } from './FromFile';

interface Ask { ids: string[]; done: (ok: boolean) => void }
let open: ((a: Ask) => void) | null = null;
const waiting: Ask[] = [];

export async function askInstallPack(ids: string[]): Promise<boolean> {
  const packs = await call('models_list');
  const need = ids.filter((id) => packs.find((p) => p.id === id)?.status !== 'installed');
  if (!need.length) return true;
  return new Promise((done) => { const a = { ids: need, done }; if (open) open(a); else waiting.push(a); });
}

export function PackPrompt() {
  const [ask, setAsk] = React.useState<Ask | null>(null);
  React.useEffect(() => {
    open = (a) => setAsk((now) => { if (now) { a.done(false); return now; } return a; });
    const first = waiting.shift();
    if (first) setAsk(first);
    return () => { open = null; };
  }, []);
  return ask ? <PackDialog ask={ask} onEnd={(ok) => { ask.done(ok); setAsk(null); }} /> : null;
}

function PackDialog({ ask, onEnd }: { ask: Ask; onEnd: (ok: boolean) => void }) {
  const t = useT();
  const [packs, setPacks] = React.useState<ModelPack[]>([]);
  const [jobs, setJobs] = React.useState<Record<string, ModelProgress>>({});
  const [started, setStarted] = React.useState(false);
  const [trouble, setTrouble] = React.useState('');
  const reload = React.useCallback(() => call('models_list').then((all) => {
    const mine = all.filter((p) => ask.ids.includes(p.id));
    setPacks(mine);
    if (mine.length && mine.every((p) => p.status === 'installed')) onEnd(true);
  }, (e: { message: string }) => setTrouble(e.message)), [ask.ids, onEnd]);
  React.useEffect(() => {
    void reload();
    return on('model:progress', (p) => {
      if (!ask.ids.includes(p.id)) return;
      setJobs((j) => ({ ...j, [p.id]: p }));
      if (p.phase === 'done') void reload();
      if (p.phase === 'failed') setTrouble(p.error ?? t('settings.models.failed'));
    });
  }, [ask.ids, reload, t]);
  const online = packs.filter((p) => p.status !== 'installed' && !p.noUrl);
  const total = online.reduce((n, p) => n + p.downloadSize, 0);
  const start = () => {
    setStarted(true); setTrouble('');
    online.forEach((p) => void call('models_download', { id: p.id }).catch((e: { message: string }) => setTrouble(e.message)));
  };
  const stop = () => {
    if (started) packs.forEach((p) => { if (jobs[p.id] && jobs[p.id]!.phase !== 'done') void call('models_cancel', { id: p.id }); });
    onEnd(false);
  };
  return (
    <Dialog title={t('settings.pack.title')} onClose={stop} className="w-[min(480px,92vw)]">
      <div className="flex flex-col gap-3 p-5">
        <p className="m-0 text-muted">{t('settings.pack.intro')}</p>
        <ul className="m-0 flex list-none flex-col gap-2 p-0">
          {packs.map((p) => <PackItem key={p.id} p={p} job={jobs[p.id]} started={started} onDone={() => void reload()} />)}
        </ul>
        {trouble ? <p role="alert" className="m-0 text-err-text">{trouble}</p> : null}
        <div className="mt-1 flex justify-end gap-2">
          <Btn onClick={stop}>{started ? t('settings.pack.stop') : t('settings.cancel')}</Btn>
          {started || !online.length ? null : <Btn tone="primary" onClick={start}>{t('settings.pack.start', { size: bytes(total) })}</Btn>}
        </div>
      </div>
    </Dialog>
  );
}

function PackItem({ p, job: j, started, onDone }: { p: ModelPack; job?: ModelProgress; started: boolean; onDone: () => void }) {
  const t = useT();
  const file = useFromFile(p, onDone, true);
  const part = j && j.total ? j.downloaded / j.total : p.status === 'installed' ? 1 : 0;
  return (
    <li className="rounded-lg bg-well px-3 py-2.5" data-pack={p.id}>
      <div className="flex items-baseline gap-2">
        <strong className="font-semibold">{p.name}</strong>
        <span className="ml-auto text-cap text-muted tabular-nums">{p.status === 'installed' ? t('settings.pack.installed') : bytes(p.downloadSize)}</span>
      </div>
      <p className="m-0 text-cap text-muted">{p.description}</p>
      {p.noUrl && p.status !== 'installed' ? <>{file.note}<div className="mt-2 flex justify-end">{file.button}</div></> : null}
      {started && p.status !== 'installed' && !p.noUrl ? (
        <div className="mt-2 flex items-center gap-2">
          <div className="yx-blade flex-1" data-part="" style={{ '--yx-part': part } as React.CSSProperties} role="progressbar" aria-label={t('settings.models.progressLabel', { name: p.name })} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(part * 100)} />
          <span className="w-44 shrink-0 text-right text-cap text-muted tabular-nums">
            {!j ? t('settings.pack.preparing') : j.phase === 'verifying' ? t('settings.models.verifying') : j.phase === 'extracting' ? t('settings.models.extracting') : j.etaSec != null ? t('settings.pack.pctEta', { pct: Math.round(part * 100), eta: eta(j.etaSec) }) : `${Math.round(part * 100)}%`}
          </span>
        </div>
      ) : null}
    </li>
  );
}

export async function openMissingModels(message: string, openSettings: () => void): Promise<boolean> {
  try {
    const [all, ...lists] = await Promise.all([call('models_list'), ...packQueries(message).map((q) => call('models_missing', { feature: q.feature }).then((ids) => ({ q, ids })))]);
    const name = (id: string) => all.find((p) => p.id === id)?.name ?? '';
    const ids = [...new Set(lists.flatMap(({ q, ids }) => (q.onlyRuntime ? ids.filter((id) => /程序/.test(name(id))) : ids)))];
    if (ids.length) return await askInstallPack(ids);
  } catch {  }
  openSettings();
  return false;
}
