import * as React from 'react';
import { capture } from '../geom';
import { useT, type Key } from '../../i18n/index.ts';
import { editCurve, visibleHandles, speedAt, type Pts } from './curveHandles.ts';

export type { Pts };
const LO = 0.1, HI = 10;
const H = 132, PAD = 10;
const shown = (v: number) => +v.toFixed(2);

export const PRESETS: [Key, Pts][] = [
  ['editor.curve.custom', [[0, 1], [1, 1]]],
  ['editor.curve.slowFast', [[0, 0.5], [0.5, 1], [1, 3]]],
  ['editor.curve.fastSlow', [[0, 3], [0.5, 1], [1, 0.5]]],
  ['editor.curve.slowMid', [[0, 2], [0.4, 0.4], [0.6, 0.4], [1, 2]]],
  ['editor.curve.fastMid', [[0, 0.8], [0.45, 4], [0.55, 4], [1, 0.8]]],
  ['editor.curve.ends', [[0, 4], [0.25, 0.6], [0.75, 0.6], [1, 4]]],
  ['editor.curve.montage', [[0, 0.6], [0.18, 0.6], [0.32, 4], [0.46, 4], [0.58, 0.5], [0.7, 0.5], [0.82, 3], [1, 3]]],
  ['editor.curve.hero', [[0, 1], [0.2, 5], [0.36, 5], [0.46, 0.4], [0.62, 0.4], [0.72, 5], [0.86, 5], [1, 1]]],
  ['editor.curve.bullet', [[0, 5], [0.38, 5], [0.45, 0.3], [0.58, 0.3], [0.65, 5], [1, 5]]],
  ['editor.curve.jump', [[0, 1], [0.38, 1], [0.46, 8], [0.56, 8], [0.64, 1], [1, 1]]],
  ['editor.curve.flashIn', [[0, 1], [0.4, 1], [0.6, 6], [1, 6]]],
  ['editor.curve.flashOut', [[0, 6], [0.4, 6], [0.6, 1], [1, 1]]],
];

export function CurveEditor({ value, onCommit: commit }: { value: Pts; onCommit: (p: Pts) => void }) {
  const t = useT();
  const ref = React.useRef<SVGSVGElement>(null);
  const [w, setW] = React.useState(260);
  const [draft, setDraft] = React.useState<Pts | null>(null);
  const [sel, setSel] = React.useState(0);
  const base = React.useMemo(() => visibleHandles(value, sel), [value, sel]);
  const pts = draft ?? base;
  const at = Math.max(0, base.findIndex(([u]) => u === sel));
  const onCommit = (next: Pts) => commit(editCurve(value, base, next));
  React.useLayoutEffect(() => {
    const ro = new ResizeObserver(([e]) => setW(e!.contentRect.width));
    if (ref.current) ro.observe(ref.current);
    return () => ro.disconnect();
  }, []);
  const X = (u: number) => PAD + u * (w - PAD * 2);
  const Y = (v: number) => PAD + (1 - Math.log(v / LO) / Math.log(HI / LO)) * (H - PAD * 2);
  const fromXY = (x: number, y: number): [number, number] => {
    const u = Math.min(1, Math.max(0, (x - PAD) / (w - PAD * 2)));
    const v = LO * Math.pow(HI / LO, 1 - Math.min(1, Math.max(0, (y - PAD) / (H - PAD * 2))));
    return [+u.toFixed(3), +v.toFixed(2)];
  };
  const local = (e: { clientX: number; clientY: number }) => { const r = ref.current!.getBoundingClientRect(); return fromXY(e.clientX - r.left, e.clientY - r.top); };

  const drag = (i: number) => (e: React.PointerEvent) => {
    e.stopPropagation();
    capture(e.target as Element, e.pointerId);
    let cur = pts;
    const move = (ev: PointerEvent) => {
      const [u, v] = local(ev);
      const lo = i === 0 ? 0 : Math.min(pts[i]![0], cur[i - 1]![0] + 0.01), hi = i === cur.length - 1 ? 1 : Math.max(pts[i]![0], cur[i + 1]![0] - 0.01);
      const fixedU = i === 0 ? 0 : i === cur.length - 1 ? 1 : Math.min(hi, Math.max(lo, u));
      cur = cur.map((p, j) => (j === i ? [fixedU, v] : p)) as Pts;
      setDraft(cur);
    };
    const up = () => { window.removeEventListener('pointermove', move); window.removeEventListener('pointerup', up); setDraft(null); if (cur !== pts) { setSel(cur[i]![0]); onCommit(cur); } };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
  };
  const line = draft ? editCurve(value, base, draft) : value;
  const path = Array.from({ length: 81 }, (_, i) => `${i ? 'L' : 'M'}${X(i / 80).toFixed(1)},${Y(speedAt(line, i / 80)).toFixed(1)}`).join('');
  return (
    <>
    <svg ref={ref} className="ed-curve" height={H} width="100%" data-testid="speed-curve"
      onDoubleClick={(e) => { const [u, v] = local(e); if (u > 0.01 && u < 0.99 && pts.every(([x]) => Math.abs(x - u) >= 0.0005)) { setSel(u); onCommit(([...pts, [u, v]] as Pts).sort((a, b) => a[0] - b[0])); } }}>
      {[10, 5, 2, 1, 0.5, 0.2, 0.1].map((v) => (
        <g key={v}><line x1={PAD} x2={w - PAD} y1={Y(v)} y2={Y(v)} className={v === 1 ? 'ed-curve-one' : 'ed-curve-grid'} /><text x={2} y={Y(v) - 2}>{v}x</text></g>
      ))}
      <path d={path} className="ed-curve-line" />
      {pts.map(([u, v], i) => (
        <circle key={i} cx={X(u)} cy={Y(v)} r={6} className="ed-curve-pt" tabIndex={0} aria-label={t('editor.curve.point', { i: i + 1, v: shown(v) })} data-on={i === at ? '' : undefined}
          onPointerDown={(e) => { setSel(u); drag(i)(e); }} onFocus={() => setSel(u)}
          onDoubleClick={(e) => { e.stopPropagation(); if (i > 0 && i < pts.length - 1) { setSel(pts[i - 1]![0]); onCommit(pts.filter((_, j) => j !== i)); } }}
          onKeyDown={(e) => {
            const f = e.key === 'ArrowUp' ? 1.1 : e.key === 'ArrowDown' ? 1 / 1.1 : 0;
            if (f) { e.preventDefault(); onCommit(pts.map((p, j) => (j === i ? [p[0], +Math.min(HI, Math.max(LO, p[1] * f)).toFixed(2)] : p)) as Pts); }
          }} />
      ))}
    </svg>
    <PointTools line={line} pts={pts} at={at} onSel={setSel} onCommit={onCommit} />
    </>
  );
}

