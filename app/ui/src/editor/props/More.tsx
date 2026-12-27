import * as React from 'react';
import { AlignCenterHorizontal, AlignCenterVertical, AlignEndHorizontal, AlignEndVertical, AlignStartHorizontal, AlignStartVertical } from 'lucide-react';
import { clipEnd, clipLen, timecode } from '../geom';
import { layerBox } from '../player/layers';
import { useAspects } from '../timeline/media';
import { useStore } from '../store';
import type { Clip, Op, Project, Track, Us } from '../types';
import { distribute, panCrop } from './framing.ts';
import { parseTime, snapTime, timeOf } from './timing.ts';
import { Row, Seg } from './controls';
import { useT, type Key } from '../../i18n/index.ts';
import { even, sizeFor } from '../../lib/canvas.ts';
import './more.css';

type Hit = { clip: Clip; track: Track };
export interface MoreCtx { drag?: { move: (ops: Op[]) => void; end: (ops: Op[]) => void }; t: Hit; apply: (ops: Op[]) => void; raw: (ops: Op[]) => void; project: Project; playhead: Us; many: Hit[] }

const pathOf = (c: Clip) => (c.source.type === 'video' || c.source.type === 'image' || c.source.type === 'freeze' ? (c.source as { path?: string }).path : undefined);


function TimeBox({ label, value, fps, tc, onCommit, disabled, testid }: { label: string; value: Us; fps: number; tc: boolean; onCommit: (us: Us) => void; disabled?: boolean; testid: string }) {
  const tx = useT();
  const store = useStore();
  const shown = tc ? timecode(value, fps) : (value / 1e6).toFixed(3);
  const [text, setText] = React.useState<string | null>(null);
  const cancelled = React.useRef(false);
  const done = () => {
    if (cancelled.current) { cancelled.current = false; return; }
    if (text === null) return;
    const us = parseTime(text, fps);
    setText(null);
    if (us === null) return store.say(tx('editor.time.bad'));
    if (us !== value) onCommit(us);
  };
  return (
    <Row label={label}>
      <input className="ed-time-in" aria-label={tx('editor.time.aria', { label })} data-testid={testid} disabled={disabled} inputMode="decimal" value={text ?? shown}
        onFocus={(e) => e.target.select()} onChange={(e) => setText(e.target.value)} onBlur={done}
        onKeyDown={(e) => { if (e.key === 'Enter') (e.target as HTMLInputElement).blur(); if (e.key === 'Escape') { cancelled.current = true; setText(null); (e.target as HTMLInputElement).blur(); } }} />
      {!tc && <span className="ed-unit">{tx('editor.time.sec')}</span>}
    </Row>
  );
}

export function TimeRows({ t, apply, project }: MoreCtx) {
  const tx = useT();
  const [tc, setTc] = React.useState(false);
  const c = t.clip;
  const fps = project.stage.fps.num / project.stage.fps.den;
  const frame = timeOf(1, fps);
  const snap = (us: Us) => snapTime(us, fps);
  const len = clipLen(c);
  const media = c.source.type === 'video' || c.source.type === 'audio';
  const duration = c.source.type === 'video' || c.source.type === 'audio' ? c.source.duration : undefined;
  const speed = c.speed && 'constant' in c.speed ? c.speed.constant : 1;
  return (
    <>
      <Row label={tx('editor.time.show')}><Seg label={tx('editor.time.show')} small value={tc ? 'tc' : 's'} options={[['s', tx('editor.time.secs')], ['tc', tx('editor.time.tc')]]} onChange={(v) => setTc(v === 'tc')} /></Row>
      <TimeBox label={tx('editor.time.start')} testid="time-start" value={c.start} fps={fps} tc={tc} disabled={!!t.track.main}
        onCommit={(us) => apply([{ op: 'move', clip: c.id, start: snap(us) } as Op])} />
      {t.track.main && <p className="ed-hint">{tx('editor.time.mainHint')}</p>}
      <TimeBox label={tx('editor.time.len')} testid="time-len" value={len} fps={fps} tc={tc}
        onCommit={(us) => apply([{ op: 'trim', clip: c.id, edge: 'end', to: c.start + Math.max(frame, snap(us)) } as Op])} />
      {media && !c.reverse && !(c.speed && 'curve' in c.speed) && (
        <TimeBox label={tx('editor.time.in')} testid="time-in" value={c.src_in} fps={fps} tc={tc}
          onCommit={(us) => apply([{ op: 'slip', clip: c.id, by: Math.round(us - c.src_in) } as Op])} />
      )}
      {duration && duration > 0 ? (
        <div className="ed-media-span" data-testid="time-source" role="img" aria-label={tx('editor.time.source', { a: (c.src_in / 1e6).toFixed(3), b: (c.src_out / 1e6).toFixed(3), total: (duration / 1e6).toFixed(3) })}>
          <i style={{ left: `${100 * c.src_in / duration}%`, width: `${100 * (c.src_out - c.src_in) / duration}%` }} />
        </div>
      ) : null}
      <p className="ed-hint" data-testid="time-end">{tx('editor.time.end', { t: tc ? timecode(clipEnd(c), fps) : (clipEnd(c) / 1e6).toFixed(3) })}{speed !== 1 ? tx('editor.time.speedNote', { x: speed }) : ''}</p>
    </>
  );
}


