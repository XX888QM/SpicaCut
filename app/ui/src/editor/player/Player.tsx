import * as React from 'react';
import { ChevronDown, Maximize, Minimize, Pause, Play, Repeat, SquarePlay } from 'lucide-react';
import { Meters } from './Meters';
import { fitView, panView, zoomView, type View } from './zoom';
import { createPortal } from 'react-dom';
import { capture, findClip, projectEnd, timecode } from '../geom';
import { judgeMask, useEd, useStore } from '../store';
import type { Clip, Op, Project, Quad, Transform, Us } from '../types';
import type { EditorStore } from '../store';
import { editingBlocked, Floating } from '../timeline/Floating';
import { useAspects } from '../timeline/media';
import { inside, layerBox, layersAt, maskMoment, toLocal, withQuad, type LayerBox } from './layers';
import { measureGaps, scaleTogether, aabb, alignShift, axesOf, boxInside, distributeShifts, frameOf, localOf, pivotShift, resize, retf, SNAP_PX, snapMove, union, type AlignEdge, type Box, type Guide, type Handle, HANDLES } from './snap';
import { StageMenu } from './StageMenu';
import { FullBar, useVolume, VolumeControl } from './Transport';
import { CropOverlay, startCrop, type CropSession } from './Crop';
import { MASK_DEF, MaskOverlay, startMask } from './MaskEdit';
import { ViewerHeader, type LayoutOptions } from './ViewerHeader';
import { tplOf } from '../props/templateFill';
import { CanvasRatio, CANVAS } from '../props/More';
import { DRAG_TYPE, type Dragged, type Project as ApiProject } from '../../api/types.ts';
import { dropOps, type DropHit } from '../../lib/ops.ts';
import './player.css';
import { useT } from '../../i18n/index.ts';

const RATES = [0.25, 0.5, 0.75, 1, 1.5, 2, 3, 4];
const r2 = (v: number) => Math.round(v * 100) / 100 || 0;
const pathOf = (c: Clip) => (c.source.type === 'video' || c.source.type === 'image' || c.source.type === 'freeze' ? c.source.path : null);

