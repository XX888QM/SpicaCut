import * as React from 'react';
import { capture } from '../geom';
import { useStore } from '../store';
import { editingBlocked } from '../timeline/Floating';
import type { Op, Visual } from '../types';
import { useT } from '../../i18n/index.ts';
import type { LayerBox } from './layers';
import { localOf } from './snap';

export type MaskValue = NonNullable<Visual['mask']>;
export const MASK_DEF: MaskValue = { shape: 'ellipse', x: 0, y: 0, w: 0.5, h: 0.5, rotation: 0, feather: 0, radius: 0, invert: false };

export interface MaskSession { clip: string; b: LayerBox; W: number; H: number; m0: MaskValue }
export function startMask(b: LayerBox, SW: number, SH: number): MaskSession | null {
  const r = localOf(b, SW, SH), c = b.crop, m = b.clip.visual?.mask;
  const dw = 1 - c.left - c.right, dh = 1 - c.top - c.bottom;
  if (!m || dw < 0.01 || dh < 0.01) return null;
  return { clip: b.clip.id, b, W: (r.a1 - r.a0) / dw, H: (r.b1 - r.b0) / dh, m0: { ...MASK_DEF, ...m } };
}

const STAR = Array.from({ length: 10 }, (_, i) => { const a = ((-90 + i * 36) * Math.PI) / 180, r = i % 2 ? 0.382 : 1; return `${r * Math.cos(a)},${r * Math.sin(a)}`; }).join(' ');
const HEART = 'M0,1 C-0.55,0.62 -1,0.22 -1,-0.32 C-1,-0.72 -0.72,-1 -0.45,-1 C-0.22,-1 -0.06,-0.86 0,-0.68 C0.06,-0.86 0.22,-1 0.45,-1 C0.72,-1 1,-0.72 1,-0.32 C1,0.22 0.55,0.62 0,1 Z';
const r4 = (v: number) => Math.round(v * 1e4) / 1e4 || 0;
const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

