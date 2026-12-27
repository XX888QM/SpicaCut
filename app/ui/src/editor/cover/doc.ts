import type { Quad, Source, TextStyle, Us } from '../types';

export type CoverBg = { type: 'frame'; at: Us } | { type: 'image'; path: string } | { type: 'color'; color: string } | { type: 'gradient'; preset: number };
export interface CoverAdjust { brightness?: number; contrast?: number; saturation?: number; blur?: number }
export interface CoverLayer { source?: Extract<Source, { type: 'text' } | { type: 'sticker' }>; subject?: string; x: number; y: number; scale: number }
export interface CoverDesign {
  width: number; height: number; background: CoverBg;
  crop?: [number, number, number, number] | null;
  adjust?: CoverAdjust;
  layers: CoverLayer[];
}
export interface CoverDoc { designs: CoverDesign[]; main: number }

export function openDoc(doc: CoverDoc): CoverDoc {
  return { main: Math.max(0, Math.min(doc.main, doc.designs.length - 1)), designs: doc.designs.map((d) => ({ ...d, layers: d.layers ?? [] })) };
}
export interface CoverDrawn { image: string; width: number; height: number; boxes: (Quad | null)[]; picture: { path: string; src: string; width: number; height: number } | null; warnings: string[] }

export const INK = '#000000';
export const SWATCHES = ['#111111', '#f4f1ea', '#ffffff', '#ff4d2e', '#ffd60a', '#2b59ff', '#00a86b', '#7a3cff'];

export const GRADIENTS = [
  'linear-gradient(135deg, #111111 0%, #3a3a3a 100%)',
  'linear-gradient(135deg, #ff5a1f 0%, #ffd60a 100%)',
  'linear-gradient(135deg, #2b59ff 0%, #00c1cd 100%)',
  'linear-gradient(160deg, #1b1035 0%, #7a3cff 55%, #ff4d8d 100%)',
  'linear-gradient(180deg, #0b1d3a 0%, #1f6f8b 100%)',
  'radial-gradient(circle at 30% 30%, #ffe8c2 0%, #f29a6b 60%, #7a2e3a 100%)',
];

export const SHAPES = [
  { id: '3:4', w: 1080, h: 1440 }, { id: '16:9', w: 1920, h: 1080 }, { id: '9:16', w: 1080, h: 1920 }, { id: '1:1', w: 1080, h: 1080 },
] as const;
export type ShapeId = (typeof SHAPES)[number]['id'];

export const ratioOf = (d: { width: number; height: number }): string => SHAPES.find((s) => s.w * d.height === s.h * d.width)?.id ?? `${d.width}×${d.height}`;

export function shapeFor(stage: { width: number; height: number }): (typeof SHAPES)[number] {
  const r = stage.width / stage.height;
  return SHAPES.reduce((best, s) => (Math.abs(Math.log(s.w / s.h / r)) < Math.abs(Math.log(best.w / best.h / r)) ? s : best));
}

export const blank = (shape: { w: number; h: number }, background: CoverBg): CoverDesign => ({ width: shape.w, height: shape.h, background, layers: [] });

export function copyTo(d: CoverDesign, shape: { w: number; h: number }): CoverDesign {
  const k = Math.min(shape.w, shape.h) / Math.min(d.width, d.height);
  const layers = d.layers.map((l) => (l.source?.type === 'text' ? { ...l, source: { ...l.source, style: { ...(l.source.style ?? {}), size: round((l.source.style?.size ?? 64) * k) } as TextStyle } } : { ...l }));
  return { ...structuredClone(d), width: shape.w, height: shape.h, crop: null, layers };
}

const round = (v: number, digits = 2) => Math.round(v * 10 ** digits) / 10 ** digits;
export const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

export const WORDS = { title: { fit: 0.26, weight: 900, y: 0.4 }, subtitle: { fit: 0.14, weight: 700, y: 0.6 }, body: { fit: 0.09, weight: 500, y: 0.7 } } as const;
export type WordsKind = keyof typeof WORDS;

export function addWords(d: CoverDesign, kind: WordsKind, text: string, style?: string): CoverDesign {
  const w = WORDS[kind];
  const size = round(Math.min(d.width, d.height) * w.fit * 0.62, 1);
  const plain = !style || style === 'classic';
  const st = { size, weight: w.weight, ...(plain ? { strokes: [{ color: INK, width: 0.08 }] } : {}) } as TextStyle;
  return { ...d, layers: [...d.layers, { source: { type: 'text', text, max_width: 0.94, style: st, ...(plain ? {} : { word_art: style }) }, x: 0.5, y: w.y, scale: 1 }] };
}

export const addSticker = (d: CoverDesign, name: string): CoverDesign => ({ ...d, layers: [...d.layers, { source: { type: 'sticker', name }, x: 0.5, y: 0.5, scale: 0.25 }] });

export const withSubject = (d: CoverDesign, matte: string): CoverDesign => ({ ...d, layers: [...d.layers.filter((l) => !l.subject), { subject: matte, x: 0.5, y: 0.5, scale: 1 }] });

