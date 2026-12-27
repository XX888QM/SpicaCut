import * as React from 'react';
import { RotateCcw } from 'lucide-react';
import { compare } from '../commands';
import { capture } from '../geom';
import { useEd, useStore } from '../store';
import type { Clip, Op, Track } from '../types';
import { t as tr, useT, type Key } from '../../i18n/index.ts';
import { dragWriter } from './dragWrite.ts';
import { curveFn } from './bspline';
import { ResetBtn, SliderRow } from './controls';
import './color.css';

type Pts = [number, number][];
type Rgb = { r: number; g: number; b: number };
type Page = { drag?: ReturnType<typeof useDragWrite>; t: { clip: Clip; track: Track }; apply: (ops: Op[]) => void };

const r4 = (x: number) => Math.round(x * 1e4) / 1e4;
const clamp = (x: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, x));
const get = (o: unknown, path: string): unknown => path.split('/').slice(1).reduce<unknown>((x, k) => (x == null ? undefined : (x as Record<string, unknown>)[k]), o);
const set = (c: Clip, path: string, value: unknown): Op => ({ op: 'set', clip: c.id, path, value });
const release = (el: Element, id: number) => { try { el.releasePointerCapture(id); } catch {  } };

export function useDragWrite(locked: boolean) {
  const store = useStore();
  return React.useMemo(() => locked
    ? { move: (_: Op[]) => {}, end: (_: Op[]) => store.say(tr('editor.store.locked')) }
    : dragWriter(store.apply), [locked, store]);
}

function useWidth<T extends HTMLElement>(init: number): [React.RefObject<T | null>, number] {
  const ref = React.useRef<T>(null);
  const [w, setW] = React.useState(init);
  React.useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    setW(el.clientWidth || init);
    const ro = new ResizeObserver(([e]) => setW(Math.round(e!.contentRect.width) || init));
    ro.observe(el);
    return () => ro.disconnect();
  }, [init]);
  return [ref, w];
}

export function CompareBtn({ compact }: { compact?: boolean }) {
  const t = useT();
  const store = useStore();
  const on = useEd((s) => s.comparing);
  const off = React.useCallback(() => { void compare(store, false); }, [store]);
  React.useEffect(() => {
    addEventListener('blur', off);
    return () => { removeEventListener('blur', off); off(); };
  }, [off]);
  if (!store.backend.preview?.compare) return null;
  return (
    <>
      <button type="button" className="ed-chip" aria-pressed={on} data-testid="compare"
        onPointerDown={(e) => { if (e.button === 0) void compare(store, true); }}
        onPointerUp={off} onPointerCancel={off} onPointerLeave={off} onBlur={off}
        onKeyDown={(e) => { if ((e.key === ' ' || e.key === 'Enter') && !e.repeat) { e.preventDefault(); void compare(store, true); } }}
        onKeyUp={(e) => { if (e.key === ' ' || e.key === 'Enter') off(); }}>{on ? t('editor.color.releaseToSee') : compact ? t('editor.color.holdShort') : t('editor.color.hold')}</button>
      {!compact && <p className="ed-hint">{t('editor.color.compareHint')}</p>}
    </>
  );
}

function Head({ hint, changed, onReset }: { hint: string; changed: boolean; onReset: () => void }) {
  const t = useT();
  return (
    <div className="ed-color-head">
      <p className="ed-hint">{hint}</p>
      <span className="ed-color-tools">
        <CompareBtn compact />
        <button type="button" className="ed-chip" disabled={!changed} onClick={onReset} title={t('editor.color.resetPageTip')}><RotateCcw size={12} />{t('editor.color.resetPage')}</button>
      </span>
    </div>
  );
}


