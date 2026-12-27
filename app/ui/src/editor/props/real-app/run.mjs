#!/usr/bin/env node
import { spawn, execFileSync } from 'node:child_process';
import { createServer } from 'node:http';
import { pageHook } from '../../../../scripts/page-hook.mjs';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, extname, join, resolve } from 'node:path';

const UI = resolve(import.meta.dirname, '../../../..');
const RS = resolve(UI, '../..');
const APP = process.env.YX_APP ?? join(RS, 'target/UI/debug/yunxin-jianji-rs');
const PACKS = process.env.YX_PACKS ?? join(process.env.YX_E2E_MODELS ?? join(RS, 'tests-e2e/.models-cache'), 'packs');
const FACE = process.env.YX_FACE_MODEL ?? join(RS, 'target/slow-models/packs/face-yunet/2023mar/face_detection_yunet_2023mar.onnx');
const MATTING = process.env.YX_MATTING_MODEL ?? join(process.env.YX_E2E_VISION ?? join(RS, 'target/slow-models/packs/matting-modnet/xenova-fa2fa54-fp16'), 'portrait.onnx');
const PERSON = process.env.YX_E2E_SAMPLE ?? join(RS, 'crates/engine/tests/fixtures/验收口播.mp4');
const UI_PORT = Number(process.env.YX_PROPS_PORT) || 5196;
const ONLY = process.env.ONLY ? process.env.ONLY.split(',').map((w) => w.trim()).filter(Boolean) : null;
const S = 1_000_000;
for (const [what, p] of [['软件', APP], ['模型包', PACKS], ['样片', PERSON]]) if (!existsSync(p)) { console.error(`没有${what}：${p}`); process.exit(2); }
const FF = existsSync(join(dirname(APP), 'ffmpeg')) ? join(dirname(APP), 'ffmpeg') : 'ffmpeg';
const FP = existsSync(join(dirname(APP), 'ffprobe')) ? join(dirname(APP), 'ffprobe') : 'ffprobe';
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const ff = (...a) => execFileSync(FF, ['-v', 'error', '-y', ...a], { stdio: ['ignore', 'ignore', 'inherit'] });

const home = mkdtempSync(join(tmpdir(), 'yx-d5-'));
const M = join(home, '素材'), OUT = join(home, '导出');
mkdirSync(M); mkdirSync(OUT);
const data = join(home, 'data'), packs = join(data, 'models/packs');
mkdirSync(packs, { recursive: true });
for (const p of readdirSync(PACKS)) {
  if (p === 'face-mesh-478' || p === 'face-yunet' && existsSync(FACE) || p === 'matting-modnet' && existsSync(MATTING)) continue;
  symlinkSync(resolve(PACKS, p), join(packs, p));
}
const pack = (id, version, file, src) => { if (!existsSync(src)) return; mkdirSync(join(packs, id, version), { recursive: true }); symlinkSync(src, join(packs, id, version, file)); writeFileSync(join(packs, id, version, '.installed.json'), JSON.stringify({ id, version })); };
pack('face-yunet', '2023mar', 'face_detection_yunet_2023mar.onnx', FACE);
pack('matting-modnet', 'xenova-fa2fa54-fp16', 'portrait.onnx', MATTING);
writeFileSync(join(data, 'settings.json'), JSON.stringify({ preview: { scrubAudio: false } }));

execFileSync('say', ['-v', 'Tingting', '-o', join(M, 's.aiff'), '大家好，我是星河租车的小李。[[slnc 700]] 今天给大家介绍，怎么租车最划算。[[slnc 700]] 提前三天预订，准新车，一天八十八块。']);
const CLEAN = join(M, '说话.wav'), NOISY = join(M, '嘈杂说话.wav'), HISS = join(M, '嘶嘶说话.wav'), QUIET = join(M, '小声说话.wav');
ff('-i', join(M, 's.aiff'), '-af', 'adelay=1000:all=1,apad=pad_dur=0.8', '-ar', '48000', '-ac', '1', CLEAN);
for (const [color, out] of [['pink', NOISY], ['white', HISS]]) ff('-i', CLEAN, '-f', 'lavfi', '-i', `anoisesrc=color=${color}:amplitude=0.03:sample_rate=48000:seed=7`, '-filter_complex', '[0:a][1:a]amix=inputs=2:normalize=0:duration=first', '-ar', '48000', '-ac', '1', out);
ff('-i', CLEAN, '-af', 'volume=-10dB', QUIET);
const DRUMS = join(M, '鼓点.wav');
ff('-f', 'lavfi', '-i', "aevalsrc='0.9*sin(2*PI*(55*mod(t-0.25\\,0.5)+120*(1-exp(-mod(t-0.25\\,0.5)*40))))*exp(-mod(t-0.25\\,0.5)*9)':s=48000:d=12", DRUMS);
const TALK = join(M, '口播.mp4'), PINK = join(M, '配乐.wav');
ff('-f', 'lavfi', '-i', 'color=c=black:s=540x960:r=30', '-i', CLEAN, '-shortest', '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-b:a', '192k', TALK);
ff('-f', 'lavfi', '-i', 'anoisesrc=color=pink:amplitude=0.25:sample_rate=48000:d=20', PINK);
const MOTION = join(M, '动的.mp4'), FACEV = join(M, '人像.mp4'), TINT = join(M, '偏蓝.mp4'), GREEN = join(M, '绿幕.png');
ff('-f', 'lavfi', '-i', 'testsrc2=s=540x960:r=30:d=4', '-c:v', 'libx264', '-pix_fmt', 'yuv420p', MOTION);
ff('-ss', '10', '-t', '2', '-i', PERSON, '-vf', 'scale=540:960', '-an', '-c:v', 'libx264', '-crf', '16', '-pix_fmt', 'yuv420p', FACEV);
ff('-i', FACEV, '-vf', 'eq=brightness=-0.13:saturation=0.75,colorbalance=rs=-0.25:bs=0.3:rm=-0.2:bm=0.25', '-c:v', 'libx264', '-crf', '16', '-pix_fmt', 'yuv420p', TINT);
ff('-f', 'lavfi', '-i', 'color=c=0x00FF00:s=540x960', '-vf', 'drawbox=x=170:y=330:w=200:h=300:color=0xE02020:t=fill', '-frames:v', '1', GREEN);
const STEP6 = join(M, '先黑后白.mp4');
ff('-f', 'lavfi', '-i', 'color=c=black:s=540x960:r=30:d=6', '-f', 'lavfi', '-i', 'color=c=white:s=540x960:r=30:d=6', '-filter_complex', '[0:v][1:v]concat=n=2:v=1:a=0', '-c:v', 'libx264', '-pix_fmt', 'yuv420p', STEP6);

const RATE = 16000;
const pcm = (file) => { const b = execFileSync(FF, ['-v', 'error', '-i', file, '-ac', '1', '-ar', String(RATE), '-f', 'f32le', '-'], { maxBuffer: 1 << 28 }); return new Float32Array(b.buffer.slice(b.byteOffset, b.byteOffset + b.length)); };
const db = (x, from, to) => { let s = 0, n = 0; for (let i = Math.max(0, Math.floor(from * RATE)); i < Math.min(x.length, Math.floor(to * RATE)); i++) { s += x[i] * x[i]; n++; } return 10 * Math.log10(s / Math.max(1, n) + 1e-12); };
const talking = (x) => { const out = []; for (let t = 0; t + 0.02 <= x.length / RATE; t += 0.02) if (db(x, t, t + 0.02) > -45) out.push(t); return out; };
const levelAt = (x, ts) => 10 * Math.log10(ts.reduce((s, t) => s + Math.pow(10, db(x, t, t + 0.02) / 10), 0) / Math.max(1, ts.length) + 1e-12);
function bands(x) {
  const N = 512, out = [], edges = Array.from({ length: 21 }, (_, i) => 100 * Math.pow(70, i / 20));
  const re = new Float64Array(N), im = new Float64Array(N);
  for (let at = 0; at + N <= x.length; at += 256) {
    for (let i = 0; i < N; i++) { re[i] = x[at + i] * (0.5 - 0.5 * Math.cos((2 * Math.PI * i) / (N - 1))); im[i] = 0; }
    fft(re, im);
    const e = new Array(20).fill(1e-12);
    for (let k = 1; k < N / 2; k++) { const f = (k * RATE) / N, b = edges.findIndex((v, i) => i < 20 && f >= v && f < edges[i + 1]); if (b >= 0) e[b] += re[k] * re[k] + im[k] * im[k]; }
    out.push(e.map((v) => 10 * Math.log10(v)));
  }
  return out;
}
function fft(re, im) {
  const n = re.length;
  for (let i = 1, j = 0; i < n; i++) { let bit = n >> 1; for (; j & bit; bit >>= 1) j ^= bit; j ^= bit; if (i < j) { [re[i], re[j]] = [re[j], re[i]]; [im[i], im[j]] = [im[j], im[i]]; } }
  for (let len = 2; len <= n; len <<= 1) {
    const a = (-2 * Math.PI) / len;
    for (let i = 0; i < n; i += len) for (let k = 0; k < len / 2; k++) {
      const c = Math.cos(a * k), s = Math.sin(a * k), xr = re[i + k + len / 2] * c - im[i + k + len / 2] * s, xi = re[i + k + len / 2] * s + im[i + k + len / 2] * c;
      re[i + k + len / 2] = re[i + k] - xr; im[i + k + len / 2] = im[i + k] - xi; re[i + k] += xr; im[i + k] += xi;
    }
  }
}
function specDiff(a, b) {
  const A = bands(a), B = bands(b), n = Math.min(A.length, B.length);
  const lvl = (F) => F.reduce((s, f) => s + Math.max(...f), 0) / Math.max(1, F.length);
  const shift = lvl(A.slice(0, n)) - lvl(B.slice(0, n));
  let s = 0, m = 0;
  for (let i = 0; i < n; i++) {
    if (Math.max(...A[i]) < -20 && Math.max(...B[i]) + shift < -20) continue;
    for (let k = 0; k < 20; k++) s += Math.abs(Math.max(A[i][k], -60) - Math.max(B[i][k] + shift, -60));
    m += 20;
  }
  return s / Math.max(1, m);
}
const W = 270, H = 480;
const rgb = (png) => execFileSync(FF, ['-v', 'error', '-i', png, '-vf', `scale=${W}:${H}`, '-f', 'rawvideo', '-pix_fmt', 'rgb24', '-'], { maxBuffer: 1 << 26 });
const area = (px, [x0, y0, x1, y1]) => {
  const s = [0, 0, 0]; let n = 0;
  for (let y = Math.floor(y0 * H); y < Math.ceil(y1 * H); y++) for (let x = Math.floor(x0 * W); x < Math.ceil(x1 * W); x++) { const i = (y * W + x) * 3; s[0] += px[i]; s[1] += px[i + 1]; s[2] += px[i + 2]; n++; }
  const [r, g, b] = s.map((v) => v / n);
  return [r, g, b, 0.299 * r + 0.587 * g + 0.114 * b];
};
const change = (a, b, [x0, y0, x1, y1] = [0, 0, 1, 1]) => {
  let s = 0, n = 0;
  for (let y = Math.floor(y0 * H); y < Math.ceil(y1 * H); y++) for (let x = Math.floor(x0 * W); x < Math.ceil(x1 * W); x++) for (let k = 0; k < 3; k++) { const i = (y * W + x) * 3 + k; s += Math.abs(a[i] - b[i]); n++; }
  return s / n;
};
const f1 = (v) => (Math.round(v * 10) / 10).toFixed(1);

const dist = join(home, 'dist');
execFileSync('npx', ['--no-install', 'vite', 'build', '--mode', 'development', '--outDir', dist, '--emptyOutDir'], { cwd: UI, stdio: 'ignore' });
const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.svg': 'image/svg+xml', '.png': 'image/png', '.jpg': 'image/jpeg', '.woff2': 'font/woff2', '.json': 'application/json' };
const ui = createServer((q, r) => {
  const rel = decodeURIComponent(q.url.split('?')[0]);
  const f = join(dist, rel === '/' ? 'index.html' : rel);
  if (!f.startsWith(dist) || !existsSync(f) || statSync(f).isDirectory()) { r.writeHead(404).end(); return; }
  r.writeHead(200, { 'content-type': TYPES[extname(f)] ?? 'application/octet-stream', 'cache-control': 'no-store' }).end(readFileSync(f));
});
await new Promise((ok, bad) => { ui.once('error', bad); ui.listen(UI_PORT, '127.0.0.1', ok); });

const hook = await pageHook(UI_PORT);
const HP = hook.port;
const BOOT = `(()=>{if(window.__boot)return;window.__boot=1;window.__errs=[];addEventListener('error',e=>window.__errs.push(String(e.message)));addEventListener('unhandledrejection',e=>window.__errs.push('promise: '+String(e.reason&&(e.reason.message||JSON.stringify(e.reason)))));window.__born=Date.now();const P='http://127.0.0.1:${HP}';const T=window.__TAURI__;window.__ev={};for(const n of ['project:changed','feature:progress','preview:state']){T.event.listen(n,e=>{const a=(window.__ev[n]=window.__ev[n]||[]);a.push(e.payload);if(a.length>400)a.shift();});}const AF=Object.getPrototypeOf(async function(){}).constructor;const one=async(t)=>{const n=t.indexOf('\\n');const id=t.slice(0,n);let out;try{const v=await new AF('inv','ev',t.slice(n+1))(T.core.invoke,k=>window.__ev[k]||[]);out={ok:v===undefined?null:v};}catch(e){out={err:e?.message||e?.code||e?.name||String(e)};}try{await fetch(P+'/result',{method:'POST',body:id+'\\n'+JSON.stringify(out)});}catch(e){}};(async()=>{try{await fetch(P+'/hello');}catch(e){}for(;;){let t='';try{t=await(await fetch(P+'/next',{cache:'no-store'})).text();}catch(e){await new Promise(r=>setTimeout(r,500));continue;}if(t)void one(t);else await new Promise(r=>setTimeout(r,120));}})();})()`;

