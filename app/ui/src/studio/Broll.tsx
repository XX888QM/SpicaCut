import React from 'react';
import { Eye, FolderInput, RefreshCw } from 'lucide-react';
import { useApp } from '../App';
import { call, toError, type Changed, type MediaItem } from '../api';
import { timecode } from '../editor/geom';
import { useT, type Key } from '../i18n';
import { Btn } from '../ui/kit';
import { jumpTo, type StudioProps } from './tools';
import { readStudioDraft, studioDraftKey, useKeepStudioDraft, type BrollDraft } from './studioDraft';
import { assets, chooseMedia, matchShots, maxLength, mediaBatches, overlayOps, type Asset, type Match, type ShelfLinks } from './brollPlan';

type Row = Match & { media: MediaItem; seconds: string; selected: boolean };
type Plan = { snapshot: Changed; files: Asset[]; rows: Row[]; hint?: Key; warnings: string[]; input: string };
const field = 'h-8 min-w-0 rounded-md border border-line bg-well px-2 text-body text-fg';
const lengthOf = (r: Row) => Math.round(Number(r.seconds) * 1e6);
const valid = (r: Row) => Number.isSafeInteger(lengthOf(r)) && lengthOf(r) >= r.frame && lengthOf(r) <= maxLength(r, r.media);
const probe = (paths: string[]) => call('broll_probe', { paths });
const brief = (rows: Row[]) => rows.map(r => ({ at: r.at, seconds: r.seconds, selected: r.selected, media: r.media.path }));
const same = (a: MediaItem, b?: MediaItem) => a.kind === b?.kind && a.size === b.size && a.duration === b.duration && a.modifiedAt === b.modifiedAt && !b.missing;

