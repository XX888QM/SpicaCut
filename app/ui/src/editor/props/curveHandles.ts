export type Pts = [number, number][];

export function speedAt(p: Pts, u: number): number {
  for (let i = 0; i + 1 < p.length; i++) {
    const [a, va] = p[i]!, [b, vb] = p[i + 1]!;
    if (u <= b) { const x = Math.min(1, Math.max(0, (u - a) / Math.max(1e-9, b - a))); return va * Math.pow(vb / va, x * x * (3 - 2 * x)); }
  }
  return p.at(-1)?.[1] ?? 1;
}

const TOL = Math.log(1.05);

export function handles(p: Pts, max = 12, limit = Infinity, selected = 0): Pts {
  if (p.length <= max) return p;
  const keep = [0];
  for (let i = 1; i < p.length - 1; i++) {
    const [u, v] = p[i]!;
    const midpoint = Math.abs(u - (Math.floor(u * 240) + 0.5) / 240) < 1e-6;
    const uniform = Math.abs(u - (p[i - 1]![0] + p[i + 1]![0]) / 2) < 1.1e-6;
    const saturated = (v === 0.1 || v === 10) && (p[i - 1]![1] === v || p[i + 1]![1] === v) && (midpoint || p[i + 1]![0] - p[i - 1]![0] < 0.06);
    if (u === selected || (!midpoint && !uniform) || (!saturated && v === +v.toFixed(2))) keep.push(i);
  }
  keep.push(p.length - 1);
  if (keep.length === p.length) return p;
  const logs = p.map(([, v]) => Math.log(v));
  while (keep.length < limit) {
    let worst = TOL, split = -1, at = -1;
    for (let j = 1; j < keep.length; j++) {
      const left = keep[j - 1]!, right = keep[j]!;
      if (right === left + 1) continue;
      const start = p[left]![0], span = p[right]![0] - start;
      const delta = logs[right]! - logs[left]!;
      let prevError = 0, prevSlope = 0;
      for (let i = left + 1; i <= right; i++) {
        const x = (p[i]![0] - start) / span;
        const error = logs[left]! + delta * x * x * (3 - 2 * x) - logs[i]!;
        const slope = delta * 6 * x * (1 - x);
        const third = (p[i]![0] - p[i - 1]![0]) / (3 * span);
        const bound = Math.max(Math.abs(error), Math.abs(prevError + prevSlope * third), Math.abs(error - slope * third));
        if (bound > worst) {
          worst = bound;
          split = i === right || (i > left + 1 && Math.abs(prevError) > Math.abs(error)) ? i - 1 : i;
          at = j;
        }
        prevError = error;
        prevSlope = slope;
      }
    }
    if (split < 0) break;
    keep.splice(at, 0, split);
  }
  return keep.map((i) => p[i]!);
}

export function visibleHandles(p: Pts, selected: number): Pts {
  const visible = handles(p, 12, 12);
  return visible.some(([u]) => u === selected) ? visible : handles(p, 12, 12, selected);
}

export function editCurve(value: Pts, base: Pts, next: Pts): Pts {
  const first = base.findIndex(([u, v], i) => next[i]?.[0] !== u || next[i]?.[1] !== v);
  if (first < 0) return value;
  if (next.length < base.length) {
    const left = base[first - 1]?.[0] ?? -1, right = base[first + 1]?.[0] ?? 2;
    return value.filter(([u]) => u <= left || u >= right);
  }
  const [to, speed] = next[first]!;
  if (next.length > base.length) {
    const points = value.filter(([u]) => Math.abs(u - to) >= 0.0005);
    points.push(next[first]!);
    return points.sort((a, b) => a[0] - b[0]);
  }
  const [from, old] = base[first]!;
  const left = base[first - 1]?.[0] ?? from, right = base[first + 1]?.[0] ?? from;
  return value.map((p) => {
    const [u, v] = p;
    if (u === from) return next[first]!;
    if (u <= left || u >= right) return p;
    const anchor = u < from ? left : right;
    const x = (u - anchor) / (from - anchor);
    const rate = v * Math.pow(speed / old, x * x * (3 - 2 * x));
    return [u + (to - from) * x, Math.max(0.1, Math.min(10, rate))];
  });
}