export function Player({ picture, onStageRect, layout }: { layout?: LayoutOptions; picture?: React.ReactNode; onStageRect?: (r: DOMRect) => void }) {
  const store = useStore();
  const tx = useT();
  const project = useEd((s) => s.project);
  const playhead = useEd((s) => s.playhead);
  const skim = useEd((s) => s.skim);
  const playing = useEd((s) => s.playing);
  const rate = useEd((s) => s.rate);
  const loop = useEd((s) => s.loop);
  const range = useEd((s) => s.range);
  const selection = useEd((s) => s.selection);
  const boxFor = useEd((s) => s.boxFor);
  const pvError = useEd((s) => s.previewError);
  const coverSize = useEd((s) => s.coverSize);
  const comparing = useEd((s) => s.comparing);
  const [hidden, setHidden] = React.useState<string | null>(null);
  const [drawn, setDrawn] = React.useState<{ x0: number; y0: number; x: number; y: number } | null>(null);
  const wrap = React.useRef<HTMLDivElement>(null);
  const stageRef = React.useRef<HTMLDivElement>(null);
  const root = React.useRef<HTMLDivElement>(null);
  const [room, setRoom] = React.useState({ w: 400, h: 600 });
  const [ratioOpen, setRatioOpen] = React.useState<HTMLButtonElement | null>(null);
  const [over, setOver] = React.useState<{ tfs: Record<string, Transform>; done?: boolean } | null>(null);
  const [measure, setMeasure] = React.useState<Box | null>(null);
  const [widthHint, setWidthHint] = React.useState<number | null>(null);
  React.useEffect(() => {
    const clear = (e: KeyboardEvent) => { if (e.key === 'Alt') setMeasure(null); };
    addEventListener('keyup', clear);
    return () => removeEventListener('keyup', clear);
  }, []);
  const [guides, setGuides] = React.useState<Guide[]>([]);
  const [hint, setHint] = React.useState<{ x: number; y: number; text: string } | null>(null);
  const [marquee, setMarquee] = React.useState<{ x0: number; y0: number; x: number; y: number } | null>(null);
  const [menuAt, setMenuAt] = React.useState<{ x: number; y: number } | null>(null);
  const [maskId, setMaskId] = React.useState<string | null>(null);
  const [cropping, setCropping] = React.useState<CropSession | null>(null);
  const picFocus = React.useRef(false);
  const [editing, setEditing] = React.useState<string | null>(null);
  const [big, setBig] = React.useState(false);
  const [view, setView] = React.useState<View | null>(null);
  const [zoomOpen, setZoomOpen] = React.useState<HTMLButtonElement | null>(null);

  const native = !!store.backend.preview;
  const backdrop = React.useRef<HTMLDivElement>(null);

  React.useLayoutEffect(() => {
    const el = wrap.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setRoom({ w: el.clientWidth, h: el.clientHeight }));
    ro.observe(el);
    return () => ro.disconnect();
  }, [!!project]); // eslint-disable-line react-hooks/exhaustive-deps

  useStageReport(stageRef, wrap, onStageRect, backdrop, !!project);
  const stageKey = project ? `${project.stage.width}x${project.stage.height}` : '';
  React.useEffect(() => setView(null), [stageKey]);
  const fitRef = React.useRef({ room, kFit: 0, SW: 0, SH: 0 });
  React.useEffect(() => {
    const el = wrap.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      const { room: rm, kFit, SW: sw, SH: sh } = fitRef.current;
      if (!kFit) return;
      const r = el.getBoundingClientRect();
      if (e.ctrlKey || e.metaKey) {
        e.preventDefault();
        setView((v) => zoomView(v, Math.exp(-e.deltaY * 0.01), [e.clientX - r.left, e.clientY - r.top], rm, kFit, sw, sh));
        return;
      }
      setView((v) => {
        if (!v) return v;
        e.preventDefault();
        const sideways = e.shiftKey && !e.deltaX;
        return panView(v, sideways ? e.deltaY : e.deltaX, sideways ? 0 : e.deltaY, rm, kFit, sw, sh);
      });
    };
    let scale = 1;
    const pinch = (event: Event) => {
      const e = event as MouseEvent & { scale: number };
      e.preventDefault();
      if (e.type === 'gesturestart') { scale = 1; return; }
      if (!(e.scale > 0) || !Number.isFinite(e.scale)) return;
      const { room: rm, kFit, SW: sw, SH: sh } = fitRef.current;
      const f = e.scale / scale, r = el.getBoundingClientRect();
      scale = e.scale;
      setView((v) => zoomView(v, f, [e.clientX - r.left, e.clientY - r.top], rm, kFit, sw, sh));
    };
    const onDown = (e: PointerEvent) => {
      if (e.button !== 1) return;
      e.preventDefault();
      e.stopPropagation();
      let last = [e.clientX, e.clientY];
      const move = (m: PointerEvent) => {
        const { room: rm, kFit, SW: sw, SH: sh } = fitRef.current;
        setView((v) => (v ? panView(v, last[0]! - m.clientX, last[1]! - m.clientY, rm, kFit, sw, sh) : v));
        last = [m.clientX, m.clientY];
      };
      const up = () => { removeEventListener('pointermove', move); removeEventListener('pointerup', up); };
      addEventListener('pointermove', move);
      addEventListener('pointerup', up);
    };
    el.addEventListener('gesturestart', pinch, { passive: false });
    el.addEventListener('gesturechange', pinch, { passive: false });
    el.addEventListener('wheel', onWheel, { passive: false });
    el.addEventListener('pointerdown', onDown, true);
    return () => {
      el.removeEventListener('gesturestart', pinch);
      el.removeEventListener('gesturechange', pinch);
      el.removeEventListener('wheel', onWheel);
      el.removeEventListener('pointerdown', onDown, true);
    };
  }, [!!project]); // eslint-disable-line react-hooks/exhaustive-deps
  useSeeThrough(root, native);
  const full = React.useCallback((on: boolean) => { setBig(on); void store.backend.preview?.fullscreen?.(on).catch((err) => store.say(err?.message ?? String(err))); }, [store]);
  React.useEffect(() => {
    if (!big) return;
    document.documentElement.dataset.yxBig = '';
    return () => { delete document.documentElement.dataset.yxBig; };
  }, [big]);
  React.useEffect(() => {
    const toggle = () => full(!big);
    addEventListener('yx-player-fullscreen', toggle);
    return () => removeEventListener('yx-player-fullscreen', toggle);
  }, [big, full]);
  React.useEffect(() => {
    if (maskId && (selection.length !== 1 || selection[0] !== maskId || playing)) setMaskId(null);
    if (cropping && (selection.length !== 1 || selection[0] !== cropping.clip || playing)) setCropping(null);
  }, [selection, maskId, cropping, playing]);
  const [vol, setVol] = useVolume();

  const t = skim ?? playhead;
  const layers = React.useMemo(() => (project ? layersAt(project, t) : []), [project, t]);
  const real = useQuads(store, project, t, !playing || selection.length > 0 || !!editing);
  const aspects = useAspects(real ? [] : [...new Set(layers.map((l) => pathOf(l.clip)).filter((p): p is string => !!p))]);
  React.useEffect(() => { if (over?.done && (!real || real.project === project)) setOver(null); }, [over, real, project]);
  const keys = React.useRef<{ arrow: (e: KeyboardEvent) => boolean; flush: () => void; crop: () => boolean }>({ arrow: () => false, flush: () => {}, crop: () => false });
  React.useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.isComposing || editingBlocked()) return;
      const el = e.target as HTMLElement | null;
      if (el?.closest?.('input, textarea, select, button, [contenteditable="true"], [role=tab], [role=slider], [role=separator]')) return;
      if (e.code === 'KeyC' && !e.metaKey && !e.ctrlKey && !e.altKey && !e.shiftKey && picFocus.current) {
        if (keys.current.crop()) { e.preventDefault(); e.stopImmediatePropagation(); }
        return;
      }
      if (!e.key.startsWith('Arrow')) { if (!/^(Shift|Meta|Control|Alt)$/.test(e.key)) keys.current.flush(); return; }
      if (!picFocus.current || e.metaKey || e.ctrlKey || e.altKey) return;
      if (keys.current.arrow(e)) { e.preventDefault(); e.stopImmediatePropagation(); }
    };
    const away = (e: Event) => {
      if (wrap.current?.contains(e.target as Node)) return;
      picFocus.current = false;
      keys.current.flush();
    };
    addEventListener('keydown', onKey, true);
    addEventListener('pointerdown', away, true);
    addEventListener('focusin', away, true);
    return () => {
      removeEventListener('keydown', onKey, true);
      removeEventListener('pointerdown', away, true);
      removeEventListener('focusin', away, true);
      keys.current.flush();
    };
  }, []);
  const nudge = React.useRef<{ list: LayerBox[]; dx: number; dy: number; timer: number } | null>(null);
  if (!project) return <div className="ed-player" ref={root} />;
  const { width: SW, height: SH } = project.stage;
  const kFit = Math.max(0, Math.min((room.w - 24) / SW, (room.h - 24) / SH));
  fitRef.current = { room, kFit, SW, SH };
  const { k, W, H, L, TOP } = fitView(view, room, kFit, SW, SH);
  const fps = project.stage.fps.num / project.stage.fps.den;
  const ratio = CANVAS.find(([, r]) => Math.abs(SW / SH / r - 1) < 0.006)?.[0] ?? `${SW}:${SH}`;

  const boxOf = (clip: Clip, track: (typeof layers)[number]['track'], quad?: Quad) => {
    const b = layerBox(project, clip, track, t, aspects[pathOf(clip) ?? ''], quad);
    const to = over?.tfs[clip.id];
    return to ? withQuad({ ...b, quad: retf(b.quad, b.tf, to, SW, SH), tf: to }) : b;
  };
  const boxes: LayerBox[] = real
    ? real.quads.flatMap(({ id, quad }) => { const h = findClip(project, id); return h ? [boxOf(h.clip, h.track, quad)] : []; })
    : layers.map(({ clip, track }) => boxOf(clip, track));
  const picked = boxes.filter((b) => selection.includes(b.clip.id));
  const sel = selection.length === 1 ? picked[0] : undefined;
  const groupBox = picked.length ? union(picked.map((b) => aabb(b.quad))) : null;
  const mask = sel && maskId === sel.clip.id && !sel.track.locked ? startMask(sel, SW, SH) : null;
  const stagePt = (e: { clientX: number; clientY: number }) => { const r = stageRef.current!.getBoundingClientRect(); return [(e.clientX - r.left) / k, (e.clientY - r.top) / k] as const; };
  const hitAt = (x: number, y: number) => [...boxes].reverse().find((b) => inside(b, x, y));
  const STAGE: Box = { x: 0, y: 0, w: SW, h: SH };

  const maskBox = (d: { x0: number; y0: number; x: number; y: number }) => {
    const id = boxFor!, hit2 = findClip(project, id);
    store.set({ boxFor: null });
    if (!hit2 || Math.abs(d.x - d.x0) < 4 || Math.abs(d.y - d.y0) < 4) return store.say(tx('editor.player.tooSmall'));
    const b = boxes.find((x) => x.clip.id === id) ?? layerBox(project, hit2.clip, hit2.track, t, aspects[pathOf(hit2.clip) ?? '']);
    const corners = [[d.x0, d.y0], [d.x, d.y0], [d.x0, d.y], [d.x, d.y]].map(([x, y]) => toLocal(b, x! / k, y! / k));
    const cl = (v: number) => Math.min(1, Math.max(0, v));
    const us = corners.map((c) => cl(c[0])), vs = corners.map((c) => cl(c[1]));
    const x = Math.min(...us), y = Math.min(...vs), w = Math.max(...us) - x, h = Math.max(...vs) - y;
    if (w < 0.005 || h < 0.005) return store.say(tx('editor.player.offClip'));
    const box2 = { x: +x.toFixed(4), y: +y.toFixed(4), w: +w.toFixed(4), h: +h.toFixed(4) };
    const at = maskMoment(hit2.clip, t) / 1e6;
    void store.runFeature('yunxin.pic-mask', { kind: 'box', clips: [id], box: box2, at: +at.toFixed(3) }, tx('editor.player.maskBox'), `mask:${id}`, judgeMask);
  };

  const commit = (list: LayerBox[], tfs: Record<string, Transform>) => {
    const seen = new Set<string>();
    const ops: Op[] = list.flatMap((b) => {
      const to = tfs[b.clip.id];
      if (!to) return [];
      const onTrack = b.trackPlaced && !b.clip.caption_style && !!b.track.caption_style;
      return (Object.keys(to) as (keyof Transform)[]).filter((key) => to[key] !== b.tf[key]).flatMap((key): Op[] => {
        const id = onTrack ? `${b.track.id}/${key}` : `${b.clip.id}/${key}`;
        if (seen.has(id)) return [];
        seen.add(id);
        return [onTrack ? { op: 'set_track', track: b.track.id, path: `/caption_style/transform/${key}`, value: to[key] } : { op: 'set', clip: b.clip.id, path: `/${b.trackPlaced && b.clip.caption_style ? "caption_style" : "visual"}/transform/${key}`, value: to[key] }];
      });
    });
    if (!ops.length) return setOver(null);
    const was = store.state.project;
    setOver({ tfs, done: false });
    void store.apply(ops).finally(() => (store.state.project === was ? setOver(null) : setOver((o) => (o ? { ...o, done: true } : o))));
  };

  const startDrag = (e: React.PointerEvent, list: LayerBox[], mode: 'move' | 'scale' | 'rotate', handle: Handle = { hx: 1, hy: 1 }, reopen = false) => {
    if (!list.length) return;
    e.preventDefault();
    e.stopPropagation();
    const el = e.currentTarget as HTMLElement;
    capture(el, e.pointerId);
    const one = list[0]!, start = one.tf, loc = localOf(one, SW, SH), ax = axesOf(start, SW, SH);
    const origin = stageRef.current!.getBoundingClientRect();
    const box0 = union(list.map((b) => aabb(b.quad)));
    const targets: Box[] = [STAGE, ...boxes.filter((b) => !list.some((x) => x.clip.id === b.clip.id)).map((b) => aabb(b.quad))];
    const x0 = e.clientX, y0 = e.clientY, a0 = Math.atan2(y0 - (origin.top + ax.cy * k), x0 - (origin.left + ax.cx * k));
    const locked = list.some((b) => b.track.locked);
    let tfs: Record<string, Transform> | null = null, moved = false;
    const move = (ev: PointerEvent) => {
      if (!moved && mode === 'move' && Math.hypot(ev.clientX - x0, ev.clientY - y0) < 2) return;
      if (!moved && locked) store.say(tx('editor.store.locked'));
      moved = true;
      if (locked) return;
      let dx = (ev.clientX - x0) / k, dy = (ev.clientY - y0) / k;
      const tol = ev.altKey ? 0 : SNAP_PX / k;
      let g: Guide[] = [], text = '';
      if (mode === 'move') {
        if (ev.shiftKey) { if (Math.abs(dx) >= Math.abs(dy)) dy = 0; else dx = 0; }
        const hit = list.every((b) => !b.tf.rotation) ? snapMove({ ...box0, x: box0.x + dx, y: box0.y + dy }, targets, tol) : { dx: 0, dy: 0, guides: [] };
        dx += hit.dx; dy += hit.dy; g = hit.guides;
        const fx = (v: number) => (g.some((x) => x.axis === 'x') ? r2(v) : Math.round(v) || 0), fy = (v: number) => (g.some((x) => x.axis === 'y') ? r2(v) : Math.round(v) || 0);
        tfs = Object.fromEntries(list.map((b) => [b.clip.id, { ...b.tf, x: fx(b.tf.x + dx), y: fy(b.tf.y + dy) }]));
        const now = tfs[one.clip.id]!;
        text = tx('editor.player.hintPos', { x: Math.round(now.x), y: Math.round(now.y) });
      } else if (mode === 'scale' && list.length > 1) {
        const scaled = scaleTogether(list, box0, handle, dx, dy, ev.altKey, SW, SH);
        tfs = scaled.tfs;
        text = tx('editor.player.hintSize', { w: Math.round(box0.w * scaled.factor), h: Math.round(box0.h * scaled.factor) });
      } else if (mode === 'scale') {
        const l = { x: dx * ax.ux[0] + dy * ax.ux[1], y: dx * ax.uy[0] + dy * ax.uy[1] };
        const proportional = handle.hx && handle.hy ? !ev.shiftKey : ev.shiftKey;
        const r = resize(loc, handle, l, { proportional, fromCenter: ev.altKey }, tol && !start.rotation ? { targets, tol, cx: ax.cx, cy: ax.cy } : undefined);
        const bound = (v: number) => Math.min(50, Math.max(0.01, v));
        const sx = bound(start.scale_x * r.kx), sy = bound(start.scale_y * r.ky), kx = sx / start.scale_x, ky = sy / start.scale_y;
        const sh = kx === r.kx && ky === r.ky ? r.shift : pivotShift(loc, handle, kx, ky, ev.altKey);
        g = r.guides;
        tfs = { [one.clip.id]: { ...start, scale_x: +sx.toFixed(4), scale_y: +sy.toFixed(4), x: r2(start.x + ax.ux[0] * sh[0] + ax.uy[0] * sh[1]), y: r2(start.y + ax.ux[1] * sh[0] + ax.uy[1] * sh[1]) } };
        text = tx('editor.player.hintSize', { w: Math.round((loc.a1 - loc.a0) * kx), h: Math.round((loc.b1 - loc.b0) * ky) });
      } else {
        let r = start.rotation + ((Math.atan2(ev.clientY - (origin.top + ax.cy * k), ev.clientX - (origin.left + ax.cx * k)) - a0) * 180) / Math.PI;
        r = ((r % 360) + 540) % 360 - 180;
        if (ev.shiftKey) r = Math.round(r / 15) * 15;
        else if (!ev.altKey) for (const snap of [-180, -90, 0, 90, 180]) if (Math.abs(r - snap) < 3) r = snap;
        if (r >= 180) r -= 360;
        tfs = { [one.clip.id]: { ...start, rotation: Math.round(r * 10) / 10 } };
        text = tx('editor.player.hintAngle', { deg: Math.round(r * 10) / 10 });
      }
      setOver({ tfs });
      setGuides((cur) => (JSON.stringify(cur) === JSON.stringify(g) ? cur : g));
      setHint({ x: ev.clientX - origin.left, y: ev.clientY - origin.top, text });
    };
    const up = (ev: PointerEvent) => {
      el.removeEventListener('pointermove', move);
      el.removeEventListener('pointerup', up);
      el.removeEventListener('pointercancel', up);
      setGuides([]);
      setHint(null);
      if (ev.type === 'pointercancel') setOver(null);
      else if (tfs) commit(list, tfs);
      else if (!moved && reopen && mode === 'move' && list.length === 1) {
        const hit = list[0]!;
        if ((hit.clip.source.type === 'text' || hit.clip.source.type === 'cue') && store.state.selection[0] === hit.clip.id) {
          dispatchEvent(new CustomEvent('yx-open-tab', { detail: 'text' }));
        }
      }
    };
    el.addEventListener('pointermove', move);
    el.addEventListener('pointerup', up);
    el.addEventListener('pointercancel', up);
  };

  const startMarquee = (e: React.PointerEvent, add: boolean, clicked?: LayerBox) => {
    e.preventDefault();
    const el = e.currentTarget as HTMLElement;
    capture(el, e.pointerId);
    const [x0, y0] = stagePt(e);
    const base = add ? store.state.selection : [];
    let open = false;
    const move = (ev: PointerEvent) => {
      const [x, y] = stagePt(ev);
      if (!open && Math.hypot(x - x0, y - y0) * Math.max(k, 1) < 8) return;
      open = true;
      setMarquee({ x0, y0, x, y });
    };
    const up = (ev: PointerEvent) => {
      el.removeEventListener('pointermove', move);
      el.removeEventListener('pointerup', up);
      setMarquee(null);
      if (!open) return clicked ? store.select(clicked.clip.id, add) : add ? undefined : store.select(null);
      const [x, y] = stagePt(ev);
      const area: Box = { x: Math.min(x0, x), y: Math.min(y0, y), w: Math.abs(x - x0), h: Math.abs(y - y0) };
      const onStage = (b: Box): Box => { const x1 = Math.max(0, b.x), y1 = Math.max(0, b.y); return { x: x1, y: y1, w: Math.min(SW, b.x + b.w) - x1, h: Math.min(SH, b.y + b.h) - y1 }; };
      const got = boxes.filter((b) => { const s = onStage(aabb(b.quad)); return s.w > 0 && s.h > 0 && boxInside(s, area); }).map((b) => b.clip.id);
      store.set({ selection: [...new Set([...base, ...got])] });
    };
    el.addEventListener('pointermove', move);
    el.addEventListener('pointerup', up);
  };

  const startWrap = (e: React.PointerEvent, b: LayerBox, side: number) => {
    e.stopPropagation(); e.preventDefault();
    if (b.track.locked) return store.say(tx('editor.store.locked'));
    const el = e.currentTarget as HTMLElement, x0 = e.clientX, y0 = e.clientY;
    const { ux } = axesOf(b.tf, SW, SH);
    const cue = b.clip.source.type === 'cue';
    capture(el, e.pointerId);
    let value: number | null = null;
    const move = (m: PointerEvent) => {
      const dx = ((m.clientX - x0) * ux[0] + (m.clientY - y0) * ux[1]) / k;
      value = +Math.min(cue ? 0.9999 : 1, Math.max(0.01, (b.w + 2 * side * dx) / (SW * b.tf.scale_x))).toFixed(4);
      setWidthHint(value * SW * b.tf.scale_x);
      setHint({ x: b.cx * k, y: (b.cy + b.h / 2) * k, text: Math.round(value * SW) + ' px' });
    };
    const end = (m: PointerEvent) => {
      el.removeEventListener('pointermove', move);
      el.removeEventListener('pointerup', end);
      el.removeEventListener('pointercancel', end);
      setWidthHint(null); setHint(null);
      if (m.type === 'pointercancel' || value === null) return;
      if (!cue) void store.apply([{ op: 'set', clip: b.clip.id, path: '/source/max_width', value }]);
      else if (b.clip.caption_style) void store.apply([{ op: 'set', clip: b.clip.id, path: '/caption_style/max_width', value }]);
      else void store.apply([{ op: 'set_track', track: b.track.id, path: '/caption_style/max_width', value }]);
    };
    el.addEventListener('pointermove', move);
    el.addEventListener('pointerup', end);
    el.addEventListener('pointercancel', end);
  };
  const onStageDown = (e: React.PointerEvent) => {
    e.stopPropagation();
    picFocus.current = true;
    if (e.button !== 0 || !k) return;
    wrap.current?.focus({ preventScroll: true });
    const [x, y] = stagePt(e);
    const b = hitAt(x, y);
    if (e.shiftKey) return startMarquee(e, true, b);
    if (e.altKey) {
      const under = [...boxes].reverse().filter((x2) => inside(x2, x, y));
      const i = under.findIndex((x2) => x2.clip.id === selection[0]);
      const next = under[(i + 1) % Math.max(1, under.length)];
      if (!next) return store.select(null);
      const same = selection[0] === next.clip.id;
      store.select(next.clip.id);
      if (same && (next.clip.source.type === 'text' || next.clip.source.type === 'cue')) {
        dispatchEvent(new CustomEvent('yx-open-tab', { detail: 'text' }));
      }
      return;
    }
    if (!b) return startMarquee(e, false);
    if (picked.length > 1 && picked.some((x2) => x2.clip.id === b.clip.id)) return startDrag(e, picked, 'move');
    const reopen = selection[0] === b.clip.id;
    if (b !== sel) store.select(b.clip.id);
    startDrag(e, [b], 'move', { hx: 1, hy: 1 }, reopen);
  };
  const onWrapDown = (e: React.PointerEvent) => {
    picFocus.current = true;
    if (e.button !== 0) return;
    wrap.current?.focus({ preventScroll: true });
    startMarquee(e, e.shiftKey);
  };
  const onStageDouble = (e: React.MouseEvent) => {
    const [x, y] = stagePt(e);
    const b = hitAt(x, y);
    if (b && (b.clip.source.type === 'text' || b.clip.source.type === 'cue') && !b.track.locked) { store.select(b.clip.id); setEditing(b.clip.id); }
    else if (b && tplOf(b.clip)) {
      if (b.track.locked) return store.say(tx('editor.store.locked'));
      if (!layout?.props) layout?.setProps(true);
      store.set({ selection: [b.clip.id], focus: 'words' });
    }
    else if (b && ['video', 'image', 'freeze', 'sticker'].includes(b.clip.source.type)) beginCrop(b);
  };
  const onMenu = (e: React.MouseEvent) => {
    e.preventDefault();
    picFocus.current = true;
    const [x, y] = stagePt(e);
    const b = hitAt(x, y);
    if (b && !selection.includes(b.clip.id)) store.select(b.clip.id);
    else if (picked.length !== selection.length) store.set({ selection: picked.map((layer) => layer.clip.id) });
    setMenuAt({ x: e.clientX, y: e.clientY });
  };
  const arrange = (how: AlignEdge | 'dx' | 'dy') => {
    const list = picked.filter((b) => !b.track.locked);
    if (!list.length) return;
    const bs = list.map((b) => aabb(b.quad));
    const shifts = how === 'dx' || how === 'dy' ? distributeShifts(bs, how === 'dx' ? 'x' : 'y') : bs.map((b) => alignShift(how, b, list.length > 1 ? union(bs) : STAGE));
    commit(list, Object.fromEntries(list.map((b, i) => [b.clip.id, { ...b.tf, x: r2(b.tf.x + shifts[i]!.dx), y: r2(b.tf.y + shifts[i]!.dy) }])));
  };
  const flushNudge = () => {
    const n = nudge.current;
    nudge.current = null;
    if (!n) return;
    clearTimeout(n.timer);
    commit(n.list, Object.fromEntries(n.list.map((b) => [b.clip.id, { ...b.tf, x: b.tf.x + n.dx, y: b.tf.y + n.dy }])));
  };
  const beginCrop = (b: LayerBox) => {
    if (b.track.locked) return store.say(tx('editor.store.locked'));
    const cs = startCrop(b, SW, SH);
    if (!cs) return store.say(tx('editor.crop.noCrop'));
    store.select(b.clip.id);
    store.pause();
    setMaskId(null);
    setCropping(cs);
  };
  const beginMask = (b: LayerBox, shape: string | null) => {
    if (b.track.locked) return store.say(tx('editor.store.locked'));
    store.pause();
    setCropping(null);
    store.select(b.clip.id);
    setMaskId(shape ? b.clip.id : null);
    const old = b.clip.visual?.mask;
    if (shape !== old?.shape) void store.apply([{ op: 'set', clip: b.clip.id, path: '/visual/mask', value: shape ? { ...MASK_DEF, ...old, shape } : null }]);
  };
  const drop = (e: React.DragEvent) => {
    const raw = e.dataTransfer.getData(DRAG_TYPE);
    if (!raw || store.state.live) return;
    e.preventDefault();
    const [x, y] = stagePt(e);
    const b = hitAt(x, y);
    try {
      const d = JSON.parse(raw) as Dragged;
      const hit: DropHit = { track: null, band: 'body' };
      if (b && d.from === 'library') {
        hit.clip = { id: b.clip.id, zone: 'replace' };
        if (d.item.kind === 'transition') hit.cut = b.clip.id;
      }
      const got = dropOps(project as unknown as ApiProject, d, store.state.playhead, hit, () => crypto.randomUUID());
      if ('replace' in got) return store.set({ popup: { kind: 'replace', clip: got.replace.clip, source: got.replace.source as never, x: e.clientX, y: e.clientY } });
      void store.apply(got.ops as unknown as Op[]);
    } catch (err) { store.say(err && typeof err === 'object' && 'code' in err && 'message' in err ? String(err.message) : tx('editor.tl.cantDrop')); }
  };
  keys.current = {
    crop: () => { if (!sel || cropping || mask || big) return false; beginCrop(sel); return true; },
    flush: flushNudge,
    arrow: (e) => {
      if (cropping || mask || big) return false;
      const list = nudge.current?.list ?? picked;
      if (!list.length) return false;
      if (list.some((b) => b.track.locked)) { store.say(tx('editor.store.locked')); return true; }
      const step = e.shiftKey ? 10 : 1;
      const n = nudge.current ?? { list, dx: 0, dy: 0, timer: 0 };
      n.dx += e.key === 'ArrowLeft' ? -step : e.key === 'ArrowRight' ? step : 0;
      n.dy += e.key === 'ArrowUp' ? -step : e.key === 'ArrowDown' ? step : 0;
      clearTimeout(n.timer);
      n.timer = window.setTimeout(flushNudge, 350);
      nudge.current = n;
      setOver({ tfs: Object.fromEntries(n.list.map((b) => [b.clip.id, { ...b.tf, x: b.tf.x + n.dx, y: b.tf.y + n.dy }])) });
      return true;
    },
  };
  const editBox = editing ? boxes.find((b) => b.clip.id === editing) : undefined;

  return (
    <div className="ed-player" ref={root} data-testid="player" data-compact={!big && room.w < 595 ? '' : undefined} data-narrow={!big && room.w < 320 ? '' : undefined} data-native={native ? '' : undefined} data-big={big ? '' : undefined} data-meters={native ? '' : undefined}>
      {!big && <Meters />}
      {native && createPortal(<div ref={backdrop} className="ed-backdrop" aria-hidden />, document.body)}
      <ViewerHeader layout={layout} at={t} />
      <div className="ed-stage-wrap" ref={wrap} tabIndex={-1} onPointerLeave={() => setMeasure(null)} onPointerMove={(e) => {
        if (!e.altKey || !groupBox || e.buttons) return setMeasure(null);
        const [x, y] = stagePt(e);
        const other = [...boxes].reverse().find((b) => !selection.includes(b.clip.id) && inside(b, x, y));
        setMeasure(other ? aabb(other.quad) : STAGE);
      }} onDrop={drop} onDragOver={(e) => { if (e.dataTransfer.types.includes(DRAG_TYPE)) { e.preventDefault(); e.dataTransfer.dropEffect = 'copy'; } }} onPointerDown={onWrapDown} onContextMenu={onMenu} data-zoomed={view ? '' : undefined} data-testid="stage-wrap">
        <div className="ed-stage" ref={stageRef} style={{ left: L, top: TOP, width: W, height: H }} onPointerDown={onStageDown} onDoubleClick={onStageDouble} data-testid="stage">
          <div id="yx-preview" className="ed-picture">{picture}</div>
          {cropping && <CropOverlay s={cropping} set={setCropping} k={k} SW={SW} SH={SH} onEnd={() => setCropping(null)} barHost={wrap.current} />}
          {mask && !big && <MaskOverlay key={JSON.stringify(mask.m0)} s={mask} k={k} SW={SW} SH={SH} onEnd={() => setMaskId(null)} />}
          {sel && !editBox && !cropping && !mask && !big && (() => {
            const f = frameOf(sel, SW, SH);
            if (widthHint !== null) f.w = widthHint;
            const grab = (name: string) => (e: React.PointerEvent) => {
              const h = HANDLES[name]!;
              if (h.hx && !h.hy && !e.ctrlKey && !e.metaKey && ['text', 'cue'].includes(sel.clip.source.type)) return startWrap(e, sel, h.hx);
              startDrag(e, [sel], 'scale', h);
            };
            return (
              <div className="ed-frame" style={{ left: (f.cx - f.w / 2) * k, top: (f.cy - f.h / 2) * k, width: f.w * k, height: f.h * k, transform: `rotate(${f.rot}deg)` }}
                data-testid="sel-frame" aria-label={tx('editor.player.selFrame')}>
                {(['nw', 'ne', 'sw', 'se'] as const).map((h) => <i key={h} className={`ed-handle ed-h-${h}`} data-handle={h} onPointerDown={grab(h)} />)}
                {(['n', 's', 'w', 'e'] as const).map((h) => <i key={h} className={`ed-handle ed-hm ed-h-${h}`} data-handle={h} onPointerDown={grab(h)} />)}
                <i className="ed-rotate" data-handle="rotate" onPointerDown={(e) => startDrag(e, [sel], 'rotate')} title={tx('editor.player.rotate')} />
              </div>
            );
          })()}
          {!big && picked.length > 1 && picked.map((b) => {
            const f = frameOf(b, SW, SH);
            return <div key={b.clip.id} className="ed-frame ed-frame-many" data-testid="multi-frame" style={{ left: (f.cx - f.w / 2) * k, top: (f.cy - f.h / 2) * k, width: f.w * k, height: f.h * k, transform: `rotate(${f.rot}deg)` }} />;
          })}
          {!big && groupBox && picked.length > 1 && <div className="ed-frame ed-group-frame" data-testid="group-frame"
            style={{ left: groupBox.x * k, top: groupBox.y * k, width: groupBox.w * k, height: groupBox.h * k }}>
            {(['nw', 'ne', 'sw', 'se'] as const).map((h) => <i key={h} className={`ed-handle ed-h-${h}`} data-group-handle={h} onPointerDown={(e) => startDrag(e, picked, 'scale', HANDLES[h])} />)}
          </div>}
          {groupBox && measure && measureGaps(groupBox, measure).map((line, i) => <span key={i} className="ed-measure" data-testid="stage-distance"
            style={{ left: line.x * k, top: line.y * k, width: line.w * k || 1, height: line.h * k || 1 }}><b>{Math.round(line.w + line.h)}</b></span>)}
          {guides.map((g) => <i key={`${g.axis}:${g.at}`} className="ed-guide" data-axis={g.axis} data-testid="snap-guide" style={g.axis === 'x' ? { left: g.at * k } : { top: g.at * k }} />)}
          {hint && <span className="ed-drag-hint" role="status" data-testid="drag-hint" style={{ left: Math.max(-L, Math.min(hint.x + 14, room.w - L - 122)), top: Math.max(-TOP, Math.min(hint.y + 14, room.h - TOP - 24)) }}>{hint.text}</span>}
          {marquee && <i className="ed-marquee" data-testid="marquee" style={{ left: Math.min(marquee.x0, marquee.x) * k, top: Math.min(marquee.y0, marquee.y) * k, width: Math.abs(marquee.x - marquee.x0) * k, height: Math.abs(marquee.y - marquee.y0) * k }} />}
          {editBox && <TextEdit box={editBox} k={k} onDone={() => setEditing(null)} />}
          {coverSize && <CoverCrop W={W} H={H} size={coverSize} />}
          {comparing && <span className="ed-compare-tag" role="status" data-testid="compare-tag">{tx('editor.player.original')}</span>}
          {boxFor && (
            <div className="ed-boxdraw" data-testid="box-draw" aria-label={tx('editor.player.drawBox')}
              onPointerDown={(e) => { e.stopPropagation(); capture(e.currentTarget, e.pointerId); const r = e.currentTarget.getBoundingClientRect(); setDrawn({ x0: e.clientX - r.left, y0: e.clientY - r.top, x: e.clientX - r.left, y: e.clientY - r.top }); }}
              onPointerMove={(e) => { if (!drawn) return; const r = e.currentTarget.getBoundingClientRect(); setDrawn({ ...drawn, x: Math.min(r.width, Math.max(0, e.clientX - r.left)), y: Math.min(r.height, Math.max(0, e.clientY - r.top)) }); }}
              onPointerUp={() => { if (drawn) maskBox(drawn); setDrawn(null); }}
              onKeyDown={(e) => { if (e.key === 'Escape') { setDrawn(null); store.set({ boxFor: null }); } }} tabIndex={0}>
              {drawn && <i style={{ left: Math.min(drawn.x0, drawn.x), top: Math.min(drawn.y0, drawn.y), width: Math.abs(drawn.x - drawn.x0), height: Math.abs(drawn.y - drawn.y0) }} />}
            </div>
          )}
        </div>
        {pvError && pvError !== hidden && (
          <div className="ed-pv-error" role="alert" data-testid="preview-error" onPointerDown={(e) => e.stopPropagation()}>
            <span>{/^有一层画不出来/.test(pvError) ? pvError : tx('editor.player.layerFailed', { msg: pvError })}</span>
            <button type="button" className="ed-icon-btn" aria-label={tx('editor.player.gotIt')} onClick={() => setHidden(pvError)}>×</button>
          </div>
        )}
      </div>
      {big && <div className="ed-full-cover" aria-hidden onClick={store.toggle} data-testid="full-cover" />}
      {big && <FullBar vol={vol} setVol={setVol} onExit={() => full(false)} rates={RATES} />}
      {menuAt && <StageMenu at={menuAt} picked={picked} all={boxes} onClose={() => setMenuAt(null)} onArrange={arrange} onCrop={beginCrop} onMask={beginMask} />}
      <div className="ed-player-bar">
        <span className="ed-tc"><b data-testid="tc-now">{timecode(t, fps)}</b><span>{timecode(projectEnd(project), fps)}</span></span>
        <span className="ed-bar-mid">
          {range ? <button type="button" className="ed-bar-btn" onClick={store.playRange} aria-label={tx('editor.player.playRange')} title={tx('editor.player.playRange')} data-testid="play-range"><SquarePlay size={15} /></button> : <span />}
          <button type="button" className="ed-play" onClick={store.toggle} title={tx(playing ? 'editor.player.pause' : 'editor.player.play')} aria-label={tx(playing ? 'editor.player.pause' : 'editor.player.play')} data-testid="play">
            {playing ? <Pause size={18} fill="currentColor" /> : <Play size={18} fill="currentColor" />}
          </button>
          <button type="button" className="ed-bar-btn" data-on={loop ? '' : undefined} aria-pressed={loop} onClick={store.toggleLoop}
            aria-label={tx(range ? 'editor.player.loopRange' : 'editor.player.loop')} title={tx(range ? 'editor.player.loopRange' : 'editor.player.loop')} data-testid="loop"><Repeat size={15} /></button>
        </span>
        <span className="ed-bar-right">
          <VolumeControl vol={vol} set={setVol} />
          <span className="ed-pop-wrap">
            <button type="button" className="ed-bar-btn" data-testid="viewer-ratio" onClick={(e) => setRatioOpen(ratioOpen ? null : e.currentTarget)} aria-expanded={!!ratioOpen} aria-haspopup="dialog" aria-label={tx('editor.player.ratio', { ratio })}>{ratio}<ChevronDown size={12} /></button>
            {ratioOpen && (
              <Floating at={ratioOpen} onClose={() => setRatioOpen(null)} className="ed-ratio-menu" role="dialog" aria-label={tx('editor.draft.ratio')}>
                <CanvasRatio project={project} apply={(ops) => { setRatioOpen(null); void store.apply(ops); }} />
              </Floating>
            )}
          </span>
          <span className="ed-pop-wrap">
            <button type="button" className="ed-bar-btn" onClick={(e) => setZoomOpen(zoomOpen ? null : e.currentTarget)} aria-expanded={!!zoomOpen} aria-haspopup="menu" aria-label={tx('editor.zoom.label', { now: view ? `${Math.round(k * 100)}%` : tx('editor.zoom.fit') })} data-testid="viewer-zoom">
              {view ? `${Math.round(k * 100)}%` : tx('editor.zoom.fit')}<ChevronDown size={12} />
            </button>
            {zoomOpen && (
              <Floating at={zoomOpen} onClose={() => setZoomOpen(null)} data-testid="viewer-zoom-menu">
                {([[tx('editor.zoom.fit'), 0], ['100%', 1], ['200%', 2]] as [string, number][]).map(([label, pct]) => (
                  <button key={label} type="button" role="menuitemradio" aria-checked={pct ? !!view && Math.abs(k - pct) < 0.005 : !view} onClick={() => {
                    setZoomOpen(null);
                    setView((v) => (pct ? zoomView(v, (pct / kFit) / (v?.z ?? 1), [room.w / 2, room.h / 2], room, kFit, SW, SH) : null));
                  }}>{label}</button>
                ))}
              </Floating>
            )}
          </span>
          <button type="button" className="ed-bar-btn" title={tx('editor.player.rate')} aria-label={tx('editor.player.rate')} onClick={() => {
            store.setRate(RATES[(RATES.indexOf(Math.abs(rate)) + 1) % RATES.length]!);
          }}>{Math.abs(rate)}×</button>
          <button type="button" className="ed-bar-btn" aria-label={tx(big ? 'editor.full.exit' : 'editor.full.enter')} title={tx(big ? 'editor.full.exit' : 'editor.full.enter')} aria-pressed={big} onClick={() => full(!big)} data-testid="big">
            {big ? <Minimize size={15} /> : <Maximize size={15} />}
          </button>
        </span>
      </div>
    </div>
  );
}