const PRELUDE = `
const $ = (s) => document.querySelector(s), $$ = (s) => [...document.querySelectorAll(s)];
const ok = (v, why) => { if (!v) throw new Error(why); };
const proj = async () => (await inv('project_snapshot', { id: ID })).project;
const clip = async (id) => (await proj()).tracks.flatMap((t) => t.clips).find((c) => c.id === id);
const clipEl = (id) => $('.ed-row [data-clip-id="' + id + '"]');
const ptr = (el, type, x, y, o = {}) => el.dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: type === 'pointerup' ? 0 : 1, pointerId: 1, isPrimary: true, pointerType: 'mouse', ...o }));
const tap = (el, o = {}) => { const r = el.getBoundingClientRect(), x = r.left + Math.min(20, r.width / 2), y = r.top + r.height / 2; ptr(el, 'pointerdown', x, y, o); ptr(el, 'pointerup', x, y, o); el.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, clientX: x, clientY: y, ...o })); };
const pick = (id, o) => { const el = clipEl(id); ok(el, '时间线上没有片段 ' + id); tap(el, o); };
const zoom = () => 2 * Math.pow(300, Number($('[data-testid=zoom]').value));
const seek = (t) => { const r = $('[data-testid=ruler]'), b = r.getBoundingClientRect(), sc = $('[data-testid=lanes]').scrollLeft; const x = b.left + (t / 1e6) * zoom() - sc; ptr(r, 'pointerdown', x, b.top + 5); ptr(r, 'pointerup', x, b.top + 5); };
const P = () => $('[data-testid=props]');
const tab = (name) => { const b = [...P().querySelectorAll('[role=tab]')].find((x) => x.textContent.trim() === name); ok(b, '属性面板没有「' + name + '」：' + [...P().querySelectorAll('[role=tab]')].map((x) => x.textContent).join(' ')); b.click(); };
const sec = (id) => P().querySelector('[data-section="' + id + '"]');
const open = (id) => { const s = sec(id); ok(s, '属性面板没有这一节：' + id); const t = s.querySelector('.ed-sec-title'); if (t.getAttribute('aria-expanded') === 'false') t.click(); };
const group = (g) => $('[data-testid=feat-' + g + ']');
const btn = (g, text) => [...(group(g)?.querySelectorAll('button') ?? [])].find((b) => b.textContent.trim() === text);
const busy = () => !!$('[data-testid=runbar]');
const note = (g) => group(g)?.querySelector('[data-testid=feat-note]');
/** 点一个功能按钮：先关掉上一次的结果条，做完会挂一条新的 */
const press = (g, text) => { note(g)?.querySelector('button')?.click(); const b = btn(g, text); ok(b, '「' + text + '」按钮没有（' + [...(group(g)?.querySelectorAll('button') ?? [])].map((x) => x.textContent).join('、') + '）'); ok(!b.disabled, '「' + text + '」点不了'); b.click(); };
const num = (label, v) => { const i = P().querySelector('input[aria-label="' + label + '数值"]'); ok(i, '没有「' + label + '」滑块'); i.focus(); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(i, String(v)); i.dispatchEvent(new Event('input', { bubbles: true })); i.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })); i.blur(); };
const shown = (label) => P().querySelector('input[aria-label="' + label + '数值"]')?.value;
const check = (title) => { const c = P().querySelector('[role=checkbox][aria-label="' + title + '开关"]'); ok(c, '没有「' + title + '」的开关'); if (c.getAttribute('aria-checked') !== 'true') c.click(); };
`;

let app = null;
const ctx = { id: '' };
function page(code, secs = 30) {
  if (process.env.TRACE) console.log('  » ' + code.trim().replace(/\s+/g, ' ').slice(0, 110));
  return hook.run(`${PRELUDE}\nconst ID = ${JSON.stringify(ctx.id)};\n${code}`, secs);
}
const run = page;
async function until(code, ms = 15000, what = '') {
  const stop = Date.now() + ms;
  for (;;) {
    const v = await run(code);
    if (v) return v;
    if (Date.now() > stop) throw new Error(`等不到${what ? `「${what}」` : `：${code.trim().slice(0, 100)}`}`);
    await sleep(250);
  }
}
const ok = (v, why) => { if (!v) throw new Error(why); };

async function launch() {
  await hook.restart(app);
  app = spawn(APP, [], { stdio: process.env.APP_LOG ? ['ignore', 'ignore', (await import('node:fs')).openSync(process.env.APP_LOG, 'a')] : 'ignore', env: { ...process.env, YUNXIN_QUIET_START: 'hidden', YUNXIN_FAKE_MIC: '1', HOME: home, YUNXIN_DATA_DIR: data, YUNXIN_DEV_PORT: String(UI_PORT), YUNXIN_DEBUG_JS: BOOT } });
  for (let i = 0; !hook.ready; i++) { if (i > 300) throw new Error('软件开了 60 秒，页面钩子没连上'); await sleep(200); }
}
async function draft(name, tracks, clips) {
  ctx.id = '';
  const p = await run(`const p = await inv('project_create', { name: ${JSON.stringify(name)} }); return p`, 30);
  ctx.id = p.id; ctx.dir = p.dir;
  const files = [...new Set(clips.map(([, c]) => c.source.path).filter(Boolean))];
  const media = await run(`return await inv('media_import', { id: ID, paths: ${JSON.stringify(files)} })`, 60);
  const dur = Object.fromEntries(media.map((m) => [m.path, m.duration]));
  const ops = [...tracks.map(([kind, id, nm]) => ({ op: 'add_track', kind, id, name: nm ?? '' })),
    ...clips.map(([track, c]) => ({ op: 'add_clip', track, clip: { ...c, source: { ...c.source, ...(c.source.type === 'video' || c.source.type === 'audio' ? { duration: dur[c.source.path] } : {}) } } }))];
  await run(`await inv('edit_apply', { id: ID, ops: ${JSON.stringify(ops)} })`, 30);
  await run(`location.hash = '#/home'`);
  await sleep(600);
  await run(`location.hash = '#/edit/' + ID + '?chat=0'`);
  await until(`return !!clipEl(${JSON.stringify(clips[0][1].id)}) && !!$('[data-testid=project-settings]')?.getClientRects().length && !P()`, 30000, '剪辑页空选时只显示项目设置入口');
  await run(`const r = $('[data-testid=stage]')?.getBoundingClientRect(); if (r) await inv('preview_attach', { id: ID, rect: { x: r.x, y: r.y, w: r.width, h: r.height } })`);
  await sleep(500);
  return p;
}
async function select(id, o = {}) {
  await run(`pick(${JSON.stringify(id)}, ${JSON.stringify(o)})`);
  await until(`return !!$('.ed-row [data-clip-id="${id}"][data-selected]') && !!P()?.getClientRects().length`, 4000, `选中 ${id} 并显示属性`);
  await sleep(200);
}
async function feature(g, text, secs = 120) {
  await run(`press(${JSON.stringify(g)}, ${JSON.stringify(text)})`);
  const n = await until(`const n = note(${JSON.stringify(g)}); return !busy() && n && { tone: n.dataset.tone, text: n.innerText.replace(/×$/, '').trim() }`, secs * 1000, `「${text}」做完`);
  ok(n.tone !== 'error', `「${text}」报错：${n.text}`);
  return n.text;
}
const clip = (id) => run(`return await clip(${JSON.stringify(id)})`);
async function exportAudio(name) {
  const path = join(OUT, `${name}.wav`);
  await run(`await inv('export_audio', { id: ID, format: 'wav', path: ${JSON.stringify(path)} })`);
  const job = await until(`const j = (await inv('export_jobs')).find((x) => x.output === ${JSON.stringify(path)}); return j && j.state !== 'running' && j`, 120000, `导出声音 ${name}`);
  ok(job.state === 'done', `导出声音没成：${job.error ?? job.state}`);
  return pcm(path);
}
async function cover(name, t) {
  const path = join(OUT, `${name}.png`);
  await run(`await inv('export_cover', { id: ID, t_us: ${Math.round(t)}, title: '', path: ${JSON.stringify(path)} })`, 60);
  return rgb(path);
}
const undo = () => run(`await inv('edit_undo', { id: ID })`);
let grabs = 0;
async function previewAt(t) {
  const path = join(OUT, `预览-${++grabs}.png`);
  await run(`await inv('debug_preview_frame', { id: ID, path: ${JSON.stringify(path)}, at: ${Math.round(t)} })`, 60);
  return rgb(path);
}

let bad = 0, passed = 0;
async function step(name, fn) {
  if (ONLY && !ONLY.some((w) => name.includes(w))) return;
  try {
    const note = await fn();
    if (note?.skip) { console.log(`跳过  ${name}：${note.skip}`); return; }
    passed++;
    console.log(`好  ${name}${note ? `  → ${typeof note === 'string' ? note : JSON.stringify(note)}` : ''}`);
  }
  catch (e) { bad++; console.log(`坏  ${name}：${String(e.message).split('\n')[0]}`); if (process.env.TRACE) console.log('  页面：', JSON.stringify(await run(`return { errs: window.__errs, born: window.__born, now: Date.now() }`).catch((x) => x.message))); }
}
const cleanup = () => { try { app?.kill(); } catch {  } ui.close(); hook.close(); };
process.on('SIGINT', () => { cleanup(); rmSync(home, { recursive: true, force: true }); process.exit(130); });

try {
  await launch();
  for (const group of [sound, picture, missing, inspector, fontTrial, mosaicExports, memory]) {
    if (!ONLY || ONLY.some((w) => group.toString().includes(w))) await group();
  }
  if (!passed && !bad) throw new Error('没有实际执行的属性面板用例');
} catch (e) {
  bad++;
  console.log(`坏  ${e.message}`);
} finally {
  cleanup();
  rmSync(home, { recursive: true, force: true });
}
console.log(`通过 ${passed} 步，坏了 ${bad} 步`);
process.exit(bad ? 1 : 0);