export const BANDS: [string, Key, string][] = [
  ['red', 'editor.hsl.red', 'var(--ed-hsl-red)'], ['orange', 'editor.hsl.orange', 'var(--ed-hsl-orange)'], ['yellow', 'editor.hsl.yellow', 'var(--ed-hsl-yellow)'], ['green', 'editor.hsl.green', 'var(--ed-hsl-green)'],
  ['cyan', 'editor.hsl.cyan', 'var(--ed-hsl-cyan)'], ['blue', 'editor.hsl.blue', 'var(--ed-hsl-blue)'], ['purple', 'editor.hsl.purple', 'var(--ed-hsl-purple)'], ['magenta', 'editor.hsl.magenta', 'var(--ed-hsl-magenta)'],
];
const HSL_KEYS: [string, Key][] = [['hue', 'editor.hsl.hue'], ['saturation', 'editor.hsl.saturation'], ['lightness', 'editor.hsl.lightness']];
function trackOf(band: string, k: string): string {
  const i = BANDS.findIndex(([b]) => b === band), c = BANDS[i]![2];
  const prev = BANDS[(i + 7) % 8]![2], next = BANDS[(i + 1) % 8]![2];
  if (k === 'hue') return `linear-gradient(to right, ${prev}, ${c}, ${next})`;
  if (k === 'saturation') return `linear-gradient(to right, color-mix(in srgb, ${c} 12%, var(--ed-color-gray)), ${c})`;
  return `linear-gradient(to right, color-mix(in srgb, ${c} 45%, var(--ed-color-black)), ${c}, color-mix(in srgb, ${c} 45%, var(--ed-color-white)))`;
}
let lastBand = 'red';

export function HslPage({ t, apply, drag: shared }: Page) {
  const tt = useT();
  const [band, setBand] = React.useState(lastBand);
  const hsl = (get(t.clip, '/visual/hsl') ?? {}) as Record<string, Record<string, number> | undefined>;
  const at = (b: string, k: string) => hsl[b]?.[k] ?? 0;
  const local = useDragWrite(!!t.track.locked);
  const drag = shared ?? local;
  const dirty = BANDS.flatMap(([b]) => HSL_KEYS.filter(([k]) => at(b, k) !== 0).map(([k]) => `/visual/hsl/${b}/${k}`));
  const pick = (b: string) => { lastBand = b; setBand(b); };
  return (
    <div className="ed-color-page" data-testid="hsl-page">
      <Head hint={tt('editor.hsl.hint')} changed={dirty.length > 0} onReset={() => apply(dirty.map((p) => set(t.clip, p, 0)))} />
      <div className="ed-hsl-dots" role="radiogroup" aria-label={tt('editor.hsl.pick')}>
        {BANDS.map(([id, name, dot]) => (
          <button key={id} type="button" role="radio" aria-checked={band === id} aria-label={tt(name)} title={tt(name)} className="ed-hsl-dot"
            data-changed={HSL_KEYS.some(([k]) => at(id, k) !== 0) ? '' : undefined} style={{ '--dot': dot } as React.CSSProperties} onClick={() => pick(id)}>
            <i />
          </button>
        ))}
      </div>
      {HSL_KEYS.map(([k, label]) => {
        const path = `/visual/hsl/${band}/${k}`;
        return (
          <SliderRow key={`${band}-${k}`} label={tt(label)} value={Math.round(at(band, k) * 100)} min={-100} max={100} reset={0} track={trackOf(band, k)}
            onLive={(v) => drag.move([set(t.clip, path, v / 100)])} onCommit={(v) => drag.end([set(t.clip, path, v / 100)])} />
        );
      })}
    </div>
  );
}


const CHANNELS: [string, Key, string][] = [['master', 'editor.tone.master', 'var(--ed-curve-master)'], ['red', 'editor.hsl.red', 'var(--ed-curve-red)'], ['green', 'editor.hsl.green', 'var(--ed-curve-green)'], ['blue', 'editor.hsl.blue', 'var(--ed-curve-blue)']];
const PLAIN: Pts = [[0, 0], [0.5, 0.5], [1, 1]];
const BLACK_AT = 0.073, WHITE_AT = 0.954;

