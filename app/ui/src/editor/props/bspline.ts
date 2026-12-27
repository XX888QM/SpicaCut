
type Pts = [number, number][];
type Fit = { knots: number[]; a: number[]; b: number[]; c: number[] };

const f = Math.fround;
const round5 = (x: number) => Math.round(x * 1e5) / 1e5;
const clamp01 = (x: number) => (x < 0 ? 0 : x > 1 ? 1 : x);
const byX = (p: [number, number], q: [number, number]) => p[0] - q[0] || +Object.is(q[0], -0) - +Object.is(p[0], -0);

export function curvePoints(raw: Pts): Pts {
  const p = raw.filter(([x, y]) => Number.isFinite(x) && Number.isFinite(y)).map(([x, y]): [number, number] => [clamp01(x), clamp01(y)]).sort(byX);
  if (!p.length || p[0]![0] > 0) p.unshift([0, 0]);
  if (p.at(-1)![0] < 1) p.push([1, 1]);
  const out: Pts = [];
  for (const [x, y] of p) {
    const prev = out.at(-1);
    if (!prev) out.push([x, y]);
    else if (!(x < prev[0] + 1e-3)) out.push([x, Math.max(y, prev[1])]);
  }
  return out.map(([x, y]) => [f(round5(x)), f(round5(y))]);
}

function fit(p: Pts): Fit | null {
  if (p.length < 2 || p.every(([x, y]) => x === y)) return null;
  const slopes = estimateSlopes(p);
  const first = fitSpline(p, slopes);
  return adjustSlopes(p, slopes, first.knots) ? fitSpline(p, slopes) : first;
}

function secants(p: Pts): [number[], number[]] {
  const slope: number[] = [], len: number[] = [];
  for (let i = 0; i + 1 < p.length; i++) {
    const dx = f(p[i + 1]![0] - p[i]![0]), dy = f(p[i + 1]![1] - p[i]![1]);
    slope.push(f(dy / dx));
    len.push(f(Math.sqrt(f(dx * dx + dy * dy))));
  }
  return [slope, len];
}

function estimateSlopes(p: Pts): number[] {
  const n = p.length;
  const [ss, len] = secants(p);
  if (n === 2) return [ss[0]!, ss[0]!];
  for (let i = 0; ; ) {
    let j = i, dl = len[i]!;
    while (j < n - 2 && Math.abs(ss[j + 1]! - ss[j]!) < f(1e-6)) { dl = f(dl + len[j + 1]!); j++; }
    for (let k = i; k <= j; k++) len[k] = dl;
    if (j >= n - 3) break;
    i = j + 1;
  }
  const m = [0];
  for (let k = 1; k < n - 1; k++) m.push(f(f(len[k]! * ss[k]! + len[k - 1]! * ss[k - 1]!) / f(len[k]! + len[k - 1]!)));
  m.push(Math.max(f(0.01), f(0.5 * f(3 * ss[n - 2]! - m[n - 2]!))));
  m[0] = Math.max(f(0.01), f(0.5 * f(3 * ss[0]! - m[1]!)));
  return m;
}

function fitSpline(p: Pts, m: number[]): Fit {
  const fit: Fit = { knots: [p[0]![0]], a: [], b: [], c: [] };
  for (let i = 0; i + 1 < p.length; i++) {
    const [xi, yi] = p[i]!, [xi1, yi1] = p[i + 1]!, m0 = m[i]!, m1 = m[i + 1]!;
    const dx = f(xi1 - xi);
    const secant = f(f(yi1 - yi) / dx);
    if (Math.abs(f(f(m0 + m1) - f(2 * secant))) < f(1e-6)) {
      fit.c.push(yi); fit.b.push(m0); fit.a.push(f(f(0.5 * f(m1 - m0)) / dx));
    } else {
      const aa = f(m0 - secant), bb = f(m1 - secant);
      const ksi = f(aa * bb) >= 0 ? f(f(xi + xi1) * 0.5)
        : Math.abs(aa) > Math.abs(bb) ? f(xi1 + f(f(aa * dx) / f(m1 - m0)))
        : f(xi + f(f(bb * dx) / f(m1 - m0)));
      const sBar = f(f(f(2 * secant) - m1) + f(f(f(m1 - m0) * f(ksi - xi)) / dx));
      const eta = f(f(sBar - m0) / f(ksi - xi));
      fit.c.push(yi); fit.b.push(m0); fit.a.push(f(0.5 * eta));
      fit.c.push(f(yi + f(m0 * f(ksi - xi)) + f(f(0.5 * eta) * f(f(ksi - xi) * f(ksi - xi)))));
      fit.b.push(sBar); fit.a.push(f(f(0.5 * f(m1 - sBar)) / f(xi1 - ksi)));
      fit.knots.push(ksi);
    }
    fit.knots.push(xi1);
  }
  return fit;
}

function adjustSlopes(p: Pts, m: number[], knots: number[]): boolean {
  let adjusted = false, i = 0;
  for (const ksi of knots) {
    if (p[i]![0] === ksi) continue;
    if (i + 1 >= p.length) break;
    const [xi, yi] = p[i]!, [xi1, yi1] = p[i + 1]!;
    const sBar = f(f(f(f(2 * f(yi1 - yi)) - f(f(ksi - xi) * m[i]!)) - f(f(xi1 - ksi) * m[i + 1]!)) / f(xi1 - xi));
    if (sBar < 0) {
      adjusted = true;
      const secant = f(f(yi1 - yi) / f(xi1 - xi));
      const blend = f(f(f(f(ksi - xi) * m[i]!) + f(f(xi1 - ksi) * m[i + 1]!)) / f(xi1 - xi));
      const aim = Math.min(f(f(0.01 * 0.5) * f(m[i]! + m[i + 1]!)), secant);
      const adjust = f(f(f(2 * secant) - aim) / blend);
      m[i] = f(m[i]! * adjust);
      m[i + 1] = f(m[i + 1]! * adjust);
    }
    i++;
  }
  return adjusted;
}

function evalFit({ knots, a, b, c }: Fit, x: number): number {
  const n = a.length, last = knots.length - 1;
  if (x <= knots[0]!) return (x - knots[0]!) * b[0]! + c[0]!;
  if (x >= knots[last]!) {
    const t = knots[last]! - knots[last - 1]!;
    const slope = 2 * a[n - 1]! * t + b[n - 1]!;
    const offs = (a[n - 1]! * t + b[n - 1]!) * t + c[n - 1]!;
    return (x - knots[last]!) * slope + offs;
  }
  let i = 0;
  while (i < last - 1 && x >= knots[i + 1]!) i++;
  const t = x - knots[i]!;
  return (a[i]! * t + b[i]!) * t + c[i]!;
}

export function curveFn(raw: Pts): (x: number) => number {
  const s = fit(curvePoints(raw));
  return (x) => (s ? evalFit(s, x) : x);
}
