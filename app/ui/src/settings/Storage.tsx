import React from 'react';
import { StorageLocation } from './StorageLocation';
import { Trash2 } from 'lucide-react';
import { call, toError, type CachePart, type Settings } from '../api';
import { bytes } from '../lib/format';
import { Btn, Dialog, Switch } from '../ui/kit';
import { useT } from '../i18n';

const openDraft = () => /^#\/edit\/([^/?]+)/.exec(location.hash)?.[1] ?? null;

export function Storage() {
  const t = useT();
  const [parts, setParts] = React.useState<CachePart[] | null>(null);
  const [asking, setAsking] = React.useState<{ part: CachePart; step: 1 | 2 } | null>(null);
  const [said, setSaid] = React.useState<{ text: string; bad?: boolean } | null>(null);
  const load = React.useCallback(() => call('cache_usage').then(setParts, (e) => setSaid({ text: toError(e).message, bad: true })), []);
  const [settings, setSettings] = React.useState<Settings | null>(null);
  React.useEffect(() => { void load(); void call('settings_get').then(setSettings, () => {}); }, [load]);
  const autoBin = settings?.storage?.autoEmptyBin === true;
  const setAutoBin = (on: boolean) => void call('settings_set', { patch: { storage: { autoEmptyBin: on } } }).then(setSettings, (e) => setSaid({ text: toError(e).message, bad: true }));
  const clear = async (part: CachePart) => {
    setAsking(null);
    try {
      const r = await call('cache_clear', { cat: part.id, keep: openDraft(), twice: part.twice });
      const skip = r.skipped.length ? t('settings.storage.skipped', { names: r.skipped.map((n) => t('settings.quoted', { n })).join(t('settings.sep')) }) : '';
      setSaid({ text: t('settings.storage.cleared', { name: part.name, size: bytes(r.freed), skip }) });
    } catch (e) { setSaid({ text: toError(e).message, bad: true }); }
    void load();
  };
  const total = parts?.reduce((n, p) => n + p.bytes, 0) ?? 0;
  return (
    <>
      <StorageLocation />
      <p className="m-0 mb-4 text-muted">{t('settings.storage.intro')}<strong className="text-fg">{t('settings.storage.introStrong')}</strong></p>
      {said ? <p role={said.bad ? 'alert' : 'status'} data-testid="storage-said" className={`m-0 mb-4 rounded-md px-3 py-2 ${said.bad ? 'bg-[color-mix(in_srgb,var(--err)_14%,transparent)] text-err-text' : 'bg-[color-mix(in_srgb,var(--ok)_14%,transparent)] text-ok'}`}>{said.text}</p> : null}
      <section className="mb-5">
        <div className="divide-y divide-[var(--border)] rounded-lg bg-raised">
          {!parts ? <p className="m-0 px-4 py-3 text-muted">{t('settings.storage.counting')}</p> : parts.map((p) => (
            <div key={p.id} data-cache={p.id} className="flex items-center gap-4 px-4 py-3">
              <div className="min-w-0 flex-1">
                <div className="text-body">{p.name}<span className="ml-2 text-cap text-muted tabular-nums">{p.bytes ? bytes(p.bytes) : t('settings.storage.none')}</span></div>
                <div className="mt-0.5 text-cap text-muted">{p.about}</div>
              </div>
              <Btn tone="quiet" disabled={!p.bytes} aria-label={t('settings.storage.clearLabel', { name: p.name })} onClick={() => setAsking({ part: p, step: 1 })}><Trash2 size={14} aria-hidden />{t('settings.storage.clear')}</Btn>
            </div>
          ))}
        </div>
        {parts ? <p className="m-0 mt-2 text-cap text-faint">{t('settings.storage.total', { size: bytes(total) })}</p> : null}
      </section>
      {settings ? (
        <section className="mb-5 rounded-lg bg-raised" data-testid="auto-bin">
          <div className="flex items-center gap-4 px-4 py-3">
            <div className="min-w-0 flex-1">
              <div className="text-body">{t('settings.storage.autoBin')}</div>
              <div className="mt-0.5 text-cap text-muted">{t('settings.storage.autoBinDesc')}</div>
            </div>
            <Switch label={t('settings.storage.autoBin')} on={autoBin} onChange={setAutoBin} />
          </div>
        </section>
      ) : null}
      {asking ? (
        <Dialog title={t(asking.step === 1 ? 'settings.storage.ask1' : 'settings.storage.ask2', { name: asking.part.name })} onClose={() => setAsking(null)} className="w-[420px]">
          <p className="m-0 p-4 text-muted">
            {asking.step === 1 ? t('settings.storage.body1', { size: bytes(asking.part.bytes), about: asking.part.about })
              : <>{t('settings.storage.again.pre')}<strong className="text-warn">{t('settings.storage.again.strong')}</strong>{t(asking.part.id === 'models' ? 'settings.storage.again.models' : 'settings.storage.again.versions')}{t('settings.storage.again.post')}</>}
          </p>
          <div className="flex justify-end gap-2 px-4 pb-4">
            <Btn onClick={() => setAsking(null)}>{t('settings.cancel')}</Btn>
            <Btn tone="danger" onClick={() => (asking.part.twice && asking.step === 1 ? setAsking({ part: asking.part, step: 2 }) : void clear(asking.part))}>
              {asking.step === 1 ? t('settings.storage.clear') : t('settings.storage.confirmClear')}
            </Btn>
          </div>
        </Dialog>
      ) : null}
    </>
  );
}