async function sound() {
  const speech = talking(pcm(CLEAN)).filter((t) => t < 4.9);
  const gaps = Array.from({ length: Math.floor(4.9 / 0.02) }, (_, i) => i * 0.02).filter((t) => t >= 1 && !speech.some((s) => Math.abs(s - t) < 0.15));
  const quiet = (x) => levelAt(x, gaps);

  await draft('降噪变声', [['audio', 'ta', '说话']], [['ta', { id: 'a1', name: '嘈杂说话', start: 0, src_in: 0, src_out: 5 * S, source: { type: 'audio', path: NOISY } }], ['ta', { id: 'a2', name: '嘶嘶说话', start: 6 * S, src_in: 0, src_out: 5 * S, source: { type: 'audio', path: HISS } }]]);
  const whole = await exportAudio('原声');
  const base = whole.slice(0, 5 * RATE), hiss0 = whole.slice(6 * RATE, 11 * RATE);
  const snr = (x) => levelAt(x, speech) - quiet(x);
  await step('换音色：确认前禁用、本机生成试听、确认替换、一步撤销', async () => {
    await select('a1');
    await run(`tab('音频'); open('enhance')`);
    await until(`return !!$('[data-testid=change-voice]')`, 5000, '换音色入口');
    await run(`$('[data-testid=change-voice]').click()`);
    await run(`ok(!$('[data-testid=change-voice-dialog] input[type=password]'), '本机换音色不应索要密钥')`);
    await until(`return !!$('[data-voice-choice=phone]')`, 5000, '离线音色');
    await run(`$('[data-voice-choice=phone]').click()`);
    await run(`ok($('[data-testid=voice-generate]').disabled, '未确认授权就能生成试听'); $('[data-testid=change-voice-dialog] input[type=checkbox]').click()`);
    await run(`$('[data-testid=voice-generate]').click()`);
    await until(`const d = $('[data-testid=change-voice-dialog]'); const e = d.querySelector('[role=alert]'); ok(!e, e?.textContent); const a = d.querySelector('audio'); return a && a.paused && Math.abs(a.duration - 5) < 0.001`, 15000, '试听与原片段同长、不自动播放');
    ok((await clip('a1')).source.path === NOISY, '试听时已改草稿');
    await run(`$('[data-testid=voice-apply]').click()`);
    await until(`return !$('[data-testid=change-voice-dialog]') && (await clip('a1')).source.path.startsWith('assets/换声/')`, 5000, '使用换声结果');
    await run(`await inv('edit_undo', {id: ID})`);
    ok((await clip('a1')).source.path === NOISY, '换音色不能一步撤销');
    return '本机试听、应用和撤销完成';
  });
  await step('降噪：点「去掉杂音」→ 片段记上降噪 → 导出的底噪比说话低得更多', async () => {
    ok(gaps.length >= 5, `样片里找不到句子中间的停顿（${gaps.length} 格）`);
    await select('a1');
    await run(`tab('音频')`);
    const said = await feature('denoise', '去掉杂音');
    ok((await clip('a1')).audio?.denoise === true, '草稿里没记上降噪');
    const x = (await exportAudio('降噪')).slice(0, 5 * RATE);
    const gain = snr(x) - snr(base);
    ok(gain >= 6, `底噪只压了 ${f1(gain)} dB（说话比底噪 ${f1(snr(base))} → ${f1(snr(x))} dB）`);
    await select('a2'); await run(`tab('音频')`);
    await feature('denoise', '去掉杂音');
    const h = (await exportAudio('降噪-嘶嘶')).slice(6 * RATE, 11 * RATE);
    await feature('denoise', '还原原声');
    await select('a1'); await run(`tab('音频')`);
    return `屋里底噪：说话比底噪响 ${f1(snr(base))} → ${f1(snr(x))} dB；纯白嘶嘶声只多了 ${f1(snr(h) - snr(hiss0))} dB（记一笔）；${said}`;
  });
  await step('还原原声：降噪、变声都去掉 → 导出跟原声一样', async () => {
    await feature('denoise', '还原原声');
    const a = (await clip('a1')).audio ?? {};
    ok(!a.denoise && !a.voice, `草稿里还有：${JSON.stringify(a)}`);
    const d = specDiff((await exportAudio('还原')).slice(0, 5 * RATE), base);
    ok(d < 1, `跟原声差 ${f1(d)} dB`);
    return `跟原声频谱差 ${f1(d)} dB`;
  });
  await step('英文界面（I4）：设置改成 English → 音量滑块填 -6 dB 写进草稿 → 降噪第一个按钮（Remove Noise）真跑 → 还原、换回中文', async () => {
    await run(`await inv('settings_set', { patch: { ui: { lang: 'en' } } })`);
    await until(`return document.documentElement.lang === 'en-US' && [...P().querySelectorAll('[role=tab]')].some((x) => x.textContent.trim() === 'Audio')`, 8000, '界面换成英文');
    await select('a1');
    await run(`P().querySelector('[role=tab]').click()`);
    await run(`const i = sec('audio').querySelector('.ed-row-ctl input[inputmode=decimal]'); ok(i, '没有音量的数字框'); i.focus(); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(i, '-6'); i.dispatchEvent(new Event('input', { bubbles: true })); i.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })); i.blur()`);
    const vol = await until(`const v = (await clip('a1')).audio?.volume; return v !== undefined && Math.abs(v - 0.5012) < 0.01 && v`, 8000, '音量写进草稿');
    const label = await run(`const b = group('denoise')?.querySelector('button'); ok(b, '没有降噪按钮'); const t = b.textContent.trim(); note('denoise')?.querySelector('button')?.click(); b.click(); return t`);
    ok(!/[\u4e00-\u9fff]/.test(label), `按钮还是中文：${label}`);
    await until(`return !busy() && !!note('denoise')`, 120000, `「${label}」做完`);
    ok((await clip('a1')).audio?.denoise === true, '草稿里没记上降噪');
    await run(`const b = group('denoise').querySelectorAll('button')[1]; note('denoise')?.querySelector('button')?.click(); b.click()`);
    await until(`return !busy() && !(await clip('a1')).audio?.denoise`, 120000, '还原原声');
    await run(`const i = sec('audio').querySelector('.ed-row-ctl input[inputmode=decimal]'); i.focus(); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(i, '0'); i.dispatchEvent(new Event('input', { bubbles: true })); i.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })); i.blur()`);
    await run(`await inv('settings_set', { patch: { ui: { lang: 'zh' } } })`);
    await until(`return document.documentElement.lang === 'zh-CN' && [...P().querySelectorAll('[role=tab]')].some((x) => x.textContent.trim() === '音频')`, 8000, '换回中文');
    return `音量 ${vol.toFixed(3)}（-6 dB），「${label}」做了降噪，还原、换回中文`;
  });
  await step('变声 20 种：一个个点 → 片段记上这种变声 → 导出的声音变了样', async () => {
    const f = (await run(`return (await inv('feature_list')).find((x) => x.id === 'yunxin.voice')`)).input.properties.mode;
    const voices = f.enum.filter((m) => !['denoise', 'off', 'vocals', 'accompaniment', 'enhance'].includes(m));
    ok(voices.length === 20, `变声不是 20 种：${voices.length}`);
    await run(`open('voice')`);
    const got = [], flat = [];
    for (const v of voices) {
      await feature('voice', f.labels[v]);
      const c = await clip('a1');
      ok(c.audio?.voice === v, `点「${f.labels[v]}」草稿里记的是 ${c.audio?.voice}`);
      const d = specDiff((await exportAudio(`变声-${v}`)).slice(0, 5 * RATE), base);
      got.push(`${f.labels[v]} ${f1(d)}`);
      if (d < 2) flat.push(`${f.labels[v]}（${f1(d)} dB）`);
    }
    await feature('denoise', '还原原声');
    ok(!flat.length, `这几种导出来跟原声几乎一样：${flat.join('、')}`);
    return `跟原声频谱差（dB）：${got.join('、')}`;
  });

  await step('人声增强：力度拉到 60% →「增强人声」→ 片段记上 enhance:60 → 导出的声音变了样、响度差不到 2 dB →「去掉」回原声', async () => {
    await select('a1');
    await run(`tab('音频'); open('enhance')`);
    await run(`num('力度', 60)`);
    await until(`return shown('力度') === '60'`, 4000, '力度显示 60');
    const said = await feature('enhance', '增强人声');
    const v = (await clip('a1')).audio?.voice;
    ok(v === 'enhance:60', `草稿里记的是 ${v}`);
    const x = (await exportAudio('人声增强')).slice(0, 5 * RATE);
    const d = specDiff(x, base), loud = levelAt(x, speech) - levelAt(base, speech);
    ok(d >= 1, `跟原声频谱只差 ${f1(d)} dB`);
    ok(Math.abs(loud) < 2, `说话的响度差了 ${f1(loud)} dB（该对齐）`);
    await feature('enhance', '去掉');
    ok(!(await clip('a1')).audio?.voice, `去掉以后还有：${(await clip('a1')).audio?.voice}`);
    const y = (await exportAudio('人声增强-去掉')).slice(0, 5 * RATE);
    ok(specDiff(y, base) < 1, `去掉以后跟原声还差 ${f1(specDiff(y, base))} dB`);
    return `频谱跟原声差 ${f1(d)} dB、说话响度差 ${f1(loud)} dB；去掉后差 ${f1(specDiff(y, base))} dB；${said.split('\n')[0]}`;
  });
  await step('试听：降噪、人声增强、变声各点一下 → 播放器拿到 .yunxin/try 里那个 wav（静音放）、网页读得到 → 文件有声音、各不一样 → 草稿没改', async () => {
    await run(`if (!window.__quiet) { const p = HTMLMediaElement.prototype.play; HTMLMediaElement.prototype.play = function () { this.muted = true; this.volume = 0; return p.call(this); }; window.__quiet = 1; }`);
    await select('a1');
    await run(`seek(${1.2 * S})`);
    await run(`tab('音频'); open('denoise'); open('enhance'); open('voice')`);
    const before = JSON.stringify((await clip('a1')).audio ?? {});
    const got = [];
    for (const [sec, mode] of [['denoise', 'off'], ['denoise', 'denoise'], ['enhance', 'enhance'], ['voice', null]]) {
      const pick = mode ? `[data-try="${mode}"]` : '[data-try]';
      const m = await run(`const b = sec(${JSON.stringify(sec)}).querySelector(${JSON.stringify(pick)}); ok(b, '${sec} 里没有试听按钮'); b.click(); return b.dataset.try`);
      const want = join(ctx.dir, '.yunxin/try', `a1-${m}.wav`);
      const a = await until(`const a = sec(${JSON.stringify(sec)}).querySelector('[data-testid=try-player] audio'); return a && a.dataset.file === ${JSON.stringify(want)} && a.readyState >= 1 && { file: a.dataset.file, src: decodeURIComponent(a.src), muted: a.muted, secs: a.duration, err: a.error && a.error.code }`, 20000, `试听 ${m} 的播放器读到文件`);
      ok(a.muted, `试听 ${m} 的播放器没静音`);
      ok(a.src.includes(want), `播放器给的不是那个文件：${a.src}`);
      ok(!a.err && a.secs > 3.5, `网页读不了试听文件（错误 ${a.err}，${a.secs} 秒）`);
      const x = pcm(want);
      ok(db(x, 0, x.length / RATE) > -45, `试听 ${m} 的文件没声音`);
      got.push([m, x]);
    }
    const [off, dn, en, fx] = got.map(([, x]) => x);
    const dEn = specDiff(en, off), dFx = specDiff(fx, off);
    ok(dEn >= 1 && dFx >= 2, `试听出来跟原声差得太少：人声增强 ${f1(dEn)} dB、${got[3][0]} ${f1(dFx)} dB`);
    ok(JSON.stringify((await clip('a1')).audio ?? {}) === before, '试听把草稿改了');
    return `${got.map(([m, x]) => `${m} ${f1(x.length / RATE)} 秒`).join('、')}；跟原声的频谱差：降噪 ${f1(specDiff(dn, off))}、人声增强 ${f1(dEn)}、${got[3][0]} ${f1(dFx)} dB；播放器都是静音的`;
  });

  await draft('踩点', [['audio', 'tb', '鼓点']], [['tb', { id: 'm1', name: '鼓点', start: 0, src_in: 0, src_out: 12 * S, source: { type: 'audio', path: DRUMS } }]]);
  await step('手动踩点：在播放头加点、删除最近的点和清空', async () => {
    await select('m1');
    await run(`tab('音频')`);
    for (const [action, count] of [['add', 1], ['remove', 0], ['add', 1], ['clear', 0]]) {
      await until(`return !!$('[data-beat="${action}"]:enabled')`, 5000, action);
      await run(`$('[data-beat="${action}"]').click()`);
      await until(`return ((await proj()).markers ?? []).filter(m => m.label === '节拍').length === ${count}`, 5000, action);
    }
    return '加、删、清空都已落到草稿';
  });
  await step('踩点三档：每一拍 / 每两拍 / 每四拍 → 「节拍」标记落在鼓点上，间隔 0.5 / 1 / 2 秒', async () => {
    await select('m1');
    await run(`tab('音频')`);
    const out = [];
    for (const [label, gap] of [['每一拍', 0.5], ['每两拍', 1], ['每四拍（重拍）', 2]]) {
      await feature('beats', label);
      const at = (await run(`return ((await proj()).markers ?? []).filter((m) => m.label === '节拍').map((m) => m.at / 1e6).sort((a, b) => a - b)`));
      ok(at.length >= 12 / gap - 3, `「${label}」只打了 ${at.length} 个`);
      const off = Math.max(...at.map((t) => Math.abs(((t - 0.25 + 0.25) % 0.5) - 0.25)));
      ok(off < 0.06, `「${label}」有标记离鼓点 ${f1(off * 1000)} 毫秒`);
      const steps = at.slice(1).map((t, i) => t - at[i]).sort((a, b) => a - b), mid = steps[Math.floor(steps.length / 2)];
      ok(Math.abs(mid - gap) < 0.06, `「${label}」间隔是 ${mid.toFixed(2)} 秒`);
      out.push(`${label} ${at.length} 个`);
      await undo();
      await until(`return ((await proj()).markers ?? []).filter((m) => m.label === '节拍').length === 0`, 5000, '撤销踩点');
    }
    await feature('beats', '每一拍'); await feature('beats', '每一拍');
    const at = await run(`return ((await proj()).markers ?? []).filter((m) => m.label === '节拍').map((m) => m.at)`);
    const dup = at.length - new Set(at).size;
    for (let k = 0; k < 2 && (await run(`return ((await proj()).markers ?? []).some((m) => m.label === '节拍')`)); k++) await undo();
    return `${out.join('、')}，都在鼓点上${dup ? `；注意：连点两次叠了 ${dup} 个重复标记` : ''}`;
  });

  await step('踩点的速度提示：填 60 拍/分（这首其实 120）→ 每一拍 → 标记隔 1 秒（不填是 0.5 秒）', async () => {
    await select('m1');
    await run(`tab('音频'); open('beats')`);
    await run(`num('速度提示', 60)`);
    await until(`return shown('速度提示') === '60'`, 4000, '速度提示显示 60');
    await feature('beats', '每一拍');
    const at = await run(`return ((await proj()).markers ?? []).filter((m) => m.label === '节拍').map((m) => m.at / 1e6).sort((a, b) => a - b)`);
    const steps = at.slice(1).map((t, i) => t - at[i]).sort((a, b) => a - b), mid = steps[Math.floor(steps.length / 2)];
    ok(at.length >= 8 && Math.abs(mid - 1) < 0.06, `${at.length} 个标记，间隔 ${mid?.toFixed(2)} 秒`);
    await undo();
    await run(`num('速度提示', 0)`);
    return `${at.length} 个标记，间隔 ${mid.toFixed(2)} 秒`;
  });

  await draft('配乐变小', [['video', 'tv', '口播'], ['audio', 'tm', '配乐']], [['tv', { id: 's1', name: '口播', start: 0, src_in: 0, src_out: 5 * S, source: { type: 'video', path: TALK } }], ['tm', { id: 'p1', name: '配乐', start: 0, src_in: 0, src_out: 10 * S, source: { type: 'audio', path: PINK } }]]);
  const STILL = Array.from({ length: 110 }, (_, i) => 5.2 + i * 0.02);
  await step('配乐自动变小：配乐上打音量关键帧 → 导出的配乐在有人说话时小了', async () => {
    await select('p1');
    await run(`tab('音频')`);
    const said = await feature('duck', '有人说话时变小');
    const keys = (await clip('p1')).keyframes?.volume ?? [];
    ok(keys.length >= 4, `配乐上只有 ${keys.length} 个音量关键帧`);
    await run(`await inv('edit_apply', { id: ID, ops: [{ op: 'set', clip: 's1', path: '/audio/volume', value: 0 }] })`);
    const x = await exportAudio('配乐变小');
    const still = STILL;
    const inner = speech.filter((t) => [-0.2, 0.2].every((d) => speech.some((s) => Math.abs(s - t - d) < 0.011)));
    const dip = levelAt(x, still) - levelAt(x, inner);
    ok(dip >= 6, `说话时配乐只小了 ${f1(dip)} dB`);
    return `说话时配乐小了 ${f1(dip)} dB（${keys.length} 个关键帧）；${said}`;
  });

  await step('配乐变小音量能调：说话时 -30 dB → 说话时小得更多 →「去掉并还原」音量线回原样、导出不再变小', async () => {
    await select('p1');
    await run(`tab('音频'); open('duck')`);
    const still = STILL;
    const inner = speech.filter((t) => [-0.2, 0.2].every((d) => speech.some((s) => Math.abs(s - t - d) < 0.011)));
    const dip = (x) => levelAt(x, still) - levelAt(x, inner);
    const keys = async () => (await clip('p1')).keyframes?.volume ?? [];
    const vol = (v) => run(`await inv('edit_apply', { id: ID, ops: [{ op: 'set', clip: 's1', path: '/audio/volume', value: ${v} }] })`);
    await vol(1);
    await run(`num('说话时', -30)`);
    await until(`return shown('说话时') === '-30'`, 4000, '说话时显示 -30');
    const said = await feature('duck', '有人说话时变小');
    await vol(0);
    const d1 = dip(await exportAudio('配乐变小-30'));
    ok(d1 >= 15, `说话时 -30 dB，配乐只小了 ${f1(d1)} dB`);
    await feature('duck', '去掉并还原');
    ok(!(await keys()).length, `去掉以后还有 ${(await keys()).length} 个音量关键帧`);
    const d2 = dip(await exportAudio('配乐变小-去掉'));
    ok(Math.abs(d2) < 1.5, `去掉以后说话时配乐还小 ${f1(d2)} dB`);
    await run(`num('说话时', -17)`);
    return `说话时 -30 dB → 小了 ${f1(d1)} dB；去掉并还原后差 ${f1(d2)} dB；${said.split('\n')[0]}`;
  });

  await draft('一样响', [['audio', 'tq', '说话']], [['tq', { id: 'e1', name: '大声', start: 0, src_in: 0, src_out: 5 * S, source: { type: 'audio', path: CLEAN } }], ['tq', { id: 'e2', name: '小声', start: 5 * S, src_in: 0, src_out: 5 * S, source: { type: 'audio', path: QUIET } }]]);
  await step('调成一样响：选中两段 → 两段音量都改了 → 导出两段响度差不到 1.5 dB', async () => {
    const gap = (x) => levelAt(x, speech) - levelAt(x, speech.map((t) => t + 5));
    const before = gap(await exportAudio('一样响-之前'));
    await select('e1'); await select('e2', { shiftKey: true });
    await run(`tab('音频'); open('even')`);
    const said = await feature('even', '选中的 2 段调成一样响');
    const [v1, v2] = [(await clip('e1')).audio?.volume ?? 1, (await clip('e2')).audio?.volume ?? 1];
    ok(v2 > v1 * 3, `音量没拉开：${v1} / ${v2}`);
    const after = gap(await exportAudio('一样响'));
    ok(Math.abs(after) < 1.5, `还差 ${f1(after)} dB`);
    return `两段差 ${f1(before)} → ${f1(after)} dB（音量 ${v1.toFixed(2)} / ${v2.toFixed(2)}）；${said}`;
  });

  await draft('等配音', [['audio', 'tm', '配乐']], [['tm', { id: 'm9', name: '配乐', start: 0, src_in: 0, src_out: 2 * S, source: { type: 'audio', path: PINK } }]]);
  await step('画面等配音说完：AI 配音比画面长 → 勾上「画面等配音说完」→ 主轨画面拉长到配音念完；不勾画面不动', async () => {
    const main = await run(`return (await proj()).tracks.find((t) => t.main).id`);
    const [mv] = await run(`return await inv('media_import', { id: ID, paths: [${JSON.stringify(MOTION)}] })`, 60);
    await run(`await inv('edit_apply', { id: ID, ops: [{ op: 'add_clip', track: ${JSON.stringify(main)}, clip: { id: 'v9', name: '画面', start: 0, src_in: 0, src_out: ${2 * S}, source: { type: 'video', path: ${JSON.stringify(MOTION)}, duration: ${mv.duration} } } }] })`);
    const ends = async () => { const p = await run(`return await proj()`); const end = (t) => Math.max(0, ...(t?.clips ?? []).map((c) => c.start + (c.src_out - c.src_in) / ((c.speed && c.speed.constant) || 1))) / 1e6;
      return { pic: end(p.tracks.find((t) => t.main)), voice: end(p.tracks.find((t) => t.name === '配音')) }; };
    const speak = async (hold) => {
      await select('m9');
      await run(`tab('音频'); open('dub')`);
      await until(`return !!$('[data-testid=voice] textarea') && !$('[data-testid=voice]').textContent.includes('正在取音色')`, 20000, '配音框和音色');
      await run(`const t = $('[data-testid=voice] textarea'); Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set.call(t, '大家好，欢迎来到星河租车。今天给大家介绍，怎么租车最划算。提前三天预订，准新车，一天八十八块。'); t.dispatchEvent(new Event('input', { bubbles: true }))`);
      await run(`const c = $('[data-testid=voice-hold] [role=checkbox]'); ok(c, '没有「画面等配音说完」'); if ((c.getAttribute('aria-checked') === 'true') !== ${hold}) c.click()`);
      await run(`const b = [...$('[data-testid=voice]').querySelectorAll('button')].find((x) => x.textContent.trim() === '开始朗读'); ok(b && !b.disabled, '开始朗读点不了'); b.click()`);
      await until(`return !$('[data-testid=voice] [role=progressbar]') && (await proj()).tracks.some((t) => t.name === '配音' && t.clips.length)`, 120000, '配音放上去');
      return ends();
    };
    const a = await speak(false);
    ok(a.voice > 4 && Math.abs(a.pic - 2) < 0.05, `不勾：画面 ${f1(a.pic)} 秒、配音到 ${f1(a.voice)} 秒`);
    await undo();
    await until(`return !(await proj()).tracks.some((t) => t.name === '配音' && t.clips.length)`, 5000, '撤掉配音');
    const b = await speak(true);
    ok(b.pic >= b.voice - 0.05, `勾上：画面到 ${f1(b.pic)} 秒，配音到 ${f1(b.voice)} 秒（画面没等配音）`);
    await undo();
    const c = await ends();
    ok(Math.abs(c.pic - 2) < 0.05 && !c.voice, `一步撤销没连画面一起回去：画面 ${f1(c.pic)} 秒、配音 ${c.voice}`);
    return `不勾：画面 2.0 秒、配音到 ${f1(a.voice)} 秒；勾上：画面拉到 ${f1(b.pic)} 秒、配音到 ${f1(b.voice)} 秒；撤一步全回去`;
  });
}