function CoverCrop({ W, H, size: [w, h] }: { W: number; H: number; size: [number, number] }) {
  const a = w / h, cw = Math.min(W, H * a), ch = Math.min(H, W / a);
  return (
    <div className="ed-cover-crop-wrap" aria-hidden>
      <div className="ed-cover-crop" data-testid="cover-crop" style={{ left: (W - cw) / 2, top: (H - ch) / 2, width: cw, height: ch }} />
    </div>
  );
}

function TextEdit({ box, k, onDone }: { box: LayerBox; k: number; onDone: () => void }) {
  const store = useStore();
  const tx = useT();
  const c = box.clip, s = c.source;
  const text = s.type === 'text' || s.type === 'cue' ? s.text : '';
  const [v, setV] = React.useState(text);
  const ref = React.useRef<HTMLTextAreaElement>(null);
  const done = React.useRef(false);
  React.useEffect(() => { ref.current?.focus(); ref.current?.select(); }, []);
  const commit = (save: boolean) => {
    if (done.current) return;
    done.current = true;
    onDone();
    if (!save || v === text) return;
    if (!v.trim()) return store.say(tx('editor.player.noEmpty'));
    void store.apply([s.type === 'cue' ? { op: 'edit_cue', clip: c.id, text: v } : { op: 'set', clip: c.id, path: '/source/text', value: v }]);
  };
  const st = ((s.type === 'cue' ? (c.caption_style ?? box.track.caption_style)?.text : s.type === 'text' ? s.style : undefined) ?? {}) as { size?: number };
  const fs = Math.max(10, (st.size || 56) * k * (box.tf.scale_y || 1));
  const w = Math.max(box.w * k, 120), h = Math.max(box.h * k, fs * 1.6);
  return (
    <textarea ref={ref} className="ed-textedit" value={v} aria-label={tx('editor.player.editText')} data-testid="text-edit"
      style={{ left: box.cx * k - w / 2, top: box.cy * k - h / 2, width: w, height: h, fontSize: fs, transform: `rotate(${box.rot}deg)` }}
      onChange={(e) => setV(e.target.value)} onBlur={() => commit(true)} onPointerDown={(e) => e.stopPropagation()}
      onKeyDown={(e) => {
        if (e.key === 'Escape') { e.preventDefault(); commit(false); }
        else if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); commit(true); }
      }} />
  );
}

