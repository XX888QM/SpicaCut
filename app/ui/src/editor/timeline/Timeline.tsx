import * as React from 'react';
import { Floating } from './Floating';
import { Captions, ChevronsLeft, ChevronsRight, Headphones, Eye, EyeOff, Film, Image as ImageIcon, Lock, LockOpen, Music, Pencil, Sparkles, Sticker, Type, Volume2, VolumeX } from 'lucide-react';
import { capture, clipEnd, clipLen, findClip, frameUs, lanes, nearest, projectEnd, shortDur, timecode, visibleRange } from '../geom';
import { canHold, commands, gapsOf, type Commands } from '../commands';
import { TRACK_MAX, TRACK_MIN, useEd, useStore, type EditorStore } from '../store';
import { SECOND, type Clip, type Op, type Project, type Track, type Us } from '../types';
import { ClipView, kfTime } from './ClipView';
import { Toolbar, ZOOM_MAX, ZOOM_MIN } from './Toolbar';
import { useTimelineKeys, zoomBy, type Zoomer } from './keys';
import { CoverPanel } from './Cover';
import { FeatureNotes, Popups } from './Popups';
import './timeline.css';
import { LiveLayer } from './Live';
import { ClipMenu, ItemsMenu, SpaceMenu, type ItemsAt, type MenuAt, type SpaceAt } from './ClipMenu';
import { TL_DRAG, TimelineTabs, draggedTab, useCompoundPath, whyNotNest } from './Tabs';
import { DRAG_TYPE, type Dragged, type MediaItem, type Project as ApiProject } from '../../api/types.ts';
import { dropOps, type DropHit, type Dropped } from '../../lib/ops.ts';
import { on } from '../../api';
import { t as translate, useT, type Key } from '../../i18n/index.ts';

export const RULER_H = 28;
import { BEAT, moveInto } from './bits';
const GAP = 4;
const SNAP_PX = 8;

export function dropTimeAt(store: EditorStore, x: number, y: number): Us | null {
  const el = document.elementFromPoint(x, y);
  const lanes = el?.closest('.ed-tl-scroll, .ed-tl-ruler-wrap') && document.querySelector<HTMLElement>('.ed-tl-scroll');
  if (lanes) return Math.max(0, Math.round(((x - lanes.getBoundingClientRect().left + lanes.scrollLeft) / store.state.zoom) * SECOND));
  return el?.closest('.ed-tl, .ed-player') ? store.state.playhead : null;
}

export function dropHitAt(store: EditorStore, x: number, y: number): { at: Us; hit: DropHit } | null {
  const p = store.state.project;
  const el = document.elementFromPoint(x, y);
  const scroll = document.querySelector<HTMLElement>('.ed-tl-scroll');
  if (!p || !scroll || !el?.closest('.ed-tl-scroll, .ed-tl-ruler-wrap')) return null;
  const box = scroll.getBoundingClientRect(), zoom = store.state.zoom;
  const at = Math.max(0, Math.round(((x - box.left + scroll.scrollLeft) / zoom) * SECOND));
  const rows = [...scroll.querySelectorAll<HTMLElement>('.ed-row[data-track]')].map((r) => ({ id: r.dataset.track!, b: r.getBoundingClientRect() })).sort((a, b) => a.b.top - b.b.top);
  if (!rows.length || y < rows[0]!.b.top) return { at, hit: { track: null, band: 'above' } };
  const i = rows.findIndex((r) => y < r.b.bottom);
  if (i < 0) return { at, hit: { track: null, band: 'below' } };
  const r = rows[i]!;
  if (y < r.b.top) return { at, hit: { track: r.id, band: 'above' } };
  const edge = Math.min(4, r.b.height / 6);
  const band = y < r.b.top + edge ? 'above' : y >= r.b.bottom - edge ? 'below' : 'body';
  const track = p.tracks.find((t) => t.id === r.id);
  const px = (t: Us) => box.left - scroll.scrollLeft + (t / SECOND) * zoom;
  const hit: DropHit = { track: r.id, band };
  const c = track?.clips.find((c) => x >= px(c.start) && x < px(clipEnd(c)));
  if (c && band === 'body') {
    const w = px(clipEnd(c)) - px(c.start), e = Math.min(12, w / 4);
    hit.clip = { id: c.id, zone: x < px(c.start) + e ? 'before' : x >= px(clipEnd(c)) - e ? 'after' : 'replace' };
  }
  const f = (SECOND * p.stage.fps.den) / p.stage.fps.num;
  let best = 24;
  track?.clips.forEach((n, k) => {
    const prev = track.clips[k - 1];
    if (!prev || Math.abs(clipEnd(prev) - n.start) > f) return;
    const d = Math.abs(px(n.start) - x);
    if (d <= best) { best = d; hit.cut = n.id; }
  });
  return { at, hit };
}

export async function dropMedia(store: EditorStore, items: MediaItem[], x: number, y: number, h = dropHitAt(store, x, y)): Promise<void> {
  let at = h?.at ?? store.state.playhead;
  const hit: DropHit = h ? { ...h.hit } : { track: null, band: 'body' };
  if (items.length > 1 && hit.clip?.zone === 'replace') delete hit.clip;
  const group = 'drop-' + crypto.randomUUID();
  const initial = store.state.project;
  if (!initial) return;
  const ops: Op[] = [];
  let previous: { track: string; sound: boolean; insert: boolean } | null = null;
  let n = 0;
  for (const [i, m] of items.entries()) {
    const p = initial;
    let got: Dropped;
    try { got = dropOps(p as unknown as ApiProject, { from: 'media', item: m }, at, i ? { ...hit, clip: undefined } : hit, () => `${group}-${n++}`); }
    catch (e) { return store.say(typeof e === 'object' && e && 'message' in e ? String((e as { message: unknown }).message) : String(e)); }
    if ('replace' in got) return store.set({ popup: { kind: 'replace', clip: got.replace.clip, source: got.replace.source as never, x, y } });
    const batch = got.ops as unknown as Op[];
    const placed = batch.find((o) => o.op === 'add_clip' || o.op === 'insert_clip');
    if (!placed) return store.say(translate('editor.tl.cantDrop'));
    const sound = m.kind === 'audio';
    if (previous && previous.sound === sound) {
      const clip: Clip = { ...placed.clip, id: '', src_in: placed.clip.src_in ?? 0, start: at };
      if (previous.insert) ops.push({ op: 'insert_clip', track: previous.track, at, clip });
      else ops.push({ op: 'paste', track: previous.track, at, clips: [clip] });
    } else {
      ops.push(...batch.filter((o) => !i || o.op !== 'set_project'));
      previous = { track: placed.track, sound, insert: placed.op === 'insert_clip' };
      if (placed.op === 'insert_clip') at = placed.at;
      else if (p.settings.magnet && p.tracks.some((tr) => tr.id === placed.track && tr.main)) {
        const main = p.tracks.find((tr) => tr.main)!;
        at = [0, ...main.clips.map(clipEnd)].reduce((a, b) => Math.abs(a - at) <= Math.abs(b - at) ? a : b);
      } else at = placed.clip.start;
    }
    at += placed.clip.src_out - (placed.clip.src_in ?? 0);
  }
  await store.apply(ops, group);
}

let peeked: Dragged | null = null;
if (typeof window !== 'undefined') {
  addEventListener('dragstart', (e) => { try { const raw = e.dataTransfer?.getData(DRAG_TYPE); peeked = raw ? JSON.parse(raw) as Dragged : null; } catch { peeked = null; } });
  addEventListener('dragend', () => { peeked = null; });
}

interface DropMark { ring?: string; ringKind?: 'replace' | 'look'; laneY?: number; cutX?: number; bad?: boolean }

export function ownHeight(t: Track, main: boolean): number {
  if (main) return 60;
  if (t.kind === 'video') return 42;
  if (t.kind === 'audio') return 34;
  return 24;
}
export const TRACK_SIZES = { small: 0.6, medium: 1, large: 1.75 } as const;
const sized = (own: number, k: number) => Math.round(Math.max(TRACK_MIN, Math.min(TRACK_MAX, own * k)));

export interface Row { track: Track; y: number; h: number; main: boolean }
export interface Geo { rows: Row[]; xOf: (t: Us) => number; rowOf: (trackId: string) => Row | undefined; zoom: number }