export function Broll({ draftId, setBusy, instruction }: StudioProps) {
  const id = draftId!;
  const t = useT();
  const { toast } = useApp();
  const draftKey = studioDraftKey('broll', id);
  const [back, setBack] = React.useState(() => readStudioDraft<BrollDraft>(draftKey, d =>
    d.instruction === (instruction ?? '') && typeof d.input === 'string' && (!d.rows || Array.isArray(d.rows))));
  const [applied, setApplied] = React.useState(false);
  const [auto, setAuto] = React.useState('');
  const [input, setInput] = React.useState(() => back?.input ?? instruction ?? '');
  const [plan, setPlan] = React.useState<Plan>();
  const [working, setWorking] = React.useState<Key>();
  const [error, setError] = React.useState('');
  const [picker, setPicker] = React.useState<number>();
  const [preview, setPreview] = React.useState<{ at: number; src?: string }>();
  const seq = React.useRef(0);
  const locked = React.useRef(false);

  const shown = plan && plan.input === input ? brief(plan.rows) : undefined;
  const editedRows = !!shown && JSON.stringify(shown) !== auto;
  const kept = back?.input === input ? back.rows : editedRows ? shown : undefined;
  const scan = async (text: string, reset = false) => {
    const token = ++seq.current;
    setError(''); setPreview(undefined); setPicker(undefined); setWorking('broll.loading');
    try {
      const [snapshot, media, settings] = await Promise.all([call('project_snapshot', { id }), call('media_list', { id }), call('settings_get')]);
      if (token !== seq.current) return;
      const links = (settings.ui.mediaShelf ?? {}) as ShelfLinks;
      const shelf = await call('media_shelf', { paths: links.paths ?? [], folders: links.folders ?? [], duplicates: false });
      if (token !== seq.current) return;
      const files = assets(snapshot.project, media, shelf.entries, links);
      const result = matchShots(snapshot.project, files, text);
      if (result.badLine) { setError(t('broll.badTime', { n: result.badLine })); return; }
      setWorking('broll.matching');
      const rows: Row[] = [];
      const resultMedia = await chooseMedia(result.rows, probe, () => token !== seq.current);
      if (!resultMedia || token !== seq.current) return;
      const warnings = [...shelf.warnings, ...resultMedia.failed.map(file => t('broll.failed', { name: file.name }))];
      for (const row of result.rows) {
        const item = resultMedia.chosen.get(row);
        if (item) rows.push({ ...row, media: item, seconds: String(Math.min(row.suggested, maxLength(row, item)) / 1e6), selected: true });
      }
      const original = JSON.stringify(brief(rows));
      if (!reset && kept?.some(k => !rows.some(r => r.at === k.at))) throw new Error(t('broll.changed'));
      for (const row of rows) {
        const o = !reset && kept?.find(k => k.at === row.at);
        if (!o) continue;
        Object.assign(row, { seconds: o.seconds, selected: o.selected });
        const file = o.media !== row.media.path ? files.find(f => f.path === o.media) : undefined;
        const media = file && (file.local ?? (await probe([file.path]))[0]);
        if (token !== seq.current) return;
        if (media && !media.missing) row.media = media;
        else if (o.media !== row.media.path) throw new Error(t('broll.changed'));
      }
      const hint = !result.end ? 'broll.noTime' : !result.hasCues ? 'broll.noCues' : !files.length ? 'broll.noMedia' : !rows.length ? 'broll.noMatch' : undefined;
      setAuto(original);
      setPlan({ snapshot, files, rows, hint, warnings, input: text });
      setBack(null);
    } catch (e) { if (token === seq.current) setError(toError(e).message); }
    finally { if (token === seq.current) setWorking(undefined); }
  };
  React.useEffect(() => {
    void scan(input);
    return () => { ++seq.current; };
  }, [id]);

  const clear = useKeepStudioDraft(draftKey, applied ? undefined : (input.trim() && input !== (instruction ?? '')) || kept
    ? { instruction: instruction ?? '', input, ...(kept ? { rows: kept } : {}) } satisfies BrollDraft : null);
  const change = (at: number, patch: Partial<Row>) => {
    setPreview(undefined);
    setPlan(p => p && ({ ...p, rows: p.rows.map(row => row.at === at ? { ...row, ...patch } : row) }));
  };
  const replace = async (row: Row, file: Asset) => {
    const token = ++seq.current;
    setPreview(undefined); setWorking('broll.matching'); setError('');
    try {
      const media = file.local ?? (await probe([file.path]))[0];
      if (!media) throw new Error(t('broll.failed', { name: file.name }));
      if (seq.current !== token) return;
      const max = maxLength(row, media);
      if (max < row.frame) { setError(t('broll.failed', { name: file.name })); return; }
      change(row.at, { media, seconds: String(Math.min(valid(row) ? lengthOf(row) : row.suggested, max) / 1e6) });
    } catch (e) { if (seq.current === token) setError(toError(e).message); }
    finally { if (seq.current === token) setWorking(undefined); }
  };
  const show = async (row: Row) => {
    const token = ++seq.current;
    if (!plan || preview?.at === row.at) { setPreview(undefined); return; }
    setPreview({ at: row.at }); setError('');
    const length = lengthOf(row);
    const ops = overlayOps(plan.snapshot.project, [{ at: row.at, media: row.media, length }], crypto.randomUUID(), t('broll.track'));
    try {
      if ((await call('project_snapshot', { id })).revision !== plan.snapshot.revision) throw new Error(t('broll.changed'));
      if (token !== seq.current) return;
      const src = await call('media_trial', { id, at: row.at + Math.floor(length / 2), ops });
      if (token === seq.current) setPreview(current => current?.at === row.at ? { at: row.at, src } : current);
    } catch (e) {
      if (token === seq.current) { setPreview(undefined); setError(toError(e).message); }
    }
  };
  const rows = plan?.rows ?? [];
  const selected = rows.filter(r => r.selected);
  const locals = new Set(plan?.files.filter(f => f.local).map(f => f.path));
  const external = [...new Set(selected.map(r => r.media.path).filter(path => !locals.has(path)))];
  const dirty = !!plan && plan.input !== input;
  const toEditor = () => {
    jumpTo(id, 0, plan?.hint === 'broll.noCues' ? 'caption' : undefined);
  };
  const apply = async () => {
    if (!plan || dirty || !selected.length || !selected.every(valid) || locked.current) return;
    locked.current = true;
    const token = ++seq.current;
    const stopped = () => token !== seq.current;
    setPreview(undefined); setBusy(true); setWorking('broll.verifying'); setError('');
    try {
      const [fresh, bin] = await Promise.all([call('project_snapshot', { id }), call('media_list', { id })]);
      if (stopped()) return;
      if (fresh.revision !== plan.snapshot.revision) throw new Error(t('broll.changed'));
      const checked = new Map(bin.map(m => [m.path, m]));
      const verified = await mediaBatches(external, probe, stopped);
      if (!verified || stopped()) return;
      for (const item of verified) checked.set(item.path, item);
      if (selected.some(r => !same(r.media, checked.get(r.media.path)))) throw new Error(t('broll.changed'));
      if (external.length) {
        setWorking('broll.copying');
        const imported = await mediaBatches(external, async paths => {
          const got = await call('media_import', { id, paths });
          dispatchEvent(new Event('yx-media-changed'));
          return got;
        }, stopped, 8);
        if (!imported || stopped()) return;
        for (const path of external) {
          const item = imported.find(m => m.path === path || m.from === path);
          if (!item || item.missing || item.kind !== checked.get(path)?.kind || item.size !== checked.get(path)?.size) throw new Error(t('broll.changed'));
          checked.set(path, item);
        }
      }
      const shots = selected.map(r => ({ at: r.at, length: lengthOf(r), media: checked.get(r.media.path)! }));
      const ops = overlayOps(fresh.project, shots, crypto.randomUUID(), t('broll.track'));
      if (!ops.length) throw new Error(t('broll.changed'));
      setWorking('broll.busy');
      await call('edit_apply', { id, ops, expectedRevision: fresh.revision });
      setApplied(true);
      clear();
      toast(t('broll.applied', { n: selected.length }));
      setBusy(false);
      jumpTo(id, shots[0]!.at);
    } catch (e) { if (!stopped()) setError(toError(e).message); }
    finally {
      if (stopped()) toast(t('broll.cancelled'));
      setBusy(false); setWorking(undefined); locked.current = false;
    }
  };
  const importMedia = async () => {
    if (locked.current) return;
    locked.current = true;
    ++seq.current; setPreview(undefined); setBusy(true); setWorking('broll.importBusy'); setError('');
    try {
      const paths = await call('dialog_pick_media');
      if (!paths.length) return;
      const got = await call('media_import', { id, paths });
      dispatchEvent(new Event('yx-media-changed'));
      if (!got.some(m => m.kind !== 'audio')) { setError(t('broll.importEmpty')); return; }
      setBusy(false);
      await scan(input);
    } catch (e) { setError(toError(e).message); }
    finally { setBusy(false); setWorking(undefined); locked.current = false; }
  };

  const fps = plan ? plan.snapshot.project.stage.fps : undefined;
  if (applied) return <p className="p-5" role="status">{t('broll.applied', { n: selected.length })}</p>;
  return (
    <div className="flex min-w-0 flex-col gap-3 p-5" data-testid="broll">
      <p className="m-0 text-body text-muted">{t('broll.hint')}</p>
      <div className="flex flex-wrap items-end gap-2">
        <label className="flex min-w-0 flex-[1_1_320px] flex-col gap-1.5 text-cap text-muted">
          {t('broll.keywords')}
          <textarea className={field + ' min-h-16 resize-y py-1.5'} value={input} rows={2} maxLength={2400} placeholder={t('broll.example')} disabled={!!working} onChange={e => { setInput(e.target.value); setPreview(undefined); }} />
        </label>
        <Btn disabled={!!working} onClick={() => void importMedia()}><FolderInput size={15} aria-hidden />{t('broll.import')}</Btn>
        <Btn disabled={!!working} tone={dirty ? 'primary' : 'plain'} onClick={() => void scan(input)}><RefreshCw size={14} aria-hidden />{t('broll.scan')}</Btn>
      </div>
      {working && <div className="flex flex-wrap items-center gap-3 py-1 text-muted">
        <span role="status">{t(working)}</span>
        {(working === 'broll.verifying' || working === 'broll.copying') &&
          <Btn onClick={() => { ++seq.current; setWorking('broll.cancelling'); }}>{t('common.cancel')}</Btn>}
      </div>}
      {error && <p role="alert" className="m-0 break-words text-err-text">{error}</p>}
      {error && kept && <Btn tone="danger" disabled={!!working} onClick={() => void scan(input, true)}>{t('broll.reset')}</Btn>}
      {plan && plan.warnings.length > 0 && <details className="text-cap text-warn">
        <summary className="cursor-pointer">{t('broll.warnings', { n: plan.warnings.length })}</summary>
        <ul className="max-h-24 overflow-y-auto break-all">{plan.warnings.map((w, i) => <li key={i}>{w}</li>)}</ul>
      </details>}
      {plan?.hint && <div className="flex flex-wrap items-center justify-center gap-3 border-t border-line py-6 text-muted">
        {t(plan.hint)}
        {(plan.hint === 'broll.noCues' || plan.hint === 'broll.noTime') && <Btn disabled={!!working} onClick={toEditor}>{t('broll.editor')}</Btn>}
      </div>}
      {plan && !!rows.length && <>
        <div className="flex flex-wrap items-center gap-3">
          <label className="inline-flex items-center gap-2 text-body"><input type="checkbox" checked={selected.length === rows.length} disabled={!!working} onChange={e => setPlan({ ...plan, rows: rows.map(r => ({ ...r, selected: e.target.checked })) })} />{t('broll.all')}</label>
          <span className="text-cap text-muted tabular-nums">{t('broll.count', { n: selected.length, total: rows.length })}</span>
          <Btn className="ml-auto" tone="primary" data-testid="broll-apply" disabled={dirty || !!working || !selected.length || !selected.every(valid)} onClick={() => void apply()}>{t('broll.apply')}</Btn>
        </div>
        {!!external.length && <p className="m-0 text-cap text-muted">{t('broll.external')}</p>}
        <div className="divide-y divide-line border-y border-line">
          {rows.map(row => {
            const time = timecode(row.at, fps ? fps.num / fps.den : 30);
            const limit = maxLength(row, row.media) / 1e6;
            const manual = !row.choices.some(f => f.path === row.media.path);
            return <div key={row.at} data-testid="broll-row" className="py-2">
              <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                <input type="checkbox" checked={row.selected} disabled={!!working} aria-label={t('broll.select', { time })} onChange={e => change(row.at, { selected: e.target.checked })} />
                <button className="h-8 text-cap tabular-nums text-muted hover:text-accent" disabled={!!working} title={t('broll.at', { time })} onClick={() => jumpTo(id, row.at)}>{time}</button>
                <span className="min-w-0 flex-[1_1_145px] truncate text-body" title={row.text}>{row.text}</span>
                <span className="max-w-44 truncate text-cap text-accent">{manual ? t('broll.manual') : row.keyword}</span>
              </div>
              <div className="flex flex-wrap items-center gap-2 pl-6">
                <select className={field + ' flex-[1_1_160px]'} aria-label={t('broll.replace', { time })} disabled={!!working} value={row.media.path}
                  onFocus={() => setPicker(row.at)} onPointerDown={() => setPicker(row.at)} onChange={e => void replace(row, plan.files.find(f => f.path === e.target.value)!)}>
                  {picker === row.at || plan.files.length * rows.length < 2000
                    ? plan.files.map(f => <option value={f.path} key={f.path} title={f.path}>{f.name}{f.labels ? ' · ' + f.labels : ''}</option>)
                    : <option value={row.media.path}>{row.media.name}</option>}
                </select>
                <label className="inline-flex items-center gap-1.5 text-cap text-muted">
                  <input className={field + ' w-20 tabular-nums aria-invalid:border-err-text'} type="number" step="any" min={row.frame / 1e6} max={limit} value={row.seconds} aria-invalid={!valid(row)} aria-label={t('broll.duration')} title={t('broll.limit', { n: limit })} disabled={!!working} onChange={e => change(row.at, { seconds: e.target.value })} />
                  {t('broll.seconds')}
                </label>
                <Btn disabled={!!working || !valid(row) || dirty} aria-expanded={preview?.at === row.at} onClick={() => void show(row)}><Eye size={14} aria-hidden />{t('broll.preview')}</Btn>
              </div>
              {!valid(row) && <p role="alert" className="m-0 mt-1 text-right text-cap text-err-text">{t('broll.limit', { n: limit })}</p>}
              {preview?.at === row.at && <div className="mt-2 grid min-h-28 place-items-center rounded-md bg-scrim text-on-scrim">
                {preview.src ? <img data-testid="broll-preview" src={preview.src} alt={row.media.name} className="max-h-[32vh] max-w-full object-contain" /> : <p role="status">{t('material.cards.previewing')}</p>}
              </div>}
            </div>;
          })}
        </div>
      </>}
    </div>
  );
}
