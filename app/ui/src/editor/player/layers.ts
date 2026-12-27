import { clipLen } from '../geom';
import type { Clip, Project, Quad, Track, Transform, Us } from '../types';

export interface LayerBox {
  clip: Clip; track: Track;
  quad: Quad;
  cx: number; cy: number; w: number; h: number; rot: number;
  tf: Transform;
  crop: { left: number; top: number; right: number; bottom: number };
  trackPlaced: boolean;
}

const NONE: Transform = { x: 0, y: 0, scale_x: 1, scale_y: 1, rotation: 0, flip_h: false, flip_v: false };
const isNone = (t: Transform) => (Object.keys(NONE) as (keyof Transform)[]).every((k) => t[k] === NONE[k]);

export function momentAt(c: Clip, t: Us): Us {
  const u = Math.min(1, Math.max(0, (t - c.start) / Math.max(1, clipLen(c))));
  return Math.round(c.reverse ? c.src_out - u * (c.src_out - c.src_in) : c.src_in + u * (c.src_out - c.src_in));
}

export const maskMoment = (c: Clip, t: Us): Us => (c.source.type === 'freeze' ? c.source.at : momentAt(c, t));

const bezier = (x1: number, x2: number) => (x: number) => {
  let lo = 0, hi = 1;
  for (let i = 0; i < 24; i++) { const s = (lo + hi) / 2; if (3 * x1 * s * (1 - s) ** 2 + 3 * x2 * s * s * (1 - s) + s ** 3 < x) lo = s; else hi = s; }
  const s = (lo + hi) / 2;
  return 3 * s * s * (1 - s) + s ** 3;
};
const EASE: Record<string, (x: number) => number> = { ease_in: bezier(0.42, 1), ease_out: bezier(0, 0.58), ease_in_out: bezier(0.42, 0.58), hold: () => 0 };

export function sample(keys: readonly { at: Us; value: number; ease?: string }[] | undefined, at: Us): number | undefined {
  if (!keys?.length) return undefined;
  if (at <= keys[0]!.at) return keys[0]!.value;
  for (let i = 0; i + 1 < keys.length; i++) {
    const a = keys[i]!, b = keys[i + 1]!;
    if (at < b.at) {
      const x = (at - a.at) / Math.max(1, b.at - a.at);
      return a.value + (b.value - a.value) * (EASE[a.ease ?? '']?.(x) ?? x);
    }
  }
  return keys.at(-1)!.value;
}

export function layersAt(p: Project, t: Us): { clip: Clip; track: Track }[] {
  return p.tracks.flatMap((track) => track.hidden || track.kind === 'audio' || track.kind === 'effect' ? []
    : track.clips.filter((c) => !c.disabled && c.start <= t && t < c.start + clipLen(c)).map((clip) => ({ clip, track })));
}

const em = (ch: string) => (/[\u2e80-\u9fff\uac00-\ud7af\uf900-\ufaff\uff00-\uffef\u3000-\u303f]/.test(ch) ? 1 : 0.56);

function textSize(c: Clip, track: Track, SW: number, SH: number): [number, number] {
  const s = c.source;
  const cue = s.type === 'cue';
  const raw = cue ? (c.caption_style ?? track.caption_style)?.text : s.type === 'text' ? s.style : undefined;
  const st = (raw ?? {}) as Record<string, unknown>;
  const size = Number(st.size) || (cue ? 56 : 64);
  const ls = Number(st.letter_spacing) || 0;
  const lh = Number(st.line_height ?? st.line_spacing) || 1.2;
  const strokes = Array.isArray(st.strokes) ? (st.strokes as { width?: number }[]) : [];
  const stroke = Math.max(0, ...strokes.map((x) => Number(x.width) || 0));
  const bg = st.background as { pad_x?: number; pad_y?: number } | null | undefined;
  const text = cue || s.type === 'text' ? s.text : '';
  const cap = (c.caption_style ?? track.caption_style) as { max_width?: number } | null | undefined;
  const maxW = cue ? (cap?.max_width ?? (SH > SW ? 0.84 : 0.9)) * SW : s.type === 'text' && s.max_width ? s.max_width * SW : Infinity;
  let w = 0, n = 0;
  for (const line of (text || ' ').split('\n')) {
    const lw = ([...line].reduce((a, ch) => a + em(ch), 0) + ls * Math.max(0, [...line].length - 1)) * size;
    const rows = Math.max(1, Math.ceil(lw / maxW));
    n += rows;
    w = Math.max(w, Math.min(lw, maxW));
  }
  const padX = (stroke + (bg ? Number(bg.pad_x) || 0 : 0)) * size * 2, padY = (stroke + (bg ? Number(bg.pad_y) || 0 : 0)) * size * 2;
  return [w + padX, n * size * lh + padY];
}

