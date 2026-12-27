import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { ENUMS, SHELL, STRUCTS } from './shell.gen.ts';
import { FEATURES } from './contract.gen.ts';
import { checkFeature } from './contract.ts';
import { FEATURE, PREVIEW, RECORD, TOP, VOICE } from './backend-samples.ts';

const SRC = fileURLToPath(new URL('../../', import.meta.url));


type Call = { cmd: string; args: Record<string, unknown> };
const sent: Call[] = [];
const g = globalThis as unknown as Record<string, unknown>;
g.window = globalThis;
g.dispatchEvent = () => true;
g.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
g.__TAURI_INTERNALS__ = {
  invoke: async (cmd: string, args?: Record<string, unknown>) => {
    sent.push({ cmd, args: args ?? {} });
    if (cmd === 'dialog_pick_media') return ['/tmp/a.mp4'];
    if (cmd === 'media_import') return [{ path: 'media/a.mp4', kind: 'video' }];
    if (cmd === 'media_thumbs') return { path: '/tmp/t.png', thumbW: 1, thumbH: 1, times: [] };
    if (cmd === 'cover_preview') return { image: '/tmp/a.jpg', picture: null, boxes: [], warnings: [], width: 1080, height: 1440 };
    if (cmd.startsWith('plugin:event|')) return 1;
    return null;
  },
  transformCallback: () => 1,
  unregisterCallback() {},
  convertFileSrc: (p: string) => `asset://${p}`,
};

const literals = (ts: string): string[] | null => /^'[^']*'( \| '[^']*')*$/.test(ts) ? ts.split(' | ').map((x) => x.slice(1, -1)) : null;

const fits = (ts: string, rust: string, v: unknown): boolean => {
  if (ts.endsWith('[]')) return Array.isArray(v) && v.every((x) => fits(ts.slice(0, -2).replace(/^\((.*)\)$/, '$1'), rust, x));
  const lit = literals(ts);
  if (lit) return typeof v === 'string' && lit.includes(v);
  if (ts === 'string') return typeof v === 'string';
  if (ts === 'boolean') return typeof v === 'boolean';
  if (ts === 'number') return typeof v === 'number' && Number.isFinite(v) && (/f32|f64/.test(rust) || Number.isInteger(v));
  return true;
};

const bare = (rust: string): string => { const m = /^(?:Option|Vec)<(.*)>$/.exec(rust); return m ? bare(m[1]!) : rust; };

function fields(at: string, rust: string, v: unknown): string[] {
  const spec = STRUCTS[bare(rust)];
  if (!spec || v === null || v === undefined) return [];
  if (Array.isArray(v)) return v.flatMap((x, i) => fields(`${at}[${i}]`, rust, x));
  if (typeof v !== 'object') return [`${at}：外壳要 ${bare(rust)} 对象，给的是 ${JSON.stringify(v)}`];
  const bad: string[] = [];
  for (const [k, x] of Object.entries(v as Record<string, unknown>)) {
    if (x === undefined) continue;
    const f = spec[k];
    if (!f) bad.push(`${at}：外壳的 ${bare(rust)} 没有字段 ${k}（认：${Object.keys(spec).join('、')}）`);
    else if (!(f.optional && x === null) && !fits(f.ts, f.rust, x)) bad.push(`${at}.${k}：外壳要 ${f.rust}，给的是 ${JSON.stringify(x)}`);
    else bad.push(...fields(`${at}.${k}`, f.rust, x));
  }
  for (const [k, f] of Object.entries(spec)) if (!f.optional && (v as Record<string, unknown>)[k] === undefined) bad.push(`${at}：缺 ${k}`);
  return bad;
}

function against(c: Call): string[] {
  const spec = SHELL[c.cmd];
  if (!spec) return [`${c.cmd}：外壳没有这个命令`];
  const bad: string[] = [];
  for (const [k, v] of Object.entries(c.args)) {
    if (v === undefined) continue;
    const a = spec[k];
    if (!a) bad.push(`${c.cmd}：外壳没有参数 ${k}（外壳认：${Object.keys(spec).join('、') || '不要参数'}）`);
    else if (!(a.optional && v === null) && !fits(a.ts, a.rust, v)) bad.push(`${c.cmd}.${k}：外壳要 ${a.rust}，给的是 ${JSON.stringify(v)}`);
    else bad.push(...fields(`${c.cmd}.${k}`, a.rust, v));
  }
  for (const [k, a] of Object.entries(spec)) if (!a.optional && c.args[k] === undefined) bad.push(`${c.cmd}：缺 ${k}`);
  if (c.cmd === 'feature_run') { const f = checkFeature(String(c.args.name), c.args.input ?? {}); if (f) bad.push(f); }
  return bad;
}