type Edge = 'left' | 'hcenter' | 'right' | 'top' | 'vcenter' | 'bottom';
const EDGES: [Edge, Key, React.ReactNode][] = [
  ['left', 'editor.align.left', <AlignStartVertical size={13} />], ['hcenter', 'editor.align.hcenter', <AlignCenterVertical size={13} />], ['right', 'editor.align.right', <AlignEndVertical size={13} />],
  ['top', 'editor.align.top', <AlignStartHorizontal size={13} />], ['vcenter', 'editor.align.vcenter', <AlignCenterHorizontal size={13} />], ['bottom', 'editor.align.bottom', <AlignEndHorizontal size={13} />],
];
const T = '/visual/transform';

function useBoxes(project: Project, many: Hit[], at: Us) {
  const aspects = useAspects([...new Set(many.map((h) => pathOf(h.clip)).filter((p): p is string => !!p))]);
  return many.map((h) => {
    const b = layerBox(project, h.clip, h.track, Math.min(Math.max(at, h.clip.start), clipEnd(h.clip) - 1), aspects[pathOf(h.clip) ?? '']);
    const xs = b.quad.map((p) => p[0]), ys = b.quad.map((p) => p[1]);
    return { h, tf: b.tf, x0: Math.min(...xs), x1: Math.max(...xs), y0: Math.min(...ys), y1: Math.max(...ys), aspect: aspects[pathOf(h.clip) ?? ''] };
  });
}

function alignOps(boxes: ReturnType<typeof useBoxes>, edge: Edge, [L, Tp, R, B]: [number, number, number, number]): Op[] {
  return boxes.flatMap((b) => {
    const horiz = edge === 'left' || edge === 'hcenter' || edge === 'right';
    const d = edge === 'left' ? L - b.x0 : edge === 'right' ? R - b.x1 : edge === 'hcenter' ? (L + R) / 2 - (b.x0 + b.x1) / 2
      : edge === 'top' ? Tp - b.y0 : edge === 'bottom' ? B - b.y1 : (Tp + B) / 2 - (b.y0 + b.y1) / 2;
    if (Math.abs(d) < 0.5) return [];
    const k = horiz ? 'x' : 'y';
    return [{ op: 'set', clip: b.h.clip.id, path: `${T}/${k}`, value: Math.round(b.tf[k] + d) } as Op];
  });
}