export function withQuad(b: Omit<LayerBox, 'cx' | 'cy' | 'w' | 'h' | 'rot'>): LayerBox {
  const [tl, tr, , bl] = b.quad;
  const cx = (b.quad[0][0] + b.quad[2][0]) / 2, cy = (b.quad[0][1] + b.quad[2][1]) / 2;
  return { ...b, cx, cy, w: Math.hypot(tr[0] - tl[0], tr[1] - tl[1]), h: Math.hypot(bl[0] - tl[0], bl[1] - tl[1]), rot: (Math.atan2(tr[1] - tl[1], tr[0] - tl[0]) * 180) / Math.PI };
}

export function layerBox(p: Project, clip: Clip, track: Track, t: Us, aspect?: number, real?: Quad): LayerBox {
  const { width: SW, height: SH } = p.stage;
  const m = momentAt(clip, t);
  const kf = clip.keyframes ?? {};
  const v = clip.visual;
  let tf: Transform = { ...NONE, ...v?.transform };
  for (const k of ['x', 'y', 'scale_x', 'scale_y', 'rotation'] as const) { const x = sample(kf[k], m); if (x !== undefined) tf[k] = x; }
  const trackPlaced = clip.source.type === 'cue' && isNone(tf);
  if (trackPlaced) tf = { ...NONE, ...(clip.caption_style ?? track.caption_style)?.transform };
  const cl = (x: number) => Math.min(1, Math.max(0, x));
  const crop = { left: 0, top: 0, right: 0, bottom: 0, ...v?.crop };
  for (const k of ['left', 'top', 'right', 'bottom'] as const) { const x = sample(kf[`crop_${k}`], m); crop[k] = cl(x ?? crop[k]); }
  if (real) return withQuad({ clip, track, quad: real, tf, crop, trackPlaced });

  const type = clip.source.type;
  let [bw, bh] = [SW, SH];
  if (type === 'text' || type === 'cue') [bw, bh] = textSize(clip, track, SW, SH);
  else if (type === 'sticker') bw = bh = Math.min(SW, SH);
  else if ((type === 'video' || type === 'image' || type === 'freeze') && aspect) {
    if (Math.abs(aspect / (SW / SH) - 1) > 0.02) { const k = (v as { fill?: { type?: string } })?.fill?.type === 'cover' ? Math.max(SW / aspect, SH) : Math.min(SW / aspect, SH); bw = aspect * k; bh = k; }
  }
  const w = bw * tf.scale_x, h = bh * tf.scale_y;
  const a = (tf.rotation * Math.PI) / 180, fx = tf.flip_h ? -1 : 1, fy = tf.flip_v ? -1 : 1;
  const at = (u: number, v: number): [number, number] => {
    const dx = (u - 0.5) * w * fx, dy = (v - 0.5) * h * fy;
    return [SW / 2 + tf.x + dx * Math.cos(a) - dy * Math.sin(a), SH / 2 + tf.y + dx * Math.sin(a) + dy * Math.cos(a)];
  };
  const quad: Quad = [at(crop.left, crop.top), at(1 - crop.right, crop.top), at(1 - crop.right, 1 - crop.bottom), at(crop.left, 1 - crop.bottom)];
  return withQuad({ clip, track, quad, tf, crop, trackPlaced });
}

export function toLocal(b: LayerBox, x: number, y: number): [number, number] {
  const [o, r, , d] = b.quad;
  const ax = r[0] - o[0], ay = r[1] - o[1], bx = d[0] - o[0], by = d[1] - o[1], px = x - o[0], py = y - o[1];
  const det = ax * by - ay * bx || 1;
  const u = (px * by - py * bx) / det, v = (ax * py - ay * px) / det;
  const c = b.crop;
  return [c.left + u * (1 - c.left - c.right), c.top + v * (1 - c.top - c.bottom)];
}

export function inside(b: LayerBox, x: number, y: number): boolean {
  const [u, v] = toLocalQuad(b.quad, x, y);
  return u >= 0 && u <= 1 && v >= 0 && v <= 1;
}
function toLocalQuad(q: Quad, x: number, y: number): [number, number] {
  const [o, r, , d] = q;
  const ax = r[0] - o[0], ay = r[1] - o[1], bx = d[0] - o[0], by = d[1] - o[1], px = x - o[0], py = y - o[1];
  const det = ax * by - ay * bx || 1;
  return [(px * by - py * bx) / det, (ax * py - ay * px) / det];
}