function ToneCurve({ points, color, name, onLive, onCommit }: { points: Pts; color: string; name: string; onLive: (p: Pts) => void; onCommit: (p: Pts) => void }) {
  const t = useT();
  const [box, w] = useWidth<HTMLDivElement>(260);
  const h = Math.min(w, 320);
  const [live, setLive] = React.useState<Pts | null>(null);
  const [hot, setHot] = React.useState(-1);
  const drag = React.useRef<{ i: number; list: Pts; gone: boolean; changed: boolean } | null>(null);
  const pts = live ?? points;
  const px = ([x, y]: [number, number]) => [x * w, (1 - y) * h] as const;
  const local = (e: { clientX: number; clientY: number }) => { const r = box.current!.getBoundingClientRect(); return [e.clientX - r.left, e.clientY - r.top] as const; };
  const near = (x: number, y: number) => pts.findIndex((p) => { const [a, b] = px(p); return Math.hypot(a - x, b - y) < 10; });
  const end = (i: number, list: Pts) => i === 0 || i === list.length - 1;
  const place = (list: Pts, i: number, x: number, y: number): Pts => {
    const lo = list[i - 1], hi = list[i + 1];
    const nx = end(i, list) ? list[i]![0] : clamp(x, lo![0] + 0.01, hi![0] - 0.01);
    const ny = clamp(y, lo ? lo[1] : 0, hi ? hi[1] : 1);
    return list.map((p, j) => (j === i ? [r4(nx), r4(ny)] : p)) as Pts;
  };
  const down = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    const [x, y] = local(e);
    let i = near(x, y), list = pts.map((p) => [...p]) as Pts, added = false;
    if (i < 0) {
      const u = clamp(x / w, 0, 1);
      i = list.findIndex((p) => p[0] > u);
      if (i <= 0 || u - list[i - 1]![0] < 0.01 || list[i]![0] - u < 0.01) return;
      list.splice(i, 0, [u, 0]);
      list = place(list, i, u, 1 - y / h);
      added = true;
    }
    capture(e.currentTarget, e.pointerId);
    drag.current = { i, list, gone: false, changed: added };
    if (added) { setLive(list); onLive(list); }
  };
  const move = (e: React.PointerEvent<HTMLDivElement>) => {
    const [x, y] = local(e), d = drag.current;
    if (!d) { setHot(near(x, y)); return; }
    if (!end(d.i, d.list) && (y < -24 || y > h + 24)) {
      const left = d.list.filter((_, k) => k !== d.i) as Pts;
      d.gone = true; d.changed = true;
      setLive(left); onLive(left);
      return;
    }
    d.gone = false; d.changed = true;
    d.list = place(d.list, d.i, x / w, 1 - y / h);
    setLive(d.list); onLive(d.list);
  };
  const up = (e: React.PointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (!d) return;
    drag.current = null;
    release(e.currentTarget, e.pointerId);
    setLive(null);
    if (d.changed) onCommit(d.gone ? (d.list.filter((_, k) => k !== d.i) as Pts) : d.list);
  };
  const dbl = (e: React.MouseEvent) => {
    const [x, y] = local(e), i = near(x, y);
    if (i > 0 && i < pts.length - 1) onCommit(pts.filter((_, k) => k !== i) as Pts);
  };
  const key = (i: number) => (e: React.KeyboardEvent) => {
    const k = e.shiftKey ? 0.05 : 0.01;
    const dx = e.key === 'ArrowLeft' ? -k : e.key === 'ArrowRight' ? k : 0, dy = e.key === 'ArrowDown' ? -k : e.key === 'ArrowUp' ? k : 0;
    if (dx || dy) { e.preventDefault(); onCommit(place(pts, i, pts[i]![0] + dx, pts[i]![1] + dy)); }
    if ((e.key === 'Delete' || e.key === 'Backspace') && !end(i, pts)) { e.preventDefault(); onCommit(pts.filter((_, j) => j !== i) as Pts); }
  };
  const f = curveFn(pts);
  const line = Array.from({ length: 97 }, (_, k) => { const x = k / 96; return `${k ? 'L' : 'M'}${(x * w).toFixed(1)},${((1 - clamp(f(x), 0, 1)) * h).toFixed(1)}`; }).join('');
  return (
    <div className="ed-tone-wrap">
      <div ref={box} className="ed-tone" style={{ height: h }} data-testid="tone-curve" role="group" aria-label={t('editor.tone.curveOf', { name })}
        onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={up} onPointerLeave={() => setHot(-1)} onDoubleClick={dbl}>
        <svg width={w} height={h} aria-hidden={false}>
          {[0.25, 0.5, 0.75].map((k) => <g key={k} className="ed-tone-grid"><line x1={k * w} x2={k * w} y1={0} y2={h} /><line x1={0} x2={w} y1={k * h} y2={k * h} /></g>)}
          {[BLACK_AT, WHITE_AT].map((k) => <line key={k} className="ed-tone-mark" x1={k * w} x2={k * w} y1={h - 7} y2={h} />)}
          <line className="ed-tone-diag" x1={0} y1={h} x2={w} y2={0} />
          <path d={line} className="ed-tone-line" style={{ stroke: color }} />
          {pts.map((p, i) => {
            const [cx, cy] = px(p);
            return <circle key={i} cx={cx} cy={cy} r={hot === i || drag.current?.i === i ? 5.5 : 4.5} className="ed-tone-pt" data-hot={hot === i ? '' : undefined} style={{ '--c': color } as React.CSSProperties}
              tabIndex={0} role="slider" aria-label={t('editor.tone.point', { i: i + 1 })} aria-valuetext={t('editor.tone.value', { x: Math.round(p[0] * 100), y: Math.round(p[1] * 100) })} onKeyDown={key(i)} />;
          })}
        </svg>
      </div>
      <div className="ed-tone-ramp" aria-hidden><i style={{ left: `${BLACK_AT * 100}%` }}>{t('editor.tone.black')}</i><i style={{ left: `${WHITE_AT * 100}%` }}>{t('editor.tone.white')}</i></div>
    </div>
  );
}

