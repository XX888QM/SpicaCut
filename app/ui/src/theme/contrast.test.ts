import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

type Theme = Record<string, string>;
function blocks(file: string): { dark: Theme; light: Theme } {
  const css = readFileSync(join(import.meta.dirname, file), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '');
  const block = (selector: string): Theme => {
    const at = css.indexOf(selector);
    assert.ok(at >= 0, `${file} 里没有 ${selector} 那段`);
    const body = css.slice(css.indexOf('{', at) + 1, css.indexOf('}', at));
    return Object.fromEntries([...body.matchAll(/--([\w-]+):\s*([^;]+);/g)].map((m) => [m[1]!, m[2]!.trim()]));
  };
  return { dark: block(":root,\n[data-theme='dark']"), light: block("[data-theme='light']") };
}
const FILES = { 'tokens.css': blocks('tokens.css'), 'editor.css': blocks('editor.css') };
const THEMES = {
  dark: { ...FILES['tokens.css'].dark, ...FILES['editor.css'].dark },
  light: { ...FILES['tokens.css'].light, ...FILES['editor.css'].light },
};

function rgba(v: string): [number, number, number, number] | null {
  const h = /^#([0-9a-f]{3,8})$/i.exec(v)?.[1];
  if (h) {
    const full = h.length <= 4 ? [...h].map((c) => c + c).join('') : h;
    const n = [0, 2, 4, 6].map((i) => parseInt(full.slice(i, i + 2) || 'ff', 16));
    return [n[0]!, n[1]!, n[2]!, n[3]! / 255];
  }
  const m = /^rgba?\(\s*([\d.]+)[\s,]+([\d.]+)[\s,]+([\d.]+)\s*(?:[/,]\s*([\d.]+)(%?))?\s*\)$/.exec(v);
  if (!m) return null;
  const a = m[4] === undefined ? 1 : Number(m[4]) / (m[5] ? 100 : 1);
  return [Number(m[1]), Number(m[2]), Number(m[3]), a];
}
const over = (c: [number, number, number, number], under: [number, number, number, number]): [number, number, number, number] =>
  [0, 1, 2].map((i) => c[i]! * c[3] + under[i]! * (1 - c[3])).concat(1) as [number, number, number, number];
