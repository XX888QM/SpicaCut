import React from 'react';
import { Captions, Clapperboard, ListVideo, MapPin, Mic, Plus, Scissors } from 'lucide-react';
import { call, fileSrc, on, toError, type Clip, type ProjectInfo } from '../api';
import { useT } from '../i18n';
import { usDuration } from '../lib/format';
import { clipLen } from '../lib/ops';
import { askInstallPack } from '../settings/askInstallPack';
import { Btn, Check2, Segmented } from '../ui/kit';
import { applyBrand, getActiveBrand, getSavedBrand } from './brandKit';
import { captions, directPreview, heading, highlightSource, manualRange, pictureClips, S, suggest, transcript, validPick, within, type Cue, type Length, type Mode, type Pick } from './highlightsPlan';
import { jumpTo, openStudio, type StudioProps } from './tools';
import { keepStudioDraft, readStudioDraft, studioDraftKey, useKeepStudioDraft, type HighlightsDraft } from './studioDraft';

const input = 'h-8 min-w-0 w-full rounded-md border border-line bg-field px-2 text-body text-fg hover:border-line-strong';
const kinds = { 15: 'highlights.hook', 30: 'highlights.point', 60: 'highlights.full' } as const;
const listen = 'highlight_listen';
type Source = { name: string; revision: number; fingerprint: string; shots: Clip[]; total: number; subs: Cue[]; preview?: Clip };

function Preview({ id, clip, pick, root }: { id: string; clip?: Clip; pick: Pick; root?: string }) {
  const t = useT();
  const [poster, setPoster] = React.useState('');
  const [failed, setFailed] = React.useState(false);
  const path = clip && clip.start <= pick.start
    && typeof clip.source.path === 'string' && !clip.source.path.split('/').includes('..') ? clip.source.path : '';
  const url = path.startsWith('/') ? path : root && path ? root + '/' + path : '';
  React.useEffect(() => {
    let live = true;
    if (!url || failed) void call('media_trial', {id, at: pick.start, ops: []}).then(v => {
      if (live) setPoster(v);
    }, () => { if (live) setFailed(true); });
    return () => { live = false; };
  }, [id, url, pick.start, failed]);
  const start = clip ? (pick.start - clip.start) / S : 0;
  const end = clip ? (pick.end - clip.start) / S : 0;
  return <div className="grid gap-1">
    <div className="grid h-36 place-items-center overflow-hidden rounded-md bg-well text-cap text-muted">
      {url && clip && !failed ? <video className="h-36 w-full object-contain" controls playsInline preload="metadata"
        aria-label={t('highlights.player')} src={fileSrc(url)} onError={() => setFailed(true)}
        onLoadedMetadata={e => { e.currentTarget.currentTime = start; }}
        onPlay={e => { const v = e.currentTarget; if (v.currentTime < start || v.currentTime >= end) v.currentTime = start; }}
        onTimeUpdate={e => { const v = e.currentTarget; if (!v.paused && v.currentTime >= end) v.pause(); }}
      /> : poster ? <img src={poster} alt={t('highlights.frame')} className="h-36 w-full object-contain" />
        : failed ? t('highlights.noPreview') : t('common.loading')}
    </div>
    <span className="text-cap text-muted">{url && clip && !failed ? t('highlights.previewHint') : t('highlights.frame')}</span>
  </div>;
}

export function Highlights(props: StudioProps) {
  return <HighlightsForm key={props.draftId} {...props} />;
}