let lastChannel = 'master';

export function CurvesPage({ t, apply, drag: shared }: Page) {
  const tt = useT();
  const [ch, setCh] = React.useState(lastChannel);
  const curves = (get(t.clip, '/visual/curves') ?? {}) as Record<string, Pts | undefined>;
  const local = useDragWrite(!!t.track.locked);
  const drag = shared ?? local;
  const path = `/visual/curves/${ch}`;
  const cur = curves[ch]?.length ? curves[ch]! : PLAIN;
  const dirty = CHANNELS.filter(([c]) => curves[c]?.length).map(([c]) => c);
  const color = CHANNELS.find(([c]) => c === ch)![2];
  return (
    <div className="ed-color-page" data-testid="curves-page">
      <Head hint={tt('editor.tone.hint')} changed={dirty.length > 0} onReset={() => apply(dirty.map((c) => set(t.clip, `/visual/curves/${c}`, [])))} />
      <div className="ed-row-ctl ed-row-free">
        <label className="ed-ctl-label">{tt('editor.tone.channel')}</label>
        <span className="ed-row-body">
          <div className="ed-seg" role="tablist" aria-label={tt('editor.tone.channels')} data-small="">
            {CHANNELS.map(([id, name, c]) => (
              <button key={id} type="button" role="tab" aria-selected={ch === id} onClick={() => { lastChannel = id; setCh(id); }}>
                <span className="ed-seg-dot" style={{ background: c }} />{tt(name)}{curves[id]?.length ? <span className="ed-seg-mark" aria-label={tt('editor.tone.changed')} /> : null}
              </button>
            ))}
          </div>
        </span>
      </div>
      <ToneCurve key={`${t.clip.id}-${ch}`} points={cur} color={color} name={tt(CHANNELS.find(([c]) => c === ch)![1])}
        onLive={(p) => drag.move([set(t.clip, path, p)])} onCommit={(p) => drag.end([set(t.clip, path, p)])} />
      <div className="ed-color-foot">
        <span className="ed-hint">{ch === 'master' ? tt('editor.tone.masterHint') : tt('editor.tone.channelHint')}</span>
        <button type="button" className="ed-chip" disabled={!curves[ch]?.length} onClick={() => apply([set(t.clip, path, [])])}><RotateCcw size={12} />{tt('editor.tone.resetOne')}</button>
      </div>
    </div>
  );
}


const RED_AT = (103 / 180) * Math.PI;
const angleOf = (hue: number) => RED_AT + hue * 2 * Math.PI;
const hueOf = (a: number) => ((((a - RED_AT) / (2 * Math.PI)) % 1) + 1) % 1;
export function wheelAt(w: Rgb, hue: number, far: number, lim: number): Rgb {
  const mean = (w.r + w.g + w.b) / 3, d = clamp(far, 0, 1) * 0.2, a = hue * 2 * Math.PI;
  const c = (k: number) => r4(clamp(mean + Math.cos(a - (k * 2 * Math.PI) / 3) * d, -lim, lim));
  return { r: c(0), g: c(1), b: c(-1) };
}
export function wheelColor(w: Rgb): { hue: number; far: number } {
  const x = w.r - (w.g + w.b) / 2, y = 0.866 * (w.g - w.b);
  return { hue: (((Math.atan2(y, x) / (2 * Math.PI)) % 1) + 1) % 1, far: Math.min(1, Math.hypot(x, y) / 0.3) };
}
const RING = `conic-gradient(from ${90 - 103}deg, ${Array.from({ length: 13 }, (_, i) => `hsl(${(360 - i * 30) % 360} 58% 54%) ${i * 30}deg`).join(', ')})`;