function useStageReport(stage: React.RefObject<HTMLDivElement | null>, wrap: React.RefObject<HTMLDivElement | null>, report: ((r: DOMRect) => void) | undefined, backdrop: React.RefObject<HTMLDivElement | null>, ready: boolean) {
  const cb = React.useRef(report);
  cb.current = report;
  const check = React.useRef(() => {});
  React.useEffect(() => {
    let last = '', raf = 0;
    const loop = () => { tick(); raf = requestAnimationFrame(loop); };
    const tick = () => {
      const s = stage.current, w = wrap.current;
      let r = new DOMRect(0, 0, 0, 0), full = r;
      if (s && w && s.offsetParent) {
        const a = s.getBoundingClientRect(), b = w.getBoundingClientRect();
        const x = Math.max(a.left, b.left), y = Math.max(a.top, b.top);
        const x2 = Math.min(a.right, b.right), y2 = Math.min(a.bottom, b.bottom);
        if (x2 - x > 1 && y2 - y > 1) { r = new DOMRect(x, y, x2 - x, y2 - y); full = new DOMRect(a.left, a.top, a.width, a.height); }
      }
      const key = [r.x, r.y, r.width, r.height, full.x, full.y, full.width, full.height].map((v) => v.toFixed(1)).join(',');
      if (key === last) return;
      last = key;
      const bd = backdrop.current;
      if (bd) Object.assign(bd.style, { left: `${r.x}px`, top: `${r.y}px`, width: `${r.width}px`, height: `${r.height}px`, display: r.width ? 'block' : 'none' });
      cb.current?.(full);
    };
    check.current = tick;
    tick();
    const timer = window.setInterval(tick, 200);
    raf = requestAnimationFrame(loop);
    return () => { cancelAnimationFrame(raf); clearInterval(timer); check.current = () => {}; cb.current?.(new DOMRect(0, 0, 0, 0)); };
  }, [stage, wrap, backdrop]);
  React.useLayoutEffect(() => check.current(), [ready]);
}