export function AlignFit({ project, playhead, many, raw }: MoreCtx) {
  const tx = useT();
  const boxes = useBoxes(project, many, playhead);
  const { width: SW, height: SH } = project.stage;
  const several = boxes.length > 1;
  const bounds: [number, number, number, number] = several ? [Math.min(...boxes.map((b) => b.x0)), Math.min(...boxes.map((b) => b.y0)), Math.max(...boxes.map((b) => b.x1)), Math.max(...boxes.map((b) => b.y1))] : [0, 0, SW, SH];
  const fitOps = (how: 'fit' | 'fill' | 'stretch'): Op[] => boxes.flatMap((b) => {
    if (!b.aspect) return [];
    const same = Math.abs(b.aspect / (SW / SH) - 1) <= 0.02;
    const cover = (b.h.clip.visual as { fill?: { type?: string } } | undefined)?.fill?.type === 'cover';
    const [bw, bh] = same ? [SW, SH] : b.aspect > SW / SH ? [SW, SW / b.aspect] : [SH * b.aspect, SH];
    const k = Math.max(SW / bw, SH / bh);
    const base = cover ? k : 1;
    const [sx, sy] = how === 'fit' ? [1 / base, 1 / base] : how === 'fill' ? [k / base, k / base] : [SW / bw / base, SH / bh / base];
    const id = b.h.clip.id, r4 = (x: number) => +x.toFixed(4);
    return [{ op: 'set', clip: id, path: `${T}/scale_x`, value: r4(sx) }, { op: 'set', clip: id, path: `${T}/scale_y`, value: r4(sy) }, { op: 'set', clip: id, path: `${T}/x`, value: 0 }, { op: 'set', clip: id, path: `${T}/y`, value: 0 }] as Op[];
  });
  const canFit = boxes.some((b) => b.aspect);
  return (
    <>
      <Row label={several ? tx('editor.align.each') : tx('editor.align.stage')}>
        <span className="ed-align" role="group" aria-label={several ? tx('editor.align.each') : tx('editor.align.stage')} data-testid="align">
          {EDGES.map(([e, k, icon]) => <button key={e} type="button" className="ed-icon-btn" aria-label={tx(k)} title={tx(k)} data-edge={e} onClick={() => { const ops = alignOps(boxes, e, bounds); if (ops.length) raw(ops); }}>{icon}</button>)}
        </span>
      </Row>
      {boxes.length >= 3 && <Row label={tx('editor.align.gaps')}>
        {(['x', 'y'] as const).map((axis) => <button type="button" className="ed-chip" data-gap={axis} key={axis} onClick={() => {
          const gaps = distribute(boxes.map((b) => ({ id: b.h.clip.id, start: b[`${axis}0`], end: b[`${axis}1`] })));
          const ops = gaps.filter(({ delta }) => Math.abs(delta) >= 0.5).map(({ id, delta }): Op => ({
            op: 'set', clip: id, path: `${T}/${axis}`, value: Math.round(boxes.find((b) => b.h.clip.id === id)!.tf[axis] + delta),
          }));
          if (ops.length) raw(ops);
        }}>{tx(axis === 'x' ? 'editor.align.gapX' : 'editor.align.gapY')}</button>)}
      </Row>}
      {canFit && (
        <Row label={tx('editor.fit.label')}>
          {(['fit', 'fill', 'stretch'] as const).map((h) => <button key={h} type="button" className="ed-chip" data-fit={h} onClick={() => raw(fitOps(h))}>{tx(`editor.fit.${h}`)}</button>)}
        </Row>
      )}
    </>
  );
}


const RATIOS: [string, number | null][] = [['original', null], ['16:9', 16 / 9], ['9:16', 9 / 16], ['1:1', 1], ['4:3', 4 / 3], ['3:4', 3 / 4]];
export function cropFor(a: number, r: number | null) {
  if (r === null || Math.abs(a / r - 1) < 0.002) return { left: 0, top: 0, right: 0, bottom: 0 };
  const side = a > r ? +((1 - r / a) / 2).toFixed(4) : 0, tb = a > r ? 0 : +((1 - a / r) / 2).toFixed(4);
  return { left: side, top: tb, right: side, bottom: tb };
}
export function CropRatio({ project, playhead, many, raw, drag }: MoreCtx) {
  const tx = useT();
  const latest = React.useRef<Op[] | null>(null);
  const finish = () => { if (latest.current) drag?.end(latest.current); latest.current = null; };
  const boxes = useBoxes(project, many, playhead).filter((b) => b.aspect);
  if (!boxes.length) return null;
  const cur = (c: Clip) => ({ left: 0, top: 0, right: 0, bottom: 0, ...c.visual?.crop });
  const crop = cur(boxes[0]!.h.clip);
  const now = RATIOS.find(([, r]) => boxes.every((b) => {
    const c = cur(b.h.clip), expected = cropFor(b.aspect!, r);
    return Math.abs(c.left + c.right - 2 * expected.left) < 0.0001 && Math.abs(c.top + c.bottom - 2 * expected.top) < 0.0001;
  }))?.[0];
  return (
    <>
    <Row label={tx('editor.crop.ratio')}>
      <span className="ed-feat-row" data-testid="crop-ratio">
        {RATIOS.map(([name, r]) => (
          <button key={name} type="button" className="ed-chip" aria-pressed={now === name} data-ratio={name}
            onClick={() => raw(boxes.map((b) => ({ op: 'set', clip: b.h.clip.id, path: '/visual/crop', value: cropFor(b.aspect!, r) }) as Op))}>
            {name === 'original' ? tx('editor.crop.original') : name}
          </button>
        ))}
      </span>
    </Row>
    {(['x', 'y'] as const).map((axis) => {
      const [a, b] = axis === 'x' ? [crop.left, crop.right] : [crop.top, crop.bottom];
      if (!a && !b) return null;
      const label = tx(axis === 'x' ? 'editor.crop.panX' : 'editor.crop.panY');
      const ops = (v: number) => boxes.map(({ h }): Op => ({ op: 'set', clip: h.clip.id, path: '/visual/crop', value: panCrop(cur(h.clip), axis, v) }));
      return <Row key={axis} label={label}>
        <input className="ed-slider" type="range" aria-label={label} min={0} max={100} value={Math.round(a / (a + b) * 100)}
          style={{ '--p': `${a / (a + b) * 100}%` } as React.CSSProperties}
          onChange={(e) => { latest.current = ops(Number(e.target.value)); (drag?.move ?? raw)(latest.current); }}
          onPointerUp={finish} onPointerCancel={finish} onKeyUp={finish} onBlur={finish} />
      </Row>;
    })}
    </>
  );
}