function PointTools({ line, pts, at, onSel, onCommit }: { line: Pts; pts: Pts; at: number; onSel: (u: number) => void; onCommit: (p: Pts) => void }) {
  const t = useT();
  const [text, setText] = React.useState<string | null>(null);
  const cur = pts[at]!;
  const add = () => {
    const j = Math.min(at, pts.length - 2), u = +((pts[j]![0] + pts[j + 1]![0]) / 2).toFixed(3);
    if (pts[j + 1]![0] - pts[j]![0] < 0.03) return;
    onCommit([...pts.slice(0, j + 1), [u, +speedAt(line, u).toFixed(2)], ...pts.slice(j + 1)] as Pts);
    onSel(u);
  };
  const del = () => { if (at > 0 && at < pts.length - 1) { onCommit(pts.filter((_, j) => j !== at)); onSel(pts[at - 1]![0]); } };
  const put = () => {
    if (text === null) return;
    const v = parseFloat(text);
    setText(null);
    if (Number.isFinite(v) && v !== shown(cur[1])) onCommit(pts.map((p, j) => (j === at ? [p[0], +Math.min(HI, Math.max(LO, v)).toFixed(2)] : p)) as Pts);
  };
  return (
    <div className="ed-feat-row ed-curve-tools" data-testid="curve-tools">
      <button type="button" className="ed-chip" onClick={add}>{t('editor.curve.add')}</button>
      <button type="button" className="ed-chip" disabled={at === 0 || at === pts.length - 1} onClick={del}>{t('editor.curve.del')}</button>
      <label className="ed-hint">{t('editor.curve.speedOf', { i: at + 1 })}</label>
      <input className="ed-time-in" aria-label={t('editor.curve.speedOf', { i: at + 1 })} data-testid="curve-speed" inputMode="decimal" value={text ?? String(shown(cur[1]))}
        onFocus={(e) => e.target.select()} onChange={(e) => setText(e.target.value)} onBlur={put} onKeyDown={(e) => e.key === 'Enter' && (e.target as HTMLInputElement).blur()} />
      <span className="ed-unit">x</span>
    </div>
  );
}
