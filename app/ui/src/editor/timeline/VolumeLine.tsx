import * as React from 'react';
import { useStore } from '../store';
import { SECOND, type Clip, type Keyframe, type Op, type Us } from '../types';
import { capture } from '../geom';
import { dbText, heardAt, keyLevel, levelAtY, lineY, localOf, momentOf } from './volume';
import { useT } from '../../i18n/index.ts';

type Ease = Extract<Op, { op: 'set_keyframe' }>['ease'];
const TOP = 14;
const OFF = 22;

export function VolumeLine({ clip, len, w, h, zoom, live, frame = 33_333 }: { clip: Clip; len: Us; w: number; h: number; zoom: number; live: boolean; frame?: Us }) {
  const store = useStore();
  const t = useT();
  const H = h - TOP;
  const keys = React.useMemo(() => [...(clip.keyframes?.volume ?? [])].sort((a, b) => a.at - b.at), [clip.keyframes]);
  const [drag, setDrag] = React.useState<{ i: number; local: Us; level: number; off: boolean } | null>(null);
  const [line, setLine] = React.useState<{ vol?: number; levels?: Map<number, number>; x: number } | null>(null);
  const [picked, setPicked] = React.useState<number | null>(null);
  const [fade, setFade] = React.useState<{ edge: 'in' | 'out'; len: Us } | null>(null);
  if (H < 12 || w < 6) return null;
  const muted = !!clip.audio?.muted;
  live = live && !muted;
  const vol = line?.vol ?? clip.audio?.volume ?? 1;
  const px = (local: Us) => (local / SECOND) * zoom;
  const toLocal = (x: number) => Math.max(0, Math.min(len, Math.round((x / zoom) * SECOND)));
  const shown: Keyframe[] = drag && !drag.off
    ? keys.map((k, i) => (i === drag.i ? { ...k, at: momentOf(clip, len, drag.local), value: vol > 0 ? drag.level / vol : k.value } : k)).sort((a, b) => a.at - b.at)
    : drag?.off ? keys.filter((_, i) => i !== drag.i)
    : line?.levels ? keys.map((k, i) => (line.levels!.has(i) && vol > 0 ? { ...k, value: line.levels!.get(i)! / vol } : k)) : keys;
  const fades = { fade_in: fade?.edge === 'in' ? fade.len : clip.audio?.fade_in ?? 0, fade_out: fade?.edge === 'out' ? fade.len : clip.audio?.fade_out ?? 0 };
  const heard = (local: number) => (muted ? 0 : heardAt({ ...clip, audio: { ...(clip.audio ?? { denoise: false }), ...fades, volume: vol } }, len, local, shown));
  const n = Math.max(2, Math.min(800, Math.ceil(w / 3)));
  const d = Array.from({ length: n + 1 }, (_, i) => {
    const local = (len * i) / n;
    return `${i ? 'L' : 'M'}${((w * i) / n).toFixed(1)} ${lineY(heard(local), H).toFixed(1)}`;
  }).join(' ');
  const timeAt = (local: Us) => clip.start + local;
  const points = muted ? [] : shown.map((k) => ({ k, x: px(localOf(clip, len, k.at)), y: lineY(vol * k.value, H) })).filter((p) => p.x >= -6 && p.x <= w + 6);
  const label = t('editor.vol.line', { db: dbText(vol) });

  const apply = (ops: Op[]) => { if (ops.length) void store.apply(ops); };
  const onKeyDown = (e: React.PointerEvent, i: number) => {
    if (!live || e.button !== 0) return;
    e.stopPropagation();
    e.preventDefault();
    capture(e.currentTarget, e.pointerId);
    setPicked(i);
    (e.currentTarget as SVGElement).focus?.();
    const k = keys[i]!, box = (e.currentTarget as Element).closest('svg')!.getBoundingClientRect();
    const was = { local: localOf(clip, len, k.at), level: vol * k.value };
    let now = { i, ...was, off: false };
    const move = (ev: PointerEvent) => {
      const y = ev.clientY - box.top;
      now = { i, local: toLocal(ev.clientX - box.left), level: levelAtY(y, H), off: y < -OFF || y > H + OFF };
      setDrag(now);
    };
    const up = () => {
      removeEventListener('pointermove', move);
      removeEventListener('pointerup', up);
      setDrag(null);
      const old = timeAt(was.local);
      if (now.off) return apply([{ op: 'remove_keyframe', clip: clip.id, prop: 'volume', at: old }]);
      if (now.local === was.local && Math.abs(now.level - was.level) < 1e-6 || vol <= 0) return;
      const put: Op = { op: 'set_keyframe', clip: clip.id, prop: 'volume', at: timeAt(now.local), value: +(now.level / vol).toFixed(4), ...(k.ease ? { ease: k.ease as Ease } : {}) };
      apply(now.local === was.local ? [put] : [{ op: 'remove_keyframe', clip: clip.id, prop: 'volume', at: old }, put]);
    };
    addEventListener('pointermove', move);
    addEventListener('pointerup', up);
  };
  const onLineDown = (e: React.PointerEvent) => {
    if (!live || e.button !== 0) return;
    e.stopPropagation();
    e.preventDefault();
    const box = (e.currentTarget as Element).closest('svg')!.getBoundingClientRect();
    const local = toLocal(e.clientX - box.left);
    if (e.metaKey || e.altKey || e.ctrlKey) {
      if (vol <= 0) return;
      const v = keyLevel(keys, momentOf(clip, len, local));
      return apply([{ op: 'set_keyframe', clip: clip.id, prop: 'volume', at: timeAt(local), value: +v.toFixed(4) }]);
    }
    capture(e.currentTarget, e.pointerId);
    setPicked(null);
    const y0 = e.clientY, base = clip.audio?.volume ?? 1;
    const m = momentOf(clip, len, local), after = keys.findIndex((k) => k.at > m);
    const idx = !keys.length ? [] : after === 0 ? [0] : after < 0 ? [keys.length - 1] : [after - 1, after];
    if (idx.length && base <= 0) return;
    const fromY = idx.length ? idx.map((i) => lineY(base * keys[i]!.value, H)) : [lineY(base, H)];
    let moved = false, got: number[] = [];
    const move = (ev: PointerEvent) => {
      if (!moved && Math.abs(ev.clientY - y0) < 2) return;
      moved = true;
      got = fromY.map((y) => levelAtY(y + ev.clientY - y0, H));
      const x = ev.clientX - box.left;
      setLine(idx.length ? { levels: new Map(idx.map((i, j) => [i, got[j]!])), x } : { vol: got[0]!, x });
    };
    const up = () => {
      removeEventListener('pointermove', move);
      removeEventListener('pointerup', up);
      setLine(null);
      if (!moved) return;
      if (!idx.length) return Math.abs(got[0]! - base) > 1e-6 ? apply([{ op: 'set', clip: clip.id, path: '/audio/volume', value: +got[0]!.toFixed(4) }]) : undefined;
      apply(idx.flatMap((i, j): Op[] => {
        const k = keys[i]!, value = +(got[j]! / base).toFixed(4);
        return Math.abs(value - k.value) < 1e-6 ? [] : [{ op: 'set_keyframe', clip: clip.id, prop: 'volume', at: timeAt(localOf(clip, len, k.at)), value, ...(k.ease ? { ease: k.ease as Ease } : {}) }];
      }));
    };
    addEventListener('pointermove', move);
    addEventListener('pointerup', up);
  };
  const onFadeDown = (e: React.PointerEvent, edge: 'in' | 'out') => {
    if (!live || e.button !== 0) return;
    e.stopPropagation();
    e.preventDefault();
    capture(e.currentTarget, e.pointerId);
    const box = (e.currentTarget as Element).closest('svg')!.getBoundingClientRect();
    const other = edge === 'in' ? clip.audio?.fade_out ?? 0 : clip.audio?.fade_in ?? 0;
    const was = edge === 'in' ? clip.audio?.fade_in ?? 0 : clip.audio?.fade_out ?? 0;
    let now = was, moved = false;
    const move = (ev: PointerEvent) => {
      if (!moved && Math.abs(ev.clientX - e.clientX) < 3) return;
      moved = true;
      const x = ev.clientX - box.left, raw = ((edge === 'in' ? x : w - x) / zoom) * SECOND;
      now = Math.max(0, Math.min(len - other, Math.round(raw / frame) * frame));
      setFade({ edge, len: now });
    };
    const up = () => {
      removeEventListener('pointermove', move);
      removeEventListener('pointerup', up);
      setFade(null);
      if (moved && now !== was) apply([{ op: 'set', clip: clip.id, path: edge === 'in' ? '/audio/fade_in' : '/audio/fade_out', value: now }]);
    };
    addEventListener('pointermove', move);
    addEventListener('pointerup', up);
  };
  const removeKey = (k: Keyframe) => { setPicked(null); apply([{ op: 'remove_keyframe', clip: clip.id, prop: 'volume', at: timeAt(localOf(clip, len, k.at)) }]); };
  const tip = drag && !drag.off ? { x: px(drag.local), level: drag.level } : line ? { x: line.x, level: line.vol ?? Math.max(...line.levels!.values()) } : null;
  return (
    <svg className="ed-vol" data-live={live ? '' : undefined} data-muted={muted ? '' : undefined} width={Math.max(1, w)} height={H} style={{ top: TOP }} data-volume-keys={keys.length}
      role={live ? 'group' : undefined} aria-label={live ? label : undefined} aria-hidden={live ? undefined : true}>
      {live && <path d={d} className="ed-vol-grab" data-volume-line="" onPointerDown={onLineDown}><title>{t('editor.vol.hint')}</title></path>}
      <path d={d} className="ed-vol-line" />
      {points.map(({ k, x, y }) => (
        <g key={k.at} data-volume-key={k.at}>
          <path d={`M${x.toFixed(1)} ${(y - 4.5).toFixed(1)}l4.5 4.5l-4.5 4.5l-4.5 -4.5Z`} className="ed-vol-key" />
          {live && <circle cx={x} cy={y} r={6} className="ed-vol-hit" data-volume-hit="" data-picked={picked === keys.indexOf(k) ? '' : undefined} tabIndex={-1} onPointerDown={(e) => onKeyDown(e, keys.indexOf(k))}
            onKeyDown={(e) => { if (e.key === 'Backspace' || e.key === 'Delete') { e.preventDefault(); e.stopPropagation(); removeKey(k); } else if (e.key === 'Escape') { e.stopPropagation(); setPicked(null); (e.currentTarget as SVGElement).blur(); } }}
            onBlur={() => setPicked(null)}
            onDoubleClick={(e) => { e.stopPropagation(); removeKey(k); }}>
            <title>{t('editor.vol.key', { db: dbText(vol * k.value) })}</title>
          </circle>}
        </g>
      ))}
      {live && (['in', 'out'] as const).map((edge) => {
        const fx = edge === 'in' ? px(fades.fade_in) : w - px(fades.fade_out);
        return <circle key={edge} cx={Math.max(4, Math.min(w - 4, fx))} cy={4} r={4} className="ed-fade" data-fade={edge} onPointerDown={(e) => onFadeDown(e, edge)}>
          <title>{t(edge === 'in' ? 'editor.vol.fadeIn' : 'editor.vol.fadeOut', { s: ((edge === 'in' ? fades.fade_in : fades.fade_out) / SECOND).toFixed(2) })}</title>
        </circle>;
      })}
      {fade && <text x={Math.min(w - 24, Math.max(24, fade.edge === 'in' ? px(fade.len) : w - px(fade.len)))} y={16} className="ed-vol-tip" data-testid="fade-tip">{t(fade.edge === 'in' ? 'editor.vol.fadeIn' : 'editor.vol.fadeOut', { s: (fade.len / SECOND).toFixed(2) })}</text>}
      {tip && <text x={Math.min(w - 24, Math.max(24, tip.x))} y={Math.max(10, lineY(tip.level, H) - 8)} className="ed-vol-tip" data-testid="vol-tip">{dbText(tip.level)}</text>}
    </svg>
  );
}
