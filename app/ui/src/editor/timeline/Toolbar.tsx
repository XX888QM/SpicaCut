import * as React from 'react';
import {
  ArrowLeftToLine, ArrowRightToLine, Bookmark, Captions, ChevronLeft, ChevronRight, Crop, Crosshair, Ellipsis, FlipHorizontal2, Link2, Magnet,
  MessageSquarePlus, Mic, MousePointer2, Music2, Rewind, RotateCw, ScanLine, Scissors, Snowflake, SquareSplitHorizontal, Trash2, Zap, ZoomIn, ZoomOut,
} from 'lucide-react';
import { useEd, useStore } from '../store';
import type { Commands } from '../commands';
import { useKeymap, type Zoomer } from './keys';
import { hint } from './keymap';
import { TL_FEATURES, useFeatures } from './Popups';
import { Floating } from './Floating';
import { clipEnd, findClip, selKind } from '../geom';
import { TimelinePlus } from './Tabs';
import { StepsButton } from './Steps';
import { t, useT, type Key } from '../../i18n/index.ts';

const I = { size: 16, strokeWidth: 1.75 } as const;

function Btn({ label, keys, onClick, disabled, on, children, testid, reason, expanded }: { label: string; keys?: string; reason?: string; expanded?: boolean; onClick: React.MouseEventHandler<HTMLButtonElement>; disabled?: boolean; on?: boolean; children: React.ReactNode; testid?: string }) {
  return (
    <button type="button" className="ed-tb-btn" data-on={on ? '' : undefined} disabled={disabled} onClick={onClick}
      aria-haspopup={expanded === undefined ? undefined : 'menu'} aria-expanded={expanded}
      title={disabled && reason ? reason : keys ? t('editor.tb.withKeys', { label, keys }) : label} aria-label={label} aria-pressed={on} data-testid={testid}>
      {children}
    </button>
  );
}

export const ZOOM_MIN = 2, ZOOM_MAX = 600;
const toSlider = (z: number) => Math.log(z / ZOOM_MIN) / Math.log(ZOOM_MAX / ZOOM_MIN);
const fromSlider = (v: number) => ZOOM_MIN * Math.pow(ZOOM_MAX / ZOOM_MIN, v);

const BEAT: [string, Key, typeof Music2][] = [['yunxin.beat-arrange', 'editor.tb.beatArrange', Music2], ['yunxin.beat-fx', 'editor.tb.beatFx', Zap]];

const msg = (e: unknown) => (typeof e === 'object' && e && 'message' in e ? String((e as { message: unknown }).message) : String(e));

function RecordBtn() {
  const store = useStore();
  const t = useT();
  const rec = store.backend.record;
  const [since, setSince] = React.useState<number | null>(null);
  const [busy, setBusy] = React.useState(false);
  const [, tick] = React.useReducer((n: number) => n + 1, 0);
  const live = React.useRef(false);
  React.useEffect(() => { if (since === null) return; const t = window.setInterval(tick, 250); return () => clearInterval(t); }, [since]);
  React.useEffect(() => () => { if (live.current) rec?.stop().catch(() => {}); }, [rec]);
  if (!rec) return null;
  const go = async () => {
    if (busy) return;
    setBusy(true);
    try {
      if (since === null) { await rec.start(); live.current = true; setSince(Date.now()); }
      else {
        live.current = false;
        setSince(null);
        const r = await rec.stop();
        store.set({ selection: [r.clip] });
        store.say(t('editor.tb.recorded'));
      }
    } catch (e) { live.current = false; setSince(null); store.say(msg(e)); } finally { setBusy(false); }
  };
  if (since === null) return <Btn label={t('editor.tb.record')} onClick={() => void go()} disabled={busy} testid="record"><Mic {...I} /></Btn>;
  const s = Math.floor((Date.now() - since) / 1000);
  return (
    <button type="button" className="ed-rec" onClick={() => void go()} aria-label={t('editor.tb.recStopLabel', { s })} data-testid="record-stop" disabled={busy}>
      <i aria-hidden />{t('editor.tb.recStop', { time: `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}` })}
    </button>
  );
}