type Drag =
  | { kind: 'press'; id: string; x0: number; y0: number; add: boolean; copy: boolean }
  | { kind: 'move'; ids: string[]; primary: string; x0: number; y0: number; dt: Us; row: number | 'above' | 'below'; snap: Us[]; at: Us | null; copy: boolean; insert: boolean }
  | { kind: 'kf'; clip: string; at: Us; x0: number; dt: Us; moved: boolean }
  | { kind: 'trans'; clip: string; x0: number; len: Us; moved: boolean }
  | { kind: 'trim'; id: string; alone: boolean; edge: 'start' | 'end'; x0: number; dt: Us; snap: Us[]; at: Us | null }
  | { kind: 'scrub' }
  | { kind: 'empty'; x0: number; y0: number; add: boolean }
  | { kind: 'box'; x0: number; y0: number; x: number; y: number; add: boolean; base: string[] };

function kfsAt(c: Clip, at: Us, tol: Us) {
  return Object.entries(c.keyframes ?? {}).flatMap(([prop, ks]) => ks.filter((k) => Math.abs(k.at - at) < tol).map((k) => ({ prop, k })));
}

function layout(p: Project, viewH: number, trackH: Record<string, number>, oldTrackH: Record<string, number>): { rows: Row[]; height: number } {
  const { above, main, below } = lanes(p);
  const list: [Track, boolean][] = [...above.map((t): [Track, boolean] => [t, false]), ...(main ? [[main, true] as [Track, boolean]] : []), ...below.map((t): [Track, boolean] => [t, false])];
  const laneHeight = (t: Track, isMain: boolean) => trackH[t.id] ?? t.height ?? oldTrackH[t.id] ?? ownHeight(t, isMain);
  const aboveH = above.reduce((s, t) => s + laneHeight(t, false) + GAP, 0);
  const mainH = main ? laneHeight(main, true) : 0;
  let y = Math.max(10, Math.round(viewH / 2 - aboveH - mainH / 2));
  const rows = list.map(([track, isMain]) => { const h = laneHeight(track, isMain); const r = { track, y, h, main: isMain }; y += h + GAP; return r; });
  return { rows, height: Math.max(viewH, y + 40) };
}

const STEPS = [1 / 30, 2 / 30, 5 / 30, 10 / 30, 0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600];
function rulerLabel(s: number, step: number): string {
  const mm = String(Math.floor(s / 60)).padStart(2, '0'), ss = String(Math.floor(s % 60)).padStart(2, '0');
  if (step >= 1 || Math.abs(s - Math.round(s)) < 1e-6) return `${mm}:${ss}`;
  return `${Math.round((s % 1) * 30)}f`;
}

function Ruler({ zoom, left, width, project, onDown, onMarker, onMenu }: { zoom: number; left: number; width: number; project: Project; onDown: (e: React.PointerEvent) => void; onMarker: (id: string, at: Us, panel: [number, number] | null) => void; onMenu?: (e: React.MouseEvent) => void }) {
  const t = useT(), store = useStore();
  const dragMarker = (e: React.PointerEvent<HTMLButtonElement>, id: string, at: Us) => {
    e.stopPropagation();
    if (e.button !== 0) return;
    const el = e.currentTarget, start = e.clientX;
    capture(el, e.pointerId);
    let delta = 0;
    const move = (ev: PointerEvent) => {
      delta = Math.max(-at, Math.round((ev.clientX - start) * SECOND / zoom));
      el.style.transform = 'translateX(' + delta / SECOND * zoom + 'px)';
    };
    const up = (ev: PointerEvent) => {
      el.removeEventListener('pointermove', move); el.removeEventListener('pointerup', up); el.removeEventListener('pointercancel', up);
      el.style.transform = '';
      if (ev.type === 'pointercancel') return;
      if (Math.abs(delta * zoom / SECOND) >= 3) void store.apply([{ op: 'set_marker', marker: id, at: at + delta }]);
      else onMarker(id, at, null);
    };
    el.addEventListener('pointermove', move); el.addEventListener('pointerup', up); el.addEventListener('pointercancel', up);
  };
  const step = STEPS.find((s) => s * zoom >= 80) ?? 600;
  const minor = step / (step >= 1 && step % 5 === 0 ? 5 : step >= 1 ? 2 : 2);
  const from = Math.floor(left / zoom / step) * step;
  const to = (left + width) / zoom;
  const ticks: React.ReactNode[] = [];
  for (let s = from; s <= to + step; s += minor) {
    const major = Math.abs(s / step - Math.round(s / step)) < 1e-6;
    const x = s * zoom - left;
    ticks.push(<i key={s.toFixed(4)} className={major ? 'ed-tick ed-tick-major' : 'ed-tick'} style={{ left: x }}>{major && <span>{rulerLabel(s, step)}</span>}</i>);
  }
  return (
    <div className="ed-ruler" onPointerDown={onDown} data-testid="ruler" onContextMenu={onMenu}>
      {ticks}
      {project.markers?.map((m) => (
        <button key={m.id} type="button" className="ed-marker" style={{ left: (m.at / SECOND) * zoom - left, ...(m.color ? { '--tl-marker': m.color } : {}) }} data-marker={m.id}
          title={t('editor.tl.markerTip', { name: m.label || t('editor.tl.marker') })} aria-label={t('editor.tl.markerLabel', { name: m.label ? t('editor.tl.quoted', { name: m.label }) : '' })}
          onPointerDown={(e) => dragMarker(e, m.id, m.at)}
          onKeyDown={(e) => { if (e.key === 'Enter') { const box = e.currentTarget.getBoundingClientRect(); onMarker(m.id, m.at, [box.left, box.bottom]); } }}
          onDoubleClick={(e) => onMarker(m.id, m.at, [e.clientX, e.clientY + 12])}
          onContextMenu={(e) => { e.preventDefault(); onMarker(m.id, m.at, [e.clientX, e.clientY + 12]); }} />
      ))}
    </div>
  );
}

const KIND_ICON = { video: ImageIcon, text: Type, sticker: Sticker, effect: Sparkles, audio: Music, caption: Captions } as const;
const KIND_NAME: Record<Track['kind'], Key> = { video: 'editor.trackKind.video', text: 'editor.trackKind.text', sticker: 'editor.trackKind.sticker', effect: 'editor.trackKind.effect', audio: 'editor.trackKind.audio', caption: 'editor.trackKind.caption' };