function HighlightsForm({ draftId, setBusy }: StudioProps) {
  const t = useT(), id = draftId!;
  const draftKey = studioDraftKey('highlights', id);
  const [saved] = React.useState(() => readStudioDraft<HighlightsDraft>(draftKey, d => Array.isArray(d.picks) && d.picks.length > 0 && Array.isArray(d.rows)));
  const [stale, setStale] = React.useState(false);
  const [auto, setAuto] = React.useState('');
  const [source, setSource] = React.useState<Source>();
  const [root, setRoot] = React.useState<string>();
  const [mode, setMode] = React.useState<Mode>('mix');
  const [count, setCount] = React.useState(3);
  const [rows, setRows] = React.useState<Cue[]>([]);
  const [picks, setPicks] = React.useState<Pick[]>([]);
  const [index, setIndex] = React.useState(0);
  const [music, setMusic] = React.useState(true);
  const [brand, setBrand] = React.useState(getActiveBrand);
  const [missingBrand, setMissingBrand] = React.useState(false);
  const [useBrand, setUseBrand] = React.useState(false);
  const [error, setError] = React.useState('');
  const [missingModel, setMissingModel] = React.useState(false);
  const [progress, setProgress] = React.useState('');
  const [stopping, setStopping] = React.useState(false);
  const [made, setMade] = React.useState<ProjectInfo[]>([]);
  const stop = React.useRef(false);
  const locked = React.useRef(false);
  const running = React.useRef<{id:string; name:string} | null>(null);
  const busy = !!progress;
  const { shots = [], subs = [], total = 0 } = source ?? {};
  const pick = picks[index], chosen = picks.filter(p => p.checked);
  const invalid = chosen.some(p => !validPick(p, total) || !shots.some(c => c.start < p.end && c.start + clipLen(c) > p.start));
  const lines = subs.length ? subs : rows;
  const uniform = picks.some(p => p.uniform);
  const brandedMusic = useBrand && !!brand?.music;

  React.useEffect(() => {
    let live = true;
    void call('project_snapshot', { id }).then(async s => {
      const fingerprint = await highlightSource(s.project);
      if (!live) return;
      const clips = pictureClips(s.project);
      const preview = directPreview(s.project);
      if (typeof preview?.source.path === 'string' && !preview.source.path.startsWith('/')) {
        void call('project_list', { covers: false }).then(list => {
          if (live) setRoot(list.find(d => d.id === id)?.dir);
        }, () => {  });
      }
      const duration = clips.reduce((max, c) => Math.max(max, c.start + clipLen(c)), 0);
      const existing = within(captions(s.project), 0, duration);
      const initial = { shots: clips, total: duration, subs: existing, revision: s.revision, fingerprint, name: s.project.name, preview };
      setSource(initial);
      if (saved) {
        if (saved.source !== fingerprint) { setStale(true); return; }
        const restored = saved.useBrand ? getSavedBrand(saved.brandId) : null;
        if (restored) setBrand(restored);
        setMissingBrand(saved.useBrand && !restored);
        setRows(existing.length ? [] : saved.rows); setMode(saved.mode); setCount(saved.count); setMusic(saved.music); setUseBrand(!!restored);
        setPicks(saved.picks); setIndex(Math.min(saved.index, saved.picks.length - 1));
        return;
      }
      start(initial);
    }).catch(e => { if (live) setError(toError(e).message); });
    return () => {
      live = false;
      stop.current = true;
      if (locked.current) setBusy(false);
      locked.current = false;
    };
  }, [id]);

  function start(input: Source) {
    refresh(input, input.subs);
    if (!input.subs.length && input.total >= 3 * S) void hear(input);
  }

  function refresh(input: Source, next: Cue[], nextMode = mode, nextCount = count) {
    const suggested = suggest(next, input.shots, input.total, nextMode, nextCount).map((p,i) =>
      ({ ...p, title: p.title || heading(input.name) + ' ' + (i + 1) }));
    setPicks(suggested);
    setAuto(JSON.stringify(suggested));
    setIndex(0);
    setError('');
  }

  function patch(i: number, change: Partial<Pick>) {
    setPicks(old => old.map((p, k) => i === k ? { ...p, ...change } : p));
  }

  const edited = JSON.stringify(picks) !== auto || !music || useBrand || count !== 3 || mode !== 'mix';
  useKeepStudioDraft(draftKey, !source || stale ? undefined : edited && chosen.length ? {
    source: source.fingerprint, mode, count, music, useBrand: useBrand || missingBrand,
    brandId: missingBrand ? saved?.brandId : useBrand ? brand?.id : undefined, rows, picks, index,
  } satisfies HighlightsDraft : null);

  const target: Length = mode === 'mix' ? 15 : mode;
  const free = picks.length < 5 && manualRange(shots, picks, target);
  function add() {
    if (!free) return;
    const title = heading(lines.find(row => row.end > free.start && row.start < free.end)?.text || source!.name) + ' ' + (picks.length + 1);
    setPicks([...picks, { ...free, title, target, checked: true }]);
    setIndex(picks.length);
  }

  async function feature(target: string, name: string, input: Record<string, unknown>) {
    running.current = {id:target,name};
    try { return await call('feature_run', { id: target, name, input }); }
    finally { running.current = null; }
  }
  async function cancel() {
    setStopping(true);
    stop.current = true;
    const task = running.current;
    if (!task) return;
    try {
      const job = await call('feature_running', {id:task.id});
      if (running.current === task && job?.name === task.name && job.by === 'ui') await call('feature_cancel', { id:task.id });
    } catch (e) { setError(toError(e).message); }
  }
  function begin(label: string) {
    locked.current = true;
    stop.current = false;
    setBusy(true); setStopping(false); setProgress(label); setError('');
  }
  function finish() {
    if (!locked.current) return;
    locked.current = false;
    setBusy(false); setProgress(''); setStopping(false);
    if (stop.current) setError(old => [old, t('highlights.stopped')].filter(Boolean).join(' '));
  }

  async function hear(input: Source) {
    if (locked.current) return;
    begin(t('highlights.listening'));
    const off = on('feature:progress', p => {
      if (p.id === id && p.name === listen && p.total > 0) setProgress(t('highlights.listening') + ' ' + Math.round(p.done / p.total * 100) + '%');
    });
    try {
      const run = async () => {
        running.current = {id, name: listen};
        return (await call('highlight_listen', {id, revision:input.revision})).data;
      };
      let data = await run();
      if (!stop.current && data.state === 'missing') {
        running.current = null;
        const packs = await call('models_missing', {feature:'asr'});
        if (!stop.current && packs.length && await askInstallPack(packs) && !stop.current) data = await run();
      }
      if (stop.current) return;
      setMissingModel(data.state === 'missing');
      const live = within(transcript(data.lines ?? []), 0, input.total);
      if (live.length) { setRows(live); refresh(input, live); }
      setError(live.length || data.state === 'missing' ? '' : t('highlights.noVoice'));
    } catch (e) { setError(toError(e).message); }
    finally { running.current = null; off(); finish(); }
  }

  async function create() {
    if (locked.current || !source || invalid || !chosen.length) return;
    begin(t('highlights.saving'));
    const warnings: string[] = [];
    try {
      for (const [i, p] of chosen.entries()) {
        if (stop.current) break;
        setProgress(t('highlights.progress', { n:i+1, total:chosen.length }));
        const { start, end, title } = p;
        const draft = await call('highlight_create', {id, cut: {
          start, end, title, revision:source.revision, cues: subs.length ? [] : within(rows, start, end),
        }});
        setMade(old => [...old, draft]);
        patch(picks.indexOf(p), {checked:false});
        const warn = (e: unknown) => warnings.push(t('highlights.partial', {title, reason:toError(e).message}));
        if (!stop.current && useBrand && brand) await applyBrand(draft.id, brand, call).catch(warn);
        if (!stop.current && music && !brandedMusic) {
          try {
            const result = await feature(draft.id, 'yunxin.auto-music', {kind:'koubo'});
            if (!result.data.clips?.length) warnings.push(t('highlights.noMusic', {title}));
          } catch (e) { warn(e); }
        }
        if (stop.current) break;
        try {
          const snap = await call('project_snapshot', {id:draft.id});
          const {width, height} = snap.project.stage, scale = Math.min(1,4096/Math.max(width,height));
          const at = (snap.project.cover as { at?:number } | undefined)?.at ?? 0;
          const design = {width:Math.round(width*scale), height:Math.round(height*scale), background:{type:'frame',at},layers:[]};
          if (stop.current) break;
          const result = await feature(draft.id, 'yunxin.cover-save', {cover:{designs:[design]}});
          if (result.data.warnings?.length) warnings.push(title + ' · ' + result.data.warnings.join(' '));
          setMade(old => old.map(d => d.id === draft.id ? {...d, cover:result.data.image} : d));
        } catch (e) { warn(e); }
      }
    } catch (e) { warnings.push(toError(e).message); }
    finally {
      setError(warnings.join(' ')); finish();
      dispatchEvent(new Event('yx-projects-changed'));
    }
  }

  if (!source || total < 3*S) return <div role="status" className="p-5 text-body text-muted">{error ||
    (!source ? t('common.loading') : total ? t('highlights.tooShort') : t('highlights.empty'))}</div>;
  if (stale) return <div className="grid gap-3 p-5 text-body">
    <p role="alert">{t('highlights.changed')}</p>
    <Btn tone="danger" data-testid="highlights-restart" onClick={() => {
      if (!keepStudioDraft(draftKey, null)) { setError(t('studio.removeFailed')); return; }
      setStale(false);
      start(source);
    }}>{t('highlights.restart')}</Btn>
    {error && <p role="alert" className="text-err-text">{error}</p>}
  </div>;
  return <div className="grid gap-3 p-5 text-body text-fg">
    {busy && <div className="sticky top-0 z-10 flex items-center justify-between gap-2 bg-raised" role="status">
      {progress}<Btn disabled={stopping} onClick={() => void cancel()}>{stopping ? t('shell.top.stopping') : t('common.stop')}</Btn>
    </div>}
    <fieldset disabled={busy} className="grid min-w-0 gap-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <Segmented<Mode> label={t('highlights.length')} value={mode} onChange={v => {setMode(v); refresh(source,lines,v);}}
          options={[{value:'mix',label:t('highlights.mix')}, ...([15,30,60] as const).map(value => ({value,label:t(kinds[value])}))]} />
        <Segmented label={t('highlights.count')} value={count} options={[3,4,5].map(value => ({value,label:t('highlights.qty',{n:value})}))}
          onChange={v => {setCount(v); refresh(source,lines,mode,v);}} />
      </div>
      <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-cap text-muted">
        <Captions size={16} /><span className="min-w-0 flex-1">
          {uniform ? t('highlights.uniform') : lines.length ? t(subs.length ? 'highlights.subtitles':'highlights.transcript',{n:lines.length}) : t('highlights.shots')}
          {!lines.length && missingModel && ' ' + t('highlights.noModel')}
        </span>
        {!subs.length && <Btn onClick={() => void hear(source)}><Mic size={15}/>{t('highlights.hear')}</Btn>}
      </div>
      <div className="flex flex-wrap gap-4 border-y border-line py-3">
        <div className="min-w-0 flex-[1_1_250px]">
          {picks.map((p,i) => <div key={i} data-testid="highlights-row" className={'flex items-center gap-2 rounded-md px-2 ' + (i === index ? 'bg-pill':'hover:bg-hover')}>
            <input type="checkbox" className="size-4 shrink-0 accent-accent" aria-label={t('highlights.select',{title:p.title})}
              checked={p.checked} onChange={e => patch(i,{checked:e.target.checked})} />
            <button type="button" aria-pressed={index === i} onClick={() => setIndex(i)} className="grid min-w-0 flex-1 gap-0.5 py-2 text-left">
              <span className={'truncate font-semibold ' + (index === i ? 'text-accent':'text-fg')}>{p.title || t('highlights.title')}</span>
              <span className="text-cap text-muted tabular-nums">{p.uniform || !lines.length ? t('highlights.seconds',{n:p.target}) : t(kinds[p.target])} · {Number.isFinite(p.start) ? usDuration(p.start) : '–'} – {Number.isFinite(p.end) ? usDuration(p.end) : '–'}</span>
            </button>
          </div>)}
          {picks.length < count && <p className="my-2 text-cap text-muted">{t('highlights.fewer')}</p>}
          {free && <Btn tone="quiet" onClick={add}><Plus size={15}/>{t('highlights.add')}</Btn>}
        </div>
        {pick && <div className="grid min-w-0 flex-[1.15_1_280px] content-start gap-2">
          {validPick({...pick,title:'_'},total) && <Preview key={pick.start+'-'+pick.end} id={id} clip={source.preview} pick={pick} root={root}/>}
          <label className="grid gap-1 text-cap text-muted">{t('highlights.title')}
            <input data-testid="highlights-title" className={input} value={pick.title} maxLength={80} onChange={e => patch(index,{title:e.target.value})} />
          </label>
          <div className="flex flex-wrap items-end gap-2">
            {(['start','end'] as const).map(edge => <label key={edge} className="grid min-w-20 flex-1 gap-1 text-cap text-muted">
              {t(edge === 'start' ? 'highlights.start':'highlights.end')}
              <input type="number" data-testid={"highlights-" + edge} className={input + ' tabular-nums'} min="0" max={total/S} step="0.1"
                value={Number.isFinite(pick[edge]) ? pick[edge]/S : ''}
                onChange={e => patch(index,{[edge]:Math.round(e.target.valueAsNumber*S)})}/>
            </label>)}
            <Btn disabled={!Number.isFinite(pick.start) || pick.start < 0 || pick.start >= total} onClick={() => jumpTo(id,pick.start)}>
              <MapPin size={14}/>{t('highlights.locate')}</Btn>
          </div>
        </div>}
      </div>
      <div className="flex flex-wrap items-center gap-4">
        {!brandedMusic && <Check2 on={music} onChange={setMusic}>{t('highlights.music')}</Check2>}
        {brand && <Check2 on={useBrand} onChange={v => { setUseBrand(v); setMissingBrand(false); if (!v) setBrand(getActiveBrand()); }}>{t('highlights.brand',{company:brand.company})}</Check2>}
        {missingBrand && <span role="alert" className="text-cap text-warn">{t('studio.brandChanged')}</span>}
      </div>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <span className="min-w-0 flex-1 text-cap text-muted">{t('highlights.safe')}</span>
        <Btn tone="primary" data-testid="highlights-create" disabled={!chosen.length || invalid} onClick={() => void create()}>
          <Scissors size={16}/>{t('highlights.create',{n:chosen.length})}</Btn>
      </div>
    </fieldset>
    {invalid && <div className="text-cap text-err-text">{t('highlights.invalid',{end:total/S})}</div>}
    {error && <div role="alert" className="text-cap break-words text-err-text">{error}</div>}
    {!!made.length && <div className="grid gap-2 border-t border-line pt-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <strong>{t('highlights.ready',{n:made.length})}</strong>
        <Btn data-testid="highlights-jobs" disabled={busy} onClick={() => openStudio('jobs',{draftIds:made.map(d => d.id)})}>
          <ListVideo size={15}/>{t('highlights.jobs')}</Btn>
      </div>
      {made.map(d => <Btn key={d.id} data-testid="highlights-result" data-draft-id={d.id} disabled={busy} className="min-w-0 justify-start" onClick={() => jumpTo(d.id,0)}>
        {d.cover ? <img src={fileSrc(d.cover)} alt="" className="h-7 w-10 shrink-0 rounded object-contain"/> : <Clapperboard size={15} className="shrink-0"/>}
        <span className="truncate">{d.name}</span><span className="ml-auto text-cap text-muted">{t('highlights.edit')}</span>
      </Btn>)}
    </div>}
  </div>;
}