async function picture() {
  await draft('调色台', [['video', 'tc', '人像']], [['tc', { id: 'k1', name: '人像', start: 0, src_in: 0, src_out: 2 * S, source: { type: 'video', path: FACEV } }]]);
  await step('调色台：HSL 拖滑块、曲线拖点、色轮拖点 → 拖的时候一路写进草稿（不止一次）→ 撤一次整个回去 → 导出的画面变了', async () => {
    await select('k1');
    await run(`tab('调节')`);
    const plain = await cover('调色台-原样', 1 * S);
    const changes = () => run(`return (ev('project:changed').filter((e) => e.id === ID).at(-1) ?? { revision: 0 }).revision`);
    const vis = async () => (await clip('k1')).visual ?? {};
    const out = [];
    const drags = [
      ['HSL', `tab('HSL'); await new Promise((r) => setTimeout(r, 80)); P().querySelector('[role=radio][aria-label="橙"]').click(); await new Promise((r) => setTimeout(r, 80));
        const i = P().querySelector('input[type=range][aria-label="饱和度"]'), set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
        ptr(i, 'pointerdown', 0, 0); for (let k = 1; k <= 8; k++) { set.call(i, String(-k * 12)); i.dispatchEvent(new Event('input', { bubbles: true })); await new Promise((r) => setTimeout(r, 40)); }
        ptr(i, 'pointerup', 0, 0);`, (v) => v.hsl?.orange?.saturation, (x) => Math.abs(x + 0.96) < 1e-6],
      ['曲线', `tab('曲线'); await new Promise((r) => setTimeout(r, 80)); const b = $('[data-testid=tone-curve]'), r = b.getBoundingClientRect(), at = (x, y) => [r.left + x * r.width, r.top + (1 - y) * r.height];
        ptr(b, 'pointerdown', ...at(0.5, 0.5)); for (let k = 1; k <= 8; k++) { ptr(b, 'pointermove', ...at(0.5, 0.5 + 0.02 * k)); await new Promise((r) => setTimeout(r, 40)); } ptr(b, 'pointerup', ...at(0.5, 0.66));`,
        (v) => v.curves?.master, (x) => Array.isArray(x) && x.some(([px, py]) => Math.abs(px - 0.5) < 0.02 && py > 0.6)],
      ['色轮', `tab('色轮'); await new Promise((r) => setTimeout(r, 80)); const d = $('[data-testid=wheel-midtones] .ed-wheel-disc'), r = d.getBoundingClientRect(), cx = r.left + r.width / 2, cy = r.top + r.height / 2, a = 343 / 180 * Math.PI;
        ptr(d, 'pointerdown', cx, cy); for (let k = 1; k <= 8; k++) { ptr(d, 'pointermove', cx + Math.cos(a) * r.width * 0.05 * k, cy - Math.sin(a) * r.width * 0.05 * k); await new Promise((r) => setTimeout(r, 40)); } ptr(d, 'pointerup', cx + Math.cos(a) * r.width * 0.4, cy - Math.sin(a) * r.width * 0.4);`,
        (v) => v.wheels?.midtones, (x) => !!x && x.b > 0.1 && x.r < 0],
    ];
    for (const [name, code, get, good] of drags) {
      const n0 = await changes();
      await run(code);
      const v = await until(`const v = (await clip('k1')).visual ?? {}; return v && JSON.stringify(v)`, 5000, name).then(JSON.parse);
      await sleep(400);
      const got = get(await vis());
      ok(good(got), `「${name}」拖完草稿里是 ${JSON.stringify(got)}（${JSON.stringify(get(v))}）`);
      const n = (await changes()) - n0;
      ok(n >= 2, `「${name}」拖的时候只写了 ${n} 次（该边拖边写）`);
      await undo();
      const back = get(await vis());
      ok(back === undefined || back === 0 || (Array.isArray(back) && !back.length) || (back && !back.r && !back.g && !back.b), `「${name}」撤一次没回去：${JSON.stringify(back)}`);
      await run(`await inv('edit_redo', { id: ID })`);
      ok(good(get(await vis())), `「${name}」重做没回来`);
      out.push(`${name} 写了 ${n} 次、撤一次就回去`);
    }
    const graded = await cover('调色台-调过', 1 * S);
    const [x, y] = [area(plain, [0, 0, 1, 1]), area(graded, [0, 0, 1, 1])];
    ok(change(plain, graded) > 4 && y[3] > x[3] + 3, `导出的画面没跟着变：平均变了 ${f1(change(plain, graded))}，亮度 ${f1(x[3])} → ${f1(y[3])}`);
    return `${out.join('；')}；导出画面平均变了 ${f1(change(plain, graded))}，亮度 ${f1(x[3])} → ${f1(y[3])}，蓝减红 ${f1(x[2] - x[0])} → ${f1(y[2] - y[0])}`;
  });

  await draft('补帧', [['video', 'tf', '画面']], [['tf', { id: 'f1', name: '动的', start: 0, src_in: 0, src_out: 4 * S, source: { type: 'video', path: MOTION } }]]);
  const repeats = async (tag) => { const f = []; for (let k = 0; k < 6; k++) f.push(await cover(`${tag}-${k}`, (1 + (k + 0.25) / 30) * S)); return f.slice(1).filter((x, i) => change(f[i], x) < 0.3).length; };
  await step('补帧：慢放一半 → 「帧融合」→ 片段换成补好的 60 帧文件 → 慢放时不再一帧放两遍', async () => {
    await select('f1');
    await run(`tab('变速')`);
    await run(`num('倍数', 0.5)`);
    await until(`return (await clip('f1')).speed?.constant === 0.5`, 5000, '倍数改成 0.5');
    await until(`return !!sec('smooth')`, 5000, '慢放以后出「补帧」');
    await run(`open('smooth')`);
    const r0 = await repeats('补帧前');
    const original = (await clip('f1')).source.path;
    const said = await feature('smooth', '帧融合（快）', 300);
    const c = await clip('f1');
    ok(c.source.path.includes('补帧-'), `片段没换成补好的文件：${c.source.path}`);
    const fps = execFileSync(FP, ['-v', 'error', '-select_streams', 'v:0', '-show_entries', 'stream=r_frame_rate', '-of', 'csv=p=0', join(ctx.dir, c.source.path)], { encoding: 'utf8' }).trim();
    const r1 = await repeats('补帧后');
    ok(r0 >= 2 && r1 === 0, `连着 6 帧里一模一样的相邻帧：补帧前 ${r0} 对 → 补帧后 ${r1} 对`);
    await feature('smooth', '关闭补帧');
    const restored = await clip('f1');
    ok(restored.source.path === original && restored.speed.constant === 0.5, '关闭补帧没有换回原视频或破坏了原倍速');
    return `${c.source.path}（${fps} 帧/秒），连着 6 帧里重复的相邻帧 ${r0} 对 → ${r1} 对；${said}`;
  });

  await draft('画面', [['video', 'tw', '风格'], ['text', 'tt', '字']], [
    ['tw', { id: 'g1', name: '偏蓝', start: 0, src_in: 0, src_out: 2 * S, source: { type: 'video', path: TINT } }],
    ['tw', { id: 'g2', name: '抠像', start: 2 * S, src_in: 0, src_out: 2 * S, source: { type: 'video', path: FACEV } }],
    ['tw', { id: 'g3', name: '美型', start: 4 * S, src_in: 0, src_out: 2 * S, source: { type: 'video', path: FACEV } }],
    ['tw', { id: 'g4', name: '美颜', start: 6 * S, src_in: 0, src_out: 2 * S, source: { type: 'video', path: FACEV } }],
    ['tw', { id: 'g5', name: '绿幕', start: 8 * S, src_in: 0, src_out: 2 * S, source: { type: 'image', path: GREEN } }],
    ['tt', { id: 'w1', name: '标题', start: 10 * S, src_in: 0, src_out: 3 * S, source: { type: 'text', text: '星河租车', style: { size: 160, weight: 700 } } }],
  ]);
  ctx.pic = ctx.id;
  const BG = [0.02, 0.02, 0.18, 0.14], BODY = [0.37, 0.5, 0.5, 0.62], FACE = [0.4, 0.12, 0.62, 0.28];
  const ADJ = [['exposure', '曝光'], ['contrast', '对比度'], ['highlights', '高光'], ['shadows', '阴影'], ['temperature', '色温'], ['tint', '色调'], ['saturation', '饱和度']];

  await step('智能调色：偏暗的画面 → 调节里写了值、滑块显示的就是它 → 导出的画面亮了 →「还原」回去', async () => {
    const before = await cover('调色前', 1 * S);
    await select('g1');
    await run(`tab('调节')`); await run(`tab('基础')`);
    const said = await feature('color', '智能调色');
    const adj = (await clip('g1')).visual?.adjust ?? {};
    const set = ADJ.filter(([k]) => Math.abs(adj[k] ?? 0) > 1e-6);
    ok(set.length >= 2, `只调了 ${set.length} 项：${JSON.stringify(adj)}`);
    const wrong = [];
    for (const [k, label] of ADJ) { const s = await run(`return shown(${JSON.stringify(label)})`); if (!(Math.abs(Number(s) - (adj[k] ?? 0) * 100) <= 0.51)) wrong.push(`${label} 显示 ${s}、写的 ${adj[k] ?? 0}`); }
    ok(!wrong.length, `滑块跟写进去的对不上：${wrong.join('；')}`);
    const after = await cover('调色后', 1 * S);
    const [x, y] = [area(before, [0, 0, 1, 1]), area(after, [0, 0, 1, 1])];
    ok(y[3] - x[3] > 3, `画面没提亮：亮度 ${f1(x[3])} → ${f1(y[3])}，蓝减红 ${f1(x[2] - x[0])} → ${f1(y[2] - y[0])}`);
    const meta = await run(`return { meta: (await proj()).meta ?? null, buttons: [...group('color').querySelectorAll('button')].map((b) => b.textContent) }`);
    ok(meta.buttons.includes('还原'), `做完没出「还原」：${JSON.stringify(meta)}`);
    await feature('color', '还原');
    const back = (await clip('g1')).visual?.adjust ?? {};
    ok(ADJ.every(([k]) => !back[k]), `还原以后还有：${JSON.stringify(back)}`);
    ok(change(await cover('调色还原', 1 * S), before) < 1.5, '还原以后画面跟原来不一样');
    return `${set.map(([k, l]) => `${l} ${Math.round(adj[k] * 100)}`).join('、')}；亮度 ${f1(x[3])} → ${f1(y[3])}，蓝减红 ${f1(x[2] - x[0])} → ${f1(y[2] - y[0])}；${said.split('\n')[0]}`;
  });
  await step('智能调色：自己拉过曝光 → 先问「要盖吗」→ 点「盖掉」才用 force 重调', async () => {
    await run(`num('曝光', 40)`);
    await until(`return Math.abs(((await clip('g1')).visual?.adjust?.exposure ?? 0) - 0.4) < 1e-6`, 5000, '曝光拉到 40');
    await run(`note('color')?.querySelector('button')?.click(); $('[data-testid=color-ask]').click()`);
    const asked = await until(`return $('[data-testid=color-confirm]')?.innerText`, 3000, '先问一句');
    ok((await clip('g1')).visual?.adjust?.exposure === 0.4, '还没答应就改了');
    await run(`setTimeout(() => btn('color', '盖掉，重新调').click(), 0)`);
    const t0 = Date.now();
    await until(`return !busy() && !!note('color')`, 120000, '重调做完');
    const took = Date.now() - t0;
    if (process.env.TRACE) console.log('  页面：', JSON.stringify(await run(`return { errs: window.__errs, born: window.__born }`)));
    const e = (await clip('g1')).visual?.adjust?.exposure;
    ok(Math.abs(e - 0.4) > 1e-6, `点了盖掉，曝光还是 ${e}`);
    await feature('color', '还原');
    return `问的：${asked.split('\n')[0]}；盖掉后曝光 ${Math.round(e * 100)}（${(took / 1000).toFixed(1)} 秒）`;
  });
  await step('对比原片：调节页按住「对比」→ 外壳收下 preview_compare（没报错）→ 松手、窗口失焦都关', async () => {
    await select('g1');
    await run(`tab('调节')`);
    const b = `$('[data-testid=compare]')`, state = () => run(`return { on: ${b}.getAttribute('aria-pressed'), text: ${b}.textContent, toast: $('.ed-toast')?.textContent ?? '' }`);
    const down = () => run(`const b = ${b}; ok(b, '调节页没有「对比」'); const r = b.getBoundingClientRect(); ptr(b, 'pointerdown', r.left + 5, r.top + 5)`);
    await down(); await sleep(800);
    const a = await state();
    ok(a.on === 'true' && !a.toast, `按住以后：${JSON.stringify(a)}`);
    await run(`const b = ${b}, r = b.getBoundingClientRect(); ptr(b, 'pointerup', r.left + 5, r.top + 5)`); await sleep(300);
    const u = await state();
    ok(u.on === 'false', `松手以后还开着：${JSON.stringify(u)}`);
    await down(); await sleep(300);
    await run(`window.dispatchEvent(new Event('blur'))`); await sleep(300);
    const w = await state();
    ok(w.on === 'false' && !w.toast, `窗口失焦以后：${JSON.stringify(w)}`);
    return `按住「${a.text}」→ 松手「${u.text}」；再按住、窗口失焦也关了；外壳没报错`;
  });
  await step('一键风格 7 种：先有滤镜「奶油肌」时提醒会换掉 → 每种都写成滤镜 look-* → 导出的画面都变了 →「去掉风格」', async () => {
    const before = await cover('风格前', 1 * S);
    await run(`const s = P().querySelector('select[aria-label="滤镜"]'); Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set.call(s, 'cream'); s.dispatchEvent(new Event('change', { bubbles: true }))`);
    await until(`return (await clip('g1')).visual?.filter?.name === 'cream'`, 5000, '先加上奶油肌');
    const warn = await until(`return $('[data-testid=look-replaces]')?.textContent`, 3000, '提醒会换掉滤镜');
    const looks = await run(`return [...group('look').querySelectorAll('button')].filter((b) => !b.closest('[data-testid=feat-note]')).map((b) => b.textContent.trim())`);
    ok(looks.length === 7, `风格不是 7 种：${looks.join('、')}`);
    const got = [];
    let first = '';
    for (const name of looks) {
      const said = await feature('look', name);
      first ||= said;
      const f = (await clip('g1')).visual?.filter;
      ok(f?.name?.startsWith('look-'), `点「${name}」滤镜是 ${JSON.stringify(f)}`);
      const d = change(await cover(`风格-${f.name}`, 1 * S), before);
      ok(d > 3, `「${name}」画面几乎没变（${f1(d)}）`);
      got.push(`${name} ${f1(d)}`);
    }
    ok(/换成了风格|奶油肌|cream/.test(first), `换掉滤镜没说：${first}`);
    await feature('look', '去掉风格');
    ok(!(await clip('g1')).visual?.filter, '去掉风格以后还有滤镜');
    return `提醒：${warn}；画面变化 ${got.join('、')}；第一次：${first.split('\n').join(' ')}`;
  });

  await step('智能抠像：勾上 → engine 算遮罩（.yunxin/matte）→ 导出的画面背景没了、人还在', async () => {
    const before = await cover('抠像前', 3 * S);
    await select('g2');
    await run(`tab('画面')`); await run(`tab('抠像')`);
    await run(`check('智能抠像')`);
    await until(`return !busy() && (await clip('g2')).matte?.length`, 300000, '抠完');
    const c = await clip('g2');
    ok(c.visual?.effects?.some((e) => e.name === 'cutout'), '没开上 cutout');
    ok(c.matte.every((m) => existsSync(join(ctx.dir, m.file))), '遮罩文件不在');
    const after = await cover('抠像后', 3 * S);
    const [b0, b1, p0, p1] = [area(before, BG)[3], area(after, BG)[3], area(before, BODY)[3], area(after, BODY)[3]];
    ok(b0 > 120 && b1 < 30 && Math.abs(p1 - p0) < 25, `背景亮度 ${f1(b0)} → ${f1(b1)}，人 ${f1(p0)} → ${f1(p1)}`);
    ctx.matte = c.matte.map((m) => m.file);
    return `背景亮度 ${f1(b0)} → ${f1(b1)}，人 ${f1(p0)} → ${f1(p1)}（${c.matte.length} 段遮罩）`;
  });
  await step('美型：勾上 → engine 找脸上的点（.yunxin/faces）→ 瘦脸、大眼拉满 → 导出的脸那块变了、背景没动', async () => {
    const before = await cover('美型前', 5 * S);
    await select('g3');
    await run(`tab('画面')`); await run(`tab('美颜')`);
    await run(`check('美型')`);
    await until(`return !busy() && (await clip('g3')).face_points`, 300000, '找完脸');
    const c = await clip('g3');
    ok(existsSync(join(ctx.dir, c.face_points)), `人脸点文件不在：${c.face_points}`);
    await run(`num('瘦脸', 100)`); await sleep(300); await run(`num('大眼', 100)`);
    await until(`const r = (await clip('g3')).visual?.effects?.find((e) => e.name === 'reshape'); return r && r.params.slim === 1 && r.params.eyes === 1`, 5000, '瘦脸大眼拉满');
    const after = await cover('美型后', 5 * S);
    const [f, b] = [change(before, after, FACE), change(before, after, BG)];
    ok(f > 2 && b < 1, `脸那块变了 ${f1(f)}，背景变了 ${f1(b)}`);
    ctx.face = c.face_points;
    return `脸那块平均变了 ${f1(f)}，背景 ${f1(b)}`;
  });
  await step('色度抠图：勾上（默认抠绿）→ 导出的绿底没了、红块还在', async () => {
    const before = await cover('抠绿前', 9 * S);
    await select('g5');
    await run(`tab('画面')`); await run(`tab('抠像')`);
    await run(`check('色度抠图（绿幕）')`);
    await until(`return (await clip('g5')).visual?.effects?.some((e) => e.name === 'chroma_key')`, 5000, '开上色度抠图');
    const after = await cover('抠绿后', 9 * S);
    const [g0, g1, r0, r1] = [area(before, BG)[1], area(after, BG)[1], area(before, [0.4, 0.42, 0.6, 0.58])[0], area(after, [0.4, 0.42, 0.6, 0.58])[0]];
    ok(g0 > 200 && g1 < 40 && r1 > 180, `绿 ${f1(g0)} → ${f1(g1)}，红块 ${f1(r0)} → ${f1(r1)}`);
    return `绿 ${f1(g0)} → ${f1(g1)}，红块 ${f1(r0)} → ${f1(r1)}`;
  });
  await step('美颜：勾上 → 导出的脸那块亮了一点', async () => {
    const before = await cover('美颜前', 7 * S);
    await select('g4');
    await run(`tab('画面')`); await run(`tab('美颜')`);
    await run(`check('美颜')`);
    await until(`return (await clip('g4')).visual?.effects?.some((e) => e.name === 'beauty')`, 5000, '开上美颜');
    const after = await cover('美颜后', 7 * S);
    const [l0, l1] = [area(before, FACE)[3], area(after, FACE)[3]];
    ok(l1 - l0 > 1 && change(before, after, BG) < 8, `脸的亮度 ${f1(l0)} → ${f1(l1)}`);
    return `脸的亮度 ${f1(l0)} → ${f1(l1)}`;
  });

  await step('美颜 19 项（没装 478 点模型）：开美颜自动识别人脸 → 缺模型弹下载框（人脸关键点那个包），点「算了」不下载；四组、三个预设、没有「保护眼镜」', async () => {
    await select('g4');
    await run(`tab('画面')`); await run(`tab('美颜')`);
    await run(`check('美颜')`);
    const ask = await until(`const d = [...document.querySelectorAll('[role=dialog]')].find((x) => /要先下载一下/.test(x.textContent)); return d && d.textContent`, 60000, '缺模型的下载框');
    ok(/人脸关键点|478/.test(ask), `下载框问的不是人脸关键点那个包：${ask.slice(0, 120)}`);
    await run(`[...[...document.querySelectorAll('[role=dialog]')].find((x) => /要先下载一下/.test(x.textContent)).querySelectorAll('button')].find((b) => b.textContent.trim() === '算了').click()`);
    await until(`return ![...document.querySelectorAll('[role=dialog]')].some((x) => /要先下载一下/.test(x.textContent))`, 5000, '点「算了」关掉');
    const got = await run(`const bs = P().querySelector('[data-section=beauty]'), re = P().querySelector('[data-section=reshape]');
      return { groups: [...bs.querySelectorAll('.ed-fx-group')].map((h) => h.textContent), sliders: bs.querySelectorAll('.ed-num input').length, colors: bs.querySelectorAll('input[type=color]').length,
        presets: [...bs.querySelectorAll('[aria-label="美颜预设"] button')].map((b) => b.textContent), reshape: re ? re.querySelectorAll('.ed-num input').length : 0, glasses: /保护眼镜|语义/.test(P().textContent), note: (P().querySelector('[data-testid=feat-face] [data-testid=feat-note]')?.textContent ?? '') }`);
    ok(got.groups.join() === '肤质,眼周与牙齿,美妆' && got.sliders === 16 && got.colors === 3 && got.presets.join() === '自然,人像,淡妆', `美颜页不对：${JSON.stringify(got)}`);
    ok(got.reshape === 5 || got.reshape === 0, `美型几项不对：${got.reshape}`);
    ok(!got.glasses, '出了「保护眼镜」「精细语义分区」（定了不做）');
    ok(/人脸关键点|478/.test(got.note), `识别人脸那条没说缺模型：${got.note}`);
    return `下载框：${ask.replace(/\s+/g, ' ').slice(0, 50)}…；${got.groups.join('、')} ${got.sliders} 个滑块 ${got.colors} 个颜色；预设 ${got.presets.join('、')}`;
  });

  await step('美颜 19 项（装上 478 点模型）：「识别人脸」有进度 → 记上 478 点 → 预设「人像」（美颜 + 瘦脸一批）→ 唇色、腮红、眼影拉满 → 导出的脸变了、背景没动 → ⌘Z 一步撤回预设', async () => {
    const MESH = process.env.YX_MESH_MODEL ?? join(RS, 'crates/vision/tools/tflite2onnx/face_mesh_478.onnx');
    if (!existsSync(MESH)) return { skip: '这台电脑没有转好的 478 点模型' };
    const cat = JSON.parse(readFileSync(join(RS, 'crates/models/catalog.json'), 'utf8')).packs.find((x) => x.id === 'face-mesh-478');
    pack('face-mesh-478', cat.version, 'face_mesh_478.onnx', MESH);
    await run(`await inv('settings_set', { patch: { shop: {} } })`);
    await select('g4');
    await run(`tab('画面')`); await run(`tab('美颜')`);
    await run(`press('face', '识别人脸')`);
    const sawBar = await until(`return busy() || !!note('face')`, 20000, '进度条或结果');
    const said = await until(`const n = note('face'); return !busy() && n && { tone: n.dataset.tone, text: n.innerText.replace(/×$/, '').trim() }`, 300000, '识别人脸做完');
    ok(said.tone !== 'error', `识别人脸报错：${said.text}`);
    const c = await clip('g4');
    ok(c.face_points && existsSync(join(ctx.dir, c.face_points)) && /"mesh"\s*:\s*true/.test(readFileSync(join(ctx.dir, c.face_points), 'utf8')), `人脸点文件没有 478 点：${c.face_points}`);
    const before = await cover('美颜19前', 7 * S);
    await run(`[...P().querySelectorAll('[aria-label="美颜预设"] button')].find((b) => b.textContent === '人像').click()`);
    const fx = await until(`const e = (await clip('g4')).visual?.effects ?? [], b = e.find((x) => x.name === 'beauty'), r = e.find((x) => x.name === 'reshape'); return b && r && b.params.dark_circles === 0.35 && b.params.blemish === 0 && r.params.slim === 0.12 && r.params.eyes === 0 && e`, 5000, '预设「人像」写进美颜和美型');
    for (const k of ['唇色', '腮红', '眼影']) { await run(`num(${JSON.stringify(k)}, 100)`); await sleep(300); }
    await until(`const b = (await clip('g4')).visual.effects.find((x) => x.name === 'beauty'); return b.params.lip === 1 && b.params.blush === 1 && b.params.shadow === 1`, 5000, '美妆三项拉满');
    const after = await cover('美颜19后', 7 * S);
    const [f, bg] = [change(before, after, FACE), change(before, after, BG)];
    ok(f > 2 && bg < 1, `脸那块变了 ${f1(f)}，背景变了 ${f1(bg)}`);
    for (let i = 0; i < 3; i++) await undo();
    await undo();
    const back = await until(`const e = (await clip('g4')).visual.effects, b = e.find((x) => x.name === 'beauty'); return b && b.params.dark_circles !== 0.35 && e`, 5000, '撤回到预设之前');
    return `识别人脸：${sawBar === true ? '看到进度条，' : ''}${said.text.slice(0, 40)}；预设人像 + 美妆拉满：脸那块变了 ${f1(f)}、背景 ${f1(bg)}；撤回后 ${back.map((x) => x.name).join('、')}`;
  });

  const TEXT = [0.15, 0.44, 0.85, 0.56];
  await step('文字位置关键帧：X 60、Y -120 同时打点后仍各自保留', async () => {
    await select('w1');
    await run(`tab('画面'); seek(11000000)`);
    await until(`return !!P().querySelector('.ed-pair input')`, 5000, '文字的位置输入框');
    for (const [i, key, value] of [[0, 'x', 60], [1, 'y', -120]]) {
      await run(`const el = P().querySelectorAll('.ed-pair input')[${i}]; el.focus(); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(el, '${value}'); el.dispatchEvent(new Event('input',{bubbles:true})); el.blur()`);
      await until(`return (await clip('w1')).visual.transform.${key} === ${value}`, 5000, key);
    }
    await run(`P().querySelector('.ed-pair').closest('.ed-row-ctl').querySelector('.ed-kf-diamond').click()`);
    await until(`const k = (await clip('w1')).keyframes; return k?.x?.[0].value === 60 && k?.y?.[0].value === -120`, 5000, '横纵位置关键帧');
    await undo(); await undo(); await undo();
    return 'X 60，Y -120';
  });
  await step('换字体：字体菜单（外壳的 fonts_list）挑一款 → 导出的字形变了', async () => {
    const fonts = await run(`return await inv('fonts_list')`);
    const want = fonts.find((f) => f.pack && f.cjk && f.family !== 'Noto Sans SC') ?? fonts.find((f) => f.family === 'Songti SC') ?? fonts.find((f) => f.cjk && !/Noto Sans SC|PingFang|Hiragino|Heiti/.test(f.family));
    ok(want, `字体菜单里没有能换的中文字体（共 ${fonts.length} 款）`);
    const before = await cover('字体前', 11.5 * S);
    await select('w1');
    await run(`tab('编辑')`);
    await until(`const b = P().querySelector('[data-testid="font-picker"]'); return !!b && !b.disabled`, 5000, '字体选择器');
    await run(`P().querySelector('[data-testid="font-picker"]').click()`);
    await until(`return !!document.querySelector('.ed-font-search')`, 5000, '字体选择器打开');
    await run(`const i = document.querySelector('.ed-font-search'); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(i, ${JSON.stringify(want.family)}); i.dispatchEvent(new Event('input', { bubbles: true }))`);
    await until(`return [...document.querySelectorAll('.ed-font-opt')].some((o) => o.dataset.family === ${JSON.stringify(want.family)})`, 5000, '字体选择器里搜到所选中文字体');
    await run(`[...document.querySelectorAll('.ed-font-opt')].find((o) => o.dataset.family === ${JSON.stringify(want.family)}).click()`);
    await until(`return (await clip('w1')).source?.style?.font === ${JSON.stringify(want.family)}`, 5000, '草稿里换了字体');
    const d = change(before, await cover('字体后', 11.5 * S), TEXT);
    ok(d > 4, `字那块只变了 ${f1(d)}`);
    return `思源黑体（默认；字体包${fonts.some((f) => f.pack) ? '装了' : '没装，退回系统黑体'}）→ ${want.name}（${want.family}，${want.pack ? '字体包' : '系统自带'}）：字那块平均变了 ${f1(d)}`;
  });
  await step('打字机：文字入场动画「打字机」→ 导出时开头只打出前面几个字', async () => {
    await run(`tab('动画')`); await run(`tab('入场')`);
    await run(`const b = [...$('[data-testid=text-anims-in]').querySelectorAll('button')].find((x) => x.textContent.trim() === '打字机'); ok(b, '文字专用里没有打字机'); b.click()`);
    await until(`return (await clip('w1')).visual?.anim?.in?.name === 'typewriter'`, 5000, '草稿里记上打字机');
    const [early, late] = [await cover('打字机-0.3', 10.3 * S), await cover('打字机-2.5', 12.5 * S)];
    const L = [0.15, 0.44, 0.45, 0.56], R = [0.55, 0.44, 0.85, 0.56];
    const [l0, r0, l1, r1] = [area(early, L)[3], area(early, R)[3], area(late, L)[3], area(late, R)[3]];
    ok(r1 > 20 && r0 < r1 * 0.3 && l0 > l1 * 0.5, `0.3 秒：左 ${f1(l0)} 右 ${f1(r0)}；2.5 秒：左 ${f1(l1)} 右 ${f1(r1)}`);
    return `0.3 秒时左半亮 ${f1(l0)}、右半 ${f1(r0)}；打完左 ${f1(l1)}、右 ${f1(r1)}`;
  });
}