export function MaskOverlay({ s, k, SW, SH, onEnd }: { s: MaskSession; k: number; SW: number; SH: number; onEnd: () => void }) {
  const store = useStore();
  const t = useT();
  const [m, setM] = React.useState(s.m0);
  const tf = s.b.tf, fx = tf.flip_h ? -1 : 1, fy = tf.flip_v ? -1 : 1;
  const W = s.W, H = s.H, short = Math.min(W, H);
  React.useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Enter' && e.key !== 'Escape') return;
      if (e.isComposing || e.defaultPrevented || editingBlocked()) return;
      if (e.target instanceof Element && e.target.closest('input, textarea, select, [contenteditable], [role=textbox]')) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      if (!e.repeat) onEnd();
    };
    addEventListener('keydown', onKey, true);
    return () => removeEventListener('keydown', onKey, true);
  }, [onEnd]);
  const mx = m.x * W * fx, my = m.y * H * fy, ang = m.rotation * fx * fy;
  const line = m.shape === 'linear' || m.shape === 'mirror';
  const hw = line ? Math.max(W, H) * 1.5 : (m.w * W) / 2, hh = m.shape === 'mirror' ? (m.h * short) / 2 : m.shape === 'linear' ? 0 : (m.h * H) / 2;
  const cx = SW / 2 + tf.x, cy = SH / 2 + tf.y;
  const grab = (how: 'move' | 'rotate' | 'feather' | 'radius' | `size:${number}:${number}`) => (e: React.PointerEvent) => {
    e.preventDefault();
    e.stopPropagation();
    const el = e.currentTarget as HTMLElement;
    capture(el, e.pointerId);
    const x0 = e.clientX, y0 = e.clientY, start = m;
    const a1 = (tf.rotation * Math.PI) / 180, a2 = a1 + (ang * Math.PI) / 180;
    const toClip = (dx: number, dy: number) => [dx * Math.cos(a1) + dy * Math.sin(a1), -dx * Math.sin(a1) + dy * Math.cos(a1)] as const;
    const toMask = (dx: number, dy: number) => [dx * Math.cos(a2) + dy * Math.sin(a2), -dx * Math.sin(a2) + dy * Math.cos(a2)] as const;
    const o = stageRect(el);
    const mcx = (cx + mx * Math.cos(a1) - my * Math.sin(a1)) * k + o.x, mcy = (cy + mx * Math.sin(a1) + my * Math.cos(a1)) * k + o.y;
    const b0 = Math.atan2(y0 - mcy, x0 - mcx);
    let now = start;
    const move = (ev: PointerEvent) => {
      const dx = (ev.clientX - x0) / k, dy = (ev.clientY - y0) / k;
      if (how === 'move') { const [lx, ly] = toClip(dx, dy); now = { ...start, x: r4(start.x + (lx / W) * fx), y: r4(start.y + (ly / H) * fy) }; }
      else if (how === 'rotate') {
        let d = start.rotation + (((Math.atan2(ev.clientY - mcy, ev.clientX - mcx) - b0) * 180) / Math.PI) * fx * fy;
        d = ((d % 360) + 540) % 360 - 180;
        if (ev.shiftKey) d = Math.round(d / 15) * 15;
        now = { ...start, rotation: Math.round(d * 10) / 10 };
      } else if (how === 'feather') { const [, ly] = toMask(dx, dy); now = { ...start, feather: r4(clamp(start.feather + ly / short, 0, 1)) }; }
      else if (how === 'radius') { const [lx, ly] = toMask(dx, dy); now = { ...start, radius: r4(clamp(start.radius + (lx + ly) / 2 / short, 0, 0.5)) }; }
      else {
        const [, hx, hy] = how.split(':').map(Number) as [number, number, number];
        const [lx, ly] = toMask(dx, dy);
        if (start.shape === 'mirror') now = { ...start, h: r4(clamp(start.h + (2 * ly * hy) / short, 0.01, 4)) };
        else now = { ...start, ...(hx ? { w: r4(clamp(start.w + (2 * lx * hx) / W, 0.02, 4)) } : {}), ...(hy ? { h: r4(clamp(start.h + (2 * ly * hy) / H, 0.02, 4)) } : {}) };
      }
      setM(now);
    };
    const up = () => {
      el.removeEventListener('pointermove', move);
      el.removeEventListener('pointerup', up);
      const ops: Op[] = (Object.keys(now) as (keyof MaskValue)[]).filter((key) => now[key] !== start[key])
        .map((key) => ({ op: 'set', clip: s.clip, path: `/visual/mask/${key}`, value: now[key] }));
      if (ops.length) void store.apply(ops);
    };
    el.addEventListener('pointermove', move);
    el.addEventListener('pointerup', up);
  };
  const S = 2 * hw * k, T = Math.max(2 * hh * k, line ? 0 : 2);
  return (
    <>
      <div className="ed-crop-catch" onPointerDown={(e) => { e.stopPropagation(); onEnd(); }} />
      <div className="ed-mask-box" style={{ left: (cx - W / 2) * k, top: (cy - H / 2) * k, width: W * k, height: H * k, transform: `rotate(${tf.rotation}deg)` }}>
        <div className="ed-mask" data-testid="mask-edit" data-shape={m.shape} aria-label={t('editor.maskEdit.frame')}
          style={{ left: (W / 2 + mx) * k - S / 2, top: (H / 2 + my) * k - T / 2, width: S, height: T, transform: `rotate(${ang}deg)` }}>
          <div className="ed-mask-shape" onPointerDown={grab('move')} data-mask-handle="move"
            style={m.shape === 'ellipse' ? { borderRadius: '50%' } : m.shape === 'rect' ? { borderRadius: m.radius * short * k } : undefined}>
            {(m.shape === 'star' || m.shape === 'heart') && (
              <svg viewBox="-1 -1 2 2" preserveAspectRatio="none" aria-hidden>
                {m.shape === 'star' ? <polygon points={STAR} /> : <path d={HEART} />}
              </svg>
            )}
          </div>
          {!line && ([[-1, -1], [1, -1], [1, 1], [-1, 1], [0, -1], [1, 0], [0, 1], [-1, 0]] as const).map(([x, y]) => (
            <i key={`${x}${y}`} className="ed-handle" data-mask-handle={`size:${x}:${y}`} onPointerDown={grab(`size:${x}:${y}`)} style={{ left: `${50 + x * 50}%`, top: `${50 + y * 50}%` }} />
          ))}
          {m.shape === 'mirror' && ([1, -1] as const).map((y) => <i key={y} className="ed-handle" data-mask-handle={`size:0:${y}`} onPointerDown={grab(`size:0:${y}`)} style={{ left: '50%', top: `${50 + y * 50}%` }} />)}
          <i className="ed-mask-rotate" data-mask-handle="rotate" title={t('editor.maskEdit.rotate')} onPointerDown={grab('rotate')} style={line ? { left: '50%', top: -28 } : undefined} />
          <i className="ed-mask-feather" data-mask-handle="feather" title={t('editor.maskEdit.feather')} onPointerDown={grab('feather')}
            style={{ top: (line ? 0 : T) + 14 + m.feather * short * k }} />
          {m.shape === 'rect' && <i className="ed-mask-radius" data-mask-handle="radius" title={t('editor.maskEdit.radius')} onPointerDown={grab('radius')}
            style={{ left: 8 + m.radius * short * k * 0.6, top: 8 + m.radius * short * k * 0.6 }} />}
        </div>
      </div>
    </>
  );
}

function stageRect(el: HTMLElement) {
  const st = el.closest('.ed-stage')?.getBoundingClientRect();
  return { x: st?.left ?? 0, y: st?.top ?? 0 };
}