test('backend-tauri.ts：每个 invoke 的命令、参数名、必填、类型都合外壳的真签名', async () => {
  const { tauriBackend } = await import('../backend-tauri.ts');
  const b = tauriBackend('d1', '/Users/x/草稿') as unknown as Record<string, unknown>;
  const groups: [string, Record<string, unknown>, Record<string, unknown[]>][] = [
    ['', b, TOP as Record<string, unknown[]>],
    ['preview.', b.preview as Record<string, unknown>, PREVIEW as Record<string, unknown[]>],
    ['feature.', b.feature as Record<string, unknown>, FEATURE as Record<string, unknown[]>],
    ['voice.', b.voice as Record<string, unknown>, VOICE as Record<string, unknown[]>],
    ['record.', b.record as Record<string, unknown>, RECORD as Record<string, unknown[]>],
  ];
  const bad: string[] = [];
  for (const [pre, obj, samples] of groups) {
    for (const [k, f] of Object.entries(obj ?? {})) {
      if (typeof f !== 'function') { if (!['preview', 'feature', 'voice', 'record'].includes(k)) bad.push(`${pre}${k} 不是方法`); continue; }
      const args = samples[k];
      if (!args) { bad.push(`backend-tauri.ts 的 ${pre}${k} 没有样例（加到 harness/backend-samples.ts）`); continue; }
      const from = sent.length;
      await (f as (...a: unknown[]) => unknown)(...args);
      const req = args.find((a) => a && typeof a === 'object' && !Array.isArray(a)) as Record<string, unknown> | undefined;
      for (const c of sent.slice(from).filter((c) => !c.cmd.startsWith('plugin:'))) {
        for (const k2 of Object.keys(req ?? {})) if (SHELL[c.cmd]?.[k2] && c.args[k2] === undefined) bad.push(`${pre}${k}：请求里有 ${k2}、外壳 ${c.cmd} 也认，没传过去`);
      }
    }
  }
  await (b.preview as { loop: (on: boolean) => Promise<void> }).loop(false);
  for (const c of sent.filter((c) => !c.cmd.startsWith('plugin:'))) bad.push(...against(c));
  const text = readFileSync(join(SRC, 'editor/backend-tauri.ts'), 'utf8');
  const named = [...text.matchAll(/\binvoke[^(]*\(\s*'([a-z0-9_]+)'/g)].map((m) => m[1]!);
  for (const n of new Set(named)) if (!sent.some((c) => c.cmd === n)) bad.push(`backend-tauri.ts 里的 ${n} 没调到（backend-samples.ts 少了样例？）`);
  assert.ok(named.length >= 25, `backend-tauri.ts 里只找到 ${named.length} 个 invoke`);
  assert.deepEqual(bad, []);
});


function files(dir: string, out: string[] = []): string[] {
  for (const n of readdirSync(dir)) {
    const p = join(dir, n);
    if (n === 'node_modules' || n === 'harness' || n === 'real-app') continue;
    if (statSync(p).isDirectory()) files(p, out);
    else if (/\.tsx?$/.test(n) && !/\.(test|gen)\.ts$/.test(n)) out.push(p);
  }
  return out;
}

function skipStr(s: string, i: number): number {
  const q = s[i]!;
  for (let j = i + 1; j < s.length; j++) { if (s[j] === '\\') j++; else if (s[j] === q) return j + 1; }
  return s.length;
}

function expr(s: string, i: number): string {
  let d = 0, j = i;
  for (; j < s.length; j++) {
    const c = s[j]!;
    if (c === "'" || c === '"' || c === '`') { j = skipStr(s, j) - 1; continue; }
    if ('([{'.includes(c)) d++;
    else if (')]}'.includes(c)) { if (d === 0) break; d--; }
    else if (c === ',' && d === 0) break;
  }
  return s.slice(i, j);
}

function block(s: string, i: number): string {
  let d = 0, j = i;
  for (; j < s.length; j++) {
    const c = s[j]!;
    if (c === "'" || c === '"' || c === '`') { j = skipStr(s, j) - 1; continue; }
    if ('([{'.includes(c)) d++;
    else if (')]}'.includes(c)) { if (d === 0) break; d--; }
  }
  return s.slice(i, j);
}

function parts(s: string): string[] {
  const out: string[] = []; let d = 0, from = 0;
  for (let j = 0; j < s.length; j++) {
    const c = s[j]!;
    if (c === "'" || c === '"' || c === '`') { j = skipStr(s, j) - 1; continue; }
    if ('([{'.includes(c)) d++; else if (')]}'.includes(c)) d--;
    else if (c === ',' && d === 0) { out.push(s.slice(from, j)); from = j + 1; }
  }
  out.push(s.slice(from));
  return out.map((x) => x.trim()).filter(Boolean);
}

function keysIn(e: string, out = new Map<string, unknown>()): { keys: Map<string, unknown>; objects: number } {
  let objects = 0;
  for (let j = 0; j < e.length; j++) {
    const c = e[j]!;
    if (c === "'" || c === '"' || c === '`') { j = skipStr(e, j) - 1; continue; }
    if (c !== '{') continue;
    const body = block(e, j + 1);
    objects++;
    for (const p of parts(body)) {
      if (p.startsWith('...')) { objects += keysIn(p.slice(3), out).objects; continue; }
      const m = /^['"]?([A-Za-z_$][\w$]*)['"]?\s*(?::\s*([\s\S]*))?$/.exec(p);
      if (!m) { out.set(`[${p}]`, undefined); continue; }
      const v = m[2]?.trim();
      out.set(m[1]!, v === undefined ? undefined : /^'[^']*'$/.test(v) ? v.slice(1, -1) : /^-?\d+(\.\d+)?$/.test(v) ? Number(v) : v === 'true' ? true : v === 'false' ? false : undefined);
    }
    j += body.length + 1;
  }
  return { keys: out, objects };
}

test('全界面写着的功能名都是真功能；直接写着的输入，参数名和写死的值照 engine 的写法', () => {
  const bad: string[] = [], dynamic: string[] = [];
  let checked = 0;
  for (const f of files(SRC)) {
    const s = readFileSync(f, 'utf8'), rel = f.slice(SRC.length);
    for (const m of s.matchAll(/['"](yunxin\.[a-z0-9-]+)['"]/g)) {
      const name = m[1]!, line = s.slice(0, m.index).split('\n').length, at = `${rel}:${line}`;
      if (name.endsWith('-')) { if (!Object.keys(FEATURES).some((k) => k.startsWith(name))) bad.push(`${at}：没有 ${name}… 开头的功能`); continue; }
      if (!FEATURES[name]) { bad.push(`${at}：engine 没有功能 ${name}`); continue; }
      const after = s.slice(m.index! + m[0].length);
      const comma = /^\s*,\s*/.exec(after);
      if (!comma) continue;
      const e = expr(after, comma[0].length).trim();
      if (/^['"`]/.test(e) || /^[\w$]+\s*(?::|=(?!=))/.test(e)) continue;
      if (/^[\w$.]+\s*\(/.test(e)) { dynamic.push(`${at} ${name}：${e.slice(0, 60)}`); continue; }
      const { keys, objects } = keysIn(e);
      if (!objects) { dynamic.push(`${at} ${name}：${e.slice(0, 60)}`); continue; }
      const props = FEATURES[name]!.properties ?? {};
      for (const [k, v] of keys) {
        if (k.startsWith('[')) { dynamic.push(`${at} ${name}：算出来的键 ${k}`); continue; }
        if (!props[k]) { bad.push(`${at}：${name} 没有参数 ${k}（认得：${Object.keys(props).join('、')}）`); continue; }
        if (v !== undefined) { const why = checkFeature(name, { [k]: v, ...Object.fromEntries((FEATURES[name]!.required ?? []).filter((r) => r !== k).map((r) => [r, dummy(props[r]!)])) }); if (why) bad.push(`${at}：${why}`); }
      }
      checked++;
    }
  }
  console.log(`直接写着输入的功能调用 ${checked} 处照写法查过；拼出来的 ${dynamic.length} 处（下面那条测试和 features.spec.ts 管）：\n  ${dynamic.join('\n  ')}`);
  assert.ok(checked >= 15, `才找到 ${checked} 处，扫描坏了？`);
  assert.deepEqual(bad, []);
});

type InputStub = { type?: string | string[]; enum?: unknown[]; minimum?: number; minItems?: number; items?: InputStub };
function dummy(s: InputStub): unknown {
  if (s.enum) return s.enum[0];
  const t = Array.isArray(s.type) ? s.type[0] : s.type;
  if (t === 'array') return Array.from({ length: s.minItems ?? 0 }, () => dummy(s.items ?? {}));
  return t === 'object' ? {} : t === 'boolean' ? false : t === 'integer' || t === 'number' ? s.minimum ?? 1 : 'x';
}

test('拼出来的输入：一键成片表单（oneClickInput）、逐字稿留下划掉（markInput）照 engine 的写法', async () => {
  const { FIELDS, oneClickInput } = await import('../../talk/make.ts');
  const { markInput, marksOf } = await import('../../talk/marks.ts');
  const bad: string[] = [];
  for (const kind of ['koubo', 'product', 'promo'] as const) {
    const vals = Object.fromEntries(FIELDS[kind].map((f: { id: string; lines?: boolean }) => [f.id, f.lines ? '第一条\n第二条' : '填的字']));
    for (const opts of [{ voice: true, music: true }, { voice: false, music: false }]) {
      const why = checkFeature('yunxin.one-click', oneClickInput(kind, vals, ['media/a.mp4'], opts));
      if (why) bad.push(`一键成片 ${kind}：${why}`);
    }
  }
  for (const f of ['talk-read-marked.json', 'talk-read-none.json']) {
    const s = JSON.parse(readFileSync(join(SRC, 'talk/fixtures', f), 'utf8')).data;
    if (!s?.lines) continue;
    for (const input of [markInput(s.src, marksOf(s)), markInput(s.src, [])]) { const why = checkFeature('yunxin.talk-mark', input); if (why) bad.push(`${f}：${why}`); }
  }
  assert.deepEqual(bad, []);
});

test('查得出写错的（关卡自检）', () => {
  assert.match(against({ cmd: 'layers_at', args: { id: 'd', tUs: 1 } }).join(), /没有参数 tUs/, '外壳要 t_us（snake_case），写成 tUs');
  assert.match(against({ cmd: 'media_waveform', args: { path: 'a', px_per_sec: 50 } }).join(), /没有参数 px_per_sec/, '外壳要 pxPerSec（默认 camelCase）');
  assert.match(against({ cmd: 'preview_seek', args: { id: 'd', at: 1.5 } }).join(), /i64/, '微秒要整数');
  assert.match(against({ cmd: 'feature_run', args: { id: 'd', name: 'yunxin.beats', input: { clip: 'a', beats: 2 } } }).join(), /没有 beats 这个参数/);
  assert.match(against({ cmd: 'no_such', args: {} }).join(), /外壳没有这个命令/);
  assert.match(against({ cmd: 'export_start', args: { id: 'd', options: { qualty: 'high' } } }).join(), /ExportOptions 没有字段 qualty/);
  assert.match(against({ cmd: 'preview_attach', args: { id: 'd', rect: { x: 0, y: 0, width: 1, height: 1 } } }).join(), /Rect 没有字段 width/);
  assert.deepEqual(against({ cmd: 'export_start', args: { id: 'd', options: { quality: 'high', fps: 30, range: [0, 1] } } }), []);
  assert.match(against({ cmd: 'export_start', args: { id: 'd', options: { quality: 'higher' } } }).join(), /ExportOptions\.quality|quality：外壳要/);
  assert.match(against({ cmd: 'export_start', args: { id: 'd', options: { codec: 'vp9' } } }).join(), /codec/);
  assert.deepEqual([...keysIn("{ text, dry: true, ...(clip ? { clip } : {}) }").keys.keys()].sort(), ['clip', 'dry', 'text']);
});

test('导出框能选的码率档、编码都是外壳认的值，外壳认的每个值界面也都能选', () => {
  const text = readFileSync(join(SRC, 'shell/ExportDialog.tsx'), 'utf8');
  const options = (id: string): string[] => {
    const m = new RegExp(`<select id="${id}"[\\s\\S]*?</select>`).exec(text);
    assert.ok(m, `ExportDialog.tsx 里没找到 <select id="${id}">`);
    return [...m[0].matchAll(/<option value="([^"]*)"/g)].map((x) => x[1]!);
  };
  const want: [string, string][] = [['ex-q', 'Quality'], ['ex-codec', 'VideoCodec']];
  for (const [id, en] of want) {
    assert.ok(ENUMS[en], `外壳没有 ${en} 这个枚举了（shell.gen.ts）`);
    assert.deepEqual([...options(id)].sort(), [...ENUMS[en]!].sort(), `导出框 ${id} 的选项要正好是外壳 ${en} 认的值`);
  }
  assert.ok(ENUMS.AlphaFormat, '外壳没有 AlphaFormat 这个枚举了（shell.gen.ts）');
  assert.ok(options('ex-alpha').includes(''), '导出框 ex-alpha 要有一项不选透明（普通 MP4）');
  assert.deepEqual(options('ex-alpha').filter((v) => v).sort(), [...ENUMS.AlphaFormat!].sort(), '导出框 ex-alpha 的透明格式要正好是外壳 AlphaFormat 认的值');
  assert.equal(STRUCTS.ExportOptions!.quality!.ts, ENUMS.Quality!.map((x) => `'${x}'`).join(' | '));
  assert.equal(STRUCTS.ExportOptions!.alpha!.ts, ENUMS.AlphaFormat!.map((x) => `'${x}'`).join(' | '));
});