async function missing() {
  if (!ctx.face && !ctx.matte) return;
  await step('删掉 .yunxin 里的人脸点和遮罩 → 重开软件 → 属性面板说「人脸数据找不到了…」「抠像数据找不到了…」→ 再算一遍就好', async () => {
    for (const f of [ctx.face, ...(ctx.matte ?? [])].filter(Boolean)) rmSync(join(ctx.dir, f), { force: true });
    await launch();
    ctx.id = ctx.pic;
    await run(`location.hash = '#/edit/' + ID + '?chat=0'`);
    await until(`return !!clipEl('g3') && !!$('[data-testid=project-settings]')?.getClientRects().length && !P()`, 30000, '重开后空选时只显示项目设置入口');
    await run(`const r = $('[data-testid=stage]')?.getBoundingClientRect(); if (r) await inv('preview_attach', { id: ID, rect: { x: r.x, y: r.y, w: r.width, h: r.height } })`);
    const raw = await run(`try { await inv('export_cover', { id: ID, t_us: 5000000, title: '', path: ${JSON.stringify(join(OUT, '缺人脸.png'))} }); return '封面照出' } catch (e) { return '封面出错：' + (e.message ?? JSON.stringify(e)) }`, 60);
    const out = [];
    for (const [id, t, sub, lost, label] of [['g3', 5.2, '美颜', 'reshape-lost', '识别人脸'], ['g2', 3.2, '抠像', 'cutout-lost', '再抠一遍']]) {
      await select(id);
      await run(`seek(${t * S})`);
      await run(`tab('画面')`); await run(`tab(${JSON.stringify(sub)})`);
      const said = await until(`return $('[data-testid=${lost}]')?.textContent`, 20000, `${id} 的「找不到了」提示（预览报的：${await run(`return (ev('preview:state').at(-1) ?? {}).error ?? '没有'`)}）`);
      ok(said.includes(label), `提示没说点「${label}」：${said}`);
      await feature(lost === 'reshape-lost' ? 'reshape' : 'cutout', label === '识别人脸' ? '识别人脸' : '再抠一遍', 300);
      await run(`seek(${(t + 0.3) * S})`);
      await until(`return !$('[data-testid=${lost}]')`, 20000, `${id} 重算以后提示消失`);
      out.push(said);
    }
    return `${out.join('；')}；${raw}`;
  });
}