const ZONES: [string, Key, number][] = [['shadows', 'editor.wheel.shadows', 0.8], ['midtones', 'editor.wheel.midtones', 0.9], ['highlights', 'editor.wheel.highlights', 0.8]];
const signed = (v: number) => { const n = Math.round(v * 100); return `${n > 0 ? '+' : n < 0 ? '−' : ''}${Math.abs(n)}`; };

function Wheel({ zone, label, lim, size, value, level, onLive, onCommit, onLevel, onReset }: {
  zone: string; label: string; lim: number; size: number; value: Rgb; level: number;
  onLive: (w: Rgb) => void; onCommit: (w: Rgb) => void; onLevel: { live: (v: number) => void; commit: (v: number) => void }; onReset: () => void;
}) {
  const t = useT();
  const [live, setLive] = React.useState<Rgb | null>(null);
  const w = live ?? value;
  const { hue, far } = wheelColor(w);
  const reach = size / 2 - 10;
  const a = angleOf(hue), px = size / 2 + Math.cos(a) * far * reach, py = size / 2 - Math.sin(a) * far * reach;
  const drag = React.useRef<{ x: number; y: number; hue: number; far: number; last: Rgb | null } | null>(null);
  const put = (next: Rgb) => { if (drag.current) drag.current.last = next; setLive(next); onLive(next); };
  const down = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    capture(e.currentTarget, e.pointerId);
    drag.current = { x: e.clientX, y: e.clientY, hue, far, last: null };
    const r = e.currentTarget.getBoundingClientRect(), dx = e.clientX - r.left - size / 2, dy = size / 2 - (e.clientY - r.top);
    if (Math.hypot(e.clientX - r.left - px, e.clientY - r.top - py) > 8 && Math.hypot(dx, dy) > size * 0.06) {
      const f = Math.min(1, Math.hypot(dx, dy) / reach), hh = hueOf(Math.atan2(dy, dx));
      drag.current = { x: e.clientX, y: e.clientY, hue: hh, far: f, last: null };
      put(wheelAt(w, hh, f, lim));
    }
  };
  const move = (e: React.PointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (!d) return;
    const k = e.shiftKey ? 0.2 : 1, a0 = angleOf(d.hue);
    const x = Math.cos(a0) * d.far * reach + (e.clientX - d.x) * k, y = Math.sin(a0) * d.far * reach - (e.clientY - d.y) * k;
    put(wheelAt(w, hueOf(Math.atan2(y, x)), Math.min(1, Math.hypot(x, y) / reach), lim));
  };
  const up = (e: React.PointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (!d) return;
    drag.current = null;
    release(e.currentTarget, e.pointerId);
    if (d.last) onCommit(d.last);
    setLive(null);
  };
  const zero = wheelAt(w, 0, 0, lim);
  const nudge = (e: React.KeyboardEvent) => {
    const k = (e.shiftKey ? 1 : 4) / reach;
    const dx = e.key === 'ArrowLeft' ? -k : e.key === 'ArrowRight' ? k : 0, dy = e.key === 'ArrowDown' ? -k : e.key === 'ArrowUp' ? k : 0;
    if (!dx && !dy) return;
    e.preventDefault();
    const x = Math.cos(a) * far + dx, y = Math.sin(a) * far + dy;
    onCommit(wheelAt(w, hueOf(Math.atan2(y, x)), Math.min(1, Math.hypot(x, y)), lim));
  };
  const mean = (w.r + w.g + w.b) / 3, plain = far < 0.006;
  const changed = !plain || level !== 0;
  return (
    <div className="ed-wheel" style={{ width: size }} data-testid={`wheel-${zone}`}>
      <div className="ed-wheel-head"><span>{label}</span>{changed ? <ResetBtn label={t('editor.wheel.resetOf', { label })} onClick={onReset} /> : <span className="ed-wheel-blank" />}</div>
      <div className="ed-wheel-disc" style={{ width: size, height: size, backgroundImage: `${'radial-gradient(circle closest-side, var(--ed-wheel-core) 0, var(--ed-wheel-veil) 58%, var(--ed-wheel-veil-edge) calc(100% - 8px), var(--ed-wheel-rim) calc(100% - 8px), var(--ed-wheel-rim) calc(100% - 6.5px), transparent calc(100% - 6px))'}, ${RING}` }}
        role="slider" tabIndex={0} aria-label={t('editor.wheel.push', { label })} aria-valuetext={plain ? t('editor.wheel.neutral') : t('editor.wheel.pushed', { deg: Math.round(hue * 360), pct: Math.round(far * 100) })}
        onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={up} onKeyDown={nudge}
        onDoubleClick={() => { if (!plain) onCommit(zero); }} title={t('editor.wheel.tip')}>
        <svg className="ed-wheel-svg" width={size} height={size} aria-hidden>
          <circle cx={size / 2} cy={size / 2} r={reach * 0.5} className="ed-wheel-guide" />
          <line x1={size / 2 - 6} x2={size / 2 + 6} y1={size / 2} y2={size / 2} className="ed-wheel-cross" />
          <line y1={size / 2 - 6} y2={size / 2 + 6} x1={size / 2} x2={size / 2} className="ed-wheel-cross" />
          {!plain && <line x1={size / 2} y1={size / 2} x2={px} y2={py} className="ed-wheel-arm" />}
        </svg>
        <span className="ed-wheel-puck" data-plain={plain ? '' : undefined} style={{ left: px, top: py, background: plain ? undefined : `hsl(${Math.round(hue * 360)} ${Math.round(35 + 50 * far)}% 60%)` }} />
      </div>
      <SliderRow compact label={t('editor.wheel.level', { label })} value={Math.round((level / lim) * 100)} min={-100} max={100} reset={0}
        onLive={(v) => onLevel.live(r4((v / 100) * lim))} onCommit={(v) => onLevel.commit(r4((v / 100) * lim))} />
      <div className="ed-wheel-rgb" aria-label={t('editor.wheel.rgb', { label })}>
        <span data-c="r">{signed(w.r - mean)}</span><span data-c="g">{signed(w.g - mean)}</span><span data-c="b">{signed(w.b - mean)}</span>
      </div>
    </div>
  );
}