export function MultiNote({ n, same }: { n: number; same: number }) {
  const tx = useT();
  return (
    <p className="ed-note" data-tone="info" role="status" data-testid="multi-note" data-n={same}>
      {tx('editor.multi.note', { n, m: same })}{same < n ? tx('editor.multi.skip', { k: n - same }) : ''}
    </p>
  );
}


export const CANVAS: [string, number][] = [['16:9', 16 / 9], ['21:9', 21 / 9], ['4:3', 4 / 3], ['2.35:1', 2.35], ['2:1', 2], ['1.85:1', 1.85], ['9:16', 9 / 16], ['3:4', 3 / 4], ['9:19.5', 9 / 19.5], ['1:1', 1], ['1:2', 0.5]];
export function CanvasRatio({ project, apply }: { project: Project; apply: (ops: Op[]) => void }) {
  const tx = useT();
  const { width: w, height: h } = project.stage;
  const long = Math.max(w, h);
  const first = project.tracks.filter((t) => t.kind === 'video').flatMap((t) => t.clips).sort((a, b) => a.start - b.start).map(pathOf).find(Boolean);
  const aspects = useAspects(first ? [first] : []);
  const orig = first ? aspects[first] : undefined;
  const set = ([nw, nh]: [number, number]) => { if (nw !== w || nh !== h) apply([{ op: 'set_project', path: '/stage/width', value: nw }, { op: 'set_project', path: '/stage/height', value: nh }] as Op[]); };
  const near = (r: number) => Math.abs(w / h / r - 1) < 0.006;
  const preset = CANVAS.find(([, r]) => near(r))?.[0];
  const [editing, setEditing] = React.useState(false);
  const value = editing ? 'custom' : preset ?? (orig && near(orig) ? 'original' : 'custom');
  const [cw, setCw] = React.useState<string | null>(null), [ch, setCh] = React.useState<string | null>(null);
  const custom = () => {
    const nw = Number(cw ?? w), nh = Number(ch ?? h);
    setCw(null); setCh(null);
    if (Number.isFinite(nw) && Number.isFinite(nh) && nw >= 16 && nh >= 16 && nw <= 8192 && nh <= 8192) set([even(nw), even(nh)]);
  };
  return (
    <>
      <Row label={tx('editor.draft.ratio')}>
        <select className="ed-select" aria-label={tx('editor.draft.ratio')} data-testid="draft-ratio" value={value}
          onChange={(e) => { const v = e.target.value; setEditing(v === 'custom'); if (v === 'original') { if (orig) set(sizeFor(long, orig)); } else if (v !== 'custom') set(sizeFor(long, CANVAS.find(([n]) => n === v)![1])); }}>
          {orig && <option value="original">{tx('editor.draft.ratioOriginal')}</option>}
          <option value="custom">{tx('editor.draft.ratioCustom')}</option>
          <optgroup label={tx('editor.draft.ratioWide')}>{CANVAS.slice(0, 6).map(([n]) => <option key={n} value={n}>{n}</option>)}</optgroup>
          <optgroup label={tx('editor.draft.ratioTall')}>{CANVAS.slice(6).map(([n]) => <option key={n} value={n}>{n === '9:19.5' ? tx('editor.draft.ratioPhone') : n}</option>)}</optgroup>
        </select>
      </Row>
      {value === 'custom' && (
        <Row label={tx('editor.draft.ratioSize')}>
          <span className="ed-pair" data-testid="draft-size" onBlur={(e) => { if (!e.currentTarget.contains(e.relatedTarget)) custom(); }}>
            <input className="ed-time-in" aria-label={tx('editor.draft.ratioW')} value={cw ?? String(w)} onChange={(e) => setCw(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && (e.target as HTMLInputElement).blur()} />
            <span className="ed-unit">×</span>
            <input className="ed-time-in" aria-label={tx('editor.draft.ratioH')} value={ch ?? String(h)} onChange={(e) => setCh(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && (e.target as HTMLInputElement).blur()} />
          </span>
        </Row>
      )}
    </>
  );
}