async function inspector() {
  const video = (id, start) => ({ id, name: id, start, src_in: 0, src_out: 2 * S, source: { type: 'video', path: FACEV } });
  await draft('属性回归', [['video', 'tv', '镜头'], ['text', 'tt', '标题']], [
    ['tv', video('m2a', 0)], ['tv', video('m2b', 2 * S)],
    ['tt', { id: 'm2t', start: 4 * S, src_in: 0, src_out: 4 * S, source: { type: 'template', template: 'text:rail', duration: 4 * S, params: { secs: 4 } } }],
  ]);
  await step('M2 模板改字：改标题回车，画面变化，Esc 放弃，撤销还原', async () => {
    await select('m2t'); await run("tab('改字')");
    await until("return !!P().querySelector('[data-first]')");
    const old = await cover('标题原样', 6 * S);
    const enter = (value, key) => run(`
      const i = P().querySelector('[data-first]'); i.focus();
      Object.getOwnPropertyDescriptor(Object.getPrototypeOf(i), 'value').set.call(i, ${JSON.stringify(value)});
      i.dispatchEvent(new Event('input', { bubbles: true }));
      await new Promise((r) => setTimeout(r, 40));
      i.dispatchEvent(new KeyboardEvent('keydown', { key: '${key}', bubbles: true }));
    `);
    await enter('星河出行', 'Enter');
    await until("return (await clip('m2t')).source.params?.fill?.texts?.['t.1'] === '星河出行'");
    const diff = change(old, await cover('标题改完', 6 * S));
    ok(diff > 0.02, '模板改了字，但导出的画面没变');
    await enter('不该保存', 'Escape'); await sleep(250);
    ok((await clip('m2t')).source.params.fill.texts['t.1'] === '星河出行', 'Esc 误保存');
    await undo();
    await until("return !(await clip('m2t')).source.params?.fill?.texts?.['t.1']");
    await run("tab('画面')");
    return '导出像素差 ' + diff.toFixed(3);
  });
  await step('M2 滑块预览与多选：按住时两段一起变，松手后一步撤销', async () => {
    await select('m2a'); await select('m2b', { shiftKey: true }); await run("tab('画面')"); await run("tab('基础')");
    await until("return P().querySelector('[data-testid=multi-note]')?.dataset.n === '2'");
    const before = await cover('多选原样', S);
    const drag = (n, done) => run(`
      const i = sec('look').querySelector('input[type=range][aria-label="不透明度"]');
      if (!${done}) ptr(i, 'pointerdown', 0, 0);
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(i, '${n}');
      i.dispatchEvent(new Event('input', { bubbles: true }));
      await new Promise((r) => setTimeout(r, 50));
      if (${done}) ptr(i, 'pointerup', 0, 0);
    `);
    const both = (v) => until(`return ((await clip('m2a')).visual?.opacity ?? 1) === ${v} && ((await clip('m2b')).visual?.opacity ?? 1) === ${v}`);
    await drag(65, false); await both(0.65);
    const during = await cover('多选按住时', S);
    ok(change(before, during) > 2, '按住时导出画面没变');
    await drag(35, true); await both(0.35);
    await undo(); await both(1);
    await select('m2a');
  });
  await step('M2 调色与滤镜层：应用到其他视频，分离滤镜后原片不重复调色', async () => {
    await select('m2a'); await run("tab('调节')"); await run("tab('基础')");
    await run("num('自然饱和度', 45)");
    await until("return (await clip('m2a')).visual?.adjust?.vibrance === 0.45");
    await run("P().querySelector('[data-testid=grade-all]').click()");
    await until("return (await clip('m2b')).visual?.adjust?.vibrance === 0.45");
    await run("const i = sec('filter').querySelector('select'); i.selectedIndex = 1; i.dispatchEvent(new Event('change', { bubbles: true }))");
    await until("return !!P().querySelector('[data-testid=filter-layer]')");
    const filter = (await clip('m2a')).visual.filter;
    await run("P().querySelector('[data-testid=filter-layer]').click()");
    const id = await until("const p=await proj(); return p.tracks.flatMap(t=>t.clips).find(c=>c.source.name==='filter_layer')?.id");
    ok(!(await clip('m2a')).visual.filter && (await clip(id)).visual.filter.name === filter.name, '滤镜没有完整移到独立轨');
    await select(id);
    await until("return !!sec('filter')");
    await undo(); await select('m2a');
  });
  await step('M2 描边和背景：开启描边，切到模糊铺底，撤销两次', async () => {
    await select('m2a'); await run("tab('画面')"); await run("tab('基础')"); await run("open('clip-look')");
    await run("P().querySelector('[data-testid=clip-look-stroke] [role=switch]').click()");
    await until("return (await clip('m2a')).visual?.stroke?.width === 2");
    await run("const i = P().querySelector('[data-testid=clip-look-fill] select'); i.value='blur'; i.dispatchEvent(new Event('change', {bubbles:true}))");
    await until("return (await clip('m2a')).visual?.fill?.type === 'blur'");
    await undo(); await undo();
    await until("const v = (await clip('m2a')).visual; return !v?.stroke && !v?.fill");
  });
  await step('M2 曲线预设：英雄时刻，加点、改速、删点', async () => {
    await select('m2a'); await run("tab('变速')"); await run("tab('曲线变速')");
    await run("const b = [...P().querySelectorAll('button')].find(x => x.textContent.trim() === '英雄时刻'); ok(b, '英雄时刻不见了'); b.click()");
    await until("return (await clip('m2a')).speed?.curve?.length === 8");
    await run("P().querySelector('[data-testid=curve-tools] button').click()");
    await until("return (await clip('m2a')).speed?.curve?.length === 9");
    await run("const i = P().querySelector('[data-testid=curve-speed]'); i.focus(); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(i,'1.7'); i.dispatchEvent(new Event('input',{bubbles:true})); await new Promise(r=>setTimeout(r,40)); i.blur()");
    await until("return (await clip('m2a')).speed?.curve?.[1]?.[1] === 1.7");
    await run("P().querySelectorAll('[data-testid=curve-tools] button')[1].click()");
    await until("return (await clip('m2a')).speed?.curve?.length === 8");
    await run("tab('画面')");
  });
  await step('模板取景和藏层（G2）：模板「燃起来」第 2 格取景放大到 200% → 写进草稿、导出的画面变了；藏起「背景」层 → 写进 hide、画面又变了；撤两步回原样', async () => {
    await draft('模板取景', [['video', 'tg', '模板']], [
      ['tg', { id: 'tb', start: 0, src_in: 0, src_out: 12 * S, source: { type: 'template', template: 'burn', duration: 12 * S, params: { fill: { media: [{ path: TINT, video: true }, { path: FACEV, video: true }] } } } }],
    ]);
    const TS = [1, 2.5, 4, 5.5, 7, 8.5, 10, 11.5];
    const frames = async (name) => { const out = []; for (const t of TS) out.push(await cover(`${name}-${t}`, t * S)); return out; };
    const most = (a, b) => Math.max(...a.map((x, i) => change(x, b[i])));
    const fillOf = async () => (await clip('tb')).source.params?.fill ?? {};
    await select('tb'); await run("tab('改字')");
    const before = await frames('模板原样');
    await run("const b = [...P().querySelectorAll('button')].find((x) => x.getAttribute('aria-label') === '调画面 2 的取景'); ok(b, '没有「调画面 2 的取景」'); b.click()");
    await until("return !!P().querySelector('[data-frame=\"1\"]')", 4000, '第 2 格的取景框');
    await run("num('取景放大', 200)");
    await until("return (await clip('tb')).source.params?.fill?.frames?.['1']?.zoom === 2", 5000, '取景放大写进草稿');
    const zoomed = await frames('模板取景放大');
    const dz = most(before, zoomed);
    ok(dz > 1, `取景放大了，导出的画面没怎么变（平均差最多 ${f1(dz)} 级）`);
    await run("open('tpl_layers')");
    await until("return !!P().querySelector('[data-layer=\"17\"]')", 4000, '模板图层列表');
    const name = await run("return P().querySelector('[data-layer=\"17\"]').innerText");
    ok(name.includes('背景'), '第 18 层不是背景：' + name);
    await run("P().querySelector('[data-layer=\"17\"] [role=switch]').click()");
    await until("return JSON.stringify((await clip('tb')).source.params?.fill?.hide) === '[17]'", 5000, '藏层写进草稿');
    const hidden = await frames('模板藏背景');
    const dh = most(zoomed, hidden);
    ok(dh > 1, `藏了背景层，导出的画面没怎么变（平均差最多 ${f1(dh)} 级）`);
    await undo(); await undo();
    await until("const f = (await clip('tb')).source.params?.fill ?? {}; return !f.hide && !f.frames", 5000, '撤两步回原样');
    ok(Object.keys(await fillOf()).every((k) => k === 'media'), '撤回后还剩别的：' + JSON.stringify(await fillOf()));
    return `取景放大后画面平均差最多 ${f1(dz)} 级，藏背景后又差 ${f1(dh)} 级`;
  });
  await step('模板视频起点（G2）：「燃起来」第 2 格放先黑后白的视频，取景里「从第几秒开始放」填 6 → 写进 fill.starts、导出的那一格从黑变白（素材第 6 秒以后的画面）；撤销回到从头放', async () => {
    await draft('模板视频起点', [['video', 'tg', '模板']], [
      ['tg', { id: 'ts', start: 0, src_in: 0, src_out: 12 * S, source: { type: 'template', template: 'burn', duration: 12 * S, params: { fill: { media: [{ path: TINT, video: true }, { path: STEP6, video: true, secs: 12 }] } } } }],
    ]);
    const TS = [1, 2.5, 4, 5.5, 7, 8.5, 10, 11.5];
    const light = (px) => { let s = 0; for (let i = 0; i < px.length; i++) s += px[i]; return s / px.length; };
    const frames = async (name) => { const out = []; for (const t of TS) out.push(light(await cover(`${name}-${t}`, t * S))); return out; };
    await select('ts'); await run("tab('改字')");
    const before = await frames('起点前');
    await run("const b = [...P().querySelectorAll('button')].find((x) => x.getAttribute('aria-label') === '调画面 2 的取景'); ok(b, '没有「调画面 2 的取景」'); b.click()");
    await until("return !!P().querySelector('[data-testid=\"tpl-start-1\"]')", 4000, '第 2 格的「从第几秒开始放」');
    await run("num('从第几秒开始放', 6)");
    const at = await until("return (await clip('ts')).source.params?.fill?.starts?.['1']", 5000, '起点写进草稿');
    ok(at === 6, `起点写成了 ${at}`);
    const after = await frames('起点 6 秒');
    const rise = Math.max(...after.map((v, i) => v - before[i])), fall = Math.min(...after.map((v, i) => v - before[i]));
    ok(rise > 15 && fall > -3, `设了起点，那一格没从黑变白：亮度变化最多 +${f1(rise)}、最少 ${f1(fall)}（每个时刻：${after.map((v, i) => f1(v - before[i])).join(' ')}）`);
    await undo();
    await until("return !(await clip('ts')).source.params?.fill?.starts", 5000, '撤销回到从头放');
    const back = await frames('起点撤销');
    const left = Math.max(...back.map((v, i) => Math.abs(v - before[i])));
    ok(left < 1, `撤销后画面没回原样（最多差 ${f1(left)}）`);
    return `第 2 格从第 6 秒放：最亮的时刻亮了 ${f1(rise)} 级；撤销后差 ${f1(left)}`;
  });
}

