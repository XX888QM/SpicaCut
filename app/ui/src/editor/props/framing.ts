import type { Crop } from '../types';

export function panCrop(crop: Crop, axis: 'x' | 'y', percent: number): Crop {
  if (Number.isNaN(percent)) return crop;
  const [a, b] = axis === 'x' ? ['left', 'right'] as const : ['top', 'bottom'] as const;
  const total = crop[a] + crop[b];
  const first = total * Math.min(1, Math.max(0, percent / 100));
  return { ...crop, [a]: first, [b]: total - first };
}

export function distribute(boxes: { id: string; start: number; end: number }[]) {
  const sorted = [...boxes].sort((a, b) => a.start - b.start);
  if (sorted.length < 3) return [];
  const full = sorted.at(-1)!.end - sorted[0]!.start;
  const gap = (full - sorted.reduce((s, b) => s + b.end - b.start, 0)) / (sorted.length - 1);
  let pos = sorted[0]!.end + gap;
  return sorted.slice(1, -1).map(({ id, start, end }) => {
    const delta = pos - start;
    pos += end - start + gap;
    return { id, delta };
  });
}
