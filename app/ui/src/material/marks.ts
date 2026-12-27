export interface Marks { from: number | null; to: number | null }
export const NO_MARKS: Marks = { from: null, to: null };

export function clampMarks(m: Marks, total: number): Marks {
  if (!(total > 0)) return NO_MARKS;
  const start = m.from !== null && m.from >= 0 ? Math.round(m.from) : null;
  const end = m.to !== null && Number.isFinite(m.to) ? Math.round(m.to) : null;
  const from = start !== null && start < total ? start : null;
  const to = end !== null && end > 0 ? Math.min(end, total) : null;
  return from !== null && to !== null && from >= to ? { from, to: null } : { from, to };
}

export const marksOf = (m: { markIn?: number; markOut?: number; duration?: number; kind: string }): Marks =>
  clampMarks({ from: m.markIn ?? null, to: m.markOut ?? null }, m.kind === 'image' ? 0 : m.duration ?? 0);