const lum = (c: [number, number, number, number]) => {
  const [r, g, b] = c.slice(0, 3).map((x) => x / 255).map((x) => (x <= 0.03928 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
};
export const ratio = (a: string, b: string) => {
  const [x, y] = [rgba(a)!, rgba(b)!].map(lum).sort((p, q) => q - p);
  return (x! + 0.05) / (y! + 0.05);
};

test('每个颜色名两套主题都给了值（tokens.css、editor.css 各自查）', () => {
  for (const [file, t] of Object.entries(FILES)) {
    const onlyDark = Object.keys(t.dark).filter((k) => !(k in t.light));
    const onlyLight = Object.keys(t.light).filter((k) => !(k in t.dark));
    assert.deepEqual([onlyDark, onlyLight], [[], []], `${file}：只在深色里有的 ${onlyDark.join('、') || '无'}；只在浅色里有的 ${onlyLight.join('、') || '无'}`);
  }
});

const TEXT_ON = ['bg-panel', 'bg-raised', 'bg-overlay', 'bg-well', 'dialog-side', 'bg-page'];
const CASES: [fg: string, bgs: string[], min: number][] = [
  ['text', [...TEXT_ON, 'bg-head', 'bg-pill', 'nav-selected'], 4.5],
  ['text-muted', [...TEXT_ON, 'bg-head', 'nav-selected'], 4.5],
  ['text-faint', [...TEXT_ON, 'bg-head'], 4.5],
  ['accent', ['bg-panel', 'bg-raised', 'bg-overlay', 'bg-head', 'dialog-side', 'nav-selected'], 4.5],
  ['err-text', ['bg-panel', 'bg-raised', 'bg-overlay'], 4.5],
  ['warn', ['bg-panel', 'bg-raised'], 4.5],
  ['ok', ['bg-panel', 'bg-raised'], 4.5],
  ['on-primary', ['primary', 'primary-hover'], 4.5],
  ['on-scrim', ['clip-video', 'clip-image', 'clip-text', 'clip-sticker', 'clip-filter', 'clip-effect', 'clip-audio'], 4.5],
  ['on-viewer', ['bg-viewer'], 4.5],
  ['on-fg', ['text'], 4.5],
  ['err', ['bg-panel'], 3],
  ['switch-on', ['bg-panel', 'bg-raised'], 3],
  ['tl-playhead', ['bg-panel'], 3],
];

const EDITOR: [fg: string, bgs: string[], min: number][] = [
  ['on-clip', ['clip-video', 'clip-image', 'clip-text', 'clip-sticker', 'clip-filter', 'clip-effect', 'clip-audio'], 4.5],
  ['ed-rgb-r', ['bg-panel'], 4.5],
  ['ed-rgb-g', ['bg-panel'], 4.5],
  ['ed-rgb-b', ['bg-panel'], 4.5],
  ['ed-strike-fg', ['ed-strike-bg'], 4.5],
  ['ed-pill-fg', ['ed-pill-bg'], 4.5],
  ['ed-pv-error-fg', ['ed-pv-error-bg'], 4.5],
  ['ed-note-title', ['ed-note-warn-bg', 'ed-note-err-bg'], 4.5],
  ['ed-note-err-text', ['ed-note-err-bg'], 4.5],
  ['ed-warn-text', ['bg-panel', 'bg-raised'], 4.5],
  ['ed-danger', ['bg-overlay'], 4.5],
  ['ed-rec-fg', ['ed-rec-bg'], 4.5],
  ['ed-art-tile-fg', ['ed-art-tile'], 4.5],
  ['ed-art-tile-on', ['ed-art-tile'], 4.5],
  ['ed-viewer-text', ['ed-viewer-bg', 'ed-viewer-overlay'], 4.5],
  ['ed-viewer-muted', ['ed-viewer-bg'], 4.5],
  ['ed-viewer-faint', ['ed-viewer-bg'], 4.5],
  ['ed-viewer-accent', ['ed-viewer-bg'], 4.5],
  ['ed-ico-fg', ['ed-ico-bg'], 3],
  ['ed-art-glyph', ['ed-art-tile'], 3],
  ['tl-marker', ['bg-panel'], 3],
  ['tl-split', ['bg-panel'], 3],
  ['ed-note-warn-edge', ['ed-note-warn-bg'], 3],
  ['ed-note-err-edge', ['ed-note-err-bg'], 3],
  ['ed-curve-master', ['ed-curve-bg'], 3],
  ['ed-curve-red', ['ed-curve-bg'], 3],
  ['ed-curve-green', ['ed-curve-bg'], 3],
  ['ed-curve-blue', ['ed-curve-bg'], 3],
  ['ed-meter-clip', ['ed-viewer-bg'], 4.5],
  ['ed-meter-ok', ['ed-viewer-bg'], 3],
  ['ed-meter-warn', ['ed-viewer-bg'], 3],
  ['ed-meter-hot', ['ed-viewer-bg'], 3],
  ['ed-meter-hold', ['ed-viewer-bg'], 3],
];

for (const [name, t] of Object.entries(THEMES)) {
  const val = (k: string): string | undefined => { const v = t[k]; return v?.startsWith('var(--') ? val(v.slice(6, -1)) : v; };
  const panel = rgba(val('bg-panel')!)!;
  const check = (cases: [string, string[], number][]) => {
    const bad: string[] = [];
    for (const [fg, bgs, min] of cases) {
      for (const bg of bgs) {
        const [a, b] = [rgba(val(fg) ?? ''), rgba(val(bg) ?? '')];
        assert.ok(a && b, `${name} --${fg} / --${bg} 要是一个颜色（现在 ${val(fg)} / ${val(bg)}）`);
        const under = over(b, panel);
        const r = ratio(`rgb(${over(a, under).slice(0, 3).join(' ')})`, `rgb(${under.slice(0, 3).join(' ')})`);
        if (r < min) bad.push(`--${fg} 对 --${bg}：${r.toFixed(2)}:1，要 ≥${min}`);
      }
    }
    assert.deepEqual(bad, []);
  };
  test(`${name}：字和底的对比度`, () => { check(CASES); });
  test(`${name}：剪辑页（editor.css）字和底的对比度`, () => {
    check(EDITOR);
  });
}

test('保留深色剪辑区的基础底色、文字、叶绿和视频轨色', () => {
  const d = THEMES.dark;
  assert.deepEqual([d['bg-app'], d['bg-panel'], d['text'], d['text-muted'], d['accent'], d['clip-video']], ['#040406', '#1b1b1d', '#f2f2f3', '#adadb2', '#a8d52b', '#324e78']);
});
