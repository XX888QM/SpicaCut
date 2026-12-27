import * as React from 'react';
import { createPortal } from 'react-dom';
import { capture } from '../geom';
import { useStore } from '../store';
import { editingBlocked } from '../timeline/Floating';
import type { Crop as CropValue, Op, Transform } from '../types';
import { useT } from '../../i18n/index.ts';
import type { LayerBox } from './layers';
import { aspectRatio, CROP_ASPECTS, cropOfRect, dragCrop, fitAspect, panCrop, rectOfCrop, type CropAspect, type Rect } from './cropBox';
import { HANDLES, localOf } from './snap';

export interface CropSession { clip: string; tf: Transform; W: number; H: number; crop0: CropValue; rect: Rect; aspect: CropAspect }

export function startCrop(b: LayerBox, SW: number, SH: number): CropSession | null {
  const r = localOf(b, SW, SH), c = b.crop;
  const dw = 1 - c.left - c.right, dh = 1 - c.top - c.bottom;
  if (dw < 0.01 || dh < 0.01 || b.clip.source.type === 'cue') return null;
  const W = (r.a1 - r.a0) / dw, H = (r.b1 - r.b0) / dh;
  return { clip: b.clip.id, tf: b.tf, W, H, crop0: { ...c }, rect: rectOfCrop(c, b.tf, W, H), aspect: 'free' };
}

export function CropOverlay({ s, set, k, SW, SH, onEnd, barHost }: { s: CropSession; set: (s: CropSession) => void; k: number; SW: number; SH: number; onEnd: () => void; barHost: HTMLElement | null }) {
  const store = useStore();
  const t = useT();
  const latest = React.useRef(s);
  latest.current = s;
  const done = React.useCallback((keep: boolean) => {
    const cur = latest.current;
    onEnd();
    if (!keep) return;
    const c = cropOfRect(cur.rect, cur.tf, cur.W, cur.H);
    const ops: Op[] = (['left', 'top', 'right', 'bottom'] as const).filter((side) => Math.abs(c[side] - cur.crop0[side]) > 1e-4)
      .map((side) => ({ op: 'set', clip: cur.clip, path: `/visual/crop/${side}`, value: c[side] }));
    if (ops.length) void store.apply(ops);
  }, [store, onEnd]);
  React.useEffect(() => {
    void store.backend.preview?.uncrop?.(s.clip).catch(() => {});
    return () => { void store.backend.preview?.uncrop?.(null).catch(() => {}); };
  }, [store, s.clip]);
  React.useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Enter' && e.key !== 'Escape') return;
      if (e.isComposing || e.defaultPrevented || editingBlocked()) return;
      if (e.target instanceof Element && e.target.closest('input, textarea, select, [contenteditable], [role=textbox]')) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      if (!e.repeat) done(e.key === 'Enter');
    };
    addEventListener('keydown', onKey, true);
    return () => removeEventListener('keydown', onKey, true);
  }, [done]);

  const a = (s.tf.rotation * Math.PI) / 180, cos = Math.cos(a), sin = Math.sin(a);
  const cx = SW / 2 + s.tf.x, cy = SH / 2 + s.tf.y;
  const ratio = aspectRatio(s.aspect, { w: s.W, h: s.H });
  const grab = (how: 'move' | keyof typeof HANDLES) => (e: React.PointerEvent) => {
    e.preventDefault();
    e.stopPropagation();
    const el = e.currentTarget as HTMLElement;
    capture(el, e.pointerId);
    const x0 = e.clientX, y0 = e.clientY, r0 = s.rect;
    const move = (ev: PointerEvent) => {
      const dx = (ev.clientX - x0) / k, dy = (ev.clientY - y0) / k;
      const d = { x: dx * cos + dy * sin, y: -dx * sin + dy * cos };
      const box = { w: s.W, h: s.H };
      set({ ...latest.current, rect: how === 'move' ? panCrop(r0, d, box) : dragCrop(r0, HANDLES[how]!, d, box, ratio, Math.max(8, 12 / k)) });
    };
    const up = () => { el.removeEventListener('pointermove', move); el.removeEventListener('pointerup', up); };
    el.addEventListener('pointermove', move);
    el.addEventListener('pointerup', up);
  };
  const pick = (asp: CropAspect) => {
    const r = aspectRatio(asp, { w: s.W, h: s.H });
    set({ ...s, aspect: asp, rect: r ? fitAspect(s.rect, r, s.W, s.H) : s.rect });
  };
  const r = s.rect;
  return (
    <>
      <div className="ed-crop-catch" onPointerDown={(e) => { e.stopPropagation(); done(true); }} />
      <div className="ed-crop-full" data-testid="crop-full" style={{ left: (cx - s.W / 2) * k, top: (cy - s.H / 2) * k, width: s.W * k, height: s.H * k, transform: `rotate(${s.tf.rotation}deg)` }}>
        <div className="ed-crop-dim" aria-hidden><i style={{ left: r.x * k, top: r.y * k, width: r.w * k, height: r.h * k }} /></div>
        <div className="ed-crop-rect" data-testid="crop-rect" aria-label={t('editor.crop.frame')} onPointerDown={grab('move')}
          style={{ left: r.x * k, top: r.y * k, width: r.w * k, height: r.h * k }}>
          <i className="ed-crop-third" style={{ left: '33.33%' }} /><i className="ed-crop-third" style={{ left: '66.66%' }} />
          <i className="ed-crop-third ed-crop-third-y" style={{ top: '33.33%' }} /><i className="ed-crop-third ed-crop-third-y" style={{ top: '66.66%' }} />
          {(Object.keys(HANDLES) as (keyof typeof HANDLES)[]).map((h) => <i key={h} className={`ed-handle ed-h-${h}${h.length === 1 ? ' ed-hm' : ''}`} data-crop-handle={h} onPointerDown={grab(h)} />)}
        </div>
      </div>
      {barHost && createPortal(<div className="ed-crop-bar" role="toolbar" aria-label={t('editor.crop.bar')} data-testid="crop-bar" onPointerDown={(e) => e.stopPropagation()}>
        {CROP_ASPECTS.map((asp) => (
          <button key={asp} type="button" aria-pressed={s.aspect === asp} data-aspect={asp} onClick={() => pick(asp)}>
            {asp === 'free' ? t('editor.crop.free') : asp === 'original' ? t('editor.crop.original') : asp}
          </button>
        ))}
        <span className="ed-crop-sep" />
        <button type="button" onClick={() => set({ ...s, aspect: 'free', rect: { x: 0, y: 0, w: s.W, h: s.H } })} data-testid="crop-reset">{t('editor.crop.reset')}</button>
        <button type="button" onClick={() => done(false)} data-testid="crop-cancel">{t('common.cancel')}</button>
        <button type="button" className="ed-crop-go" onClick={() => done(true)} data-testid="crop-done">{t('editor.crop.done')}</button>
      </div>, barHost)}
    </>
  );
}
