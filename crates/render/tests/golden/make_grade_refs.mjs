import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const src = process.argv[2] ?? join(here, '../../../../../源码');
const R = join(src, 'packages/openfilm/src/color/');
const C = await import(join(R, 'index.mjs'));
const { parseCtf, compile, bake, withHsl, withCurves, withWheels } = C;
const inOps = parseCtf(readFileSync(join(R, 'transforms/in-rec709.ctf'), 'utf8'));
const outOps = parseCtf(readFileSync(join(R, 'transforms/out-rec709.ctf'), 'utf8'));
const run = (ops) => { const fn = compile(ops); const o = [0, 0, 0]; return (c) => { fn(c[0], c[1], c[2], o); return [...o]; }; };

const colors = [];
for (const v of [0, 0.05, 0.2, 0.5, 0.8, 1]) colors.push([v, v, v]);
colors.push([1, 0, 0], [0, 1, 0], [0, 0, 1], [1, 1, 0], [0, 1, 1], [1, 0, 1]);
colors.push([0.85, 0.63, 0.49], [0.9, 0.72, 0.6], [0.36, 0.55, 0.85], [0.3, 0.5, 0.2], [0.8, 0.2, 0.2], [0.2, 0.3, 0.8], [1, 0.5, 0], [0.6, 0.4, 0.8], [0.1, 0.1, 0.12], [0.95, 0.93, 0.9]);
for (let i = 0; i < 40; i++) colors.push([0, 1, 2].map((k) => { const y = Math.sin((i * 3 + k) * 78.233) * 12345.678; return y - Math.floor(y); }));
for (const c of colors) for (let k = 0; k < 3; k++) c[k] = Math.round(c[k] * 255) / 255;

const working = run(inOps), shown = run(outOps);
const ccts = colors.map(working);
function preview(ops) {
  const n = 33, { lut } = bake(ops, { size: n });
  const t = Float64Array.from(lut, (v) => Math.f16round(v));
  return (c) => {
    const p = c.map((v) => Math.min(1, Math.max(0, v)) * (n - 1));
    const i = p.map((v) => Math.min(n - 2, Math.floor(v)));
    const fr = p.map((v, k) => v - i[k]);
    const out = [0, 0, 0];
    for (let m = 0; m < 8; m++) {
      const d = [m & 1, (m >> 1) & 1, (m >> 2) & 1];
      const w = d.reduce((acc, x, k) => acc * (x ? fr[k] : 1 - fr[k]), 1);
      const at = (((i[2] + d[2]) * n + i[1] + d[1]) * n + i[0] + d[0]) * 3;
      for (let k = 0; k < 3; k++) out[k] += w * t[at + k];
    }
    return out;
  };
}

const hslOf = (h) => Object.fromEntries(Object.entries(h).map(([k, b]) => [k, Object.fromEntries(Object.entries(b).map(([x, v]) => [x, v * 100]))]));
const wheelOf = (w) => Object.fromEntries(Object.entries(w).map(([z, v]) => [z, { r: 1 + (v.r ?? 0), g: 1 + (v.g ?? 0), b: 1 + (v.b ?? 0), m: 1 + (v.level ?? 0) }]));
const cases = [
  { name: 'HSL 红往橙转、更艳、更暗', visual: { hsl: { red: { hue: 0.6, saturation: 0.5, lightness: -0.3 } } } },
  { name: 'HSL 蓝往青转、更淡、更亮', visual: { hsl: { blue: { hue: -0.6, saturation: -0.5, lightness: 0.4 } } } },
  { name: 'HSL 八种都动', visual: { hsl: { red: { hue: 0.2 }, orange: { saturation: -0.4 }, yellow: { lightness: 0.5 }, green: { hue: -0.5, saturation: 0.3 }, cyan: { saturation: 0.6 }, blue: { lightness: -0.4 }, purple: { hue: 0.7 }, magenta: { saturation: -1 } } } },
  { name: 'S 形曲线', visual: { curves: { master: [[0, 0], [0.25, 0.18], [0.5, 0.5], [0.75, 0.82], [1, 1]] } } },
  { name: '只动红曲线', visual: { curves: { red: [[0, 0], [0.5, 0.6], [1, 1]] } } },
  { name: '曲线抬黑压白加蓝', visual: { curves: { master: [[0, 0.08], [1, 0.92]], blue: [[0, 0], [0.4, 0.45], [1, 1]] } } },
  { name: '色轮暗部推蓝', visual: { wheels: { shadows: { r: -0.1, g: -0.05, b: 0.15 } } } },
  { name: '色轮亮部暖、提亮', visual: { wheels: { highlights: { r: 0.12, g: 0.02, b: -0.14, level: 0.2 } } } },
  { name: '色轮中间调绿、压暗', visual: { wheels: { midtones: { r: -0.1, g: 0.2, b: -0.1, level: -0.2 } } } },
  { name: '三样一起', visual: { wheels: { shadows: { b: 0.1 }, highlights: { r: 0.1 } }, curves: { master: [[0, 0], [0.3, 0.25], [0.7, 0.75], [1, 1]] }, hsl: { orange: { saturation: -0.3 }, blue: { saturation: 0.4 } } } },
];
for (const c of cases) {
  let text = null;
  if (c.visual.wheels) text = withWheels(text, wheelOf(c.visual.wheels));
  if (c.visual.curves) text = withCurves(text, c.visual.curves);
  if (c.visual.hsl) text = withHsl(text, hslOf(c.visual.hsl));
  const layer = parseCtf(text);
  const grade = run(layer), full = run([...inOps, ...layer, ...outOps]);
  c.out = colors.map(full);
  c.working = ccts.map(grade);
  c.preview = colors.map(preview([...inOps, ...layer, ...outOps]));
}
writeFileSync(join(here, 'grade_refs.json'), JSON.stringify({ about: '现版 openfilm/src/color 算的：colors 屏幕颜色；working 进 ACEScct（in-rec709）；shown 是 working 再出来（out-rec709）；每个 case 的 working 是在 ACEScct 里调完、out 是整条（精确）、preview 是现版预览的画法（整条烤成 33³ 三线性查）', colors, working: ccts, shown: ccts.map(shown), cases }, null, 0));
console.log(`写好 ${cases.length} 个场景、${colors.length} 种颜色`);