export function WheelsPage({ t, apply, drag: shared }: Page) {
  const tt = useT();
  const [box, width] = useWidth<HTMLDivElement>(260);
  const per = width >= 340 ? 3 : 2, gap = 14;
  const size = Math.max(92, Math.min(132, Math.floor((width - (per - 1) * gap) / per)));
  const wheels = (get(t.clip, '/visual/wheels') ?? {}) as Record<string, Partial<Rgb & { level: number }> | undefined>;
  const local = useDragWrite(!!t.track.locked);
  const drag = shared ?? local;
  const of = (z: string): Rgb & { level: number } => ({ r: wheels[z]?.r ?? 0, g: wheels[z]?.g ?? 0, b: wheels[z]?.b ?? 0, level: wheels[z]?.level ?? 0 });
  const rgbOps = (z: string, w: Rgb) => (['r', 'g', 'b'] as const).map((k) => set(t.clip, `/visual/wheels/${z}/${k}`, w[k]));
  const nonzero = (z: string) => (['r', 'g', 'b', 'level'] as const).filter((k) => of(z)[k] !== 0).map((k) => set(t.clip, `/visual/wheels/${z}/${k}`, 0));
  const dirty = ZONES.flatMap(([z]) => nonzero(z));
  return (
    <div className="ed-color-page" data-testid="wheels-page">
      <Head hint={tt('editor.wheel.hint')} changed={dirty.length > 0} onReset={() => apply(dirty)} />
      <div ref={box} className="ed-wheels" style={{ gap }}>
        {ZONES.map(([z, label, lim]) => {
          const v = of(z);
          return (
            <Wheel key={`${t.clip.id}-${z}`} zone={z} label={tt(label)} lim={lim} size={size} value={v} level={v.level}
              onLive={(w) => drag.move(rgbOps(z, w))} onCommit={(w) => drag.end(rgbOps(z, w))}
              onLevel={{ live: (x) => drag.move([set(t.clip, `/visual/wheels/${z}/level`, x)]), commit: (x) => drag.end([set(t.clip, `/visual/wheels/${z}/level`, x)]) }}
              onReset={() => apply(nonzero(z))} />
          );
        })}
      </div>
      <p className="ed-hint">{tt('editor.wheel.more')}</p>
    </div>
  );
}
