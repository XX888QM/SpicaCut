import React from 'react';
import { Eye, Pencil, RefreshCw } from 'lucide-react';
import { call, toError, type Commands, type ProjectInfo } from '../api';
import { useT } from '../i18n';
import { usDuration } from '../lib/format';
import { Btn, Check2, IconBtn, Segmented } from '../ui/kit';
import { jumpTo, openStudio, type StudioProps } from './tools';

const formats = {
  douyin: [1080, 1920, '9:16'],
  red: [1080, 1440, '3:4'],
  channels: [1080, 1920, '9:16'],
  bili: [1920, 1080, '16:9'],
  moments: [1080, 1920, '9:16'],
} as const;
type Platform = keyof typeof formats;
const platforms = Object.keys(formats) as Platform[];
const modes = ['follow', 'center', 'fit'] as const;
type Mode = typeof modes[number];
type Preview = Commands['platform_version'][1];
type Operation = { token: string; stop: boolean };

function stop(op: Operation) {
  op.stop = true;
  void call('platform_cancel', { token: op.token }).catch(() => {});
}

export function Platforms({ draftId, setBusy }: StudioProps) {
  const t = useT();
  const id = draftId!;
  const [selected, select] = React.useState<Platform[]>(['douyin']);
  const [active, show] = React.useState<Platform>('douyin');
  const [framing, setFraming] = React.useState<Partial<Record<Platform, Mode>>>({});
  const mode = framing[active] ?? 'follow';
  const [seconds, setSeconds] = React.useState(15);
  const [refresh, reload] = React.useReducer((n: number) => n + 1, 0);
  const [sample, setSample] = React.useState<Preview>();
  const [loading, setLoading] = React.useState(true);
  const [error, setError] = React.useState('');
  const [status, setStatus] = React.useState('');
  const [saving, setSaving] = React.useState(false);
  const [stopping, setStopping] = React.useState(false);
  const [results, setResults] = React.useState<Partial<Record<Platform, ProjectInfo>>>({});
  const [failures, setFailures] = React.useState<Partial<Record<Platform, string>>>({});
  const current = React.useRef<Operation | null>(null);
  const revision = React.useRef<number | undefined>(undefined);
  const [w, h] = formats[active];
  const label = (key: Platform) => t(`platforms.${key}`);
  const pending = loading || saving;
  const created = Object.values(results);
  const all = selected.length === platforms.length;
  const limit = active === 'moments' ? seconds : 15;

  React.useEffect(() => {
    const op = { token: crypto.randomUUID(), stop: false };
    current.current = op;
    revision.current = undefined;
    setLoading(true); setStopping(false); setSample(undefined); setError(''); setStatus('');
    void (async () => {
      try {
        const snapshot = await call('project_snapshot', { id });
        if (op.stop) return;
        revision.current = snapshot.revision;
        const result = await call('platform_version', { id, platform: active, mode, seconds: limit, preview: true, token: op.token, revision: snapshot.revision });
        if (!op.stop) setSample(result);
      } catch (e) {
        if (!op.stop) setError(toError(e).message);
      } finally {
        if (current.current === op) {
          current.current = null; setLoading(false); setStopping(false);
          if (op.stop) setStatus(t('platforms.cancelled'));
        }
      }
    })();
    return () => {
      if (current.current === op) { current.current = null; stop(op); }
    };
  }, [id, active, mode, limit, refresh, t]);

  React.useEffect(() => () => {
    if (current.current) stop(current.current);
  }, []);

  async function create(targets = selected) {
    const sourceRevision = revision.current;
    if (current.current || pending || !targets.length || sourceRevision === undefined) return;
    const savedIds = new Set([id, ...created.map((draft) => draft.id)]);
    const op: Operation = { token: '', stop: false };
    current.current = op;
    setBusy(true); setSaving(true); setError('');
    try {
      for (const [i, platform] of targets.entries()) {
        if (op.stop) break;
        op.token = crypto.randomUUID();
        setStatus(t('platforms.saving', { platform: label(platform), i: i + 1, n: targets.length }));
        try {
          const { draft } = await call('platform_version', { id, platform, mode: framing[platform] ?? 'follow', seconds: platform === 'moments' ? seconds : 15, preview: false, token: op.token, revision: sourceRevision });
          if (!draft?.id || savedIds.has(draft.id)) throw new Error(t('platforms.notSaved'));
          savedIds.add(draft.id);
          setFailures((old) => ({ ...old, [platform]: undefined }));
          setResults((old) => ({ ...old, [platform]: draft }));
          select((old) => old.filter((key) => key !== platform));
        } catch (e) {
          if (op.stop && toError(e).code === 'cancelled') break;
          if (toError(e).code === 'stale') {
            revision.current = undefined;
            setError(t('platforms.changed')); break;
          }
          setFailures((old) => ({ ...old, [platform]: toError(e).message || t('platforms.notSaved') }));
        }
      }
    } finally {
      current.current = null; setSaving(false); setBusy(false); setStopping(false);
      setStatus(op.stop ? t('platforms.cancelled') : '');
    }
  }

  return <div className="@container p-5 text-body text-fg">
    <div className="grid items-start gap-5 @min-[570px]:grid-cols-[minmax(0,1fr)_minmax(300px,1.12fr)]">
      <div className="min-w-0">
        <div className="mb-2 flex items-center gap-2">
          <strong className="min-w-0 truncate">{label(active)}</strong>
          <span className="ml-auto text-cap text-muted tabular-nums">{w} × {h}{sample && ` · ${usDuration(sample.duration)}`}</span>
          <IconBtn icon={RefreshCw} disabled={pending} label={t('platforms.preview', { platform: label(active) })} onClick={reload} />
        </div>
        <div className="grid h-56 place-items-center rounded-md bg-well px-2 text-center text-cap text-muted @min-[570px]:h-64">
          {sample?.poster ? <div className="relative max-w-full" style={{ aspectRatio: w / h, height: w < h ? '100%' : undefined, width: w > h ? '100%' : undefined }}>
            <img data-platform-poster={active} className="absolute inset-0 size-full object-contain" src={sample.poster} alt={t('platforms.preview', { platform: label(active) })} />
            <span aria-hidden className="absolute border border-dashed border-accent" style={{ inset: sample.safe.map((n) => n + '%').join(' ') }} />
          </div> : loading ? t('platforms.previewing') : sample ? t('platforms.missing') : <Btn disabled={saving} onClick={reload}>{t('common.retry')}</Btn>}
        </div>
        <div className="mt-2 space-y-1 text-cap text-muted">
          {sample?.poster && <p>{t('platforms.safe')}</p>}
          {sample && <p>{t('platforms.stats', { tracked: sample.tracked, centered: sample.centered, captions: sample.captions })}</p>}
          {sample && !!sample.layers && <p>{t('platforms.layers', { n: sample.layers })}</p>}
          {sample && sample.preserved > 0 && <p>{t('platforms.skipped', { n: sample.preserved })}</p>}
        </div>
      </div>
      <fieldset disabled={saving} className="min-w-0">
        <div className="mb-1 flex items-center justify-between">
          <strong>{t('platforms.choose')}</strong>
          <Btn data-platform-all tone="quiet" onClick={() => select(all ? [] : platforms)}>{t(all ? 'platforms.none' : 'platforms.all')}</Btn>
        </div>
        {platforms.map((key) => <div data-platform={key} key={key} className={`flex min-h-9 flex-wrap items-center gap-x-2 rounded-md px-2 ${active === key ? 'bg-field' : ''}`}>
          <Check2 on={selected.includes(key)} onChange={(on) => {
            select((keys) => on ? [...keys, key] : keys.filter((k) => k !== key));
            if (on) show(key);
          }}>{label(key)}</Check2>
          <span className="ml-auto text-cap text-muted tabular-nums">{t(`platforms.${framing[key] ?? 'follow'}`)} · {formats[key][2]}</span>
          {results[key] && <IconBtn data-edit data-draft={results[key].id} icon={Pencil} label={t('platforms.edit', { platform: label(key) })} onClick={() => jumpTo(results[key]!.id, 0)} />}
          <IconBtn data-preview icon={Eye} active={active === key} label={t('platforms.preview', { platform: label(key) })} onClick={() => active === key ? reload() : show(key)} />
          {failures[key] && <div className="mb-1 flex w-full items-center gap-2">
            <span role="alert" className="min-w-0 flex-1 break-words text-cap text-err-text">{failures[key]}</span>
            <Btn data-platform-retry={key} disabled={pending || revision.current === undefined} aria-label={t('platforms.retry', { platform: label(key) })}
              onClick={() => void create([key])}>{t('common.retry')}</Btn>
          </div>}
        </div>)}
        <div className="mt-3 grid gap-2">
          <div className="flex flex-wrap items-center justify-between gap-1">
            <strong>{label(active)} · {t('platforms.mode')}</strong>
            <Btn tone="quiet" disabled={platforms.every((key) => (framing[key] ?? 'follow') === mode)}
              onClick={() => setFraming(Object.fromEntries(platforms.map((key) => [key, mode])))}>{t('platforms.applyAll')}</Btn>
          </div>
          <Segmented<Mode> label={t('platforms.mode')} className="w-full" value={mode} onChange={(value) => setFraming((old) => ({ ...old, [active]: value }))} options={modes.map((value) => ({ value, label: t(`platforms.${value}`) }))} />
          <p className="text-cap text-muted">{t(`platforms.${mode}Hint`)}</p>
          {(selected.includes('moments') || active === 'moments') && <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="text-cap">{t('platforms.length')}</span>
            <Segmented label={t('platforms.length')} value={seconds} onChange={setSeconds} options={[15, 30, 60].map((value) => ({ value, label: t('platforms.seconds', { n: value }) }))} />
          </div>}
        </div>
      </fieldset>
    </div>
    {error && <p role="alert" className="mt-3 text-cap break-words whitespace-pre-line text-err-text">{error}</p>}
    <div className="mt-4 flex flex-wrap items-center justify-end gap-2 border-t border-line pt-3">
      <p role="status" className="mr-auto min-w-36 flex-1 text-cap text-muted">{stopping ? t('platforms.stopping') : status || (created.length ? t('platforms.created', { n: created.length }) : t('platforms.note'))}</p>
      {pending ? <Btn disabled={stopping} onClick={() => { if (current.current) { setStopping(true); stop(current.current); } }}>{t('common.cancel')}</Btn> : <>
        {!!created.length && <Btn data-platform-export tone={selected.length ? 'plain' : 'primary'} onClick={() => openStudio('jobs', { draftIds: created.map((d) => d.id) })}>{t('platforms.export', { n: created.length })}</Btn>}
        {(!created.length || selected.length > 0) && <Btn data-platform-create tone="primary" disabled={!selected.length || revision.current === undefined} onClick={() => void create()}>{t('platforms.save', { n: selected.length })}</Btn>}
      </>}
    </div>
  </div>;
}