function useSeeThrough(root: React.RefObject<HTMLDivElement | null>, on: boolean) {
  React.useLayoutEffect(() => {
    if (!on || !root.current) return;
    const saved: [HTMLElement, string, string][] = [];
    for (let el = root.current.parentElement; el; el = el.parentElement) {
      const cs = getComputedStyle(el);
      if (cs.backgroundColor === 'rgba(0, 0, 0, 0)' && cs.backgroundImage === 'none') continue;
      saved.push([el, el.style.getPropertyValue('background'), el.style.getPropertyPriority('background')]);
      el.style.setProperty('background', 'transparent', 'important');
    }
    return () => saved.forEach(([el, v, prio]) => (v ? el.style.setProperty('background', v, prio) : el.style.removeProperty('background')));
  }, [root, on]);
}

function useQuads(store: EditorStore, project: Project | null, t: Us, want: boolean): { project: Project; t: Us; quads: { id: string; quad: Quad }[] } | null {
  const fetchQ = store.backend.preview?.layersAt;
  const [got, setGot] = React.useState<{ project: Project; t: Us; quads: { id: string; quad: Quad }[] } | null>(null);
  const busy = React.useRef(false);
  const next = React.useRef<{ p: Project; t: Us } | null>(null);
  const retries = React.useRef(0);
  const [retry, setRetry] = React.useState(0);
  React.useEffect(() => { retries.current = 0; }, [project, t]);
  React.useEffect(() => {
    if (!fetchQ || !project || !want) return;
    next.current = { p: project, t };
    if (busy.current) return;
    const go = () => {
      const job = next.current;
      next.current = null;
      if (!job) { busy.current = false; return; }
      busy.current = true;
      fetchQ(job.t).then(
        (quads) => { retries.current = 0; setGot({ project: job.p, t: job.t, quads }); },
        () => { setGot(null); if (retries.current < 30) { retries.current++; setTimeout(() => setRetry((n) => n + 1), 150); } },
      ).finally(go);
    };
    go();
  }, [fetchQ, project, t, want, retry]);
  return fetchQ && got && got.project === project && got.t === t ? got : null;
}