async function fontTrial() {
  const text = (id, y) => ({ id, name: id, start: 0, src_in: 0, src_out: 4 * S, source: { type: 'text', text: '星河租车', style: { size: 150, weight: 700 } }, visual: { transform: { y } } });
  const d = await draft('字体试看', [['text', 'ta', '上面的字'], ['text', 'tb', '下面的字']], [['ta', text('ft1', -500)], ['tb', text('ft2', 500)]]);
  const UP = [0.05, 0.15, 0.95, 0.45], DOWN = [0.05, 0.55, 0.95, 0.85];
  const fonts = await run(`return await inv('fonts_list')`);
  const want = fonts.find((f) => f.pack && f.cjk && f.family !== 'Noto Sans SC') ?? fonts.find((f) => f.family === 'Songti SC') ?? fonts.find((f) => f.cjk && !/Noto Sans SC|PingFang|Hiragino|Heiti/.test(f.family));
  ok(want, `字体菜单里没有能换的中文字体（共 ${fonts.length} 款）`);
  const file = join(d.dir, 'project.yxproj');
  const state = async () => ({ ft1: JSON.stringify((await clip('ft1')).source), ft2: JSON.stringify((await clip('ft2')).source), steps: (await run(`return (await inv('edit_steps', { id: ID })).at`)), saved: await run(`return !!document.querySelector('.yx-save')`), mtime: statSync(file).mtimeMs });
  const openPicker = async () => {
    await run(`tab('编辑')`);
    await until(`const b = P().querySelector('[data-testid="font-picker"]'); return !!b && !b.disabled`, 5000, '字体选择器');
    await run(`P().querySelector('[data-testid="font-picker"]').click()`);
    await until(`return !!document.querySelector('.ed-font-search')`, 5000, '字体选择器打开');
    await run(`const i = document.querySelector('.ed-font-search'); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(i, ${JSON.stringify(want.family)}); i.dispatchEvent(new Event('input', { bubbles: true }))`);
    await until(`return [...document.querySelectorAll('.ed-font-opt')].some((o) => o.dataset.family === ${JSON.stringify(want.family)})`, 5000, '搜到这款字体');
  };
  const opt = `[...document.querySelectorAll('.ed-font-opt')].find((o) => o.dataset.family === ${JSON.stringify(want.family)})`;
  const hover = () => run(`const o = ${opt}; o.dispatchEvent(new PointerEvent('pointerover', { bubbles: true, relatedTarget: null, pointerType: 'mouse', isPrimary: true })); return o.hasAttribute('data-active')`);
  const leave = () => run(`const o = ${opt}; o.dispatchEvent(new PointerEvent('pointerout', { bubbles: true, relatedTarget: null, pointerType: 'mouse', isPrimary: true }))`);
  const waitPreview = async (base, regions, cond, what) => {
    let last = [];
    for (let i = 0; i < 40; i++) { const f = await previewAt(1 * S); last = regions.map((r) => change(base, f, r)); if (cond(last)) return last; await sleep(250); }
    throw new Error(`${what}：预览字那块差 ${last.map(f1).join(' / ')}`);
  };
  await step('字体试看：选一段字，字体选择器里停在一款上 → 预览画面换成这款，草稿、撤销步数、「已自动保存」、草稿文件都没变；移出列表回原样；点了才真改', async () => {
    await select('ft1');
    const base = await previewAt(1 * S);
    const s0 = await state();
    await openPicker();
    ok(await hover(), '停上去那一行没亮（悬停没到）');
    const [on] = await waitPreview(base, [UP], (x) => x[0] > 4, '停在字体上画面没变');
    await sleep(1500);
    const s1 = await state();
    ok(JSON.stringify(s1) === JSON.stringify(s0), `试看改到了别处：前 ${JSON.stringify(s0)}，后 ${JSON.stringify(s1)}`);
    await leave();
    const [off] = await waitPreview(base, [UP], (x) => x[0] < 1, '移出列表画面没回原样');
    ok(await hover(), '停上去那一行没亮（悬停没到）');
    await waitPreview(base, [UP], (x) => x[0] > 4, '再停上去画面没变');
    await run(`${opt}.click()`);
    await until(`return (await clip('ft1')).source?.style?.font === ${JSON.stringify(want.family)}`, 5000, '点了才写进草稿');
    const s2 = await state();
    ok(s2.steps === s0.steps + 1 && s2.ft2 === s0.ft2, `点选以后：撤销 ${s0.steps} → ${s2.steps} 步，另一段 ${s2.ft2 === s0.ft2 ? '没动' : '也动了'}`);
    await undo();
    await until(`return !(await clip('ft1')).source?.style?.font`, 5000, '撤销回默认字体');
    return `${want.name}：停上去字那块差 ${f1(on)}、移出后 ${f1(off)}；草稿、撤销步数、存盘都没动，点了才改（撤销 +1）`;
  });
  await step('字体试看两段：选两段字，停在一款上 → 上下两段字都换了，草稿没动；移出回原样', async () => {
    await select('ft1'); await select('ft2', { shiftKey: true });
    const base = await previewAt(1 * S);
    const s0 = await state();
    await openPicker();
    ok(await hover(), '停上去那一行没亮（悬停没到）');
    const [up, down] = await waitPreview(base, [UP, DOWN], (x) => x[0] > 4 && x[1] > 4, '两段没都换');
    const s1 = await state();
    ok(s1.ft1 === s0.ft1 && s1.ft2 === s0.ft2 && s1.steps === s0.steps, '试看两段改到了草稿或撤销');
    await leave();
    const back = await waitPreview(base, [UP, DOWN], (x) => x[0] < 1 && x[1] < 1, '移出列表两段没回原样');
    await run(`document.querySelector('.ed-font-search').dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))`);
    return `上面差 ${f1(up)}、下面差 ${f1(down)}；移出后 ${back.map(f1).join(' / ')}`;
  });
}