function Head({ row, apply, onCover, onMove }: { row: Row; apply: (ops: Op[]) => void; onCover: (at: DOMRect) => void; onMove: (track: string, onto: string) => void }) {
  const tx = useT();
  const store = useStore();
  const t = row.track;
  const Icon = row.main ? Film : KIND_ICON[t.kind];
  const set = (path: string, value: boolean) => apply([{ op: 'set_track', track: t.id, path, value }]);
  const name = t.name || tx(row.main ? 'editor.tl.main' : KIND_NAME[t.kind]);
  const [renaming, setRenaming] = React.useState(false);
  const [menu, setMenu] = React.useState<[number, number] | null>(null);
  const own = ownHeight(t, row.main);
  const done = React.useRef(false);
  const startRename = () => { done.current = false; setRenaming(true); };
  const rename = (v: string | null) => {
    if (done.current) return;
    done.current = true;
    setRenaming(false);
    const n = v?.trim();
    if (v === null || n === (t.name ?? '')) return;
    apply([{ op: 'set_track', track: t.id, path: '/name', value: n ?? '' }]);
  };
  const resize = (e: React.PointerEvent) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    const y0 = e.clientY, h0 = row.h;
    const move = (m: PointerEvent) => store.setTrackH(t.id, h0 + m.clientY - y0, false);
    const up = (m: PointerEvent) => { removeEventListener('pointermove', move); removeEventListener('pointerup', up); store.setTrackH(t.id, h0 + m.clientY - y0); };
    addEventListener('pointermove', move);
    addEventListener('pointerup', up);
  };
  const size = (Object.keys(TRACK_SIZES) as (keyof typeof TRACK_SIZES)[]).find((k) => sized(own, TRACK_SIZES[k]) === row.h);
  const [moving, setMoving] = React.useState(false);
  const grab = (e: React.PointerEvent) => {
    if (e.button !== 0 || t.locked || row.main || (e.target as HTMLElement).closest('button, input, [role=separator]')) return;
    const y0 = e.clientY;
    let on = false;
    const move = (m: PointerEvent) => { if (!on && Math.abs(m.clientY - y0) > 4) { on = true; setMoving(true); } };
    const up = (m: PointerEvent) => {
      removeEventListener('pointermove', move); removeEventListener('pointerup', up);
      setMoving(false);
      const onto = document.elementFromPoint(m.clientX, m.clientY)?.closest<HTMLElement>('[data-track-head]')?.dataset.trackHead;
      if (on && onto && onto !== t.id) onMove(t.id, onto);
    };
    addEventListener('pointermove', move);
    addEventListener('pointerup', up);
  };
  return (
    <div className="ed-head" data-main={row.main ? '' : undefined} style={{ top: row.y, height: row.h }} data-track-head={t.id} data-moving={moving ? '' : undefined}
      onPointerDown={grab} title={row.main ? undefined : tx('editor.track.dragTip')}
      onContextMenu={(e) => { e.preventDefault(); setMenu([e.clientX, e.clientY]); }}>
      <span className="ed-head-icon" title={name}>{row.main ? <b>{tx('editor.tl.main')}</b> : <Icon size={14} strokeWidth={1.75} />}</span>
      {renaming
        ? <input className="ed-head-input" defaultValue={t.name ?? ''} placeholder={name} aria-label={tx('editor.track.rename')} autoFocus maxLength={40} data-testid="track-name-input"
            onBlur={(e) => rename(e.currentTarget.value)} onPointerDown={(e) => e.stopPropagation()}
            onKeyDown={(e) => { e.stopPropagation(); if (e.nativeEvent.isComposing) return; if (e.key === 'Enter') rename(e.currentTarget.value); else if (e.key === 'Escape') rename(null); }} />
        : <span className="ed-head-name" title={t.locked ? tx('editor.track.lockedName', { name }) : tx('editor.track.renameTip', { name })} data-testid="track-name"
            onDoubleClick={() => { if (!t.locked) startRename(); }}>{t.name || (row.main ? '' : name)}</span>}
      <span className="ed-head-tools" data-sticky={t.locked || t.hidden || t.muted || t.solo ? '' : undefined}>
        <button type="button" title={tx(t.locked ? 'editor.tl.unlock' : 'editor.tl.lock')} aria-label={tx(t.locked ? 'editor.tl.unlock' : 'editor.tl.lock')} aria-pressed={!!t.locked} data-on={t.locked ? '' : undefined} onClick={() => set('/locked', !t.locked)}>
          {t.locked ? <Lock size={12} /> : <LockOpen size={12} />}
        </button>
        {t.kind !== 'audio' && (
          <button type="button" disabled={t.locked} title={t.locked ? tx('editor.store.locked') : tx(t.hidden ? 'editor.tl.show' : 'editor.tl.hide')} aria-label={tx(t.hidden ? 'editor.tl.show' : 'editor.tl.hide')} aria-pressed={!!t.hidden} data-on={t.hidden ? '' : undefined} onClick={() => set('/hidden', !t.hidden)}>
            {t.hidden ? <EyeOff size={12} /> : <Eye size={12} />}
          </button>
        )}
        {(t.kind === 'audio' || t.kind === 'video') && <button type="button" disabled={t.locked} title={t.locked ? tx('editor.store.locked') : tx(t.solo ? 'editor.menu.unsolo' : 'editor.menu.solo')} aria-label={tx(t.solo ? 'editor.menu.unsolo' : 'editor.menu.solo')} aria-pressed={!!t.solo} data-on={t.solo ? '' : undefined} onClick={() => set('/solo', !t.solo)}><Headphones size={12} /></button>}
        {(t.kind === 'audio' || t.kind === 'video') && (
          <button type="button" disabled={t.locked} title={t.locked ? tx('editor.store.locked') : tx(t.muted ? 'editor.tl.unmute' : 'editor.tl.mute')} aria-label={tx(t.muted ? 'editor.tl.unmute' : 'editor.tl.mute')} aria-pressed={!!t.muted} data-on={t.muted ? '' : undefined} onClick={() => set('/muted', !t.muted)}>
            {t.muted ? <VolumeX size={12} /> : <Volume2 size={12} />}
          </button>
        )}
      </span>
      {row.main && <button type="button" className="ed-cover" aria-label={tx('editor.tl.setCover')} onClick={(e) => onCover(e.currentTarget.getBoundingClientRect())} data-testid="cover"><Pencil size={12} />{tx('editor.tl.cover')}</button>}
      <i className="ed-head-resize" role="separator" aria-orientation="horizontal" aria-label={tx('editor.track.resize', { name })} aria-valuenow={row.h} tabIndex={0}
        onPointerDown={resize} onDoubleClick={() => store.setTrackH(t.id, null)} data-testid="track-resize"
        onKeyDown={(e) => { const d = e.key === 'ArrowDown' ? 4 : e.key === 'ArrowUp' ? -4 : 0; if (d) { e.preventDefault(); e.stopPropagation(); store.setTrackH(t.id, row.h + d * (e.shiftKey ? 4 : 1)); } }} />
      {menu && (
        <HeadMenu at={menu} onClose={() => setMenu(null)} items={[
          ...(Object.keys(TRACK_SIZES) as (keyof typeof TRACK_SIZES)[]).map((k): [string, () => void, boolean] => [tx(`editor.track.${k}`), () => store.setTrackH(t.id, k === 'medium' ? null : sized(own, TRACK_SIZES[k])), size === k]),
          [tx('editor.track.allHeight'), () => apply((store.state.project?.tracks ?? []).filter((x) => !x.locked && x.height !== row.h).map((x) => ({ op: 'set_track', track: x.id, path: '/height', value: row.h }))), false],
          [tx('editor.track.tidy'), () => apply((store.state.project?.tracks ?? []).filter((x) => !x.locked && !x.main && !x.clips.length).map((x) => ({ op: 'remove_track', track: x.id }))), false],
          [tx('editor.track.rename'), startRename, false, !!t.locked],
          [tx('editor.track.remove'), () => apply([{ op: 'remove_track', track: t.id }]), false, row.main || !!t.locked],
        ]} />
      )}
    </div>
  );
}

function HeadMenu({ at, items, onClose }: { at: [number, number]; items: [string, () => void, boolean, boolean?][]; onClose: () => void }) {
  return (
    <Floating at={{ x: at[0], y: at[1] }} onClose={onClose} data-testid="track-menu">
      {items.map(([label, run, on, off], i) => <button key={label} type="button" role={i < 3 ? "menuitemradio" : "menuitem"} aria-checked={i < 3 ? on : undefined} disabled={off} onClick={() => { onClose(); run(); }}>{label}</button>)}
    </Floating>
  );
}

function Playhead({ zoom, scroller, height }: { zoom: number; scroller: React.RefObject<HTMLDivElement | null>; height: number }) {
  const t = useEd((s) => s.playhead);
  const playing = useEd((s) => s.playing);
  const x = (t / SECOND) * zoom;
  React.useEffect(() => {
    const el = scroller.current;
    if (!el || !playing) return;
    const w = el.clientWidth;
    if (x > el.scrollLeft + w - 40 || x < el.scrollLeft) el.scrollLeft = Math.max(0, x - 40);
  }, [x, playing, scroller]);
  return <div className="ed-playhead" style={{ transform: `translateX(${x}px)`, height }} data-testid="playhead" data-t={t} />;
}
function PlayheadKnob({ zoom, left }: { zoom: number; left: number }) {
  const t = useEd((s) => s.playhead);
  return <div className="ed-playhead-knob" style={{ transform: `translateX(${(t / SECOND) * zoom - left}px)` }} />;
}