function RunChip() {
  const store = useStore();
  const t = useT();
  const r = useEd((s) => s.running);
  if (!r) return null;
  const p = r.progress, pct = p && p.total > 0 ? `${Math.round((p.done / p.total) * 100)}%` : '…';
  return (
    <span className="ed-runchip" role="status" data-testid="runchip" title={t('editor.tb.runTip')}>
      <span>{t('editor.tb.running', { label: r.label, pct })}</span><button type="button" onClick={store.stopFeature} aria-label={t('editor.tb.stopIt', { label: r.label })}>{t('common.stop')}</button>
    </span>
  );
}

export function Toolbar({ cmd, zoomer }: { cmd: Commands; zoomer: Zoomer }) {
  const store = useStore();
  const project = useEd((s) => s.project);
  const selection = useEd((s) => s.selection);
  const gap = useEd((s) => s.gap);
  const picked = React.useMemo(() => project ? selection.flatMap((id) => {
    const hit = findClip(project, id);
    return hit && !hit.track.locked ? [hit] : [];
  }) : [], [project, selection]);
  const visual = picked.some((h) => h.track.kind !== 'audio');
  const reversible = picked.some((h) => ['video', 'audio'].includes(h.clip.source.type));
  const crop = picked[0]?.clip;
  const canCrop = !!crop && selection[0] === crop.id && (['video', 'image'].includes(selKind(crop)) || crop.source.type === 'template');
  const canFreeze = useEd((s) => picked.some(({ clip }) => clip.source.type === 'video' && clip.start <= s.playhead && s.playhead < clipEnd(clip)));
  const tool = useEd((s) => s.tool);
  const zoom = useEd((s) => s.zoom);
  const snap = useEd((s) => s.snap);
  const axis = useEd((s) => s.previewAxis);
  const magnet = useEd((s) => !!s.project?.settings.magnet);
  const linkage = useEd((s) => !!s.project?.settings.linkage);
  const [menu, setMenu] = React.useState<HTMLButtonElement | null>(null);
  const can = useFeatures();
  const t = useT();
  const reason = !selection.length ? t('editor.cmd.selectFirst') : !picked.length ? t('editor.store.locked') : t('editor.tb.unsupported');
  useKeymap();

  const strip = React.useRef<HTMLDivElement>(null);
  const [edges, setEdges] = React.useState({ left: false, right: false });
  React.useLayoutEffect(() => {
    const el = strip.current!;
    const update = () => {
      const left = el.scrollLeft > 1, right = el.scrollWidth - el.clientWidth - el.scrollLeft > 1;
      setEdges((old) => old.left === left && old.right === right ? old : { left, right });
    };
    const observer = new ResizeObserver(update);
    observer.observe(el);
    for (const group of el.children) observer.observe(group);
    el.addEventListener('scroll', update);
    update();
    return () => { observer.disconnect(); el.removeEventListener('scroll', update); };
  }, []);
  const scroll = (dir: number) => {
    const el = strip.current!;
    el.scrollBy({ left: dir * Math.max(80, el.clientWidth - 48) });
  };
  return (
    <div className="ed-tb" role="toolbar" aria-label={t('editor.tb.label')}>
      <RunChip />
      {edges.left && <Btn label={t('editor.tb.scrollLeft')} onClick={() => scroll(-1)}><ChevronLeft {...I} /></Btn>}
      <div className="ed-tb-strip" ref={strip}>
        <div className="ed-tb-group">
          <TimelinePlus />
          <span className="ed-tb-sep" />
          <Btn label={t(tool === 'split' ? 'editor.tb.blade' : 'editor.tb.select')} keys={hint(tool === 'split' ? 'split-tool' : 'select-tool')} on={tool === 'split'}
            onClick={() => store.set({ tool: tool === 'split' ? 'select' : 'split' })} testid="tool-mode">
            {tool === 'split' ? <Scissors {...I} /> : <MousePointer2 {...I} />}
          </Btn>
          <span className="ed-tb-sep" />
          <Btn label={t('editor.tb.split')} keys={hint('split')} onClick={() => cmd.splitAt()} testid="split"><SquareSplitHorizontal {...I} /></Btn>
          <Btn label={t('editor.tb.trimStart')} keys={hint('trim-start')} onClick={() => cmd.trimTo('start')} testid="trim-left"><ArrowLeftToLine {...I} /></Btn>
          <Btn label={t('editor.tb.trimEnd')} keys={hint('trim-end')} onClick={() => cmd.trimTo('end')} testid="trim-right"><ArrowRightToLine {...I} /></Btn>
          <Btn label={t('common.delete')} keys={hint('remove')} disabled={!picked.length && !gap} reason={reason} onClick={() => cmd.remove()} testid="delete"><Trash2 {...I} /></Btn>
          <span className="ed-tb-sep" />
          <Btn label={t('editor.tb.freeze')} disabled={!canFreeze} reason={picked.length ? t('editor.tb.freezeTip') : reason} onClick={cmd.freeze}><Snowflake {...I} /></Btn>
          <Btn label={t('editor.tb.reverse')} disabled={!reversible} reason={reason} onClick={cmd.reverse}><Rewind {...I} /></Btn>
          <Btn label={t('editor.tb.mirror')} disabled={!visual} reason={reason} onClick={cmd.mirror}><FlipHorizontal2 {...I} /></Btn>
          <Btn label={t('editor.tb.rotate')} disabled={!visual} reason={reason} onClick={cmd.rotate}><RotateCw {...I} /></Btn>
          <Btn label={t('editor.tb.crop')} disabled={!canCrop} reason={reason} onClick={cmd.crop}><Crop {...I} /></Btn>
          <span className="ed-tb-sep" />
          <button type="button" className="ed-tb-ai" disabled={!project} onClick={() => store.onAction({ kind: 'talk', clip: store.state.selection[0] })}><Scissors size={14} strokeWidth={1.75} />{t('editor.tb.talk')}</button>
          <button type="button" className="ed-tb-ai" disabled={!project} onClick={() => store.onAction({ kind: 'captions', clip: store.state.selection[0] })}><Captions size={14} strokeWidth={1.75} />{t('editor.tb.captions')}</button>
          <button type="button" className="ed-tb-ai" disabled={!selection.length} onClick={() => cmd.refer()} data-testid="refer" title={t('editor.tb.referTip')}><MessageSquarePlus size={14} strokeWidth={1.75} />{t('editor.tb.refer')}</button>
          {BEAT.some(([name]) => can.has(name)) && <span className="ed-tb-sep" />}
          {BEAT.filter(([name]) => can.has(name)).map(([name, label, Icon]) => (
            <button key={name} type="button" className="ed-tb-ai" data-testid={`tb-${name.slice(7)}`} title={t('editor.tb.featTip', { label: t(TL_FEATURES[name]!.label), about: t(TL_FEATURES[name]!.about) })} onClick={(e) => {
              const p = store.state.project, r = e.currentTarget.getBoundingClientRect();
              const pics = p ? store.state.selection.filter((id) => { const t = findClip(p, id)?.clip.source.type; return t === 'video' || t === 'image'; }) : [];
              store.set({ popup: { kind: 'feature', name, ...(pics.length ? { clips: pics } : {}), x: r.left, y: r.bottom + 6 } });
            }}><Icon size={14} strokeWidth={1.75} />{t(label)}</button>
          ))}
        </div>
        <div className="ed-tb-group">
          <RecordBtn />
          <StepsButton />
          <Btn label={t('editor.tb.marker')} keys={hint('marker')} onClick={cmd.marker}><Bookmark {...I} /></Btn>
          <span className="ed-tb-sep" />
          <Btn label={t('editor.tb.magnet')} on={magnet} onClick={() => cmd.setting('magnet', !magnet)} testid="magnet"><Magnet {...I} /></Btn>
          <Btn label={t('editor.tb.snap')} keys={hint('snap')} on={snap} onClick={() => store.set({ snap: !snap })}><Crosshair {...I} /></Btn>
          <Btn label={t('editor.tb.linkage')} on={linkage} onClick={() => cmd.setting('linkage', !linkage)}><Link2 {...I} /></Btn>
          <Btn label={t('editor.tb.axis')} keys={hint('axis')} on={axis} onClick={() => store.set({ previewAxis: !axis, skim: null })}><ScanLine {...I} /></Btn>
          <span className="ed-tb-sep" />
          <Btn label={t('editor.tb.zoomOut')} disabled={zoom <= ZOOM_MIN} keys={hint('zoom', 1)} onClick={zoomer.zoomOut}><ZoomOut {...I} /></Btn>
          <input className="ed-zoom" type="range" min={0} max={1} step={0.001} value={toSlider(zoom)} aria-label={t('editor.tb.zoom')}
            onChange={(e) => store.set({ zoom: fromSlider(Number(e.target.value)) })} data-testid="zoom" />
          <Btn label={t('editor.tb.zoomIn')} disabled={zoom >= ZOOM_MAX} keys={hint('zoom')} onClick={zoomer.zoomIn}><ZoomIn {...I} /></Btn>
          <div className="ed-pop-wrap">
            <Btn label={t('common.more')} expanded={!!menu} onClick={(e) => setMenu(menu ? null : e.currentTarget)}><Ellipsis {...I} /></Btn>
            {menu && (
              <Floating at={menu} onClose={() => setMenu(null)} aria-label={t('common.more')}>
                <button role="menuitem" type="button" disabled={picked.length < 2} onClick={() => { cmd.link(); setMenu(null); }}>{t('editor.tb.group')}</button>
                <button role="menuitem" type="button" disabled={!picked.some((h) => h.clip.link)} onClick={() => { cmd.unlink(); setMenu(null); }}>{t('editor.tb.ungroup')}</button>
                <button role="menuitem" type="button" onClick={() => { cmd.selectAll(); setMenu(null); }}>{t('editor.tb.selectAll')}<kbd>{hint('select-all')}</kbd></button>
                <button role="menuitem" type="button" disabled={!cmd.canPaste()} onClick={() => { void cmd.paste(); setMenu(null); }}>{t('editor.tb.paste')}<kbd>{hint('paste')}</kbd></button>
                <button role="menuitem" type="button" onClick={() => { zoomer.fit(); setMenu(null); }}>{t('editor.tb.fit')}<kbd>{hint('fit')}</kbd></button>
                <button role="menuitem" type="button" onClick={() => { cmd.selectSide(false); setMenu(null); }}>{t('editor.tb.selectLeft')}<kbd>{hint('select-side')}</kbd></button>
                <button role="menuitem" type="button" onClick={() => { cmd.selectSide(true); setMenu(null); }}>{t('editor.tb.selectRight')}<kbd>{hint('select-side', 1)}</kbd></button>
                <button role="menuitem" type="button" onClick={() => { cmd.toMarker(-1); setMenu(null); }}>{t('editor.tb.prevMarker')}<kbd>{hint('to-marker')}</kbd></button>
                <button role="menuitem" type="button" onClick={() => { cmd.toMarker(1); setMenu(null); }}>{t('editor.tb.nextMarker')}<kbd>{hint('to-marker', 1)}</kbd></button>
                <button role="menuitem" type="button" data-testid="keys-open" onClick={(e) => { const r = e.currentTarget.getBoundingClientRect(); store.set({ popup: { kind: 'keys', x: r.left - 160, y: 60 } }); setMenu(null); }}>{t('editor.tb.keys')}</button>
              </Floating>
            )}
          </div>
        </div>
      </div>
      {edges.right && <Btn label={t('editor.tb.scrollRight')} onClick={() => scroll(1)}><ChevronRight {...I} /></Btn>}
    </div>
  );
}