async function mosaicExports() {
  const exportTimed = async (name) => {
    const out = join(OUT, `${name}.mp4`);
    const t0 = Date.now();
    await run(`await inv('export_start', { id: ID, options: { output: ${JSON.stringify(out)} } })`, 30);
    const job = await until(`const j = (await inv('export_jobs')).find((x) => x.output === ${JSON.stringify(out)}); return j && j.state !== 'running' && j`, 600000, `导出 ${name}`);
    ok(job.state === 'done', `导出没成：${job.error ?? job.state}`);
    ok(existsSync(out) && statSync(out).size > 10000, '成片文件没有或太小');
    return (Date.now() - t0) / 1000;
  };
  const scan = async (clips) => {
    const r = await run(`return await inv('feature_run', { id: ID, name: 'yunxin.pic-mask', input: { kind: 'faces', clips: ${JSON.stringify(clips)} } })`, 600);
    await until(`const c = await Promise.all(${JSON.stringify(clips)}.map((id) => clip(id))); return c.every((x) => x.face_mask)`, 10000, '打码记进草稿');
    return r;
  };
  const person = (id, start, from) => ({ id, name: id, start, src_in: from * S, src_out: (from + 3) * S, source: { type: 'video', path: PERSON } });
  await step('打码左右分屏：两段真人口播左右分屏、只给左边那段打码、带字幕 → 能导出（不误拦、逐帧复查过），用时记下来（分屏复查提速）', async () => {
    await draft('打码分屏', [['video', 'tv', '主'], ['video', 'tp', '右边']], [['tv', person('ml', 0, 10)], ['tp', person('mr', 0, 20)]]);
    await run(`return await inv('feature_run', { id: ID, name: 'yunxin.pic-split', input: { kind: 'lr', clips: ['ml', 'mr'] } })`, 120);
    await scan(['ml']);
    await run(`await inv('edit_apply', { id: ID, ops: [{ op: 'add_track', kind: 'caption', id: 'mc' }, { op: 'add_cue', track: 'mc', cue: { start: 0, end: 1500000, text: '分屏打码' } }, { op: 'add_cue', track: 'mc', cue: { start: 1500000, end: 3000000, text: '带着字幕' } }] })`);
    const plain = await (async () => { const a = await clip('ml'); return a; })();
    ok(plain.face_mask && !(await clip('mr')).face_mask, '只该左边那段打码');
    const secs = await exportTimed('打码分屏');
    await run(`return await inv('feature_run', { id: ID, name: 'yunxin.pic-mask', input: { kind: 'off', clips: ['ml'] } })`, 120);
    await until(`return !(await clip('ml')).face_mask`, 10000, '去掉打码');
    const base = await exportTimed('不打码分屏');
    ok(secs <= Math.max(20, base * 6), `3 秒的分屏打码片导了 ${secs.toFixed(1)} 秒，同一片不打码只要 ${base.toFixed(1)} 秒（engine 实测分屏 10 秒带复查 9 秒多）`);
    return `3 秒左右分屏（左边打码、带字幕）导出 ${secs.toFixed(1)} 秒；同一片不打码 ${base.toFixed(1)} 秒`;
  });
  await step('打码叠化：本人没打码的一段叠化到打了码的一段 → 能导出（叠化里露出的那段不算打码漏脸，不误拦）', async () => {
    await draft('打码叠化', [['video', 'tv', '主']], [['tv', person('da', 0, 10)], ['tv', person('db', 3 * S, 20)]]);
    await scan(['db']);
    await run(`await inv('edit_apply', { id: ID, ops: [{ op: 'add_transition', clip: 'db', duration: 800000, kind: 'dissolve' }] })`);
    await until(`const p = await proj(); return JSON.stringify(p).includes('dissolve')`, 5000, '叠化放上了');
    const secs = await exportTimed('打码叠化');
    return `本人叠化到打码片段：导出 ${secs.toFixed(1)} 秒，没被拦`;
  });
}

async function memory() {
  const picked = `[...P().querySelectorAll('[role=tab]')].find((x) => x.getAttribute('aria-selected') === 'true')?.textContent.trim()`;
  const points = (id) => run(`return (await clip(${JSON.stringify(id)})).speed?.curve?.length ?? 0`);
  await draft('曲线和页签', [['video', 'tw', '主']], [['tw', { id: 'w1', start: 0, src_in: 0, src_out: 4 * S, source: { type: 'video', path: MOTION } }]]);
  await step('曲线删点：曲线变速的片段中间切开，前半段删掉切口前面那个中间手柄，两边手柄之间的细点一起去掉', async () => {
    await run(`await inv('edit_apply', { id: ID, ops: [{ op: 'set_speed', clip: 'w1', speed: { curve: [[0, 1], [0.2, 1], [0.9, 6], [1, 6]] } }] })`);
    await sleep(600);
    const half = await run(`return Math.round(clipEl('w1').getBoundingClientRect().width / zoom() * 5e5)`);
    await run(`await inv('edit_apply', { id: ID, ops: [{ op: 'split', clip: 'w1', at: ${half} }] })`);
    await sleep(600);
    await select('w1');
    await run(`tab('变速')`); await run(`tab('曲线变速')`);
    const n1 = await points('w1');
    const handles = await until(`const n = P().querySelectorAll('[data-testid=speed-curve] circle').length; return n >= 3 && n`, 5000, '前半段的曲线手柄');
    await run(`const c = P().querySelectorAll('[data-testid=speed-curve] circle')[${handles - 2}], r = c.getBoundingClientRect(); ptr(c, 'pointerdown', r.left + r.width / 2, r.top + r.height / 2); ptr(c, 'pointerup', r.left + r.width / 2, r.top + r.height / 2)`);
    await sleep(200);
    await run(`const b = P().querySelectorAll('[data-testid=curve-tools] button')[1]; ok(b && !b.disabled, '删点按钮点不了'); b.click()`);
    await until(`return (await clip('w1')).speed?.curve?.length < ${n1}`, 5000, '删掉手柄后点数变少');
    const n2 = await points('w1');
    ok(n1 - n2 > 1, `只少了 ${n1 - n2} 个点（${n1} → ${n2}，手柄 ${handles} 个）`);
    return `曲线点 ${n1} → ${n2}（手柄 ${handles} 个）`;
  });
  await step('页签记忆：视频停在「变速」页，取消选中再选回来还在', async () => {
    await select('w1');
    await run(`tab('变速')`);
    await run(`window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape', bubbles: true }))`);
    await until(`return !P() && !$('.ed-row [data-clip-id][data-selected]')`, 5000, '取消选中后属性栏收起');
    await select('w1');
    const now = await run(`return ${picked}`);
    ok(now === '变速', '再选回来停在：' + now);
  });
  await step('换字幕不跳页：停在字幕的样式页，选另一条字幕页签不变', async () => {
    await run(`await inv('edit_apply', { id: ID, ops: [{ op: 'add_track', kind: 'caption', id: 'tq', name: '' }, { op: 'add_cue', track: 'tq', cue: { start: 0, end: 700000, text: '第一条' } }, { op: 'add_cue', track: 'tq', cue: { start: 800000, end: 1500000, text: '第二条' } }] })`);
    const ids = await until(`const c = (await proj()).tracks.find((t) => t.id === 'tq').clips.map((x) => x.id); return c.length === 2 && c.every((x) => clipEl(x)) && c`, 5000, '两条字幕上了时间线');
    await select(ids[0]);
    await run(`tab('整体样式')`);
    await select(ids[1]);
    await sleep(400);
    const now = await run(`return ${picked}`);
    ok(now === '整体样式', '换了字幕停在：' + now);
  });
  await step('页签记忆：选着文字时双击画面上的模板，右边属性栏到「改字」页、光标在第一句', async () => {
    await draft('双击模板', [['video', 'dv', '画面'], ['text', 'dw', '文字'], ['text', 'dt', '模板']], [
      ['dv', { id: 'pic', name: '绿幕', start: 0, src_in: 0, src_out: 4 * S, source: { type: 'image', path: GREEN } }],
      ['dw', { id: 'word', name: '标题', start: 4 * S, src_in: 0, src_out: 4 * S, source: { type: 'text', text: '星河租车' } }],
      ['dt', { id: 'tpl', start: 0, src_in: 0, src_out: 4 * S, source: { type: 'template', template: 'text:rail', duration: 4 * S, params: { secs: 4 } } }],
    ]);
    await select('pic');
    await run(`tab('调节')`);
    await select('word');
    const got = await run(`
      const stage = $('[data-testid=stage]'), box = stage.getBoundingClientRect(), x = box.left + box.width / 2, y = box.top + box.height / 2;
      const mouse = (type, detail) => stage.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, clientX: x, clientY: y, detail }));
      const beat = () => new Promise((r) => setTimeout(r, 50));
      const frame = window.requestAnimationFrame, due = [];
      window.requestAnimationFrame = (f) => due.push(f);
      document.addEventListener('dblclick', (e) => e.stopPropagation(), { once: true });
      for (const n of [1, 2]) { ptr(stage, 'pointerdown', x, y, { detail: n }); ptr(stage, 'pointerup', x, y, { detail: n }); mouse('click', n); }
      mouse('dblclick', 2);
      await beat();
      window.dispatchEvent(new MouseEvent('dblclick'));
      await beat();
      window.requestAnimationFrame = frame;
      due.forEach((f) => f(performance.now()));
      const side = $('.ed-workspace-props [data-testid=props]');
      return { clip: $$('.ed-row [data-clip-id][data-selected]').map((e) => e.dataset.clipId).join(), tab: side?.querySelector('[role=tab][aria-selected=true]')?.textContent.trim(), first: !!side && document.activeElement === side.querySelector('[data-testid=tpl-words] [data-first]') };
    `);
    ok(got.clip === 'tpl', '双击没选中模板，选中的是：' + got.clip);
    ok(got.tab === '改字', '双击模板后右边属性栏停在：' + got.tab);
    ok(got.first, '「改字」页第一句没拿到光标');
  });
}