export function Timeline() {
  const store = useStore();
  const t = useT();
  const cmd: Commands = React.useMemo(() => commands(store), [store]);
  const navigation = useCompoundPath();
  const live = useEd((s) => s.live);
  const before = useEd((s) => s.liveBefore);
  const motion = useEd((s) => s.motion);
  const current = useEd((s) => s.project);
  const words = useEd((s) => s.wordTicks);
  const project = live && before ? before : current;
  const zoom = useEd((s) => s.zoom);
  const selection = useEd((s) => s.selection);
  const tool = useEd((s) => s.tool);
  const snapOn = useEd((s) => s.snap);
  const scroller = React.useRef<HTMLDivElement>(null);
  const hoverLine = React.useRef<HTMLDivElement>(null);
  const [view, setView] = React.useState({ left: 0, top: 0, width: 800, height: 300 });
  const [drag, drawDrag] = React.useState<Drag | null>(null);
  const dragRef = React.useRef<Drag | null>(null);
  const setDrag = (next: Drag | null) => { dragRef.current = next; drawDrag(next); };
  const [menu, setMenu] = React.useState<MenuAt | null>(null);
  const [collapsed, setCollapsed] = React.useState(false);
  const [missing, setMissing] = React.useState(() => new Set<string>());
  const horizontalAlt = React.useRef(false);
  React.useEffect(() => {
    let changed = false;
    const off = on('settings:changed', (s) => { changed = true; horizontalAlt.current = s.ui?.horizontalScroll === 'alt'; });
    void store.backend.uiGet?.('horizontalScroll').then((v) => { if (!changed) horizontalAlt.current = v === 'alt'; }, () => {});
    const receive = (e: Event) => setMissing(new Set((e as CustomEvent<string[]>).detail));
    window.addEventListener('yx-missing-media', receive);
    return () => { changed = true; off(); window.removeEventListener('yx-missing-media', receive); };
  }, [store]);
  const [dropMark, setDropMark] = React.useState<DropMark | null>(null);
  const [space, setSpace] = React.useState<SpaceAt | null>(null);
  const [items, setItems] = React.useState<ItemsAt | null>(null);
  const lastPtr = React.useRef<{ clientX: number; clientY: number; altKey: boolean } | null>(null);
  const edgeTimer = React.useRef(0);
  const gap = useEd((s) => s.gap);
  const [cover, setCover] = React.useState<DOMRect | null>(null);
  const [nestWhy, setNestWhy] = React.useState<string | null>(null);
  React.useEffect(() => {
    const off = () => {
      setDropMark(null);
      setNestWhy(null);
      if (hoverLine.current) hoverLine.current.style.display = 'none';
    };
    addEventListener('dragend', off);
    addEventListener('drop', off);
    return () => { removeEventListener('dragend', off); removeEventListener('drop', off); };
  }, []);
  React.useEffect(() => {
    const cancel = () => {
      const d = dragRef.current;
      if (!d) return;
      clearInterval(edgeTimer.current);
      edgeTimer.current = 0;
      if (d.kind === 'scrub') store.scrubEnd();
      if (d.kind === 'box') store.set({ selection: d.base });
      setDrag(null);
    };
    const escape = (e: KeyboardEvent) => {
      if (!dragRef.current || e.key !== 'Escape' || e.isComposing) return;
      e.preventDefault();
      cancel();
    };
    addEventListener('keydown', escape, true);
    addEventListener('blur', cancel);
    return () => { removeEventListener('keydown', escape, true); removeEventListener('blur', cancel); };
  }, [store]);
  const peekRaf = React.useRef(0);
  const peekWant = React.useRef<Us | null>(null);
  const range = useEd((s) => s.range);

  const zoomer: Zoomer = React.useMemo(() => ({
    zoomIn: () => zoomBy(store, 1.4),
    zoomOut: () => zoomBy(store, 1 / 1.4),
    fit() {
      const el = scroller.current, p = store.state.project;
      const secs = p ? projectEnd(p) / SECOND : 0;
      if (!el || secs <= 0) return;
      store.set({ zoom: Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, (el.clientWidth - 24) / secs)) });
      el.scrollLeft = 0;
    },
  }), [store]);
  useTimelineKeys(store, cmd, zoomer);

  React.useLayoutEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const measure = () => setView({ left: el.scrollLeft, top: el.scrollTop, width: el.clientWidth, height: el.clientHeight });
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    const onScroll = measure;
    el.addEventListener('scroll', onScroll, { passive: true });
    const onWheel = (e: WheelEvent) => {
      if (!(e.metaKey || e.ctrlKey)) {
        if ((horizontalAlt.current ? e.altKey : e.shiftKey) && e.deltaY) { e.preventDefault(); el.scrollLeft += e.deltaY; }
        return;
      }
      e.preventDefault();
      const z0 = store.state.zoom, z = Math.min(600, Math.max(2, z0 * Math.exp(-e.deltaY * 0.01)));
      const px = e.clientX - el.getBoundingClientRect().left;
      const t = (el.scrollLeft + px) / z0;
      store.set({ zoom: z });
      requestAnimationFrame(() => { el.scrollLeft = t * z - px; });
    };
    el.addEventListener('wheel', onWheel, { passive: false });
    return () => { ro.disconnect(); el.removeEventListener('scroll', onScroll); el.removeEventListener('wheel', onWheel); };
  }, [store, !!project]); // eslint-disable-line react-hooks/exhaustive-deps

  const fitted = React.useRef(false);
  React.useEffect(() => {
    const el = scroller.current;
    if (fitted.current || !project || !el || el.clientWidth < 50) return;
    fitted.current = true;
    const secs = projectEnd(project) / SECOND;
    if (secs > 0) store.set({ zoom: Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, (el.clientWidth * 0.8) / secs)) });
  }, [project, store, view.width]);

  const trackH = useEd((s) => s.trackH), oldTrackH = useEd((s) => s.oldTrackH);
  const scene = React.useMemo(() => (project ? layout(project, view.height, trackH, oldTrackH) : { rows: [], height: view.height }), [project, view.height, trackH, oldTrackH]);
  const { rows } = scene;
  const geo: Geo = React.useMemo(() => ({ rows, zoom, xOf: (t: Us) => (t / SECOND) * zoom, rowOf: (id: string) => rows.find((r) => r.track.id === id) }), [rows, zoom]);
  const liveLayout = React.useMemo(() => live && live.project !== project
    ? layout(live.project, view.height, trackH, oldTrackH) : scene,
  [live, project, view.height, trackH, oldTrackH, scene]);

  const end = project ? projectEnd(project) : 0;
  const extent = live && live.project !== project ? Math.max(end, projectEnd(live.project)) : end;
  const contentW = Math.max(view.width, ((extent / SECOND) + 30) * zoom);
  React.useLayoutEffect(() => {
    const el = scroller.current;
    if (!el || view.left + view.width <= contentW) return;
    const left = el.scrollLeft;
    if (left !== view.left) setView(v => ({ ...v, left }));
  }, [contentW, view.left, view.width]);

  if (!project) return <div className="ed-tl" />;
  const height = Math.max(scene.height, liveLayout.height);
  const toUs = (px: number) => Math.round((px / zoom) * SECOND);
  const sel = new Set(selection);

  const localX = (clientX: number) => clientX - scroller.current!.getBoundingClientRect().left + scroller.current!.scrollLeft;
  const localY = (clientY: number) => clientY - scroller.current!.getBoundingClientRect().top + scroller.current!.scrollTop;
  const rowAt = (y: number): number | 'above' | 'below' => {
    const i = rows.findIndex((r) => y >= r.y - GAP / 2 && y < r.y + r.h + GAP / 2);
    if (i >= 0) return i;
    return rows.length && y < rows[0]!.y ? 'above' : 'below';
  };
  const snapPts = (exclude: string[], then: (pts: Us[]) => void) => {
    if (!store.state.snap) return;
    store.backend.snapPoints(project, exclude).then((pts) => then([...pts, store.state.playhead]), () => {});
  };

  const peekAt = (t: Us) => {
    peekWant.current = t;
    if (peekRaf.current) return;
    peekRaf.current = window.setTimeout(() => { peekRaf.current = 0; if (peekWant.current !== null) store.peek(peekWant.current); }, 30);
  };
  const peekStop = () => { peekWant.current = null; clearTimeout(peekRaf.current); peekRaf.current = 0; store.peekEnd(); };
  const stopEdgeScroll = () => { clearInterval(edgeTimer.current); edgeTimer.current = 0; };
  const edgeScroll = (clientX: number) => {
    const el = scroller.current, d = dragRef.current;
    if (!el || !d || !['move', 'trim', 'box', 'kf'].includes(d.kind)) return stopEdgeScroll();
    const b = el.getBoundingClientRect(), near = clientX < b.left + 40 ? -1 : clientX > b.right - 40 ? 1 : 0;
    if (!near) return stopEdgeScroll();
    if (edgeTimer.current) return;
    edgeTimer.current = window.setInterval(() => {
      const p = lastPtr.current, el2 = scroller.current;
      if (!p || !el2 || !dragRef.current) return stopEdgeScroll();
      const bb = el2.getBoundingClientRect(), into = p.clientX < bb.left + 40 ? p.clientX - bb.left - 40 : p.clientX > bb.right - 40 ? p.clientX - bb.right + 40 : 0;
      if (!into) return stopEdgeScroll();
      el2.scrollLeft = Math.max(0, el2.scrollLeft + Math.sign(into) * Math.min(30, 4 + Math.abs(into) / 2));
      el2.dispatchEvent(new PointerEvent('pointermove', { bubbles: true, clientX: p.clientX, clientY: p.clientY, altKey: p.altKey }));
    }, 30);
  };

  const moveTrack = (id: string, onto: string) => {
    const from = project.tracks.find((x) => x.id === id), to = project.tracks.find((x) => x.id === onto);
    if (!from || !to) return;
    if (from.locked || to.locked) return store.say(t('editor.store.locked'));
    if (to.main || from.main || (from.kind === 'audio') !== (to.kind === 'audio')) return store.say(t('editor.track.cantMove'));
    void store.apply([{ op: 'move_track', track: id, to: project.tracks.indexOf(to) }]);
  };

  const onLanesDown = (e: React.PointerEvent) => {
    if (e.button !== 0 || live) return;
    const target = e.target as HTMLElement;
    const clipEl = target.closest<HTMLElement>('[data-clip-id]');
    const x = localX(e.clientX), y = localY(e.clientY);
    if (store.state.gap) store.set({ gap: null });
    if (target.closest('.ed-playhead')) { setDrag({ kind: 'scrub' }); capture(e.currentTarget, e.pointerId); return; }
    if (!clipEl) { setDrag({ kind: 'empty', x0: x, y0: y, add: e.shiftKey || e.metaKey }); capture(e.currentTarget as HTMLElement, e.pointerId); return; }
    const id = clipEl.dataset.clipId!;
    const hit = findClip(project, id);
    if (target.dataset.trans !== undefined) {
      target.focus({ preventScroll: true });
      if (hit?.track.locked || !hit?.clip.transition) { store.select(id); store.set({ focus: 'transition' }); return; }
      capture(e.currentTarget as HTMLElement, e.pointerId);
      setDrag({ kind: 'trans', clip: id, x0: x, len: hit.clip.transition.duration, moved: false });
      return;
    }
    if (target.dataset.kf !== undefined && hit && !hit.track.locked) {
      capture(e.currentTarget as HTMLElement, e.pointerId);
      setDrag({ kind: 'kf', clip: id, at: Number(target.dataset.kf), x0: x, dt: 0, moved: false });
      return;
    }
    if (!hit || hit.track.locked) {
      const add = e.shiftKey || e.metaKey;
      const same = store.state.selection[0] === id;
      store.select(id, add);
      if (!add && same && hit && (hit.clip.source.type === 'text' || hit.clip.source.type === 'cue') && store.state.selection[0] === id) {
        dispatchEvent(new CustomEvent('yx-open-tab', { detail: 'text' }));
      }
      return;
    }
    if (tool === 'split') { store.apply([{ op: 'split', clip: id, at: toUs(x) }]); return; }
    capture(e.currentTarget as HTMLElement, e.pointerId);
    const edge = target.dataset.edge as 'start' | 'end' | undefined;
    if (edge) {
      if (!sel.has(id)) store.select(id);
      const d: Drag = { kind: 'trim', id, alone: e.altKey, edge, x0: x, dt: 0, snap: [], at: null };
      setDrag(d);
      snapPts([id], (pts) => d.snap.push(...pts));
      return;
    }
    const add = e.shiftKey || e.metaKey;
    if (!sel.has(id) || add) store.select(id, add);
    setDrag({ kind: 'press', id, x0: x, y0: y, add, copy: e.altKey });
  };

  const onLanesMove = (e: React.PointerEvent) => {
    const x = localX(e.clientX), y = localY(e.clientY);
    if (hoverLine.current) {
      const show = tool === 'split' || store.state.previewAxis;
      hoverLine.current.style.display = show && !drag ? 'block' : 'none';
      hoverLine.current.style.transform = `translateX(${x}px)`;
      if (store.state.previewAxis && !drag) peekAt(toUs(x));
    }
    let d = dragRef.current;
    if (!d) return;
    lastPtr.current = { clientX: e.clientX, clientY: e.clientY, altKey: e.altKey };
    edgeScroll(e.clientX);
    if (d.kind === 'scrub') { store.scrub(toUs(x)); return; }
    if (d.kind === 'kf') {
      const c = findClip(project, d.clip)!.clip, t0 = kfTime(c, d.at);
      const dt = Math.max(c.start - t0, Math.min(clipEnd(c) - t0, toUs(x - d.x0)));
      if (!d.moved && Math.abs(x - d.x0) < 3) return;
      setDrag({ ...d, dt, moved: true });
      return;
    }
    if (d.kind === 'trans') {
      if (!d.moved && Math.abs(x - d.x0) < 3) return;
      const c = findClip(project, d.clip)!, prev = c.track.clips[c.track.clips.indexOf(c.clip) - 1];
      const most = Math.min(clipLen(c.clip), prev ? clipLen(prev) : Infinity), f = frameUs(project);
      const len = Math.max(f, Math.min(most, Math.round((c.clip.transition!.duration + 2 * toUs(x - d.x0)) / f) * f));
      setDrag({ ...d, len, moved: true });
      return;
    }
    if (d.kind === 'empty' || d.kind === 'box') {
      if (d.kind === 'empty' && Math.hypot(x - d.x0, y - d.y0) < 4) return;
      const base = d.kind === 'box' ? d.base : d.add ? store.state.selection : [];
      const box = { kind: 'box' as const, x0: d.x0, y0: d.y0, x, y, add: d.add, base };
      setDrag(box);
      const [x1, x2] = [Math.min(x, d.x0), Math.max(x, d.x0)], [y1, y2] = [Math.min(y, d.y0), Math.max(y, d.y0)];
      const hit = rows.filter((r) => !r.track.locked && r.y < y2 && r.y + r.h > y1)
        .flatMap((r) => r.track.clips.filter((c) => (c.start / SECOND) * zoom < x2 && (clipEnd(c) / SECOND) * zoom > x1).map((c) => c.id));
      store.set({ selection: [...new Set([...base, ...hit])] });
      return;
    }
    if (d.kind === 'press') {
      if (Math.hypot(x - d.x0, y - d.y0) < 4) return;
      const ids = store.state.selection.filter((s) => !findClip(project, s)?.track.locked);
      if (!ids.includes(d.id)) return;
      const snap: Us[] = [];
      snapPts(ids, (pts) => snap.push(...pts));
      d = { kind: 'move', ids, primary: d.id, copy: d.copy, insert: !d.copy && e.altKey, x0: d.x0, y0: d.y0, dt: 0, row: rowAt(d.y0), snap, at: null };
    }
    if (d.kind === 'move') {
      const c = findClip(project, d.primary)!.clip;
      let dt = toUs(x - d.x0);
      const minStart = Math.min(...d.ids.map((id) => findClip(project, id)!.clip.start));
      dt = Math.max(dt, -minStart);
      let at: Us | null = null;
      if (snapOn && d.snap.length) {
        const lim = toUs(SNAP_PX);
        const a = nearest(d.snap, c.start + dt, lim), b = nearest(d.snap, clipEnd(c) + dt, lim);
        if (a !== null && (b === null || Math.abs(a - c.start - dt) <= Math.abs(b - clipEnd(c) - dt))) { dt = a - c.start; at = a; }
        else if (b !== null) { dt = b - clipEnd(c); at = b; }
      }
      setDrag({ ...d, dt, at, row: d.ids.length === 1 ? rowAt(y) : d.row, insert: !d.copy && e.altKey });
      return;
    }
    if (d.kind === 'trim') {
      const c = findClip(project, d.id)!.clip;
      let dt = toUs(x - d.x0);
      const minLen = frameUs(project);
      const speed = c.speed && 'constant' in c.speed ? c.speed.constant : 1;
      const dur = 'duration' in c.source && c.source.duration ? c.source.duration : Infinity;
      const still = !('duration' in c.source);
      if (d.edge === 'start') {
        dt = Math.min(dt, clipLen(c) - minLen);
        if (!still) dt = Math.max(dt, -c.src_in / speed);
        dt = Math.max(dt, -c.start);
      } else {
        dt = Math.max(dt, minLen - clipLen(c));
        if (!still) dt = Math.min(dt, (dur - c.src_out) / speed);
      }
      let at: Us | null = null;
      if (snapOn && d.snap.length) {
        const edgeT = (d.edge === 'start' ? c.start : clipEnd(c)) + dt;
        const s = nearest(d.snap, edgeT, toUs(SNAP_PX));
        if (s !== null) { dt += s - edgeT; at = s; }
      }
      setDrag({ ...d, dt, at });
    }
  };

  const onLanesUp = (e?: React.PointerEvent) => {
    const d = dragRef.current;
    setDrag(null);
    stopEdgeScroll();
    if (d?.kind === 'scrub') store.scrubEnd();
    if (d?.kind === 'empty') {
      if (!d.add) store.select(null);
      store.seek(toUs(d.x0));
      const ri = rowAt(d.y0), row = typeof ri === 'number' ? rows[ri]!.track : null, t = toUs(d.x0);
      const g = row && !row.locked ? gapsOf(row).find(([a, b]) => t >= a && t < b) : undefined;
      if (g && row && !store.state.selection.length) store.set({ gap: { track: row.id, from: g[0], to: g[1] } });
    }
    if (d?.kind === 'kf') {
      const c = findClip(project, d.clip)!.clip, t0 = kfTime(c, d.at);
      if (!d.moved) return store.seek(t0);
      if (!d.dt) return;
      const f = frameUs(project), to = Math.round((t0 + d.dt) / f) * f;
      const ks = kfsAt(c, d.at, 1).filter(({ prop }) => prop !== 'volume');
      return void store.apply(ks.flatMap(({ prop, k }): Op[] => [
        { op: 'remove_keyframe', clip: c.id, prop: prop as never, at: t0 },
        { op: 'set_keyframe', clip: c.id, prop: prop as never, at: Math.max(c.start, Math.min(clipEnd(c), to)), value: k.value, ...(k.ease ? { ease: k.ease as never } : {}) },
      ]));
    }
    if (d?.kind === 'trans') {
      const c = findClip(project, d.clip)!.clip;
      if (!d.moved) { store.select(d.clip); store.set({ focus: 'transition' }); return; }
      if (d.len !== c.transition!.duration) void store.apply([{ op: 'add_transition', clip: c.id, kind: c.transition!.kind, duration: d.len }]);
      return;
    }
    if (d?.kind === 'press') {
      if (d.add || d.copy || store.state.selection[0] !== d.id) return;
      const type = findClip(project, d.id)?.clip.source.type;
      if (type === 'text' || type === 'cue') dispatchEvent(new CustomEvent('yx-open-tab', { detail: 'text' }));
      return;
    }
    if (!d || d.kind === 'scrub' || d.kind === 'empty' || d.kind === 'box') return;
    if (d.kind === 'trim') {
      if (!d.dt) return;
      const c = findClip(project, d.id)!.clip;
      const trim: Op = { op: 'trim', clip: d.id, edge: d.edge, to: Math.round((d.edge === 'start' ? c.start : clipEnd(c)) + d.dt) };
      const group = d.alone && c.link ? project.tracks.flatMap((t) => t.clips.filter((o) => o.link === c.link).map((o) => o.id)) : [];
      void store.apply(group.length > 1 ? [{ op: 'unlink', clips: [d.id] }, trim, { op: 'link', clips: group }] : [trim]);
      return;
    }
    const from = findClip(project, d.primary)!;
    const fromRow = rows.findIndex((r) => r.track.id === from.track.id);
    let ops: Op[] = [];
    let track: string | undefined;
    if (d.row === 'above' || d.row === 'below') {
      if (d.ids.length === 1 && (d.row === 'above' ? from.track.kind !== 'audio' : from.track.kind === 'audio')) {
        track = `t${Date.now().toString(36)}`;
        ops.push({ op: 'add_track', kind: from.track.kind, id: track });
      }
    } else if (d.row !== fromRow) {
      const target = rows[d.row]!.track;
      if (target.locked) return store.say(t('common.ops.locked'));
      if (!canHold(target, from.clip)) return store.say(t('editor.tl.cantDrop'));
      track = target.id;
    }
    if (d.copy && (d.dt || track)) {
      const cs = d.ids.map((id) => findClip(project, id)!.clip);
      const first = Math.min(...cs.map((c) => c.start));
      const to = track ?? (typeof d.row === 'number' && canHold(rows[d.row]!.track, from.clip) && !rows[d.row]!.track.locked ? rows[d.row]!.track.id : from.track.id);
      const fresh = ops.filter((o) => o.op === 'add_track');
      return void cmd.pasteClips([...fresh], to, first + d.dt, cs);
    }
    if (!d.dt && !track) return;
    if (d.ids.length === 1 && !ops.length && typeof d.row === 'number') {
      const target = rows[d.row]!.track, start = from.clip.start + d.dt;
      if (e?.altKey ?? d.insert) return void store.apply(moveInto(from.clip, from.track, target, start, true));
      if (!(target.main && project.settings.magnet) && target.clips.some((c) => c.id !== from.clip.id && c.start < start + clipLen(from.clip) && clipEnd(c) > start)) {
        track = crypto.randomUUID();
        ops.push({ op: 'add_track', kind: target.kind, id: track, at: project.tracks.indexOf(target) + 1 });
      }
    }
    ops = ops.concat(d.ids.map((id): Op => {
      const c = findClip(project, id)!.clip;
      return id === d.primary && track ? { op: 'move', clip: id, start: c.start + d.dt, track } : { op: 'move', clip: id, start: c.start + d.dt };
    }));
    store.apply(ops);
  };

  const onRulerDown = (e: React.PointerEvent) => {
    if (e.button !== 0) return;
    const el = e.currentTarget as HTMLElement;
    capture(el, e.pointerId);
    const left = el.getBoundingClientRect().left;
    const at = (cx: number) => Math.round(((cx - left + view.left) / zoom) * SECOND);
    const start = at(e.clientX);
    if (!e.shiftKey) store.seek(start);
    const move = (ev: PointerEvent) => e.shiftKey ? store.setRange(start, at(ev.clientX)) : store.scrub(at(ev.clientX));
    const up = () => { el.removeEventListener('pointermove', move); el.removeEventListener('pointerup', up); el.removeEventListener('pointercancel', up); store.scrubEnd(); };
    el.addEventListener('pointercancel', up);
    el.addEventListener('pointermove', move);
    el.addEventListener('pointerup', up);
  };

  const onContext = (e: React.MouseEvent) => {
    const clipEl = (e.target as HTMLElement).closest<HTMLElement>('[data-clip-id]');
    if (live) return;
    const kfEl = (e.target as HTMLElement).closest<HTMLElement>('[data-kf], [data-volume-key]');
    if (kfEl && clipEl) {
      e.preventDefault();
      const c = findClip(project, clipEl.dataset.clipId!);
      if (!c || c.track.locked) return;
      const volume = kfEl.dataset.volumeKey !== undefined;
      const at = Number(kfEl.dataset.volumeKey ?? kfEl.dataset.kf), t0 = kfTime(c.clip, at);
      const ks = kfsAt(c.clip, at, 1).filter(({ prop }) => (prop === 'volume') === volume);
      const ease = (name: string) => () => store.apply(ks.map(({ prop, k }): Op => ({ op: 'set_keyframe', clip: c.clip.id, prop: prop as never, at: t0, value: k.value, ease: name as never })));
      setItems({ x: e.clientX, y: e.clientY, testid: 'kf-menu', items: [
        [t('editor.kf.copy'), () => {
          const play = store.state.playhead;
          const dest = play >= c.clip.start && play <= clipEnd(c.clip) && Math.abs(play - t0) >= frameUs(project) / 2
            ? play : t0 + frameUs(project) <= clipEnd(c.clip) ? t0 + frameUs(project) : Math.max(c.clip.start, t0 - frameUs(project));
          return store.apply(ks.map(({ prop, k }): Op => ({ op: 'set_keyframe', clip: c.clip.id, prop: prop as never, at: dest, value: k.value, ...(k.ease ? { ease: k.ease as never } : {}) })));
        }],
        [t('editor.kf.remove'), () => store.apply(ks.map(({ prop }): Op => ({ op: 'remove_keyframe', clip: c.clip.id, prop: prop as never, at: t0 })))],
        [t('editor.kf.linear'), ease('linear')], [t('editor.kf.easeIn'), ease('ease_in')], [t('editor.kf.easeOut'), ease('ease_out')], [t('editor.kf.easeInOut'), ease('ease_in_out')], [t('editor.kf.hold'), ease('hold')],
      ] });
      return;
    }
    if (clipEl && (e.target as HTMLElement).dataset.trans !== undefined) {
      e.preventDefault();
      const id = clipEl.dataset.clipId!;
      if (findClip(project, id)?.track.locked) return store.say(t('editor.store.locked'));
      setItems({ x: e.clientX, y: e.clientY, testid: 'trans-menu', items: [[t('editor.trans.remove'), () => store.apply([{ op: 'remove_transition', clip: id }])]] });
      return;
    }
    if (!clipEl) {
      e.preventDefault();
      const ri = rowAt(localY(e.clientY)), row = typeof ri === 'number' ? rows[ri]!.track : null, at = toUs(localX(e.clientX));
      setSpace({ x: e.clientX, y: e.clientY, at, track: row?.id ?? null });
      return;
    }
    e.preventDefault();
    const id = clipEl.dataset.clipId!;
    if (!sel.has(id)) store.select(id);
    setMenu({ x: e.clientX, y: e.clientY, clip: id });
  };

  const stamp = Date.now().toString(36);
  let nid = 0;
  const landing = (d: Dragged, x: number, y: number): { at: Us; hit: DropHit; got?: Dropped; err?: string } | null => {
    const h = dropHitAt(store, x, y);
    if (!h) return null;
    try { return { ...h, got: dropOps(project as unknown as ApiProject, d, h.at, h.hit, () => `t${stamp}${nid++}`) }; }
    catch (err) { return { ...h, err: typeof err === 'object' && err && 'message' in err ? String((err as { message: unknown }).message) : t('editor.tl.cantDrop') }; }
  };
  const markOf = (l: NonNullable<ReturnType<typeof landing>>): DropMark => {
    if (l.err || !l.got) return { bad: true };
    if ('replace' in l.got) return { ring: l.got.replace.clip, ringKind: 'replace' };
    const ops = l.got.ops as Op[], first = ops.find((op) => op.op !== 'set_project')!;
    if (first.op === 'set') return { ring: first.clip, ringKind: 'look' };
    if (first.op === 'add_transition') { const c = findClip(project, first.clip)?.clip; return c ? { cutX: (c.start / SECOND) * zoom } : {}; }
    if (first.op === 'insert_clip') return { cutX: first.at / SECOND * zoom };
    if (first.op !== 'add_track') return {};
    const row = rows.find((r) => r.track.id === l.hit.track);
    if (!row) return { laneY: l.hit.band === 'above' ? Math.max(0, (rows[0]?.y ?? 0) - 30) : (rows.at(-1)?.y ?? 0) + (rows.at(-1)?.h ?? 0) + 6 };
    const low = l.hit.band === 'below' || (l.hit.band === 'body' && row.track.kind === 'audio');
    return { laneY: low ? row.y + row.h - 11 : row.y - 11 };
  };
  const onDragOver = (e: React.DragEvent) => {
    if (!live && e.dataTransfer.types.includes(TL_DRAG)) {
      const ri = rowAt(localY(e.clientY)), row = typeof ri === 'number' ? rows[ri]!.track : null;
      const why = row?.locked ? t('editor.store.locked') : whyNotNest(project, draggedTab() ?? '');
      if (why !== nestWhy) setNestWhy(why);
      if (why) { e.dataTransfer.dropEffect = 'none'; if (hoverLine.current) hoverLine.current.style.display = 'none'; return; }
      e.preventDefault();
      e.dataTransfer.dropEffect = 'copy';
      if (hoverLine.current) { hoverLine.current.style.display = 'block'; hoverLine.current.style.transform = `translateX(${localX(e.clientX)}px)`; }
      return;
    }
    if (live || !e.dataTransfer.types.includes(DRAG_TYPE)) return;
    e.preventDefault();
    const l = peeked ? landing(peeked, e.clientX, e.clientY) : null;
    const m = l ? markOf(l) : {};
    e.dataTransfer.dropEffect = m.bad ? 'none' : 'copy';
    if (JSON.stringify(m) !== JSON.stringify(dropMark)) setDropMark(m);
    if (hoverLine.current) { hoverLine.current.style.display = m.ring || m.bad ? 'none' : 'block'; hoverLine.current.style.transform = `translateX(${localX(e.clientX)}px)`; }
  };
  const onDrop = (e: React.DragEvent) => {
    const tab = e.dataTransfer.getData(TL_DRAG);
    if (tab && !live) {
      e.preventDefault();
      setNestWhy(null);
      if (hoverLine.current) hoverLine.current.style.display = 'none';
      const why = whyNotNest(project, tab);
      if (why) return store.say(why);
      const ri = rowAt(localY(e.clientY)), row = typeof ri === 'number' ? rows[ri]!.track : null;
      if (row?.locked) return store.say(t('editor.store.locked'));
      store.apply([{ op: 'nest_timeline', timeline: tab, at: toUs(localX(e.clientX)), ...(row?.kind === 'video' ? { track: row.id } : {}) }]);
      return;
    }
    const raw = e.dataTransfer.getData(DRAG_TYPE);
    if (!raw || live) return;
    e.preventDefault();
    setDropMark(null);
    if (hoverLine.current) hoverLine.current.style.display = 'none';
    let d: Dragged;
    try { d = JSON.parse(raw) as Dragged; } catch { return store.say(t('editor.tl.cantDrop')); }
    const l = landing(d, e.clientX, e.clientY);
    if (!l?.got) return store.say(l?.err ?? t('editor.tl.cantDrop'));
    if ('replace' in l.got) return store.set({ popup: { kind: 'replace', clip: l.got.replace.clip, source: l.got.replace.source as never, x: e.clientX, y: e.clientY } });
    void store.apply(l.got.ops as unknown as Op[]);
  };

  const readout = (d: Drag | null): React.ReactNode => {
    const at = (t: Us, row: Row | undefined, text: string, key: string) => row ? <div key={key} className="ed-readout" style={{ left: (t / SECOND) * zoom, top: Math.max(0, row.y - 20) }} data-testid="readout">{text}</div> : null;
    const sign = (v: Us) => `${v < 0 ? '−' : '+'}${(Math.abs(v) / SECOND).toFixed(2)}s`;
    const fps = project.stage.fps.num / project.stage.fps.den;
    if (d?.kind === 'move' && (d.dt || d.row !== rowAt(d.y0))) {
      const h = findClip(project, d.primary)!, r = typeof d.row === 'number' ? rows[d.row] : geo.rowOf(h.track.id);
      return at(h.clip.start + d.dt, r, `${d.copy ? t('editor.readout.copy') : d.insert && d.ids.length === 1 ? t('editor.readout.insert') : ''}${sign(d.dt)} · ${timecode(h.clip.start + d.dt, fps)}`, 'move');
    }
    if (d?.kind === 'trim' && d.dt) {
      const h = findClip(project, d.id)!, len = clipLen(h.clip) + (d.edge === 'start' ? -d.dt : d.dt);
      return at(d.edge === 'start' ? h.clip.start + d.dt : h.clip.start, geo.rowOf(h.track.id), t('editor.readout.trim', { len: shortDur(len), d: sign(d.edge === 'start' ? -d.dt : d.dt) }), 'trim');
    }
    if (d?.kind === 'kf' && d.moved) {
      const h = findClip(project, d.clip)!, t0 = kfTime(h.clip, d.at) + d.dt, r = geo.rowOf(h.track.id);
      return [<i key="kfd" className="ed-kf ed-kf-drag" style={{ left: (t0 / SECOND) * zoom, top: r ? r.y + r.h - 10 : 0 }} />, at(t0, r, timecode(t0, fps), 'kf')];
    }
    if (d?.kind === 'trans' && d.moved) {
      const h = findClip(project, d.clip)!;
      return at(h.clip.start, geo.rowOf(h.track.id), t('editor.readout.trans', { s: (d.len / SECOND).toFixed(2) }), 'trans');
    }
    return null;
  };

  const tFrom = toUs(view.left - 200), tTo = toUs(view.left + view.width + 200);
  const moving = drag?.kind === 'move' ? drag : null;
  const trimming = drag?.kind === 'trim' ? drag : null;
  const snapAt = moving?.at ?? trimming?.at ?? null;
  const beatMarks = (project.markers ?? []).filter((m) => m.label === BEAT).map((m) => m.at);

  const rowEls = rows.map((r, ri) => {
    const [a, b] = visibleRange(r.track.clips, tFrom, tTo);
    const items: React.ReactNode[] = [];
    for (let i = a; i < b; i++) {
      const c = r.track.clips[i]!;
      let start = c.start, len = clipLen(c);
      if (trimming?.id === c.id) { if (trimming.edge === 'start') { start += trimming.dt; len -= trimming.dt; } else len += trimming.dt; }
      const ghost = !!moving?.ids.includes(c.id) && !moving.copy;
      items.push(<ClipView key={c.id} clip={c} words={c.source.type === 'video' || c.source.type === 'audio' ? words[c.source.path] : c.source.type === 'cue' ? c.source.words : undefined} x={(start / SECOND) * zoom} w={(len / SECOND) * zoom - 1} h={r.h} zoom={zoom} selected={sel.has(c.id)} missing={'path' in c.source && missing.has(c.source.path)} frame={frameUs(project)} ghost={ghost} locked={r.track.locked} drop={dropMark?.ring === c.id ? dropMark.ringKind : undefined} />);
    }
    if (moving) for (const id of moving.ids) {
      const hit = findClip(project, id)!;
      const fromRow = rows.findIndex((x) => x.track.id === hit.track.id);
      const target = id === moving.primary && typeof moving.row === 'number' && canHold(rows[moving.row]!.track, hit.clip) ? moving.row : fromRow;
      if (target !== ri) continue;
      items.push(<div key={`drag-${id}`} className="ed-drag"><ClipView clip={hit.clip} x={((hit.clip.start + moving.dt) / SECOND) * zoom} w={(clipLen(hit.clip) / SECOND) * zoom - 1} h={r.h} zoom={zoom} selected /></div>);
    }
    const beats = r.track.kind === 'audio' ? beatMarks.filter((t) => t >= tFrom && t <= tTo && r.track.clips.some((c) => c.start <= t && t <= clipEnd(c))) : [];
    return (
      <div key={r.track.id} className="ed-row" data-main={r.main ? '' : undefined} data-track={r.track.id} data-locked={r.track.locked ? '' : undefined} data-hidden={r.track.hidden ? '' : undefined} style={{ top: r.y, height: r.h }}>
        {items}
        {beats.map((t) => <i key={t} className="ed-beat" style={{ left: (t / SECOND) * zoom }} />)}
        {r.main && !r.track.clips.length && <div className="ed-empty">{t('editor.tl.empty')}</div>}
      </div>
    );
  });
  const newLane = moving && (moving.row === 'above' || moving.row === 'below') && moving.ids.length === 1
    ? <div className="ed-newlane" style={{ top: moving.row === 'above' ? Math.max(0, (rows[0]?.y ?? 0) - 30) : (rows.at(-1)?.y ?? 0) + (rows.at(-1)?.h ?? 0) + 6 }} /> : null;

  return (
    <div className="ed-tl" data-tool={tool} data-dragging={drag ? drag.kind : undefined}>
      <Toolbar cmd={cmd} zoomer={zoomer} />
      <TimelineTabs navigation={navigation} />
      <FeatureNotes />
      <div className="ed-tl-body" data-collapsed={collapsed ? '' : undefined}>
        <div className="ed-tl-corner"><button type="button" aria-label={t(collapsed ? 'editor.track.expand' : 'editor.track.collapse')} aria-expanded={!collapsed} onClick={() => setCollapsed(!collapsed)}>{collapsed ? <ChevronsRight size={14} /> : <ChevronsLeft size={14} />}</button></div>
        <div className="ed-tl-ruler-wrap">
          <Ruler zoom={zoom} left={view.left} width={view.width} project={project} onDown={onRulerDown}
            onMarker={(id, at, panel) => { store.seek(at); if (panel) store.set({ popup: { kind: 'marker', id, x: panel[0], y: panel[1] } }); }}
            onMenu={(e) => { if ((e.target as HTMLElement).closest('[data-marker]')) return; e.preventDefault(); setItems({ x: e.clientX, y: e.clientY, testid: 'ruler-menu', items: [[t('editor.menu.speedAll'), () => store.set({ popup: { kind: 'feature', name: 'yunxin.speed-all', x: e.clientX, y: e.clientY + 12 } })]] }); }} />
          {range && <div className="ed-range-ruler" title={t('editor.tl.range')} style={{ left: (range[0] / SECOND) * zoom - view.left, width: ((range[1] - range[0]) / SECOND) * zoom }} data-testid="range" />}
          {range && <div className="ed-range-tools" style={{ left: Math.max(0, Math.min(view.width - 130, range[0] / SECOND * zoom - view.left)) }}>
            <button type="button" aria-label={t('editor.space.exportRange')} onClick={() => store.onAction({ kind: 'export' })}>{t('editor.space.exportRange')}</button>
            <button type="button" aria-label={t('editor.space.clearRange')} onClick={store.clearRange}>×</button>
          </div>}
          <PlayheadKnob zoom={zoom} left={view.left} />
        </div>
        <div className="ed-tl-heads">
          <div style={{ transform: `translateY(${-view.top}px)`, height }}>
            {rows.map((r) => <Head key={r.track.id} row={r} apply={store.apply} onCover={setCover} onMove={moveTrack} />)}
          </div>
        </div>
        <div className="ed-tl-scroll" ref={scroller} onPointerDown={onLanesDown} onPointerMove={onLanesMove} onPointerUp={onLanesUp} onPointerCancel={() => { setDrag(null); store.scrubEnd(); stopEdgeScroll(); }}
          onPointerLeave={() => { if (hoverLine.current) hoverLine.current.style.display = 'none'; peekStop(); }}
          onContextMenu={onContext} onDragOver={onDragOver} onDrop={onDrop}
          onKeyDown={(e) => {
            const id = (e.target as HTMLElement).closest<HTMLElement>('[data-clip-id]')?.dataset.clipId;
            if ((e.key === 'Backspace' || e.key === 'Delete') && (e.target as HTMLElement).dataset.trans !== undefined && id) {
              e.preventDefault(); e.stopPropagation();
              if (findClip(project, id)?.track.locked) return store.say(t('editor.store.locked'));
              void store.apply([{ op: 'remove_transition', clip: id }]);
            }
          }}
          onDragLeave={(e) => { if (e.currentTarget.contains(e.relatedTarget as Node | null)) return; if (hoverLine.current) hoverLine.current.style.display = 'none'; setNestWhy(null); setDropMark(null); }}
          onDoubleClick={(e) => {
            if (tool !== 'select' || live) return;
            const el = document.elementFromPoint(e.clientX, e.clientY);
            if (el?.closest('[data-edge], [data-trans], [data-kf], [data-volume-key]')) return;
            const id = el?.closest<HTMLElement>('[data-clip-id]')?.dataset.clipId;
            if (id) void navigation.enter(id);
          }}
          data-nodrop={nestWhy ? '' : undefined} title={nestWhy ?? undefined} data-testid="lanes">
          <div className="ed-tl-content" style={{ width: contentW, height }}>
            {rowEls}
            {newLane}
            {dropMark?.laneY !== undefined && <div className="ed-newlane" style={{ top: dropMark.laneY }} data-testid="drop-lane" />}
            {dropMark?.cutX !== undefined && <div className="ed-snapline ed-drop-cut" style={{ transform: `translateX(${dropMark.cutX}px)`, height }} data-testid="drop-cut" />}
            {gap && (() => { const r = geo.rowOf(gap.track); return r ? <div className="ed-gap" style={{ left: (gap.from / SECOND) * zoom, width: ((gap.to - gap.from) / SECOND) * zoom, top: r.y, height: r.h }} data-testid="gap" title={t('editor.gap.tip')} /> : null; })()}
            {readout(drag)}
            {snapAt !== null && <div className="ed-snapline" style={{ transform: `translateX(${(snapAt / SECOND) * zoom}px)`, height }} />}
            <div className="ed-hoverline" ref={hoverLine} style={{ height }} />
            <Playhead zoom={zoom} scroller={scroller} height={height} />
            {range && <div className="ed-range" style={{ left: (range[0] / SECOND) * zoom, width: ((range[1] - range[0]) / SECOND) * zoom, height }} />}
            {drag?.kind === 'box' && <div className="ed-box" data-testid="box" style={{ left: Math.min(drag.x0, drag.x), top: Math.min(drag.y0, drag.y), width: Math.abs(drag.x - drag.x0), height: Math.abs(drag.y - drag.y0) }} />}
            {(live || motion) && <LiveLayer key={live?.revision ?? motion?.revision} change={live} motion={motion}
              geo={geo} destinations={liveLayout.rows} root={scroller} />}
          </div>
        </div>
      </div>
      {(live || motion) && <button type="button" className="ed-live-skip" onClick={store.skipLive} data-testid="live-skip">{t('editor.tl.skipLive')}</button>}
      {menu && <ClipMenu at={menu} cmd={cmd} enter={navigation.enter} onClose={() => setMenu(null)} />}
      {space && <SpaceMenu at={space} cmd={cmd} onClose={() => setSpace(null)} />}
      {items && <ItemsMenu at={items} onClose={() => setItems(null)} />}
      {cover && <CoverPanel at={cover} onClose={() => setCover(null)} />}
      <Popups cmd={cmd} />
    </div>
  );
}
