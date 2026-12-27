import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join, relative } from 'node:path';

const SRC = join(import.meta.dirname, '..');
const SKIP_DIR = /^(i18n|theme|node_modules|real-app|fixtures|harness|mock-media)$/;
const SKIP_FILE = /\.test\.ts$|\.gen\.ts$|\.d\.ts$/;

const CJK = /[\u3000-\u303f\u3400-\u9fff\uf900-\ufaff\uff00-\uffef]/;
const PALETTE = 'red|orange|amber|yellow|lime|green|emerald|teal|cyan|sky|blue|indigo|violet|purple|fuchsia|pink|rose|slate|gray|zinc|neutral|stone|white|black';
const COLOUR_TS = [
  /(?<=['"`\s(:[,_])#(?:[0-9a-fA-F]{8}|[0-9a-fA-F]{6}|[0-9a-fA-F]{3,4})\b/,
  /(?<![a-zA-Z-])(?:rgba?|hsla?|oklch|oklab|hwb)\(/,
  new RegExp(`(?<![\\w-])(?:bg|text|border|ring|fill|stroke|from|to|via|outline|shadow|accent|caret|decoration|divide|placeholder)-(?:${PALETTE})(?:-\\d+)?\\b`),
  /\b(?:color|background|backgroundColor|fill|stroke|borderColor)\s*[:=]\s*['"](?:white|black|red|green|blue|gray|grey|yellow|orange)['"]/,
];
const COLOUR_CSS = [/#(?:[0-9a-fA-F]{8}|[0-9a-fA-F]{6}|[0-9a-fA-F]{3,4})\b/, /(?<![a-zA-Z-])(?:rgba?|hsla?|oklch|oklab|hwb)\(/, /:\s*(?:white|black)\b|[\s,(](?:white|black)\s*[;),]/];

export function stripComments(src: string, css = false): string {
  let out = '';
  let i = 0;
  let last = '';
  const blank = (s: string) => s.replace(/[^\n]/g, ' ');
  while (i < src.length) {
    const c = src[i]!, n = src[i + 1];
    if (c === '/' && n === '*') {
      const end = src.indexOf('*/', i + 2);
      const stop = end < 0 ? src.length : end + 2;
      out += blank(src.slice(i, stop)); i = stop; continue;
    }
    if (!css && c === '/' && n === '/') {
      const end = src.indexOf('\n', i);
      const stop = end < 0 ? src.length : end;
      out += blank(src.slice(i, stop)); i = stop; continue;
    }
    if (c === '"' || c === "'" || c === '`') {
      let j = i + 1;
      while (j < src.length && src[j] !== c) { if (src[j] === '\\') j++; j++; }
      out += src.slice(i, j + 1); i = j + 1; last = c; continue;
    }
    if (!css && c === '/' && (last === '' || '(,=:[!&|?{};+-*%<>~^'.includes(last) || /\breturn$/.test(out.trimEnd()))) {
      let j = i + 1, cls = false;
      while (j < src.length && src[j] !== '\n' && (cls || src[j] !== '/')) {
        if (src[j] === '\\') j++;
        else if (src[j] === '[') cls = true;
        else if (src[j] === ']') cls = false;
        j++;
      }
      out += src.slice(i, j + 1); i = j + 1; last = '/'; continue;
    }
    out += c;
    if (!/\s/.test(c)) last = c;
    i++;
  }
  return out;
}

interface Rule { glob: RegExp; text: string | null; line: number; raw: string; used: boolean }
function readAllow(): Rule[] {
  const rules: Rule[] = [];
  readFileSync(join(import.meta.dirname, 'hardcoded-allow.txt'), 'utf8').split('\n').forEach((raw, k) => {
    if (!raw.trim() || raw.trim().startsWith('#')) return;
    const m = /^(\S+)(?:\s+(.*?))?\s+#\s+(\S.*)$/.exec(raw.trim());
    assert.ok(m, `hardcoded-allow.txt 第 ${k + 1} 行要写成「文件 [那段字]  # 原因」：${raw}`);
    const glob = new RegExp(`^${m[1]!.replace(/[.+^${}()|[\]\\]/g, '\\$&').replace(/\*\*/g, '\0').replace(/\*/g, '[^/]*').replace(/\0/g, '.*')}$`);
    rules.push({ glob, text: m[2]?.trim() || null, line: k + 1, raw, used: false });
  });
  return rules;
}

function files(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const p = join(dir, name);
    if (statSync(p).isDirectory()) return SKIP_DIR.test(name) ? [] : files(p);
    return /\.(tsx?|css)$/.test(name) && !SKIP_FILE.test(name) ? [p] : [];
  });
}

function problems(line: string, css: boolean): string[] {
  const out: string[] = [];
  if (!css && CJK.test(line)) out.push('中文');
  if ((css ? COLOUR_CSS : COLOUR_TS).some((re) => re.test(line))) out.push('颜色');
  return out;
}

test('组件里没有硬写的中文和颜色（例外在 hardcoded-allow.txt）', () => {
  const rules = readAllow();
  const bad: string[] = [];
  for (const file of files(SRC)) {
    const rel = relative(SRC, file).split('\\').join('/');
    const css = file.endsWith('.css');
    const whole = rules.filter((r) => r.text === null && r.glob.test(rel));
    const lines = stripComments(readFileSync(file, 'utf8'), css).split('\n');
    lines.forEach((line, k) => {
      if (!problems(line, css).length) return;
      let rest = line;
      for (const r of rules) {
        if (r.text !== null && r.glob.test(rel) && rest.includes(r.text)) { rest = rest.split(r.text).join(''); r.used = true; }
      }
      const left = problems(rest, css);
      if (!left.length) return;
      if (whole.length) { for (const r of whole) r.used = true; return; }
      bad.push(`${rel}:${k + 1}  ${left.join('、')}  ${line.trim().slice(0, 110)}`);
    });
  }
  const stale = rules.filter((r) => !r.used).map((r) => `hardcoded-allow.txt 第 ${r.line} 行用不上了（删掉）：${r.raw.trim()}`);
  assert.deepEqual([...stale, ...bad.slice(0, 400), ...(bad.length > 400 ? [`……还有 ${bad.length - 400} 处`] : [])], [],
    `${bad.length} 处硬写：中文放进 i18n/zh 和 en（t('键')），颜色用 theme/ 的名字；真有理由的写进 src/i18n/hardcoded-allow.txt`);
});

test('关卡自检：去注释认得出字符串、正则里的 //，抓得到硬写', () => {
  const src = "const a = 'http://x'; // 注释里的中文\n/* 块注释 #fff */ const r = /\\/\\/ 剪/; <b>开始</b>; x = 'bg-black/60';";
  const s = stripComments(src);
  assert.ok(s.includes("'http://x'") && !s.includes('注释') && !s.includes('#fff'));
  assert.ok(s.includes('剪') && s.includes('开始'));
  assert.deepEqual(problems("<b className='text-white'>好</b>", false), ['中文', '颜色']);
  assert.deepEqual(problems("color: 'var(--text)', go('#/home')", false), []);
  assert.deepEqual(problems("className='[text-shadow:0_1px_6px_rgb(0_0_0/.35)] bg-[#2b2b2e] shadow-[0_0_1px_#000]'", false), ['颜色']);
  assert.deepEqual(problems('.a { color: var(--text); }', true), []);
  assert.deepEqual(problems('.a { background: #fff; }', true), ['颜色']);
});