export const setLayer = (d: CoverDesign, i: number, patch: Partial<CoverLayer>): CoverDesign => ({ ...d, layers: d.layers.map((l, j) => (j === i ? { ...l, ...patch } : l)) });
export function setWords(d: CoverDesign, i: number, patch: { text?: string; word_art?: string | null; style?: Partial<TextStyle> }): CoverDesign {
  const l = d.layers[i];
  if (l?.source?.type !== 'text') return d;
  const { word_art: art, style, text } = patch;
  const src = { ...l.source, ...(text !== undefined ? { text } : {}), style: { ...(l.source.style ?? {}), ...(style ?? {}) } as TextStyle };
  if (art === null) delete src.word_art; else if (art !== undefined) src.word_art = art;
  return setLayer(d, i, { source: src });
}
export function moveLayer(d: CoverDesign, i: number, by: 1 | -1): [CoverDesign, number] {
  const j = i + by;
  if (j < 0 || j >= d.layers.length) return [d, i];
  const layers = [...d.layers];
  [layers[i], layers[j]] = [layers[j]!, layers[i]!];
  return [{ ...d, layers }, j];
}
export function copyLayer(d: CoverDesign, i: number): [CoverDesign, number] {
  const l = d.layers[i];
  if (!l || l.subject) return [d, i];
  const k = 0.03 * Math.min(d.width, d.height);
  const c = { ...structuredClone(l), ...moved(l, k, k, d) };
  return [{ ...d, layers: [...d.layers.slice(0, i + 1), c, ...d.layers.slice(i + 1)] }, i + 1];
}
export const removeLayer = (d: CoverDesign, i: number): CoverDesign => ({ ...d, layers: d.layers.filter((_, j) => j !== i) });

export const withBackground = (d: CoverDesign, background: CoverBg): CoverDesign => ({ ...d, background, crop: null, layers: d.layers.filter((l) => !l.subject) });


export const moved = (l: CoverLayer, dx: number, dy: number, d: { width: number; height: number }): Pick<CoverLayer, 'x' | 'y'> =>
  ({ x: round(clamp(l.x + dx / d.width, 0, 1), 4), y: round(clamp(l.y + dy / d.height, 0, 1), 4) });
export const scaled = (l: CoverLayer, r0: number, r1: number): number => round(clamp(l.scale * (r1 / Math.max(1, r0)), 0.05, 20), 3);

export function inQuad(q: Quad, x: number, y: number): boolean {
  let inside = false;
  for (let i = 0, j = 3; i < 4; j = i++) {
    const [xi, yi] = q[i]!, [xj, yj] = q[j]!;
    if (yi > y !== yj > y && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) inside = !inside;
  }
  return inside;
}
export function bounds(q: Quad): [number, number, number, number] {
  const xs = q.map((p) => p[0]), ys = q.map((p) => p[1]);
  const l = Math.min(...xs), t = Math.min(...ys);
  return [l, t, Math.max(...xs) - l, Math.max(...ys) - t];
}


export type Box = [number, number, number, number];
export function fillBox(d: { width: number; height: number }, aspect: number): Box {
  const w = Math.max(d.width, d.height * aspect), h = w / aspect;
  return [(d.width - w) / 2, (d.height - h) / 2, w, h];
}
export function kept(b: Box, d: { width: number; height: number }, fill: Box, most = 5): Box {
  const z = clamp(b[2] / fill[2], 1, most), w = fill[2] * z, h = fill[3] * z;
  const cx = b[0] + b[2] / 2, cy = b[1] + b[3] / 2;
  return [Math.min(0, Math.max(d.width - w, cx - w / 2)), Math.min(0, Math.max(d.height - h, cy - h / 2)), w, h];
}
export const zoomAbout = (b: Box, f: number, px: number, py: number): Box => [px - (px - b[0]) * f, py - (py - b[1]) * f, b[2] * f, b[3] * f];


export function withAiWords(d: CoverDesign, ai: { title: string; sub?: string; style?: string }): CoverDesign {
  const texts = d.layers.map((l, i) => ({ l, i })).filter((x) => x.l.source?.type === 'text')
    .sort((a, b) => ((b.l.source as { style?: TextStyle }).style?.size ?? 0) * b.l.scale - ((a.l.source as { style?: TextStyle }).style?.size ?? 0) * a.l.scale);
  const art = ai.style && ai.style !== 'classic' ? ai.style : null;
  let out = d;
  const put = (slot: number, kind: WordsKind, text: string) => {
    const at = texts[slot];
    if (at) out = setWords(out, at.i, { text, word_art: art, ...(art ? {} : { style: { strokes: [{ color: INK, width: 0.08 }] } }) });
    else if (text) out = addWords(out, kind, text, ai.style);
  };
  put(0, 'title', ai.title);
  if (ai.sub) put(1, 'subtitle', ai.sub);
  return out;
}


export interface History<T> { past: T[]; now: T; future: T[] }
export const history = <T>(now: T): History<T> => ({ past: [], now, future: [] });
export const push = <T>(h: History<T>, next: T): History<T> => (next === h.now ? h : { past: [...h.past.slice(-99), h.now], now: next, future: [] });
export const undo = <T>(h: History<T>): History<T> => (h.past.length ? { past: h.past.slice(0, -1), now: h.past.at(-1)!, future: [h.now, ...h.future] } : h);
export const redo = <T>(h: History<T>): History<T> => (h.future.length ? { past: [...h.past, h.now], now: h.future[0]!, future: h.future.slice(1) } : h);
