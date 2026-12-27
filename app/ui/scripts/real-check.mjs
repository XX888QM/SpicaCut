#!/usr/bin/env node
import { spawn, spawnSync } from 'node:child_process';
import http from 'node:http';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { writeTextPptx } from './text-pptx.mjs';
import { copyOldDraft } from './legacy-fixture.mjs';
import { stopTestApp } from './page-hook.mjs';

if (process.argv[2] && process.argv[2] !== 'self') throw new Error('仅支持自用版验收');
const UI = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const ROOT = path.resolve(UI, '../..');
const ONLY = process.env.ONLY ? process.env.ONLY.split('|').map((w) => w.trim()).filter(Boolean) : null;
if (ONLY && process.env.EVAL) { console.error('ONLY 和 EVAL 不能同时使用'); process.exit(2); }
const BIN = process.env.BIN || path.join(ROOT, 'target/UI/debug', 'yunxin-jianji-rs');
const MUSIC = process.env.YX_E2E_MUSIC || path.join(UI, 'src/api/mock-media/music1.mp3');
const SAMPLE = process.env.SAMPLE || process.env.YX_E2E_SAMPLE || path.join(ROOT, 'tests-e2e/work-all/out.mp4');
const WORK = fs.mkdtempSync(path.join(os.tmpdir(), 'yx-b4-'));
const HOME = path.join(WORK, 'home');
const linkSpeechPacks = () => {
  const cache = path.join(process.env.YX_E2E_MODELS || path.join(ROOT, 'tests-e2e/.models-cache'), 'packs');
  const packs = path.join(HOME, 'data/models/packs');
  fs.mkdirSync(packs, { recursive: true });
  const asr = fs.existsSync(cache) ? fs.readdirSync(cache).filter(n => n.startsWith('asr-')) : [];
  ok(asr.length >= 3, '项目的模型缓存里没有语音识别包（tests-e2e/.models-cache/packs/asr-*）：' + asr);
  for (const name of asr) if (!fs.existsSync(path.join(packs, name))) fs.symlinkSync(path.join(cache, name), path.join(packs, name));
  return asr;
};
const OLD = path.join(HOME, 'Movies/云鑫剪辑/Projects/旧口播');

for (const f of [BIN, SAMPLE]) if (!fs.existsSync(f)) { console.error(`没有 ${f}`); process.exit(2); }
fs.mkdirSync(path.dirname(OLD), { recursive: true });
copyOldDraft(process.env.YX_E2E_DRAFT || path.join(ROOT, 'crates/migrate/tests/fixtures/make/talk'), OLD);
const FOLDER = path.join(WORK, '素材夹');
fs.mkdirSync(path.join(FOLDER, '里面'), { recursive: true });
fs.copyFileSync(SAMPLE, path.join(FOLDER, 'a.mp4'));
fs.copyFileSync(SAMPLE, path.join(FOLDER, '里面/b.mp4'));
fs.writeFileSync(path.join(FOLDER, '说明.txt'), 'x');
const SAMPLE_COPY = path.join(WORK, '样片.mp4');
const PICK = path.join(WORK, '选文件框.txt');
fs.copyFileSync(SAMPLE, SAMPLE_COPY);

const PRELUDE = `
const T = () => document.body.innerText;
const B = (t) => [...document.querySelectorAll('button,[role=menuitem]')].find((b) => (b.innerText || '').trim() === t || b.getAttribute('aria-label') === t);
const type = (el, v) => { Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, v); el.dispatchEvent(new Event('input', { bubbles: true })); };
const dlg = () => document.querySelector('[role=dialog]');
const esc = () => dlg()?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
`;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const queue = new Map(), results = new Map();
let waiting = null, helloSeen = false, seq = 0;
const hook = http.createServer((req, res) => {
  res.setHeader('access-control-allow-origin', '*');
  res.setHeader('cache-control', 'no-store');
  if (req.url === '/hello') { helloSeen = true; res.end('ok'); }
  else if (req.url === '/next') {
    const next = queue.keys().next();
    if (!next.done) { res.end(queue.get(next.value)); queue.delete(next.value); return; }
    const timeout = setTimeout(() => res.end(''), 20000);
    res.once('close', () => { clearTimeout(timeout); if (waiting === res) waiting = null; });
    if (waiting) waiting.end('');
    waiting = res;
  } else if (req.url === '/result') {
    let body = '';
    req.on('data', data => { body += data; });
    req.on('end', () => {
      let reply;
      try { reply = JSON.parse(body); }
      catch { res.writeHead(400).end(); return; }
      res.end('ok');
      results.get(reply?.testId)?.(reply);
    });
  } else res.end('');
});
const run = (code, secs = 60) => new Promise((resolve, reject) => {
  const testId = ++seq;
  const timer = setTimeout(() => {
    const sent = !queue.delete(testId);
    results.delete(testId);
    reject(new Error('页面 ' + secs + ' 秒没回，操作 ' + testId + (sent ? ' 已送出' : ' 未领取')));
  }, secs * 1000);
  results.set(testId, r => {
    results.delete(testId);
    clearTimeout(timer);
    r.err ? reject(new Error(r.err)) : resolve(r.ok);
  });
  if (process.env.TRACE) console.log('  » 操作 ' + testId);
  const text = JSON.stringify({ testId, code: PRELUDE + code });
  if (waiting && !waiting.destroyed && !waiting.writableEnded) {
    const res = waiting;
    waiting = null;
    res.end(text);
  } else queue.set(testId, text);
});
await new Promise((r) => hook.listen(0, '127.0.0.1', r));
const HP = hook.address().port;
const BOOT = `(()=>{if(window.__boot)return;window.__boot=1;const P='http://127.0.0.1:${HP}';const T=window.__TAURI__;const inv=T.core.invoke;window.__ev={};for(const n of ['preview:state','project:changed','export:progress','export:finished','ai:event','media:skipped','settings:open','media:proxy','feature:progress']){T.event.listen(n,e=>{const a=(window.__ev[n]=window.__ev[n]||[]);a.push(e.payload);if(a.length>600)a.shift();});}const AF=Object.getPrototypeOf(async function(){}).constructor;(async()=>{try{await fetch(P+'/hello',{mode:'no-cors'});}catch(e){}for(;;){let t='';try{t=await(await fetch(P+'/next')).text();}catch(e){await new Promise(r=>setTimeout(r,500));continue;}if(!t)continue;const{testId,code}=JSON.parse(t);let out;try{const v=await new AF('inv','ev',code)(inv,n=>window.__ev[n]||[]);out={ok:v===undefined?null:v};}catch(e){out={err:(e&&(e.message||JSON.stringify(e)))||String(e)};}try{await fetch(P+'/result',{method:'POST',mode:'no-cors',body:JSON.stringify({...out,testId})});}catch(e){}}})();})()`;

let editSequence;
let lastSystem = '';
let lastBody = '';
const fake = http.createServer((req, res) => {
  let b = ''; req.on('data', (c) => (b += c)); req.on('end', () => {
    const j = (code, o) => { res.writeHead(code, { 'content-type': 'application/json' }); res.end(JSON.stringify(o)); };
    if (req.url === '/version.json') return j(200, { version: '9.9.9', url: 'https://example.com/download', notes: '新版加了平台预设' });
    if (req.url === '/v1/chat/completions') {
      const body = JSON.parse(b || '{}'); const ms = body.messages || []; const after = ms.at(-1)?.role === 'tool';
      lastSystem = ms.filter((m) => m.role === 'system').map((m) => String(m.content ?? '')).join('\n');
      lastBody = b;
      if (req.headers.authorization !== 'Bearer sk-test-not-real') return j(401, { error: { message: 'Authentication Fails, Your api key is invalid' } });
      if (body.model !== 'fake') return j(400, { error: { message: 'Invalid model' } });
      if (b.includes('只找明显的错别字')) return j(200, { id: 'x', object: 'chat.completion', model: 'fake', choices: [{ index: 0, message: { role: 'assistant', content: '{"errors":[]}' }, finish_reason: 'stop' }], usage: { prompt_tokens: 10, completion_tokens: 5, total_tokens: 15 } });
      if (String(ms.filter((m) => m.role === 'user').at(-1)?.content ?? '').includes('想一想')) return j(200, { id: 'x', object: 'chat.completion', model: 'fake', choices: [{ index: 0, message: { role: 'assistant', content: '想好了：先剪开头。', reasoning_content: '片子 10 秒，开头 2 秒是黑的，先剪掉。' }, finish_reason: 'stop' }], usage: { prompt_tokens: 10, completion_tokens: 5, total_tokens: 15 } });
      const wantTemplate = String(ms.filter((m) => m.role === 'user').at(-1)?.content ?? '').includes('模板');
      const call = wantTemplate ? { name: 'jianji_run', arguments: { name: 'yunxin.template-apply', input: { template: 'road' } } } : { name: 'jianji_timeline', arguments: editSequence ?? { ops: [{ op: 'add_marker', at: 1000000, label: '看这里' }], notes: ['打标记'] } };
      const msg = after ? { role: 'assistant', content: editSequence ? '已分好镜头，加上标题、字幕和配乐。' : wantTemplate ? '模板套上了。' : '好了，加了个标记。' } : { role: 'assistant', content: '', tool_calls: [{ id: 'call_' + ms.length, type: 'function', function: { name: call.name, arguments: JSON.stringify(call.arguments) } }] };
      const answer = () => j(200, { id: 'x', object: 'chat.completion', model: 'fake', choices: [{ index: 0, message: msg, finish_reason: after ? 'stop' : 'tool_calls' }], usage: { prompt_tokens: 10, completion_tokens: 5, total_tokens: 15 } });
      if (!after && String(ms.filter((m) => m.role === 'user').at(-1)?.content ?? '').includes('慢慢')) return void setTimeout(() => { if (!res.destroyed && !res.writableEnded) answer(); }, 3000);
      return answer();
    }
    j(404, {});
  });
});
await new Promise((r) => fake.listen(0, '127.0.0.1', r));
const FP = fake.address().port;

const { build, preview } = await import('vite');
const config = { root: UI, mode: 'development', logLevel: 'error', build: { outDir: path.join(WORK, 'dist') } };
await build(config);
const vite = await preview({ ...config, preview: { host: '127.0.0.1', port: Number(process.env.PORT || 0), strictPort: true } });
const PORT = vite.httpServer.address().port;
const startApp = () => spawn(BIN, [], { env: { ...process.env, HOME, YUNXIN_DATA_DIR: path.join(HOME, 'data'), YUNXIN_DEV_PORT: String(PORT), YUNXIN_START_PAGE: '#/home', YUNXIN_DEBUG_JS: BOOT, YUNXIN_QUIET_START: 'hidden', YUNXIN_HISTORY_EVERY_MS: '1500', YUNXIN_FAKE_PICK: PICK, YUNXIN_FAKE_PLAY: path.join(WORK, '播放记录.txt'), YUNXIN_UPDATE_URL: `http://127.0.0.1:${FP}/version.json` }, stdio: 'ignore' });
let app = startApp();
const cleanup = () => { try { app.kill(); } catch {} try { vite.httpServer.close(); } catch {} hook.close(); fake.close(); if (!process.env.KEEP_WORK) try { fs.rmSync(WORK, { recursive: true, force: true }); } catch {} };
const restartApp = async () => {
  helloSeen = false;
  await stopTestApp(app);
  waiting?.end(); waiting = null; queue.clear(); results.clear();
  app = startApp();
  const stop = Date.now() + 90000;
  while (!helloSeen) { if (Date.now() > stop) throw new Error('重开软件 90 秒页面没连上'); await new Promise((r) => setTimeout(r, 300)); }
  await new Promise((r) => setTimeout(r, 1500));
  while (!(await run(`return !!document.querySelector('nav[aria-label=主导航], nav[aria-label="Main navigation"]')`, 30))) { if (Date.now() > stop) throw new Error('重开软件后首页没出来'); await new Promise((r) => setTimeout(r, 500)); }
};
process.on('exit', cleanup); process.on('SIGINT', () => process.exit(130)); process.on('SIGTERM', () => process.exit(143));

let pass = 0, fail = 0;
const check = async (name, fn) => {
  if (ONLY && !ONLY.some((w) => name.includes(w))) return;
  const t0 = Date.now(), secs = () => `（${((Date.now() - t0) / 1000).toFixed(1)} 秒）`;
  try { const note = await fn(); pass++; console.log(`通过  ${name}${note ? '  → ' + note : ''}${secs()}`); }
  catch (e) { fail++; console.log(`没过  ${name}${secs()}\n        ${String(e.message).split('\n')[0]}`); }
};
const ok = (c, m) => { if (!c) throw new Error(m); };
const exists = (p, m = 1) => { ok(fs.existsSync(p) && fs.statSync(p).size >= m, `文件没有或太小：${p}`); };

const end = Date.now() + 90000;
while (!helloSeen) { if (Date.now() > end) { console.error('软件开了 90 秒页面里的脚本没连上（vite 起来了吗？软件是不是旧的？）'); process.exit(2); } await new Promise((r) => setTimeout(r, 300)); }
await sleep(1500);

if (process.env.EVAL) {
  for (const part of fs.readFileSync(process.env.EVAL, 'utf8').split('\n---\n')) { const nap = /^SLEEP (\d+)$/.exec(part.trim()); if (nap) { await sleep(Number(nap[1])); console.log('睡了 ' + nap[1]); continue; } try { console.log(JSON.stringify(await run(part.replaceAll('__FP__', String(FP)), 30))); } catch (e) { console.log('错：' + e.message); } }
  cleanup(); process.exit(0);
}
const nav = async (hash) => { await run(`location.hash = ${JSON.stringify(hash)}`, 20); await sleep(1200); };
const until = async (code, ms = 20000) => { const stop = Date.now() + ms; for (;;) { const v = await run(code, 20); if (v) return v; if (Date.now() > stop) throw new Error('等不到：' + code.trim().slice(0, 90)); await sleep(300); } };
const soon = async (code, ms) => { try { return await until(code, ms); } catch { return null; } };
const soonNode = async (fn, ms) => { const stop = Date.now() + ms; for (;;) { const v = await fn(); if (v || Date.now() >= stop) return v; await sleep(150); } };
const click = async (label) => { const r = await run(`const b = B(${JSON.stringify(label)}); if (!b) return false; b.click(); return true`, 20); ok(r, `找不到按钮「${label}」`); await sleep(400); };
const ready = async () => { await until(`return !!document.querySelector('[role=tablist]')`, 40000); await sleep(600); };
const home = async () => { await nav('#/templates'); await nav('#/home'); await sleep(800); };
const dropOn = (paths, sel) => run(`const el = ${sel}; if (!el) return false; const r = el.getBoundingClientRect(), k = devicePixelRatio || 1; await window.__TAURI__.event.emit('tauri://drag-drop', { paths: ${JSON.stringify(paths)}, position: { x: (r.left + r.width / 2) * k, y: (r.top + r.height / 2) * k } }); return true`);

const select = (attr, value) => `document.querySelector(${JSON.stringify(`[${attr}="${value}"]`)})`;
const byTest = (id) => select('data-testid', id);
const clickNode = (expr) => until(`const el = ${expr}; if (!el || el.matches(':disabled')) return false; el.click(); return true`);
const tapClip = (id) => until(`
const el = document.querySelector('.ed-row [data-clip-id=${JSON.stringify(id)}]');
if (!el) return false;
const ptr = (el, type, x, y) => el.dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: type === 'pointerup' ? 0 : 1, pointerId: 1, isPrimary: true, pointerType: 'mouse' }));
const r = el.getBoundingClientRect(), x = r.left + Math.min(20, r.width / 2), y = r.top + r.height / 2;
ptr(el, 'pointerdown', x, y); ptr(el, 'pointerup', x, y);
el.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, clientX: x, clientY: y }));
return true`);
const setField = (expr, value) => run(`const el = ${expr};
  const proto = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
  Object.getOwnPropertyDescriptor(proto, 'value').set.call(el, ${JSON.stringify(value)});
  el.dispatchEvent(new Event('input', { bubbles: true }))`);
const snap = (id) => run(`return await inv('project_snapshot', { id: '${id}' })`);
const sameDraft = async (id, before, label) => {
  const after = await snap(id);
  ok(before.revision === after.revision && JSON.stringify(before.project) === JSON.stringify(after.project), label);
};
const clipItems = (p) => p.tracks.flatMap(t => t.clips);

const fakeAi = () => run(`await inv('settings_set', { patch: { ai: { provider: 'custom', baseUrl: 'http://127.0.0.1:${FP}/v1', model: 'fake', keys: { custom: 'sk-test-not-real' } } } })`);
const info = await run(`return await inv('app_info')`);
console.log(`版本 ${info.version}，edition=${info.edition}，数据 ${info.dataDir}`);
if (process.env.YX_ACCEPT_VERSION) ok(info.version === process.env.YX_ACCEPT_VERSION, `实际程序版本 ${info.version}，应为 ${process.env.YX_ACCEPT_VERSION}`);
ok(info.edition === 'self', '要自用版的程序');

const FF = (n) => path.join(process.env.YX_ACCEPT_TARGET ? path.join(process.env.YX_ACCEPT_TARGET, 'debug') : path.dirname(BIN), n);
const probe = (file) => { const r = spawnSync(FF('ffprobe'), ['-v', 'error', '-select_streams', 'v:0', '-show_entries', 'stream=width,height,r_frame_rate', '-of', 'json', file], { encoding: 'utf8' }); const v = JSON.parse(r.stdout || '{}').streams?.[0]; ok(v, 'ffprobe 读不了 ' + file); const [a, b] = v.r_frame_rate.split('/').map(Number); return { w: v.width, h: v.height, fps: a / (b || 1), rate: v.r_frame_rate }; };
const ymax = (file, at) => { const r = spawnSync(FF('ffmpeg'), ['-v', 'error', '-ss', String(at), '-i', file, '-frames:v', '1', '-vf', 'signalstats,metadata=print:file=-', '-f', 'null', '-'], { encoding: 'utf8' }); const m = /YMAX=(\d+)/.exec(r.stdout || ''); ok(m, 'ffmpeg 读不出亮度 ' + file); return Number(m[1]); };
const doExport = async (id, options, secs = 180) => {
  const job = await run(`return await inv('export_start', { id: ${JSON.stringify(id)}, options: ${JSON.stringify(options)} })`, 30);
  const done = await until(`const j = (await inv('export_jobs')).find((x) => x.job === ${JSON.stringify(job.job)}); return j && j.state !== 'running' && j`, secs * 1000);
  ok(done.state === 'done', `导出没成：${done.state} ${done.error ?? ''}`);
  return done;
};
const newDraft = async (name, withSample = true) => {
  const id = await run(`return (await inv('project_create', { name: ${JSON.stringify(name)} })).id`);
  if (withSample) { await run(`await inv('media_import', { id: ${JSON.stringify(id)}, paths: [${JSON.stringify(SAMPLE_COPY)}] })`, 60); }
  return id;
};
const openEdit = async (id, q = 'tab=media&chat=0') => { await nav('#/home'); await nav(`#/edit/${id}?${q}`); await ready(); };
const project = (id) => run(`return (await inv('project_open', { id: ${JSON.stringify(id)} })).project`, 30);
const bitrate = (file) => { const r = spawnSync(FF('ffprobe'), ['-v', 'error', '-select_streams', 'v:0', '-show_entries', 'stream=bit_rate,codec_name:format=bit_rate', '-of', 'json', file], { encoding: 'utf8' }); const j = JSON.parse(r.stdout || '{}'); const s = j.streams?.[0] ?? {}; const b = Number(s.bit_rate) || Number(j.format?.bit_rate); ok(b > 0, 'ffprobe 读不出码率 ' + file); return { bps: b, codec: s.codec_name }; };
const gray = (png) => { const r = spawnSync(FF('ffprobe'), ['-v', 'error', '-show_entries', 'stream=width,height', '-of', 'csv=p=0', png], { encoding: 'utf8' }); const [w, h] = (r.stdout || '').trim().split(',').map(Number); const d = spawnSync(FF('ffmpeg'), ['-v', 'error', '-i', png, '-f', 'rawvideo', '-pix_fmt', 'gray', '-'], { maxBuffer: 1 << 28 }); ok(w > 0 && d.stdout?.length === w * h, '解不开 ' + png); return { w, h, px: d.stdout }; };
const meanOf = (g) => g.px.reduce((a, v) => a + v, 0) / g.px.length;
const sharpOf = (g) => { let s = 0, n = 0; for (let y = 0; y < g.h; y += 2) for (let x = 0; x + 1 < g.w; x++) { s += Math.abs(g.px[y * g.w + x] - g.px[y * g.w + x + 1]); n++; } return s / n; };
let grabs = 0;
const grabFrame = async (id, o = {}) => { const f = path.join(WORK, `预览-${++grabs}.png`); await run(`return await inv('debug_preview_frame', { id: ${JSON.stringify(id)}, path: ${JSON.stringify(f)}, ${o.at !== undefined ? `at: ${o.at}, ` : ''}scrub: ${!!o.scrub}, long: ${o.long ?? 320} })`, 60); exists(f, 100); return gray(f); };
const attach = (id) => run(`const r = document.querySelector('[data-testid=stage]')?.getBoundingClientRect(); await inv('preview_attach', { id: ${JSON.stringify(id)}, rect: r ? { x: r.x, y: r.y, w: r.width, h: r.height } : { x: 0, y: 0, w: 270, h: 480 } })`, 30);
const bands = (file, at) => [0, 1, 2].map((i) => { const r = spawnSync(FF('ffmpeg'), ['-v', 'error', '-ss', String(at), '-i', file, '-frames:v', '1', '-vf', `crop=iw:ih/3:0:${i}*ih/3,signalstats,metadata=print:file=-`, '-f', 'null', '-'], { encoding: 'utf8' }); const m = /YAVG=([\d.]+)/.exec(r.stdout || ''); ok(m, 'ffmpeg 读不出亮度'); return Number(m[1]); });
const SHOTS = process.env.SHOTS_DIR || path.join(WORK, 'shots');
const pathOf = (t) => (t.match(/\n(\/[^\n]+)\n/) || [])[1];


const pickSeg = async (groups, label, expectedTheme = '') => {
  const r = await run(`const g = [...document.querySelectorAll('[role=radiogroup]')].find((x) => ${JSON.stringify(groups)}.includes(x.getAttribute('aria-label')));
    const b = g && [...g.querySelectorAll('[role=radio]')].find((x) => x.innerText.trim() === ${JSON.stringify(label)});
    if (!b) return false;
    b.click();
    const theme = ${JSON.stringify(expectedTheme)};
    if (theme) {
      const item = document.querySelector('button.yx-launch-item');
      if (document.documentElement.dataset.theme !== theme || !item || getComputedStyle(item).color !== getComputedStyle(document.body).color)
        throw Error('切换主题的第一帧中，首页工具文字和背景没有同步换色');
    }
    return true`, 20);
  ok(r, `设置里找不到「${groups.join('/')}」的「${label}」`); await sleep(500);
};
const rootState = () => run(`const s = getComputedStyle(document.body); return { theme: document.documentElement.dataset.theme, lang: document.documentElement.lang, bg: getComputedStyle(document.querySelector('[role=dialog]') || document.body).backgroundColor, panelVar: getComputedStyle(document.documentElement).getPropertyValue('--bg-panel').trim(), dark: matchMedia('(prefers-color-scheme: dark)').matches }`);
const leftCjk = (selector, keep) => run(`const el = ${selector}; if (!el) return null; let t = el.innerText.replace(/(^|\\s)[~/][^\\s]*/g, ' '); for (const k of ${JSON.stringify(keep)}) t = t.split(k).join(''); return [...new Set(t.match(/[\\u3400-\\u9fff\\u3000-\\u303f\\uff00-\\uffef]+/g) || [])]`);
const I3_THEME = ['外观', 'Appearance'], I3_LANG = ['语言', 'Language'];
const overflowIn = (root) => run(`const r = ${root}; if (!r) return null; return [...r.querySelectorAll('button, [role=tab], [role=radio], label, a, h3, h4')].filter((e) => e.clientWidth > 0 && e.scrollWidth > e.clientWidth + 1).map((e) => (e.innerText || e.getAttribute('aria-label') || '').trim().replace(/\\s+/g, ' ').slice(0, 30))`);

const dlgBtn = (label) => run(`const b = [...(dlg()?.querySelectorAll('button') ?? [])].find((x) => x.innerText.trim() === ${JSON.stringify(label)}); if (!b) return false; b.click(); return true`);
const recycleCheck = (tag) => check(`回收站（M7，${tag}）：彻底删除先问（写着草稿名、多大、找不回来、不能撤销），只删草稿自己的文件夹、外面的素材还在；别的草稿用着它文件夹里的素材就留着并点名；清空回收站；存储页能关「放满 30 天自动清空」；放满 30 天的重开软件就没了`, async () => {
  const mk = async (name) => run(`return await inv('project_create', { name: ${JSON.stringify(name)} })`);
  const A = await mk(`M7回收A${tag}`), B = await mk(`M7回收B${tag}`), C = await mk(`M7回收C${tag}`), D = await mk(`M7回收D${tag}`);
  const own = path.join(A.dir, 'assets/镜头.mp4'); fs.mkdirSync(path.dirname(own), { recursive: true }); fs.copyFileSync(SAMPLE, own);
  await run(`await inv('media_import', { id: ${JSON.stringify(A.id)}, paths: [${JSON.stringify(SAMPLE_COPY)}, ${JSON.stringify(own)}] })`, 60);
  await run(`await inv('media_import', { id: ${JSON.stringify(B.id)}, paths: [${JSON.stringify(own)}] })`, 60);
  for (const d of [A, C, D]) await run(`await inv('project_delete', { id: ${JSON.stringify(d.id)} })`);
  const trashDir = (d) => path.join(path.dirname(path.dirname(d.dir)), '最近删除', d.id);
  ok(fs.existsSync(trashDir(C)), '删了 C 没进最近删除：' + trashDir(C));
  await nav('#/templates'); await nav('#/trash'); await sleep(800);
  const row = await until(`const li = document.querySelector('li[data-trashed="M7回收C${tag}"]'); return li && li.innerText`, 10000);
  ok(/占 \d+ (KB|MB|GB)/.test(row), '回收站这一行没写多大：' + row);
  ok(await run(`return !!B('清空回收站')`), '没有「清空回收站」');
  await click(`彻底删除「M7回收C${tag}」`);
  const ask = await run(`return dlg()?.innerText || ''`);
  ok(ask.includes(`M7回收C${tag}`) && /占 \d+ (KB|MB|GB)/.test(ask) && /找不回来/.test(ask) && /不能撤销/.test(ask), '彻底删除没问清楚：' + ask);
  ok(await dlgBtn('彻底删除'), '框里没有「彻底删除」'); await sleep(1000);
  ok(!fs.existsSync(trashDir(C)), 'C 的文件夹还在');
  await click(`彻底删除「M7回收A${tag}」`); ok(await dlgBtn('彻底删除'), '框里没有「彻底删除」');
  const kept = await until(`const m = T().match(/「M7回收A${tag}」没删[^\\n]*/); return m && m[0]`, 8000);
  ok(kept.includes(`M7回收B${tag}`), '没点名谁在用：' + kept);
  ok(fs.existsSync(path.join(trashDir(A), 'assets/镜头.mp4')), 'B 用着的素材被删了');
  await run(`await inv('project_delete', { id: ${JSON.stringify(B.id)} })`);
  await nav('#/templates'); await nav('#/trash'); await sleep(800);
  try { await until(`return !!B('清空回收站')`, 15000); } catch { throw new Error('回收站页没出「清空回收站」：' + (await run(`return location.hash + ' | ' + T().replace(/\n+/g, ' | ').slice(0, 300)`))); }
  await click('清空回收站');
  const askAll = await run(`return dlg()?.innerText || ''`);
  ok(/清空回收站/.test(askAll) && /找不回来/.test(askAll) && /不能撤销/.test(askAll), '清空没问清楚：' + askAll);
  ok(await dlgBtn('清空回收站'), '框里没有「清空回收站」'); await sleep(1500);
  const left = await run(`return (await inv('project_trash_list')).map((x) => x.name)`);
  ok(!left.some((n) => n.startsWith('M7回收')), '清空后还剩：' + left);
  ok(![A, B, D].some((d) => fs.existsSync(trashDir(d))), '清空后文件夹还在');
  exists(SAMPLE_COPY, 1000);
  await nav('#/home?settings=storage'); await sleep(800);
  const sw = `document.querySelector('[data-testid=auto-bin] [role=switch]')`;
  ok(await run(`return ${sw}?.getAttribute('aria-checked') === 'false'`), '未确认就默认开启了自动清理');
  await run(`${sw}.click()`); await sleep(600);
  ok((await run(`return (await inv('settings_get')).storage.autoEmptyBin`)) === true, '开了没存进设置');
  await run(`${sw}.click()`); await sleep(600);
  ok((await run(`return (await inv('settings_get')).storage.autoEmptyBin`)) === false, '关了没存进设置');
  await run(`${sw}.click()`); await sleep(600);
  ok((await run(`return (await inv('settings_get')).storage.autoEmptyBin`)) === true, '开回来没存进设置');
  await run(`esc()`);
  const E = await mk(`M7回收E${tag}`), F = await mk(`M7回收F${tag}`);
  for (const d of [E, F]) await run(`await inv('project_delete', { id: ${JSON.stringify(d.id)} })`);
  fs.writeFileSync(path.join(trashDir(E), '.deleted_at'), String(Date.now() - 31 * 86400000));
  fs.writeFileSync(path.join(trashDir(F), '.deleted_at'), String(Date.now() - 29 * 86400000));
  await restartApp();
  const after = await until(`const l = (await inv('project_trash_list')).map((x) => x.name); return !l.includes('M7回收E${tag}') && l`, 15000);
  ok(after.includes(`M7回收F${tag}`), '没满 30 天的也删了：' + after);
  ok(!fs.existsSync(trashDir(E)), '满 30 天的文件夹还在');
  await run(`await inv('project_purge', { ids: [${JSON.stringify(F.id)}] })`);
  return `问的：${ask.replace(/\n+/g, ' ').slice(0, 80)}；留着的：${kept.slice(0, 60)}`;
});

{
  await check('窗口顶部拖动：首页和侧栏各页的空白处能拖，内容和按钮不被盖住', async () => {
    for (const page of ['home', 'templates', 'library', 'trash', 'home']) {
      await nav('#/' + page);
      const hits = await run(`
        const bar = document.querySelector('[data-tauri-drag-region]');
        const main = document.querySelector('main');
        const nav = document.querySelector('nav');
        const height = bar.getBoundingClientRect().height;
        const missed = [];
        for (const x of [110, innerWidth / 2, innerWidth - 90]) {
          for (const y of [4, height / 2, height - 2]) {
            const hit = document.elementFromPoint(x, y);
            if (hit !== bar) missed.push([x, y, hit?.tagName]);
          }
        }
        const content = document.elementFromPoint(innerWidth / 2, height + 15);
        return { missed, height, content: main.contains(content), nav: nav.contains(document.elementFromPoint(110, height + 15)) };
      `);
      ok(hits.height === 40 && !hits.missed.length && hits.content && hits.nav, page + ' ' + JSON.stringify(hits));
    }
  });

  await check('搜索草稿和功能：⌘K 查草稿、回车打开、切到字幕、缩放界面并复原、设置横向滚动', async () => {
    const id = await newDraft('快速定位测试', false);
    await home();
    const search = async (word) => {
      await run(`window.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', code: 'KeyK', metaKey: true, bubbles: true }))`);
      await until(`return document.activeElement?.getAttribute('aria-controls') === 'quick-results'`);
      await run(`type(document.activeElement, ${JSON.stringify(word)})`);
      await until(`return document.getElementById('quick-0')?.innerText.includes(${JSON.stringify(word)})`);
      ok(!(await overflowIn('dlg()'))?.length, '搜索结果文字溢出');
      await run(`document.activeElement.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))`);
      await until(`return !document.getElementById('quick-results')`);
    };
    await search('快速定位测试');
    await ready();
    ok(await run(`return location.hash === '#/edit/${id}'`), '没有打开选中的草稿');
    await search('字幕');
    await until(`return document.querySelector('[data-tab=caption]')?.getAttribute('aria-selected') === 'true'`);
    const width = await run('return innerWidth');
    await run(`await window.__TAURI__.event.emit('menu', { action: 'ui_larger' })`);
    await until(`return innerWidth < ${width} && localStorage.getItem('yx.interfaceZoom') === '110'`);
    await run(`await window.__TAURI__.event.emit('menu', { action: 'ui_actual' })`);
    await until(`return Math.abs(innerWidth - ${width}) <= 1 && localStorage.getItem('yx.interfaceZoom') === '100'`);
    await search('设置');
    await pickSeg(['按住哪个键横向滚动'], 'Option');
    ok(await run(`return (await inv('settings_get')).ui.horizontalScroll === 'alt'`), '滚动键未保存');
    await pickSeg(['按住哪个键横向滚动'], 'Shift');
    await run('esc()');
    await home();
  });

  await check('多草稿：键盘切换、恢复播放头、改名、关闭和删除同步', async () => {
    const a = await newDraft('多草稿甲', false), b = await newDraft('多草稿乙', false);
    const tab = (id) => `document.querySelector('[data-draft-tab="${id}"]')`;
    const active = (id) => `${tab(id)}?.getAttribute('aria-current') === 'page'`;
    const at = `Number(document.querySelector('[data-testid=playhead]')?.dataset.t)`;
    await run(`await inv('edit_apply', { id: '${a}', ops: [{ op: 'add_track', kind: 'caption', id: 't_tabs' }, { op: 'add_cue', track: 't_tabs', cue: { start: 0, end: 2000000, text: '定位' } }] })`);
    await openEdit(a);
    await attach(a);
    await until(`return !!document.querySelector('[data-testid=ruler]') && !!document.querySelector('[data-testid=zoom]')`);
    await run(`const ruler = document.querySelector('[data-testid=ruler]'), rect = ruler.getBoundingClientRect();
      const zoom = 2 * Math.pow(300, Number(document.querySelector('[data-testid=zoom]').value));
      const x = rect.left + zoom - document.querySelector('[data-testid=lanes]').scrollLeft;
      for (const event of ['pointerdown', 'pointerup']) ruler.dispatchEvent(new PointerEvent(event, {
        bubbles: true, cancelable: true, composed: true, clientX: x, clientY: rect.top + 5,
        button: 0, buttons: event === 'pointerup' ? 0 : 1, pointerId: 1, isPrimary: true, pointerType: 'mouse'
      }))`);
    await until(`return Math.abs(${at} - 1000000) < 50000`);
    await openEdit(b);
    await until(`return ${active(b)} && !!${tab(a)}`);
    await run(`${tab(b)}.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowLeft', bubbles: true, cancelable: true }))`);
    await until(`return ${active(a)} && Math.abs(${at} - 1000000) < 50000`);
    ok(await run(`return document.querySelectorAll('[data-testid=playhead]').length === 1 && document.activeElement === ${tab(a)}`), '时间线重复或没有跟随键盘焦点');
    await nav('#/home');
    await run(`await inv('project_rename', { id: '${a}', name: '多草稿改名' })`);
    await openEdit(b);
    ok(await run(`return ${tab(a)}?.textContent === '多草稿改名'`), '改名未同步');
    await run(`document.querySelector('[data-close-draft="${b}"]').click()`);
    await until(`return location.hash === '#/edit/${a}' && !${tab(b)} && Math.abs(${at} - 1000000) < 50000`);
    await nav('#/home');
    await run(`await inv('project_delete', { id: '${a}' })`);
    await openEdit(b);
    ok(await run(`return !${tab(a)} && location.hash.startsWith('#/edit/${b}')`), '已删除的草稿仍在或关闭标签误删了草稿');
    await nav('#/home');
  });

  await check('草稿卡片：右键和更多操作一致，取消删除不动草稿', async () => {
    const id = await newDraft('右键检查', false);
    await home();
    const link = `document.querySelector('a[href="#/edit/${id}"]')`;
    await until(`return !!${link}`);
    const items = `[...document.querySelectorAll('[role=menuitem]')].map(b => b.innerText.trim()).join('|')`;
    await click('「右键检查」更多操作');
    const expected = await run(`return ${items}`);
    ok(expected === '重命名|置顶|复制一份|从历史版本恢复|移到…|在访达里显示|打包这个草稿|删除', expected);
    await run(`document.activeElement.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))`);
    await until(`return !document.querySelector('[role=menu]')`);
    const blocked = await run(`const r = ${link}.getBoundingClientRect(), x = r.left + 44, y = r.top + 40;
      return !document.elementFromPoint(x,y).dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, button: 2, clientX: x, clientY: y }))`);
    ok(blocked, '右键仍然交给系统链接菜单');
    await until(`return ${items} === ${JSON.stringify(expected)} && location.hash === '#/home'`);
    ok(await run(`return getComputedStyle(document.querySelector('[role=menu]')).opacity === '1'`), '右键菜单停留在透明状态');
    await click('删除');
    ok(await run(`return dlg()?.innerText.includes('右键检查')`), '确认框不是右键选中的草稿');
    ok(await run(`return getComputedStyle(dlg()).opacity === '1'`), '确认框不可见');
    ok(await dlgBtn('算了'), '取消按钮缺失');
    await until(`return !dlg() && (await inv('project_list', { covers: false })).some(p => p.id === '${id}')`);
  });

  await check('草稿卡片：多选时点封面和名字增减选择，退出多选后单击打开', async () => {
    await newDraft('多选甲', false);
    const id = await newDraft('多选乙', false);
    await home();
    const box = (name) => `document.querySelector('input[aria-label="选择草稿「${name}」"]')`;
    await until(`return !!${box('多选甲')} && !!${box('多选乙')}`);
    const tap = (name, onTitle = false) => run(`const hit = ${box(name)}.closest('li').querySelector('[data-draft-hit]');
      const target = ${onTitle ? `[...hit.querySelectorAll('span[title]')].find(x => x.title === ${JSON.stringify(name)})` : 'hit.firstElementChild'};
      if (!target) throw Error('卡片没有可点击的名字或封面'); target.click()`);
    const count = (n) => until(`return location.hash === '#/home' && !!B('删除选中的 ${n} 个')`, 4000);
    await run(`${box('多选甲')}.click()`);
    await count(1);
    await tap('多选乙');
    await count(2);
    await tap('多选甲', true);
    await count(1);
    ok(await run(`return ${box('多选乙')}.checked && !${box('多选甲')}.checked`), '选中状态错误');
    await tap('多选乙');
    await until(`return !!document.querySelector('a[href="#/edit/${id}"]') && !B('删除选中的 1 个')`);
    await run(`${box('多选甲')}.click()`);
    await click('取消');
    await tap('多选乙');
    await until(`return location.hash === '#/edit/${id}'`);
    await nav('#/home');
  });

  await check('首页草稿：复制一份、删除前问一句、删了进回收站', async () => {
    await run(`await inv('project_create', { name: 'B4测试' })`); await home();
    await click('「B4测试」更多操作');
    ok(await run(`return !!B('复制一份')`), '没有「复制一份」（入口被藏了）');
    await click('复制一份'); await sleep(800);
    const names = (await run(`return (await inv('project_list', { covers: false })).map((x) => x.name)`)).slice();
    ok(names.includes('B4测试 副本'), '副本名不对：' + names);
    await click('「B4测试」更多操作'); await click('删除');
    const ask = await run(`return dlg()?.innerText`); ok(/回收站/.test(ask), '删除没有确认：' + ask);
    await click('删除'); await sleep(800);
    const trash = await run(`return (await inv('project_trash_list')).map((x) => x.name)`); ok(trash.includes('B4测试'), '没进回收站');
  });

  await recycleCheck('自用');

  await check('旧草稿（隔离 HOME 里的副本）：列出、导入、显示没带过来的几项、新草稿真有了；帧率照旧草稿的 29.97（30000/1001）、运动模糊开着的带过来（K4）', async () => {
    await home();
    ok(await run(`return !!B('打开旧版草稿')`), '「打开旧版草稿」被藏了（外壳没 old_drafts_list）');
    await click('打开旧版草稿'); await sleep(800);
    const listed = await run(`return dlg().innerText`); ok(/旧口播/.test(listed), '列表里没有旧口播：' + listed);
    await click('导入「旧口播」');
    const done = await until(`return /导进来了/.test(dlg()?.innerText || '') && dlg().innerText`, 40000);
    ok(/没能原样带过来|所有内容都带过来了/.test(done), '没显示结果：' + done);
    const names = await run(`return (await inv('project_list', { covers: false })).map((x) => x.name)`); ok(names.includes('旧口播'), '新草稿没建：' + names);
    ok(!/没定帧率|没有帧率/.test(done), '报告还说旧草稿没有帧率：' + done);
    const stage = await run(`const p = (await inv('project_list', { covers: false })).find((x) => x.name === '旧口播'); return (await inv('project_open', { id: p.id })).project.stage`);
    const fps = stage.fps;
    ok(fps && fps.num === 30000 && fps.den === 1001, '帧率没照旧草稿：' + JSON.stringify(fps));
    ok(stage.motion_blur && stage.motion_blur.samples === 16 && stage.motion_blur.shutter === 0.5, '运动模糊没带过来：' + JSON.stringify(stage.motion_blur));
    await run(`esc()`);
    return `帧率 ${fps.num}/${fps.den}、运动模糊 ${stage.motion_blur.samples} 个时刻；` + done.replace(/\n+/g, ' | ').slice(0, 200);
  });

  let draft = '';
  await check('素材：文件夹导入（里层的视频要进来，txt 不进）、预览、移除', async () => {
    draft = (await run(`return (await inv('project_create', { name: 'B4素材' })).id`));
    const got = await run(`return (await inv('media_import', { id: ${JSON.stringify(draft)}, paths: [${JSON.stringify(FOLDER)}] })).length`, 60);
    const list = await run(`return (await inv('media_list', { id: ${JSON.stringify(draft)} })).length`);
    ok(got === 2 && list === 2, `文件夹导入应进 2 个视频，实际 ${got}/${list}`);
    await nav(`#/edit/${draft}?tab=media&chat=0`); await ready();
    ok(await run(`return !!B('导入文件夹')`), '没有「导入文件夹」按钮');
    await run(`document.querySelector('button[aria-label^="预览「"]').click()`); await sleep(500);
    const pv = await run(`return dlg()?.getAttribute('aria-label')`); ok(pv, '预览没弹出来'); await run(`esc()`); await sleep(300);
    await run(`document.querySelector('button[aria-label$="从素材栏拿掉"]').click()`); await sleep(800);
    const after = await run(`return (await inv('media_list', { id: ${JSON.stringify(draft)} })).length`);
    ok(after === 1, `移除后应剩 1 个，实际 ${after}`);
    return pv;
  });

  await check('导出框：480P 有；字幕、GIF、声音、剪映草稿各自出文件；视频能收起并有提醒', async () => {
    const id = JSON.stringify(draft);
    await run(`await inv('media_import', { id: ${id}, paths: [${JSON.stringify(SAMPLE_COPY)}] })`, 60);
    await nav('#/home'); await nav(`#/edit/${draft}?tab=media&chat=0`); await ready();
    await run(`[...document.querySelectorAll('button[aria-label$="加到播放头"]')].find((b) => b.getAttribute('aria-label').includes('样片')).click()`); await sleep(1500);
    const tr = await run(`return (await inv('edit_apply', { id: ${id}, ops: [{ op: 'add_track', kind: 'caption', id: 't_cap' }, { op: 'add_cue', track: 't_cap', cue: { start: 0, end: 1500000, text: '你好' } }] })).project.tracks.map((t) => t.kind + ':' + t.clips.length)`, 30);
    ok(tr.some((t) => t.startsWith('video:') && !t.endsWith(':0')), '样片没放上去：' + tr);
    await nav('#/home'); await nav(`#/edit/${draft}?export=1&chat=0`); await ready();
    const res = await run(`return [...document.querySelectorAll('#ex-res option')].map((x) => x.textContent)`);
    const tabs = await run(`return [...dlg().querySelectorAll('[role=radio]')].map((b) => b.innerText)`);
    ok(res.some((t) => t.includes('480P')), '分辨率里没有 480P：' + res);
    const made = [];
    const extra = async (tab, pat, minSize) => {
      if (!tabs.includes(tab)) return;
      await click(tab); await run(`dlg().querySelector('button[type=submit]').click()`);
      const txt = await until(`const t = dlg()?.innerText || ''; return ${pat}.test(t) && t`, 120000);
      ok(/导出好了|做好了/.test(txt), `${tab}：${txt}`);
      const f = pathOf(txt); exists(f, minSize); made.push(tab);
      await click('再导一个');
    };
    await extra('字幕文件', '/导出好了|没导出来/', 5);
    await extra('只要声音', '/导出好了|没导出来/', 1000);
    await extra('剪辑工程', '/做好了|没导出来/', 0);
    ok(tabs.includes('GIF'), '导出框没有 GIF');
    {
      await run('esc()');
      await until('return !dlg()');
      await run(`const k = (code, o = {}) => window.dispatchEvent(new KeyboardEvent('keydown', { code, bubbles: true, ...o })); k('KeyI'); k('ArrowRight', { shiftKey: true }); k('ArrowRight', { shiftKey: true }); k('KeyO')`);
      await click('导出');
      await until(`return dlg()?.innerText.includes('只导出选中范围')`);
      await click('GIF');
      await run(`dlg().querySelector('button[type=submit]').click()`);
      const txt = await until(`const t = dlg()?.innerText || ''; return /导出好了|没导出来|正在导出/.test(t) && t`, 20000);
      const fin = /正在导出/.test(txt) ? await until(`const t = dlg()?.innerText || ''; return /导出好了|没导出来/.test(t) && t`, 120000) : txt;
      ok(/导出好了/.test(fin), 'GIF：' + fin.replace(/\n+/g, ' | ').slice(0, 200));
      exists(pathOf(fin), 1000); made.push('GIF');
      const gifLen = Number(spawnSync(FF('ffprobe'), ['-v', 'error', '-show_entries', 'format=duration', '-of', 'csv=p=0', pathOf(fin)], { encoding: 'utf8' }).stdout);
      ok(Math.abs(gifLen - 2) <= 0.15, 'GIF 没按入出点导出，时长 ' + gifLen);
      await click('再导一个');
    }
    await run(`[...dlg().querySelectorAll('[role=radio]')].find((b) => b.innerText === '视频').click()`); await sleep(300);
    await run(`for (const [sel, v] of [['#ex-res', '4k'], ['#ex-fps', '60']]) { const el = document.querySelector(sel); Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set.call(el, v); el.dispatchEvent(new Event('change', { bubbles: true })); }`);
    await run(`dlg().querySelector('button[type=submit]').click()`);
    await sleep(500);
    try { await until(`return !!B('收起，接着剪')`, 30000); } catch { throw new Error('视频导出框没出现「收起」：' + (await run(`return (dlg()?.innerText || '').replace(/\\n+/g, ' | ').slice(0, 300)`))); }
    await click('收起，接着剪');
    ok(await run(`return !dlg()`), '收起后框还在');
    const notice = await until(`const m = T().match(/导出好了[\\s\\S]{0,160}/); return m && m[0]`, 240000);
    const out = pathOf(notice + '\n');
    exists(out, 1000);
    const v = probe(out);
    const seconds = Number(spawnSync(FF('ffprobe'), ['-v', 'error', '-show_entries', 'format=duration', '-of', 'csv=p=0', out], { encoding: 'utf8' }).stdout);
    ok(v.w === 2160 && v.h === 3840 && v.fps === 60 && Math.abs(seconds - 2) < 0.1, '视频没有保留范围和格式 ' + JSON.stringify({ ...v, seconds }));
    return `出了：视频（收起后有提醒，${v.w}×${v.h}，${v.fps} 帧，${seconds} 秒）、${made.join('、')}；GIF 和成片都读回两秒选区`;
  });

  await check('AI 卡片：假模型叫 jianji_timeline，卡片写「改时间线：打标记」和理由', async () => {
    await fakeAi();
    await nav('#/home'); await nav(`#/edit/${draft}?chat=1`); await ready();
    await run(`inv('ai_chat_send', { id: ${JSON.stringify(draft)}, text: '在第一秒打个标记' })`);
    await until(`return ev('ai:event').some((e) => e.event.type === 'done' || e.event.type === 'error')`, 60000); await sleep(600);
    const r = await run(`return { cards: [...document.querySelectorAll('aside .rounded-lg.border')].map((e) => e.innerText), seen: ev('ai:event').map((e) => e.event.type + (e.event.message ? ':' + e.event.message : '')).join(',') }`);
    ok(r.cards.some((c) => /改时间线：打标记/.test(c) && /\n打标记/.test(c)), '卡片不对：' + JSON.stringify(r));
  });

  await check('AI「套模板」：快捷句在，假模型经 jianji_run 套 road，时间线上真有模板片段', async () => {
    const id = await newDraft('B4套模板', false);
    await openEdit(id, 'chat=1');
    await run(`ev('ai:event').length = 0`);
    await click('套模板');
    try { await until(`return ev('ai:event').some((e) => e.event.type === 'done' || e.event.type === 'error')`, 60000); } catch { throw new Error('AI 没说完：' + JSON.stringify(await run(`return ev('ai:event').map((e) => e.event.type + (e.event.message ? ':' + e.event.message : '') + (e.event.text ? ':' + String(e.event.text).slice(0, 80) : ''))`))); }
    await sleep(600);
    const evs = await run(`return ev('ai:event').map((e) => e.event)`);
    ok(!evs.some((e) => e.type === 'error'), '对话出错：' + JSON.stringify(evs.find((e) => e.type === 'error')));
    const res = evs.find((e) => e.type === 'tool_result');
    ok(res?.ok, '套模板这一步没成：' + JSON.stringify(res));
    const p = await project(id);
    const tpl = p.tracks.flatMap((t) => t.clips).find((c) => c.source.type === 'template' && /road/.test(c.source.template));
    ok(tpl, '时间线上没有 road 模板片段：' + JSON.stringify(p.tracks.map((t) => t.kind + ':' + t.clips.length)));
    const card = await run(`return [...document.querySelectorAll('aside .rounded-lg.border')].map((e) => e.innerText).join(' | ')`);
    return card.replace(/\n+/g, ' ').slice(0, 80);
  });

  await check('开始创作（M7）：视频拖到「开始创作」上 = 新建草稿并导入、进编辑页；落在导航上同样导入，弹框打开时不接收', async () => {
    await home();
    const count = () => run(`return (await inv('project_list', { covers: false })).length`);
    const before = await count();
    const navTarget = `document.querySelector('nav[aria-label=主导航]')`;
    await nav('#/home?settings=general');
    await until(`return !!dlg()`, 8000);
    ok(await dropOn([SAMPLE_COPY], navTarget), '首页没有导航');
    await sleep(800);
    ok((await count()) === before, '设置开着时误建了草稿');
    await run(`esc()`);
    await until(`return !dlg()`, 8000);
    ok(await dropOn([SAMPLE_COPY], navTarget), '首页没有导航');
    const first = await until(`return location.hash.startsWith('#/edit/') && location.hash`, 30000);
    const firstId = first.split('/')[2].split('?')[0];
    ok(await run(`return (await inv('media_list', { id: ${JSON.stringify(firstId)} })).some(x => x.path === ${JSON.stringify(SAMPLE_COPY)})`), '首页任意位置拖入没有导入');
    await home();
    ok(await dropOn([SAMPLE_COPY], `document.getElementById('start-title')?.nextElementSibling`), '首页没有「开始创作」');
    const hash = await until(`return location.hash.startsWith('#/edit/') && location.hash`, 30000);
    const id = hash.split('/')[2].split('?')[0];
    const media = await until(`const m = await inv('media_list', { id: ${JSON.stringify(id)} }); return m.length && m.map((x) => x.path)`, 20000);
    ok((await count()) === before + 2, '两次拖放应各建一个草稿');
    ok(media.length === 1 && media[0] === SAMPLE_COPY, '新草稿的素材栏不对：' + media);
    return `新草稿 ${id}，素材 ${path.basename(media[0])}`;
  });

  await check('编辑页（M7）：视频文件拖进素材栏 → 进素材栏（media_import）、说「导进来 1 个」，时间线不动', async () => {
    const id = await newDraft('M7拖进编辑页', false);
    await openEdit(id);
    const file = path.join(FOLDER, 'a.mp4');
    ok(await dropOn([file], `document.querySelector('section[aria-label=素材]')`), '编辑页没有素材栏');
    const said = await until(`const m = T().match(/导进来 1 个/); return m && m[0]`, 20000);
    const media = await run(`return (await inv('media_list', { id: ${JSON.stringify(id)} })).map((m) => m.path)`);
    ok(media.length === 1 && media[0] === file, '素材栏不对：' + media);
    const clips = (await project(id)).tracks.reduce((n, t) => n + t.clips.length, 0);
    ok(clips === 0, '拖进素材栏不该上时间线：' + clips);
    return said;
  });

  await check('首页与素材库（M7）：批量选中、存储用量、链接文件夹、按内容查重、标签和星级重开还在', async () => {
    const a = await newDraft('M7批量一', false), b = await newDraft('M7批量二', false);
    await home();
    for (const name of ['M7批量一', 'M7批量二']) {
      await until(`const box = document.querySelector('input[aria-label="选择草稿「${name}」"]'); if (!box) return false; box.click(); return true`);
    }
    await click('删除选中的 2 个');
    ok(await dlgBtn('删除'), '批量删除没有确认');
    await until(`const ids = (await inv('project_trash_list')).map(x => x.id); return ${JSON.stringify([a, b])}.every(id => ids.includes(id))`);
    await nav('#/home?settings=storage');
    await until(`return !!document.querySelector('[data-testid=project-location] details')`);
    ok(await run(`return document.querySelector('[data-testid=project-location]').innerText.includes('可用')`), '存储页没显示可用空间');
    await run(`esc()`);
    await nav('#/library');
    fs.writeFileSync(PICK, FOLDER);
    await until(`return B('链接文件夹')?.disabled === false`);
    await click('链接文件夹');
    const file = path.join(FOLDER, 'a.mp4');
    const row = `[...document.querySelectorAll('li button[title]')].find(x => x.title === ${JSON.stringify(file)})`;
    await until(`return !!(${row})`);
    await click('查找重复');
    await until(`return !!(${row}) && T().includes('b.mp4')`);
    await run(`(${row}).click()`);
    await run(`type(dlg().querySelector('[name=tags]'), '旅拍'); dlg().querySelector('[name=stars]').value = '4'`);
    ok(await dlgBtn('保存信息'), '没有保存按钮');
    await until(`return !dlg() && T().includes('旅拍')`);
    await nav('#/home'); await nav('#/library');
    await until(`return !!(${row}) && T().includes('旅拍')`);
    await run(`(${row}).click()`);
    ok(await run(`return dlg()?.querySelector('[name=stars]')?.value === '4'`), '星级没保存');
    await run(`esc()`);
    return '存储用量、批量删除、个人素材库与元数据';
  });

  await check('编辑页（M7）：从访达拖进画面，试用滤镜不写草稿，应用后能撤销', async () => {
    const id = await newDraft('M7画面试用', false);
    await openEdit(id);
    await attach(id);
    ok(await dropOn([SAMPLE_COPY], `document.querySelector('[data-testid=stage]')`), '没有播放器');
    const main = `(await inv('project_open', { id: ${JSON.stringify(id)} })).project.tracks.find(t => t.main)?.clips[0]`;
    await until(`return (${main})?.source?.path === ${JSON.stringify(SAMPLE_COPY)}`, 30000);
    await run(`document.querySelector('[data-tab=filter]').click()`);
    const trial = `document.querySelector('section[aria-label=素材] button[title="在当前画面上试看"]')`;
    await until(`return !!${trial}`);
    await run(`${trial}.click()`);
    await until(`return document.querySelector('[data-testid=material-trial]')?.naturalWidth > 0`, 30000);
    ok(await run(`return !(${main}).visual?.filter`), '试用已经改了草稿');
    ok(await dlgBtn('应用到草稿'), '没有应用');
    await until(`return !!(${main}).visual?.filter?.name`);
    await run(`await inv('edit_undo', { id: ${JSON.stringify(id)} })`);
    ok(await run(`return !(${main}).visual?.filter`), '撤销后还有滤镜');
    return '播放器拖放、预览、应用与撤销';
  });

  let chatDraft = '';
  await check('对话剪辑：自定义接口按钮直接打开接口设置', async () => {
    await fakeAi();
    chatDraft = await newDraft('M7对话', false);
    await openEdit(chatDraft, 'chat=1');
    await click('设置自定义接口');
    await until(`return !!dlg()?.querySelector('input[aria-label="接口地址"]')`);
    ok((await run(`return (await inv('settings_get')).ai.provider`)) === 'custom', '接口不是自定义');
    await run(`esc()`);
  });

  await check('保存并测试（M7）：自定义接口连通、密钥打码、拒绝错误密钥，视觉授权随模型切换重置', async () => {
    await run(`await inv('settings_set', { patch: { ai: { provider: 'custom', baseUrl: null, model: null, keys: { custom: null } } } })`);
    await nav('#/templates'); await nav('#/home?settings=ai'); await sleep(800);
    const fill = (label, v) => run(`const el = document.querySelector('input[aria-label=${JSON.stringify(label)}]'); if (!el) return false; type(el, ${JSON.stringify(v)}); return true`);
    const tryIt = async (key) => {
      ok(await fill('接口地址', `http://127.0.0.1:${FP}/v1`), '没有「接口地址」');
      ok(await fill('模型名称', 'fake'), '没有「模型名称」');
      ok(await fill('API 密钥', key), '没有「API 密钥」');
      await click('保存并测试');
      return until(`const s = [...(dlg()?.querySelectorAll('[role=status]') ?? [])].map(x => x.innerText).find(x => x && x !== '正在测试…' && !/存好了|已保存/.test(x)); return s`, 30000);
    };
    const good = await tryIt('sk-test-not-real');
    ok(good.includes('连上了，fake 能用'), '试一下没说连上：' + good);
    const st = await run(`return (await inv('settings_get')).ai`);
    ok(st.provider === 'custom' && st.vision === false && st.baseUrl === `http://127.0.0.1:${FP}/v1` && st.model === 'fake' && st.keys.custom && st.keys.custom !== 'sk-test-not-real', '没存进设置或钥匙没打码');
    const vision = `dlg()?.querySelector('[role=switch][aria-label*="预览帧"]')`;
    ok(await run(`return ${vision}?.getAttribute('aria-checked') === 'false'`), '未主动允许就开启了视觉');
    await clickNode(vision);
    await until(`return (await inv('settings_get')).ai.vision === true`);
    await run(`await inv('settings_set', { patch: { ai: { model: 'other' } } })`);
    ok(await run(`return (await inv('settings_get')).ai.vision === false`), '更换模型后视觉授权未重置');
    await nav('#/templates'); await nav('#/home?settings=ai'); await sleep(800);
    const bad = await tryIt('sk-wrong-key-0000');
    ok(!/连上了/.test(bad) && /密钥|Key|401|认证|授权|invalid/i.test(bad) && !bad.includes('sk-wrong-key-0000'), '钥匙错了还说连上：' + bad);
    await fakeAi();
    await run(`esc()`);
    return `对：${good}；错：${bad.slice(0, 60)}`;
  });

  await check('思考过程（M7）：假模型回思考过程，对话里多一块「想了一下」，点开是那段话', async () => {
    await fakeAi();
    chatDraft ||= await newDraft('M7对话', false);
    await openEdit(chatDraft, 'chat=1');
    await run(`ev('ai:event').length = 0`);
    await run(`const el = document.querySelector('textarea[aria-label]'); Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set.call(el, '想一想先剪哪'); el.dispatchEvent(new Event('input', { bubbles: true }))`);
    await sleep(200); await run(`document.querySelector('aside form button[type=submit]').click()`);
    await until(`return ev('ai:event').some((e) => e.event.type === 'done' || e.event.type === 'error')`, 60000); await sleep(600);
    const think = await run(`const d = [...document.querySelectorAll('aside details')].find((x) => x.querySelector('summary')?.innerText.trim() === '想了一下'); if (!d) return null; d.open = true; return d.innerText`);
    ok(think && think.includes('开头 2 秒是黑的'), '对话里没有思考过程：' + think + ' / ' + JSON.stringify(await run(`return ev('ai:event').map((e) => e.event.type)`)));
    ok(await run(`return T().includes('想好了：先剪开头。')`), '回答没显示');
    return think.replace(/\n+/g, ' ');
  });

  await check('新对话、问过的、收起（M7）：「问过的」列着问过的话、点了跳到那句；「新对话」先问一句、清掉后对话和存盘都空；收起成一条窄边、再打开', async () => {
    await openEdit(chatDraft, 'chat=1');
    const say = async (text) => {
      await run(`ev('ai:event').length = 0`);
      await run(`inv('ai_chat_send', { id: ${JSON.stringify(chatDraft)}, text: ${JSON.stringify(text)} })`);
      await until(`return ev('ai:event').some((e) => e.event.type === 'done' || e.event.type === 'error')`, 60000);
    };
    await say('在第一秒打个标记'); await say('再想一想第二步' + '\n还有这件事'.repeat(40));
    await nav('#/home'); await openEdit(chatDraft, 'chat=1');
    await sleep(800);
    await click('问过的');
    const items = await run(`return [...document.querySelectorAll('[role=menuitem]')].map((x) => x.innerText.trim())`);
    ok(['想一想先剪哪', '在第一秒打个标记'].every((q) => items.includes(q)) && items.some((q) => q.startsWith('再想一想第二步')), '「问过的」里没列全：' + items);
    await run(`[...document.querySelectorAll('[role=menuitem]')].find((x) => x.innerText.trim() === '想一想先剪哪').click()`); await sleep(600);
    const at = await run(`const m = [...document.querySelectorAll('aside [data-msg]')].find((x) => x.innerText.includes('想一想先剪哪')), list = m.parentElement; return { scroll: list.scrollHeight > list.clientHeight + 4, top: m.getBoundingClientRect().top - list.getBoundingClientRect().top }`);
    ok(!at.scroll || Math.abs(at.top) < 40, '点了没跳到那句：' + JSON.stringify(at));
    await click('新对话');
    ok(/开个新对话/.test(await run(`return dlg()?.getAttribute('aria-label') || ''`)), '新对话没先问');
    ok(await dlgBtn('清掉，重新开始'), '框里没有「清掉，重新开始」'); await sleep(800);
    ok((await run(`return document.querySelectorAll('aside [data-msg]').length`)) === 0, '对话没清');
    ok((await run(`return (await inv('ai_chat_history', { id: ${JSON.stringify(chatDraft)} })).length`)) === 0, '存盘的对话没清');
    await click('收起 AI 助手');
    ok(await run(`return !!document.querySelector('aside[aria-label="AI 助手（收起）"]') && !document.querySelector('aside form')`), '没收起来');
    await click('打开 AI 助手');
    ok(await run(`return !!document.querySelector('aside form')`), '打不开');
    return `问过的 ${items.length} 条${at.scroll ? `，跳到那句（离顶 ${Math.round(at.top)}px）` : '（没滚动条，不量位置）'}`;
  });

  const markersOf = async (id) => ((await run(`return (await inv('project_snapshot', { id: ${JSON.stringify(id)} })).project.markers ?? []`)) ?? []).length;
  const chatDone = (id, ms = 30000) => until(`return ev('ai:event').some((e) => e.id === ${JSON.stringify(id)} && (e.event.type === 'done' || e.event.type === 'error'))`, ms);
  const chatIdle = (id, ms = 5000) => until(`return !(await inv('ai_chat_running', { id: ${JSON.stringify(id)} })).running`, ms);
  await check('对话停下（#14、#19）：AI 还在想的时候点「停下」，马上停、对话说停了；等过了它本来要动手的时候，草稿也没被改', async () => {
    await fakeAi();
    const id = await newDraft('对话停下', false);
    await openEdit(id, 'chat=1');
    await run(`ev('ai:event').length = 0`);
    await run(`const i = document.querySelector('aside textarea'); Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set.call(i, '慢慢在第一秒打个标记'); i.dispatchEvent(new Event('input', { bubbles: true }))`);
    await sleep(200); await run(`document.querySelector('aside form button[type=submit]').click()`);
    await until(`return !!B('停下')`, 5000); await sleep(600);
    const t0 = Date.now(); await click('停下');
    await chatIdle(id); const took = Date.now() - t0;
    ok(took < 3000, `停下用了 ${took} 毫秒，没马上停`);
    await sleep(3500);
    ok((await markersOf(id)) === 0, '点了停下，草稿还是被 AI 改了（多了标记）');
    ok(await run(`return !B('停下') && !!document.querySelector('aside form button[type=submit]')`), '停了以后对话框还像在忙');
    return `点停下 ${took} 毫秒后不在说了，3.5 秒后草稿没动`;
  });
  await check('对话切草稿（#3、#19）：在 A 里让 AI 干活，它还在想时打开草稿 B，改动落在 A，B 不动', async () => {
    await fakeAi();
    const a = await newDraft('对话A', false), b = await newDraft('对话B', false);
    await openEdit(a, 'chat=1');
    await run(`ev('ai:event').length = 0; inv('ai_chat_send', { id: ${JSON.stringify(a)}, text: '慢慢在第一秒打个标记' })`);
    await sleep(800);
    await openEdit(b, 'chat=1');
    await chatDone(a);
    await chatIdle(a);
    const [na, nb] = [await markersOf(a), await markersOf(b)];
    ok(na === 1 && nb === 0, `标记落错了草稿：A ${na} 个、B ${nb} 个`);
    return 'AI 想着的时候切到 B，标记还是打在 A';
  });
  await check('对话删草稿（#12、#19）：AI 回答途中删掉草稿，进了最近删除，能恢复回来（不留一个只有对话的空壳挡着）', async () => {
    await fakeAi();
    const id = await newDraft('对话中删掉', false);
    await openEdit(id, 'chat=1');
    await run(`ev('ai:event').length = 0; inv('ai_chat_send', { id: ${JSON.stringify(id)}, text: '慢慢在第一秒打个标记' })`);
    await sleep(800);
    await nav('#/home');
    await run(`await inv('project_delete', { id: ${JSON.stringify(id)} })`);
    await chatIdle(id, 8000).catch(() => {});
    await sleep(3500);
    ok(await run(`return (await inv('project_trash_list')).some((d) => d.id === ${JSON.stringify(id)})`), '最近删除里没有它');
    const back = await run(`try { return (await inv('project_restore', { id: ${JSON.stringify(id)} })).id } catch (e) { return 'ERR ' + (e.message || JSON.stringify(e)) }`);
    ok(back === id, '恢复不回来：' + back);
    ok(await run(`return (await inv('project_list', {})).some((d) => d.id === ${JSON.stringify(id)})`), '恢复以后首页没有它');
    return '删了能从最近删除恢复';
  });
  await check('对话发不出去再发（#19）：设置没填好时，打的字发不出去会回到输入框；点快捷句发不出去，那句留着、带「重新发送」；填好后重新发送，AI 照常干活', async () => {
    await fakeAi();
    const id = await newDraft('对话重发', false);
    await openEdit(id, 'chat=1');
    const typed = '在第一秒打个标记';
    await run(`await inv('settings_set', { patch: { ai: { model: null } } })`);
    const closeSettings = async () => {
      await until(`return !!dlg()?.querySelector('input[aria-label="模型名称"]')`, 8000);
      await run(`esc()`);
      await until(`return !dlg()`);
    };
    let box, kept;
    try {
      await run(`const i = document.querySelector('aside textarea'); Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set.call(i, ${JSON.stringify(typed)}); i.dispatchEvent(new Event('input', { bubbles: true }))`);
      await sleep(200); await run(`document.querySelector('aside form button[type=submit]').click()`);
      await closeSettings();
      box = await until(`const v = document.querySelector('aside textarea')?.value; return v === ${JSON.stringify(typed)} && !document.querySelector('aside [data-msg]') && v`, 8000).catch(() => null);
      await run(`const i = document.querySelector('aside textarea'); Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set.call(i, ''); i.dispatchEvent(new Event('input', { bubbles: true }))`);
      await sleep(300); await click('套模板');
      await closeSettings();
      kept = await until(`return !!document.querySelector('[data-testid=chat-retry-send]') && [...document.querySelectorAll('aside [data-failed=true]')].length`, 8000).catch(() => 0);
    } finally { await fakeAi(); }
    ok(box === typed, '打的字发不出去没回到输入框：' + JSON.stringify(await run(`return { box: document.querySelector('aside textarea')?.value, msgs: [...document.querySelectorAll('aside [data-msg]')].map((m) => m.innerText) }`)));
    ok(kept === 1, '快捷句发不出去没留着、没有「重新发送」');
    await run(`ev('ai:event').length = 0`); await sleep(300);
    await run(`document.querySelector('[data-testid=chat-retry-send]').click()`);
    await chatDone(id); await chatIdle(id);
    const evs = await run(`return ev('ai:event').filter((e) => e.id === ${JSON.stringify(id)}).map((e) => e.event)`);
    ok(evs.some((e) => e.type === 'tool_result' && e.ok), '重新发送以后 AI 没干成：' + JSON.stringify(evs.filter((e) => e.type === 'error' || e.type === 'tool_result')));
    ok(await run(`return !document.querySelector('aside [data-failed=true]')`), '重新发送成功了还标着没发出去');
    return '打的字回到输入框；快捷句留着点重新发送 → 模板套上了';
  });

  await check('导出提醒：抠像遮罩文件没了，照样导出但右下角提醒写着没抠，并给一句怎么办', async () => {
    const id = await newDraft('B4抠像提醒');
    await openEdit(id, 'tab=media&chat=0');
    await run(`[...document.querySelectorAll('button[aria-label$="加到播放头"]')].find((b) => b.getAttribute('aria-label').includes('样片')).click()`); await soon(`return (await inv('project_snapshot', { id: ${JSON.stringify(id)} })).project.tracks.some((t) => t.clips.some((c) => c.source.type === 'video'))`, 1500);
    const dir = await run(`return (await inv('project_list', { covers: false })).find((p) => p.id === ${JSON.stringify(id)}).dir`);
    const matte = path.join(dir, '.yunxin/matte/b4/0-3000000.mp4'); fs.mkdirSync(path.dirname(matte), { recursive: true });
    spawnSync(FF('ffmpeg'), ['-v', 'error', '-y', '-f', 'lavfi', '-i', 'color=c=gray:s=270x480:d=3:r=30', '-pix_fmt', 'yuv420p', matte]);
    exists(matte, 500);
    const clip = (await project(id)).tracks.flatMap((t) => t.clips).find((c) => c.source.type === 'video');
    ok(clip, '样片没在时间线上');
    await run(`await inv('edit_apply', { id: ${JSON.stringify(id)}, ops: [{ op: 'set', clip: ${JSON.stringify(clip.id)}, path: '/matte', value: [{ from: 0, to: 3000000, file: '.yunxin/matte/b4/0-3000000.mp4' }] }, { op: 'set', clip: ${JSON.stringify(clip.id)}, path: '/visual/effects', value: [{ name: 'cutout', params: {} }] }] })`);
    const ok1 = await doExport(id, { output: path.join(WORK, '抠像-好.mp4'), width: 270, height: 480, fps: 30, range: [0, 1500000] });
    ok(!(ok1.warnings ?? []).length, '遮罩在却有提醒：' + JSON.stringify(ok1.warnings));
    await run(`document.querySelectorAll('[data-testid=export-warnings]').forEach((e) => e.remove())`);
    fs.rmSync(matte);
    const bad = await doExport(id, { output: path.join(WORK, '抠像-缺.mp4'), width: 270, height: 480, fps: 30, range: [0, 1500000] });
    ok((bad.warnings ?? []).some((w) => w.includes('抠像数据找不到')), '没有提醒：' + JSON.stringify(bad.warnings));
    exists(bad.output, 1000);
    const note = await until(`return document.querySelector('[data-testid=export-warnings]')?.innerText`, 15000);
    ok(note.includes('抠像数据找不到') && note.includes('再抠一遍'), note);
    return bad.warnings[0];
  });

  await check('使用模板：中间空一格，选的素材还在自己那一格（不往前挤），空格轮着用前面的', async () => {
    const id = await newDraft('B4空格', false);
    const names = [1, 2, 3, 4].map((i) => path.join(WORK, `空格${i}.mp4`));
    for (const f of names) fs.copyFileSync(SAMPLE, f);
    await run(`await inv('media_import', { id: ${JSON.stringify(id)}, paths: ${JSON.stringify(names)} })`, 60);
    await openEdit(id, 'tab=template&pick=road&chat=0');
    await until(`return !!dlg() && document.querySelectorAll('select[aria-label^="第 "]').length >= 3`, 20000);
    const info = await run(`const sel = [...document.querySelectorAll('select[aria-label^="第 "]')]; return { n: sel.length, opts: sel.map((s) => [...s.options].map((o) => o.value).filter(Boolean)) }`);
    ok(info.n >= 3, '这套模板不到 3 个空位：' + info.n);
    const pick = (i, v) => run(`const el = document.querySelectorAll('select[aria-label^="第 "]')[${i}]; Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set.call(el, ${JSON.stringify(v)}); el.dispatchEvent(new Event('change', { bubbles: true }))`);
    const a = info.opts[0][0], c = info.opts[2].find((v) => v !== a) ?? info.opts[2][0];
    await pick(0, a); await pick(2, c);
    await run(`[...dlg().querySelectorAll('button')].find((b) => b.innerText.trim() === '放到播放头').click()`); await sleep(1500);
    const tpl = (await project(id)).tracks.flatMap((t) => t.clips).find((x) => x.source.type === 'template');
    ok(tpl, '时间线上没有模板片段');
    const m = tpl.source.params.fill.media.map((x) => x.path);
    ok(m.length === info.n, `素材要按格数给满 ${info.n} 个，实际 ${m.length}`);
    ok(m[0] === a && m[2] === c, `选的素材没落在自己那一格：第 1 格 ${m[0] === a}，第 3 格 ${m[2] === c}`);
    ok(m[1] === a, '空的第 2 格应轮着用前面选过的（第 1 格那个）');
    return `${info.n} 格：${m.map((x) => path.basename(x)).join(' ')}`;
  });

  await check('模板视频起点（对话框，G2）：「燃起来」第 1 格选一段视频、「从第几秒开始放」填 5 → 放到播放头 → 草稿里这个模板的 fill.starts 是第 1 格从 5 秒', async () => {
    const id = await newDraft('模板起点', false);
    const clipFile = path.join(WORK, '模板起点.mp4'); fs.copyFileSync(SAMPLE, clipFile);
    await run(`await inv('media_import', { id: ${JSON.stringify(id)}, paths: [${JSON.stringify(clipFile)}] })`, 60);
    await openEdit(id, 'tab=template&pick=burn&chat=0');
    await until(`return !!dlg() && document.querySelectorAll('select[aria-label^="第 "]').length >= 1`, 20000);
    await run(`const el = document.querySelectorAll('select[aria-label^="第 "]')[0]; const v = [...el.options].map((o) => o.value).find((x) => x.endsWith('模板起点.mp4')); Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set.call(el, v); el.dispatchEvent(new Event('change', { bubbles: true }))`);
    await until(`return !!document.querySelector('[data-testid="tpl-start-0"] input[aria-label="从第几秒开始放数值"]')`, 5000).catch(async () => { throw new Error('第 1 格没出「从第几秒开始放」：' + JSON.stringify(await run(`const el = document.querySelectorAll('select[aria-label^="第 "]')[0]; return { value: el.value, opts: [...el.options].map((o) => o.value.split('/').pop()), starts: [...document.querySelectorAll('[data-testid^="tpl-start-"], [data-start-none]')].map((x) => x.outerHTML.slice(0, 120)) }`))); });
    await run(`const i = document.querySelector('[data-testid="tpl-start-0"] input[aria-label="从第几秒开始放数值"]'); i.focus(); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(i, '5'); i.dispatchEvent(new Event('input', { bubbles: true })); i.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })); i.blur()`);
    await until(`return Number(document.querySelector('[data-testid="tpl-start-0"] input[aria-label="从第几秒开始放数值"]').value) === 5`, 5000);
    await run(`[...dlg().querySelectorAll('button')].find((b) => b.innerText.trim() === '放到播放头').click()`);
    const fill = await until(`const c = (await inv('project_snapshot', { id: ${JSON.stringify(id)} })).project.tracks.flatMap((t) => t.clips).find((x) => x.source.type === 'template'); return c && c.source.params.fill`, 15000);
    ok(fill.starts && Number(fill.starts['0']) === 5 && fill.media?.[0]?.path?.endsWith('模板起点.mp4'), '草稿里的起点不对：' + JSON.stringify(fill));
    return `fill.starts = ${JSON.stringify(fill.starts)}`;
  });

  await check('口播包装：重点词、章节一行一条「时间 字」，写错的行不发并一行一条说', async () => {
    const id = await newDraft('B4口播包装');
    await openEdit(id, 'tab=media&chat=0');
    await run(`[...document.querySelectorAll('button[aria-label$="加到播放头"]')].find((b) => b.getAttribute('aria-label').includes('样片')).click()`); await soon(`return (await inv('project_snapshot', { id: ${JSON.stringify(id)} })).project.tracks.some((t) => t.clips.some((c) => c.source.type === 'video'))`, 1500);
    await nav('#/home'); await nav(`#/edit/${id}?tab=template&pick=make:talk&chat=0`); await ready();
    await until(`return !!dlg() && !!document.querySelector('textarea')`, 20000);
    const area = (label) => `[...dlg().querySelectorAll('label')].find((l) => l.innerText.includes(${JSON.stringify(label)})).control`;
    const fill = (label, v) => run(`const el = ${area(label)}; Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set.call(el, ${JSON.stringify(v)}); el.dispatchEvent(new Event('input', { bubbles: true }))`);
    const ph = await run(`return ${area('重点词')}.placeholder`);
    ok(/0:12/.test(ph), '输入框没有例子：' + ph);
    await fill('重点词', '0:01 押金全退\nabc 乱写\n9:59 太晚了');
    await fill('章节', '0:00 开场\n0:03 价格');
    await sleep(300);
    const bad = await run(`return dlg().innerText`);
    ok(/第 2 行：看不懂时间「abc」/.test(bad), '没说哪一行不对：' + bad.slice(-200));
    ok(/第 3 行：时间 599 秒超出了视频的长度/.test(bad), '时间超出视频长度没提醒：' + bad.slice(-200));
    await run(`[...dlg().querySelectorAll('button')].find((b) => b.innerText.trim() === '开始做片子').click()`); await sleep(1200);
    ok(/有 2 行写得不对/.test(await run(`return dlg().innerText`)), '没拦下写错的');
    ok(!(await project(id)).tracks.flatMap((t) => t.clips).some((x) => x.source.type === 'template'), '写错了却发出去做了');
    await fill('重点词', '0:01 押金全退|免费取消\n00:05 车况透明');
    await run(`[...dlg().querySelectorAll('button')].find((b) => b.innerText.trim() === '开始做片子').click()`);
    const after = await until(`const t = dlg()?.innerText || ''; return (/做好|用了|套好|好的/.test(t) || !dlg()) && 'done'`, 90000).catch(() => 'timeout');
    const clip = (await project(id)).tracks.flatMap((t) => t.clips).find((x) => x.source.type === 'template');
    ok(clip, '改对了还是没做出来：' + await run(`return (dlg()?.innerText || '').slice(-200)`));
    const inp = clip.source.params.make.input;
    ok(Array.isArray(inp.keywords) && inp.keywords[0].at === 1 && inp.keywords[0].sub === '免费取消' && inp.keywords.length === 2, 'keywords 不对：' + JSON.stringify(inp.keywords));
    ok(Array.isArray(inp.chapters) && inp.chapters.length === 2 && inp.chapters[1].at === 3, 'chapters 不对：' + JSON.stringify(inp.chapters));
    return after;
  });

  await check('文字模板：文本页有 16 个，点一个放成模板片段，导出的画面真有字', async () => {
    const lib = await run(`return (await inv('library_list', { tab: 'text' })).filter((x) => x.ref.startsWith('text:')).length`);
    ok(lib === 16, `文本页里的文字模板应是 16 个，实际 ${lib}`);
    const id = await newDraft('B4文字', false);
    await openEdit(id, 'tab=text&chat=0');
    await click('「竖条标题」加到播放头'); await sleep(1200);
    const p = await project(id);
    const clips = p.tracks.flatMap((t) => t.clips.map((c) => ({ kind: t.kind, src: c.source })));
    const tpl = clips.find((c) => c.src.type === 'template' && c.src.template === 'text:rail');
    ok(tpl, '时间线上没有文字模板片段：' + JSON.stringify(clips));
    const out = path.join(WORK, '文字模板.mp4');
    await doExport(id, { output: out, width: 540, height: 960, fps: 30, range: [0, 2000000] });
    exists(out, 1000);
    const y = ymax(out, 1);
    ok(y > 200, `导出画面是黑的（最亮 ${y}），文字没画出来`);
    return `最亮 ${y}`;
  });

  await check('文字模板 16 个：各自按分类放（标题靠上、底部条靠下、别的居中），导出帧拼成一张总览图', async () => {
    const items = await run(`return (await inv('library_list', { tab: 'text' })).filter((x) => x.ref.startsWith('text:')).map((x) => ({ ref: x.ref, name: x.name, group: x.group }))`);
    const id = await newDraft('B4文字全', false);
    await openEdit(id, 'tab=text&chat=0');
    fs.mkdirSync(SHOTS, { recursive: true });
    const lines = [];
    let n = 0;
    const count = `return (await inv('project_snapshot', { id: ${JSON.stringify(id)} })).project.tracks.flatMap((t) => t.clips).length`;
    for (const it of items) {
      const before = await run(count);
      ok(await run(`const b = B(${JSON.stringify(`「${it.name}」加到播放头`)}); if (!b) return false; b.click(); return true`), `找不到按钮「「${it.name}」加到播放头」`);
      await soon(`${count} > ${before}`, 1300);
      const out = path.join(WORK, `文字-${it.ref.slice(5)}.mp4`);
      await doExport(id, { output: out, width: 540, height: 960, fps: 30, range: [0, 3000000] });
      const [top, mid, bot] = bands(out, 2.5);
      const where = Math.max(top, mid, bot) === top ? '上' : Math.max(top, mid, bot) === bot ? '下' : '中';
      const want = it.group === '标题' ? '上' : it.group === '底部条' ? '下' : null;
      lines.push(`${it.name}(${it.group}) 在${where}`);
      if (want) ok(where === want, `「${it.name}」（${it.group}）应在${want}，实际在${where}（上 ${top.toFixed(1)} 中 ${mid.toFixed(1)} 下 ${bot.toFixed(1)}）`);
      ok(Math.max(top, mid, bot) > 8, `「${it.name}」画面是黑的`);
      spawnSync(FF('ffmpeg'), ['-v', 'error', '-y', '-ss', '2.5', '-i', out, '-frames:v', '1', path.join(SHOTS, `t${String(++n).padStart(2, '0')}.png`)]);
      await run(`await inv('edit_undo', { id: ${JSON.stringify(id)} })`); await soon(`${count} === ${before}`, 500);
    }
    spawnSync(FF('ffmpeg'), ['-v', 'error', '-y', '-framerate', '1', '-i', path.join(SHOTS, 't%02d.png'), '-vf', 'scale=270:480,tile=8x2', '-frames:v', '1', path.join(SHOTS, '文字模板总览.png')]);
    exists(path.join(SHOTS, '文字模板总览.png'), 1000);
    return lines.join('；');
  });

  await check('配乐：空曲库说明未配乐，保留手动音轨，只去掉自动配乐', async () => {
    const id = await newDraft('B4配乐');
    await openEdit(id, 'tab=media&chat=0');
    await run(`[...document.querySelectorAll('button[aria-label$="加到播放头"]')].find((b) => b.getAttribute('aria-label').includes('样片')).click()`);
    await soon(`return (await inv('project_snapshot', { id: ${JSON.stringify(id)} })).project.tracks.some((t) => t.clips.length)`, 1500);
    await run(`document.querySelector('[role=tab][data-tab=audio]').click()`); await soon(`return !!document.querySelector('[data-testid=music-bar]')`, 800);
    ok(await run(`return !!document.querySelector('[data-testid=music-bar]')`), '音频页没有配乐条（engine 没有 auto-music？）');
    await run(`const sel = document.querySelector('select[aria-label="配乐场景"]'); Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set.call(sel, 'product'); sel.dispatchEvent(new Event('change', { bubbles: true }))`);
    await click('配乐');
    const result = `document.querySelector('[data-testid=music-bar] [role=status]')?.innerText`;
    await until(`return ${result}?.includes('这次没配乐')`);
    ok(!(await project(id)).tracks.some(t => t.kind === 'audio' && t.clips.length), '无可用配乐时添加了音轨');
    await run(`const [m] = await inv('media_import', { id: ${JSON.stringify(id)}, paths: [${JSON.stringify(MUSIC)}] });
      const clip = { id: 'manual', name: '本地音乐', start: 0, src_in: 0, src_out: 1000000, source: { type: 'audio', path: m.path, duration: m.duration } };
      await inv('edit_apply', { id: ${JSON.stringify(id)}, ops: [
        { op: 'add_track', kind: 'audio', id: 'bed' }, { op: 'add_clip', track: 'bed', clip },
        { op: 'add_clip', track: 'bed', clip: { ...clip, id: 'automatic', name: '配乐《测试》', start: 1000000 } }
      ] })`);
    await click('去掉配乐');
    await until(`return ${result}?.includes('去掉了 1 段配乐')`);
    const kept = (await project(id)).tracks.find(t => t.id === 'bed')?.clips;
    ok(kept?.length === 1 && kept[0].id === 'manual', '去掉配乐误改了手动音轨');
    await click('配乐');
    await until(`return ${result}?.includes('片子里已经有配乐了')`);
    ok(clipItems(await project(id)).filter(c => c.source.type === 'audio').length === 1, '已有配乐时重复添加了音轨');
  });

  await check('关于：检查更新（版本文件在本机假服务器，写着 9.9.9）', async () => {
    await nav('#/home?settings=about'); await sleep(800);
    await click('检查更新');
    const t = await until(`const t = document.querySelector('[data-testid=updates]')?.innerText || ''; return /有新版|没有配置|最新/.test(t) && t`, 20000);
    ok(/有新版 9\.9\.9/.test(t), t);
    await run(`esc()`);
  });

  await check('平台预设：选抖音 = 1080P、30 帧、推荐码率；选 B站 帧率不超过片子的；自己改一项回到「自定义」', async () => {
    const id = await newDraft('B4平台');
    await openEdit(id, 'tab=media&chat=0');
    await run(`[...document.querySelectorAll('button[aria-label$="加到播放头"]')].find((b) => b.getAttribute('aria-label').includes('样片')).click()`); await soon(`return (await inv('project_snapshot', { id: ${JSON.stringify(id)} })).project.tracks.some((t) => t.clips.some((c) => c.source.type === 'video'))`, 1500);
    await nav('#/home'); await nav(`#/edit/${id}?export=1&chat=0`); await ready(); await soon(`return !!document.querySelector('#ex-res') && !!document.querySelector('#ex-fps') && !!document.querySelector('#ex-preset')`, 800);
    const set = (sel, v) => run(`const el = document.querySelector(${JSON.stringify(sel)}); Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set.call(el, ${JSON.stringify(v)}); el.dispatchEvent(new Event('change', { bubbles: true }))`);
    const read = () => run(`return { res: document.querySelector('#ex-res').value, fps: document.querySelector('#ex-fps').value, q: document.querySelector('#ex-q').value, preset: document.querySelector('#ex-preset').value }`);
    await set('#ex-fps', '60'); await set('#ex-preset', 'douyin'); await sleep(300);
    const d = await read(); ok(d.res === '1080p' && d.fps === '30' && d.q === 'normal', JSON.stringify(d));
    await set('#ex-preset', 'bilibili'); await sleep(300);
    const b = await read(); ok(b.res === '1080p' && ['30', '60'].includes(b.fps), JSON.stringify(b));
    await set('#ex-fps', '24'); await sleep(300);
    ok((await read()).preset === '', '自己改了帧率，平台没回到「自定义」');
    await run(`esc()`);
  });

  await check('素材预览：标入点出点，只插这一段到播放头', async () => {
    const id = await newDraft('B4预览', false);
    const source = path.join(WORK, '选择的预览样片.mp4');
    const other = path.join(WORK, '未选中的预览样片.mp4');
    fs.copyFileSync(SAMPLE_COPY, source);
    fs.copyFileSync(SAMPLE_COPY, other);
    await openEdit(id, 'tab=media&chat=0');
    const mediaButton = `document.querySelector('[data-media-path] button[aria-label^="预览「"]')`;
    await withPicker([source], async () => {
      await click('导入');
      await until(`return !!${mediaButton}`);
    });
    await withPicker([other], async () => {
      const rejected = await run(`try { await inv('dialog_pick_media', { original: ${JSON.stringify(source)} }); return false; }
        catch (e) { return e.code === 'invalid'; }`);
      ok(rejected, '重选时不能把其他文件当作原素材');
    });
    const status = await run(`return Promise.all(${JSON.stringify([source, other])}.map(async path => {
      const url = window.__TAURI__.core.convertFileSrc(path);
      return (await fetch(url, { headers: { Range: 'bytes=0-7' } })).status;
    }))`);
    ok(status[0] === 206 && status[1] === 403, '选择框应该只放行选中视频的分段读取：' + status);
    const showSource = async () => {
      await run(`document.addEventListener('loadstart', e => { if (e.target.tagName === 'VIDEO') e.target.muted = true; }, { once: true, capture: true });
        ${mediaButton}.click()`);
      await until(`const v=dlg()?.querySelector('video');return v && v.readyState>=1 && v.duration>5`);
    };
    await showSource();
    await run(`const v = dlg().querySelector('video'); v.pause(); v.currentTime = 2`); await sleep(500);
    await click('设为入点');
    await run(`dlg().querySelector('video').currentTime = 5`); await sleep(500);
    await click('设为出点');
    await run(`[...dlg().querySelectorAll('button')].find((b) => b.innerText.includes('插入这一段')).click()`); await sleep(1500);
    const p = await project(id);
    const c = p.tracks.flatMap((t) => t.clips).find((x) => x.source.type === 'video');
    ok(c, '没插进时间线');
    ok(Math.abs(c.src_in - 2e6) < 4e5 && Math.abs(c.src_out - 5e6) < 4e5, `入点出点不对：${c.src_in}–${c.src_out}`);
    await showSource();
    ok(await run(`const el = dlg().querySelector('[data-testid=preview-marks]'); return el.innerText.includes('0:02') && el.innerText.includes('0:05')`), '源监视器没记住这一段');
    await run(`const v = dlg().querySelector('video'); v.pause(); v.currentTime = 3`); await sleep(300);
    await run(`dlg().querySelector('video').dispatchEvent(new KeyboardEvent('keydown', { code: 'KeyI', key: 'i', bubbles: true }))`);
    await run(`dlg().querySelector('video').dispatchEvent(new KeyboardEvent('keydown', { code: 'Period', key: '.', bubbles: true }))`);
    await until(`return !dlg()`);
    const changed = (await project(id)).tracks.flatMap((t) => t.clips).find((x) => Math.abs(x.src_in - 3e6) < 4e5 && Math.abs(x.src_out - 5e6) < 4e5);
    ok(changed, '按 I 和句号没有覆盖到播放头');
    return `${(c.src_in / 1e6).toFixed(1)}–${(c.src_out / 1e6).toFixed(1)} 秒`;
  });

  await check('素材入出点重开还在：素材预览里标入点出点 → 关掉软件、同一个 HOME 重开 → 打开同一个素材，入出点还在（存在草稿的素材清单里）', async () => {
    const id = await newDraft('入出点重开', false);
    const source = path.join(WORK, '入出点重开.mp4');
    fs.copyFileSync(SAMPLE_COPY, source);
    await openEdit(id, 'tab=media&chat=0');
    const mediaButton = `document.querySelector('[data-media-path] button[aria-label^="预览「"]')`;
    await withPicker([source], async () => { await click('导入'); await until(`return !!${mediaButton}`); });
    const show = async () => {
      await run(`document.addEventListener('loadstart', e => { if (e.target.tagName === 'VIDEO') e.target.muted = true; }, { once: true, capture: true });
        ${mediaButton}.click()`);
      await until(`const v=dlg()?.querySelector('video');return v && v.readyState>=1 && v.duration>5`);
    };
    await show();
    await run(`const v = dlg().querySelector('video'); v.pause(); v.currentTime = 2`); await sleep(500);
    await click('设为入点');
    await run(`dlg().querySelector('video').currentTime = 6`); await sleep(500);
    await click('设为出点');
    const shown = await until(`const t = dlg()?.querySelector('[data-testid=preview-marks]')?.innerText || ''; return t.includes('0:02') && t.includes('0:06') && t`, 5000);
    const saved = await until(`const m = (await inv('media_list', { id: ${JSON.stringify(id)} }))[0]; return m.markIn > 0 && m.markOut > 0 && [m.markIn, m.markOut]`, 8000);
    ok(Math.abs(saved[0] - 2e6) < 4e5 && Math.abs(saved[1] - 6e6) < 4e5, '存进素材清单的入出点不对：' + saved);
    await run(`esc()`); await sleep(300);
    await restartApp();
    await openEdit(id, 'tab=media&chat=0');
    await until(`return !!${mediaButton}`);
    await show();
    const again = await until(`const t = dlg()?.querySelector('[data-testid=preview-marks]')?.innerText || ''; return t.includes('0:02') && t.includes('0:06') && t`, 8000)
      .catch(async () => { throw new Error('重开以后入出点没了：' + await run(`return dlg()?.querySelector('[data-testid=preview-marks]')?.innerText || '（没有入出点那一行）'`)); });
    await run(`esc()`); await sleep(300);
    return `标了 ${shown.replace(/\s+/g, ' ').slice(0, 40)}；重开后 ${again.replace(/\s+/g, ' ').slice(0, 40)}`;
  });

  await check('导出：480P 和各帧率真导出来（ffprobe 量宽高和帧率）；换导出文件夹，文件就落到新文件夹', async () => {
    const id = await newDraft('B4帧率');
    await openEdit(id, 'tab=media&chat=0');
    await run(`[...document.querySelectorAll('button[aria-label$="加到播放头"]')].find((b) => b.getAttribute('aria-label').includes('样片')).click()`); await soon(`return (await inv('project_snapshot', { id: ${JSON.stringify(id)} })).project.tracks.some((t) => t.clips.some((c) => c.source.type === 'video'))`, 1500);
    const got = [];
    for (const [w, h, fps] of [[480, 854, 24], [720, 1280, 25], [1080, 1920, 50], [1080, 1920, 60]]) {
      const out = path.join(WORK, `帧率-${h}-${fps}.mp4`);
      await doExport(id, { output: out, width: w, height: h, fps, range: [0, 2000000] });
      const v = probe(out);
      ok(v.rate === `${fps}/1`, `要 ${fps}/1，量出 ${v.rate}`);
      ok(Math.min(v.w, v.h) === w, `短边要 ${w}，量出 ${v.w}×${v.h}`);
      got.push(`${v.w}×${v.h}@${v.fps}`);
    }
    const dir = path.join(WORK, '换了的导出夹'); fs.mkdirSync(dir);
    await run(`await inv('settings_set', { patch: { export: { dir: ${JSON.stringify(dir)} } } })`);
    const job = await doExport(id, { fps: 30, range: [0, 1000000] });
    ok(job.output.startsWith(dir), `没放进新文件夹：${job.output}`); exists(job.output, 1000);
    return got.join('，');
  });

  await check('导出码率：「更高」比「推荐」明显大；设置页选的默认编码、码率，导出框带上、真导出来就是它', async () => {
    const id = await newDraft('G1码率');
    await openEdit(id, 'tab=media&chat=0');
    await run(`[...document.querySelectorAll('button[aria-label$="加到播放头"]')].find((b) => b.getAttribute('aria-label').includes('样片')).click()`); await soon(`return (await inv('project_snapshot', { id: ${JSON.stringify(id)} })).project.tracks.some((t) => t.clips.some((c) => c.source.type === 'video'))`, 1500);
    const rate = {};
    for (const q of ['normal', 'high']) {
      const out = path.join(WORK, `码率-${q}.mp4`);
      await doExport(id, { output: out, width: 1080, height: 1920, fps: 30, range: [0, 4000000], quality: q });
      rate[q] = bitrate(out).bps;
    }
    ok(rate.high > rate.normal * 1.25, `「更高」码率 ${(rate.high / 1e6).toFixed(2)} Mbps 没比「推荐」${(rate.normal / 1e6).toFixed(2)} Mbps 明显大（该是 1.6 倍上下）`);
    await nav('#/home?settings=general'); await soon(`return !!document.querySelector('[role=radiogroup][aria-label="编码"]') && !!document.querySelector('[role=radiogroup][aria-label="码率"]')`, 800);
    const pick = (group, label) => run(`const g = document.querySelector('[role=radiogroup][aria-label="${group}"]'); const b = [...(g?.querySelectorAll('[role=radio]') ?? [])].find((x) => x.innerText.trim() === '${label}'); if (!b) return false; b.click(); return true`);
    ok(await pick('编码', 'HEVC') && await pick('码率', '更高'), '设置页没有「编码」「码率」两组');
    const st = await until(`const s = (await inv('settings_get')).export; return s.codec === 'hevc' && s.quality === 'high' && s`, 10000);
    await run(`esc()`); await sleep(400);
    try {
      await nav('#/home'); await nav(`#/edit/${id}?export=1&chat=0`); await ready();
      await soon(`return document.querySelector('#ex-q')?.value === 'high' && document.querySelector('#ex-codec')?.value === 'hevc'`, 800);
      const sel = await run(`return { q: document.querySelector('#ex-q')?.value, c: document.querySelector('#ex-codec')?.value }`);
      ok(sel.q === 'high' && sel.c === 'hevc', '导出框没带上设置里的默认：' + JSON.stringify(sel));
      await run(`const el = document.querySelector('#ex-res'); Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set.call(el, '1080p'); el.dispatchEvent(new Event('change', { bubbles: true }))`);
      await run(`dlg().querySelector('button[type=submit]').click()`);
      const txt = await until(`const t = dlg()?.innerText || T(); return /导出好了|没导出来/.test(t) && t`, 300000);
      ok(/导出好了/.test(txt), '导出没成：' + txt.slice(0, 200));
      const f = pathOf(txt) || pathOf(txt + '\n');
      exists(f, 1000);
      const b = bitrate(f), secs = Number(spawnSync(FF('ffprobe'), ['-v', 'error', '-show_entries', 'format=duration', '-of', 'csv=p=0', f], { encoding: 'utf8' }).stdout) || 0;
      ok(b.codec === 'hevc', `设置里选的 HEVC，导出来是 ${b.codec}`);
      ok(b.bps > rate.normal * 0.8, `设置里选的「更高」没用上：HEVC ${(b.bps / 1e6).toFixed(2)} Mbps，H.264 推荐 ${(rate.normal / 1e6).toFixed(2)} Mbps（推荐档的 HEVC 该是 0.6 倍上下）`);
      return `H.264 推荐 ${(rate.normal / 1e6).toFixed(2)} / 更高 ${(rate.high / 1e6).toFixed(2)} Mbps；设置 ${st.codec}+${st.quality} → 导出 ${b.codec} ${(b.bps / 1e6).toFixed(2)} Mbps（${secs.toFixed(1)} 秒）`;
    } finally {
      await run(`esc()`).catch(() => {});
      await run(`await inv('settings_set', { patch: { export: { codec: 'h264', quality: 'normal' } } })`);
    }
  });

  await check('低清代理：导一段大视频 → 后台做好代理 → 拖动时出的帧来自代理 → 停下来那帧是原片（开发版的预览抓帧命令看画面）', async () => {
    const big = path.join(WORK, '大视频.mp4');
    const mk = spawnSync(FF('ffmpeg'), ['-v', 'error', '-y', '-f', 'lavfi', '-i', 'color=c=gray:s=2560x1440:r=30:d=3', '-vf', "geq=lum='255*lt(mod(X,4),2)':cb=128:cr=128", '-c:v', 'libx264', '-crf', '6', '-pix_fmt', 'yuv420p', big], { encoding: 'utf8' });
    ok(mk.status === 0, '做不出大视频：' + mk.stderr);
    const id = await newDraft('G1代理', false);
    await run(`await inv('edit_apply', { id: ${JSON.stringify(id)}, ops: [{ op: 'set_project', path: '/stage/width', value: 2560 }, { op: 'set_project', path: '/stage/height', value: 1440 }] })`, 30);
    const items = await run(`return await inv('media_import', { id: ${JSON.stringify(id)}, paths: [${JSON.stringify(big)}] })`, 60);
    const m = items.find((x) => x.kind === 'video');
    ok(m && m.width === 2560, '大视频没导进来：' + JSON.stringify(items));
    const main = (await project(id)).tracks.find((t) => t.main);
    const clip = { start: 0, src_in: 0, src_out: 3000000, source: { type: 'video', path: m.path, duration: m.duration ?? 3000000 } };
    await run(`await inv('edit_apply', { id: ${JSON.stringify(id)}, ops: [{ op: 'insert_clip', track: ${JSON.stringify(main.id)}, at: 0, clip: ${JSON.stringify(clip)} }] })`, 30);
    const find = (d) => { for (const e of fs.readdirSync(d, { withFileTypes: true })) { const f = path.join(d, e.name); if (e.isDirectory()) { const r = find(f); if (r) return r; } else if (f.includes(`${path.sep}.yunxin${path.sep}proxy${path.sep}`) && f.endsWith('.mp4')) return f; } return null; };
    const t0 = Date.now();
    let proxy;
    for (;;) { proxy = find(HOME); if (proxy) break; ok(Date.now() - t0 < 120000, '两分钟了代理还没做好'); await sleep(1000); }
    for (let last = -1; ; await sleep(1000)) { const n = fs.statSync(proxy).size; if (n === last && n > 0) break; last = n; }
    const pv = probe(proxy);
    ok(Math.min(pv.w, pv.h) === 540, `代理不是短边 540：${pv.w}×${pv.h}`);
    await openEdit(id, 'tab=media&chat=0'); await attach(id); await sleep(2500);
    const still = await grabFrame(id, { at: 1000000, long: 2560 });
    const scrub = await grabFrame(id, { at: 1000000, long: 2560, scrub: true });
    const again = await grabFrame(id, { at: 1000000, long: 2560 });
    const [a, b, c] = [still, scrub, again].map(sharpOf);
    ok(a > 60, `停着的帧细条纹没了（相邻差 ${a.toFixed(1)}），不是原片`);
    ok(b < a / 3, `拖动的帧跟原片一样清楚（相邻差 ${b.toFixed(1)}，原片 ${a.toFixed(1)}），没走代理`);
    ok(Math.abs(meanOf(scrub) - meanOf(still)) < 25, `代理的帧亮度差太多：${meanOf(scrub).toFixed(0)} / ${meanOf(still).toFixed(0)}`);
    ok(Math.abs(c - a) < 3, `拖完停下来又是原片：相邻差 ${c.toFixed(1)}，第一次 ${a.toFixed(1)}`);
    await nav(`#/edit/${id}?tab=media&chat=0&settings=general`);
    await attach(id);
    const toggle = (label) => run(`const sw = document.querySelector('[role=switch][aria-label="${label}"]'); if (!sw) throw Error('没有开关：${label}'); sw.click()`);
    try {
      await toggle('预览代理');
      await until(`return !(await inv('settings_get')).preview.proxyOn && !document.querySelector('[role=radiogroup][aria-label="代理清晰度"]')`);
      const off = sharpOf(await grabFrame(id, { at: 1000000, long: 2560, scrub: true }));
      ok(Math.abs(off - a) < 3, '代理关掉后还在读旧文件');
      await toggle('预览代理');
      await until(`return !!document.querySelector('[role=radiogroup][aria-label="代理清晰度"]')`);
      for (const size of [720, 1080]) {
        await pickSeg(['代理清晰度'], size + 'p');
        await until(`return (await inv('settings_get')).preview.proxySize === ${size}`);
        const f = proxy.replace(/\.mp4$/, '-' + size + 'p.mp4');
        const stop = Date.now() + 90000;
        while (!fs.existsSync(f)) { ok(Date.now() < stop, '没做出代理 ' + size); await sleep(300); }
        const p = probe(f);
        ok(Math.min(p.w, p.h) === size, '代理清晰度没跟着设置变');
      }
      await toggle('精细预览');
      await until(`return !(await inv('settings_get')).preview.finePreview && !(await inv('preview_render', {action:'status'})).available`);
      await toggle('精细预览');
      await until(`return !!B('渲染播放头附近')`);
      await click('渲染播放头附近');
      const fine = await until(`const s = await inv('preview_render', {action:'status'}); return ['ready','failed'].includes(s.state) && s`, 90000);
      ok(fine.ready > 0 && fine.ready === fine.total && fine.state === 'ready', '精细预览失败：' + JSON.stringify(fine));
      await click('清除预览缓存');
      await until(`return (await inv('preview_render', {action:'status'})).state === 'idle'`);
      const retimed = await run(`const id = ${JSON.stringify(id)};
        await inv('preview_seek', {id, at:1050000});
        await inv('edit_apply', {id, ops:[{op:'set_project',path:'/stage/fps',value:{num:25,den:1}}]});
        ev('preview:state').length = 0;
        const r = await inv('preview_render', {action:'render'});
        await inv('preview_render', {action:'cancel'});
        return r`);
      ok(retimed.total === 25, '改帧率后精细预览还按旧帧率渲染');
      await until(`return ev('preview:state').some((s) => s.id === ${JSON.stringify(id)} && s.pos === 1050000)`);
    } finally {
      await run(`await inv('settings_set', {patch:{preview:{proxyOn:true,proxySize:540,finePreview:true}}}); esc()`);
    }
    return `代理 ${pv.w}×${pv.h}（${((Date.now() - t0) / 1000).toFixed(0)} 秒做好）；相邻差：停着 ${a.toFixed(1)}，拖动 ${b.toFixed(1)}，再停 ${c.toFixed(1)}`;
  });

  await check('对比原片：按住 ⇧D 预览画面真变回没调过的样子，松开回来（开发版的预览抓帧命令看画面）', async () => {
    const id = await newDraft('G1对比');
    await openEdit(id, 'tab=media&chat=0');
    await run(`[...document.querySelectorAll('button[aria-label$="加到播放头"]')].find((b) => b.getAttribute('aria-label').includes('样片')).click()`); await soon(`return (await inv('project_snapshot', { id: ${JSON.stringify(id)} })).project.tracks.some((t) => t.clips.some((c) => c.source.type === 'video'))`, 1500);
    const c = (await project(id)).tracks.flatMap((t) => t.clips).find((x) => x.source.type === 'video');
    ok(c, '样片没放上去');
    await run(`await inv('edit_apply', { id: ${JSON.stringify(id)}, ops: [{ op: 'set', clip: ${JSON.stringify(c.id)}, path: '/visual/adjust/brightness', value: -0.6 }] })`, 30);
    await attach(id); await sleep(800);
    const at = c.start + 1000000;
    const dim = meanOf(await grabFrame(id, { at }));
    const key = (type) => run(`window.dispatchEvent(new KeyboardEvent('${type}', { code: 'KeyD', key: 'D', shiftKey: true, bubbles: true }))`);
    await key('keydown'); await sleep(600);
    const orig = meanOf(await grabFrame(id, { at }));
    await key('keyup'); await sleep(600);
    const back = meanOf(await grabFrame(id, { at }));
    ok(orig > dim + 15, `按住 ⇧D 画面没变回原片：调暗的 ${dim.toFixed(0)}，按住时 ${orig.toFixed(0)}`);
    ok(Math.abs(back - dim) < 3, `松开没回来：${back.toFixed(0)}，调暗的是 ${dim.toFixed(0)}`);
    return `平均亮度：调暗 ${dim.toFixed(0)} → 按住 ⇧D ${orig.toFixed(0)} → 松开 ${back.toFixed(0)}`;
  });

  await check('花字：文本页点一个花字，时间线上放上带花字的字，导出的画面真是那个花字（鎏金：金色）', async () => {
    const arts = await run(`return (await inv('library_list', { tab: 'text' })).filter((x) => !x.ref.startsWith('text:'))`);
    const gold = arts.find((x) => x.ref === 'gold');
    ok(gold, '文本页没有花字「鎏金」：' + arts.map((x) => x.ref).join(','));
    const id = await newDraft('G1花字', false);
    await openEdit(id, 'tab=text&chat=0');
    await click(`「${gold.name}」加到播放头`); await sleep(1200);
    const t = (await project(id)).tracks.flatMap((x) => x.clips).find((x) => x.source.type === 'text');
    ok(t && t.source.word_art === 'gold', '时间线上没有带「鎏金」花字的字：' + JSON.stringify(t?.source));
    const out = path.join(WORK, '花字.mp4');
    await doExport(id, { output: out, width: 540, height: 960, fps: 30, range: [0, 2000000] });
    const png = path.join(WORK, '花字.png');
    spawnSync(FF('ffmpeg'), ['-v', 'error', '-y', '-ss', '1', '-i', out, '-frames:v', '1', png]);
    const d = spawnSync(FF('ffmpeg'), ['-v', 'error', '-i', png, '-f', 'rawvideo', '-pix_fmt', 'rgb24', '-'], { maxBuffer: 1 << 26 }).stdout;
    let warm = 0, lit = 0;
    for (let i = 0; i + 2 < d.length; i += 3) if (Math.max(d[i], d[i + 1], d[i + 2]) > 120) { lit++; if (d[i] - d[i + 2] > 60) warm++; }
    ok(lit > 300 && warm > lit * 0.3, `导出的字不是金色：亮点 ${lit}，偏金的 ${warm}`);
    return `亮点 ${lit}，偏金的 ${warm}`;
  });

  await check('菜单「使用帮助」弹出帮助页，快捷键清单读自按键文件', async () => {
    await run(`window.__TAURI__.event.emit('menu', { action: 'help' })`);
    const t = await until(`return dlg()?.getAttribute('aria-label') === '使用帮助' && dlg().innerText`, 10000);
    ok(/拖素材/.test(t), t.slice(0, 120));
    const rows = await run(`return document.querySelectorAll('[role=dialog] dt').length`);
    ok(rows >= 30, `快捷键只显示 ${rows} 行（表有 34 行）`);
  });

  await check('历史版本：改几下自动出版本，列表写着差在哪、有小封面；恢复旧版本先问一句，时间线跟着变；撤销回到新的', async () => {
    const id = await newDraft('B4历史'); const sid = JSON.stringify(id);
    for (let i = 0; i < 4 && await run(`return !!dlg()`); i++) { await run(`esc()`); await sleep(300); }
    await openEdit(id, 'tab=media&chat=0');
    const list = () => run(`return await inv('history_list', { id: ${sid} })`, 30);
    const ids = (p) => p.tracks.flatMap((t) => t.clips.map((c) => c.id)).sort();
    const shown = (want) => until(`return JSON.stringify([...document.querySelectorAll('.ed-row [data-clip-id]')].map((e) => e.dataset.clipId).sort()) === ${JSON.stringify(JSON.stringify(want))}`, 15000)
      .catch(async () => { throw new Error(`时间线上的片段不对：要 ${want}，显示 ${await run(`return [...document.querySelectorAll('.ed-row [data-clip-id]')].map((e) => e.dataset.clipId).sort().join(',')`)}`); });
    await run(`[...document.querySelectorAll('button[aria-label$="加到播放头"]')].find((b) => b.getAttribute('aria-label').includes('样片')).click()`);
    await until(`return (await inv('history_list', { id: ${sid} })).length >= 1`, 15000);
    await sleep(1800);
    const p1 = await project(id);
    ok(ids(p1).length === 1, '样片没放上去：' + ids(p1));
    const snap1 = (await list())[0].snap;
    await sleep(2000);
    await run(`await inv('edit_apply', { id: ${sid}, ops: [{ op: 'add_track', kind: 'caption', id: 't_his' }, { op: 'add_cue', track: 't_his', cue: { start: 0, end: 1500000, text: '第二版' } }] })`);
    await sleep(2000);
    const c = p1.tracks.flatMap((t) => t.clips)[0];
    await run(`await inv('edit_apply', { id: ${sid}, ops: [{ op: 'split', clip: ${JSON.stringify(c.id)}, at: ${Math.round(c.start + c.len / 2)} }] })`);
    const all = await until(`const l = await inv('history_list', { id: ${sid} }); return l.length >= 3 && l`, 15000);
    const p3 = await project(id);
    ok(ids(p3).length === 3, '第三版应是 2 段画面 + 1 条字幕：' + ids(p3));
    const v1 = all.find((x) => x.snap === snap1);
    ok(v1 && v1.summary === '比现在少 1 个片段、少 1 条字幕', '第一版的差别写得不对：' + JSON.stringify(v1));
    ok(all.filter((x) => x.reason === '编辑中自动存').length >= 2, '编辑中没自动存：' + all.map((x) => x.reason));
    const pk = await run(`return await inv('history_peek', { id: ${sid}, snap: ${JSON.stringify(snap1)} })`, 90);
    ok(pk.poster, '小封面没画出来'); exists(pk.poster, 500);

    await click('历史版本');
    await until(`return document.querySelectorAll('[data-snap]').length >= 3`, 15000);
    await until(`return !!document.querySelector('[data-snap="${snap1}"] img')`, 90000);
    const row = await run(`return document.querySelector('[data-snap="${snap1}"]').innerText.replace(/\\n+/g, ' ')`);
    ok(row.includes('少 1 个片段') && row.includes('编辑中自动存'), '列表那一行：' + row);
    await run(`document.querySelector('[data-snap="${snap1}"] [data-restore]').click()`); await sleep(400);
    const ask = await run(`return document.querySelector('[data-confirm]')?.innerText || ''`);
    ok(/现在的样子会先存成一个版本/.test(ask), '恢复前没问：' + ask);
    await click('确定恢复');
    await until(`return !document.querySelector('[data-snap]')`, 15000)
      .catch(async () => { throw new Error('恢复后面板没关：' + await run(`return document.querySelector('[role=alert]')?.innerText || '（没有报错）'`)); });
    const back = await project(id);
    ok(JSON.stringify(ids(back)) === JSON.stringify(ids(p1)), `恢复后草稿不是第一版：${ids(back)}`);
    await shown(ids(p1));
    const kept = await list();
    ok(kept.some((x) => x.summary === '比现在多 1 个片段、多 1 条字幕'), '恢复前的样子没留成版本：' + kept.map((x) => `${x.reason}:${x.summary}`).join(' | '));

    await click('撤销（⌘Z）');
    await until(`return (await inv('project_open', { id: ${sid} })).project.tracks.flatMap((t) => t.clips).length === 3`, 15000);
    await shown(ids(p3));
    return `${all.length} 个版本；第一版：${v1.summary}；小封面 ${fs.statSync(pk.poster).size} 字节`;
  });
  await check('设置 → 本地配音保存目录后仍须授权运行程序（F5）', async () => {
    await nav('#/home?settings=ai'); await sleep(800);
    for (const [label, key] of [['本地配音程序目录', 'home'], ['声音库目录', 'voices']]) {
      const dir = path.join(WORK, key);
      await until(`return !!document.querySelector('[data-testid=clone-voice] input[aria-label="${label}"]')`);
      await run(`const i = document.querySelector('[data-testid=clone-voice] input[aria-label="${label}"]'); type(i, ${JSON.stringify(dir)}); i.dispatchEvent(new FocusEvent('focusout', { bubbles: true }))`);
      await until(`return (await inv('settings_get')).localVoice?.${key} === ${JSON.stringify(dir)}`, 10000);
    }
    ok(await run(`const v = (await inv('settings_get')).localVoice; return !!v && v.enabled === false`), '设置目录后不应直接运行配音程序');
    await run(`await inv('settings_set', { patch: { localVoice: null } })`); await run(`esc()`);
  });

  const J = JSON.stringify;
  const dirOf = (id) => run(`return (await inv('project_list', { covers: false })).find((x) => x.id === ${J(id)}).dir`);
  const clickTop = async (label) => { ok(await run(`const b = [...[...document.querySelectorAll('[role=dialog]')].at(-1).querySelectorAll('button')].find((x) => x.innerText.trim() === ${J(label)}); if (!b) return false; b.click(); return true`), `弹窗里没有「${label}」`); await sleep(500); };

  await check('草稿文件夹：新建、改名、「移到…」放进去又移出来；有草稿的删不了、空的能删；只是记录，草稿文件夹在硬盘上不挪', async () => {
    const d = await run(`return await inv('project_create', { name: 'G2文件夹里的' })`);
    await home();
    await click('新建文件夹');
    await run(`type(document.querySelector('input[aria-label=文件夹名]'), '门店')`); await clickTop('建好');
    await click('文件夹「门店」更多操作'); await click('重命名');
    await run(`type(document.querySelector('input[aria-label=文件夹名]'), '门店视频')`); await clickTop('改好了');
    const select = `document.querySelector('input[aria-label="选择草稿「G2文件夹里的」"]')`;
    await run(`${select}.click()`);
    await until(`return !!B('删除选中的 1 个')`);
    await run(`${select}.closest('li').dispatchEvent(new MouseEvent('contextmenu', { button: 2, bubbles: true, cancelable: true, clientX: innerWidth - 4, clientY: innerHeight - 4 }))`);
    await until(`const r = document.querySelector('[role=menu]')?.getBoundingClientRect(); return r && r.right <= innerWidth && r.bottom <= innerHeight && r.left >= 0 && r.top >= 0`);
    ok(await run(`return ${select}.checked`), '右键意外改变了选择');
    ok(await run(`const b = [...document.querySelectorAll('[role=menuitem]')].find(x => x.innerText.trim() === '移到…');
      if (!b) return false; b.click(); return true`), '右键菜单里没有「移到…」');
    await clickTop('门店视频');
    const fl = await run(`return await inv('folder_list')`);
    const f = fl.folders.find((x) => x.name === '门店视频'); ok(f && fl.placed[d.id] === f.id, '没放进去：' + JSON.stringify(fl));
    await until(`return !${select} && !B('删除选中的 1 个')`, 4000);
    await click('打开文件夹「门店视频」');
    ok(await run(`return !!document.querySelector('a[aria-label="打开「G2文件夹里的」"]')`), '文件夹里没列出来');
    ok((await dirOf(d.id)) === d.dir && fs.existsSync(path.join(d.dir, 'project.yxproj')), '草稿文件夹被挪了');
    await click('回到本地草稿');
    await click('文件夹「门店视频」更多操作'); await click('删除文件夹');
    const no = await until(`const m = T().match(/还有 1 个草稿[^\\n]*/); return m && m[0]`, 5000);
    ok((await run(`return (await inv('folder_list')).folders.length`)) === 1, '有草稿的文件夹被删了');
    await click('打开文件夹「门店视频」'); await click('「G2文件夹里的」更多操作'); await click('移到…'); await clickTop('不放文件夹（最外面）');
    ok(!(await run(`return (await inv('folder_list')).placed[${J(d.id)}]`)), '没移出来');
    await click('回到本地草稿'); await click('文件夹「门店视频」更多操作'); await click('删除文件夹');
    await until(`return (await inv('folder_list')).folders.length === 0`, 5000);
    ok(await run(`return !!document.querySelector('a[aria-label="打开「G2文件夹里的」"]')`), '删了空文件夹，草稿没回到最外面');
    return no;
  });

  await check('打包搬家：先报大小；打成 zip 不覆盖；删掉原素材再打开包，素材全找得到、导得出一帧；能换名字打开；找不到的素材只列出来', async () => {
    const src = path.join(WORK, '搬家素材/原片.mp4');
    fs.mkdirSync(path.dirname(src), { recursive: true }); fs.copyFileSync(SAMPLE, src);
    const id = await run(`return (await inv('project_create', { name: 'G2搬家' })).id`);
    await run(`await inv('media_import', { id: ${J(id)}, paths: [${J(src)}] })`, 60);
    await openEdit(id);
    await run(`[...document.querySelectorAll('button[aria-label$="加到播放头"]')].find((b) => b.getAttribute('aria-label').includes('原片')).click()`); await sleep(1500);
    await run(`await inv('edit_apply', { id: ${J(id)}, ops: [{ op: 'add_track', kind: 'caption', id: 't_cap' }, { op: 'add_cue', track: 't_cap', cue: { start: 0, end: 1500000, text: '搬家了' } }] })`, 30);
    await home();
    await click('「G2搬家」更多操作'); await click('打包这个草稿');
    const plan = await until(`return document.querySelector('[data-testid=pack-plan]')?.innerText`, 20000);
    ok(/一共 \d+ 个文件，[\d.]+ (KB|MB|GB)/.test(plan) && /其中 1 个在草稿外面/.test(plan), '没先报大小：' + plan);
    ok(await run(`return !!B('选放哪，开始打包')`), '没有开始打包的按钮'); await run(`esc()`); await sleep(400);
    const into = path.join(WORK, '包'); fs.mkdirSync(into, { recursive: true });
    const p1 = await run(`return await inv('pack_start', { id: ${J(id)}, dir: ${J(into)}, zip: true })`, 180);
    const p2 = await run(`return await inv('pack_start', { id: ${J(id)}, dir: ${J(into)}, zip: true })`, 180);
    ok(p1.path !== p2.path && fs.existsSync(p1.path) && fs.existsSync(p2.path), '第二次把第一次的盖了：' + p1.path + ' / ' + p2.path);
    ok(fs.readdirSync(into).length === 2, '包的文件夹里有多余的：' + fs.readdirSync(into));
    fs.rmSync(src);
    const miss = await run(`return (await inv('pack_plan', { id: ${J(id)} })).missing`);
    ok(miss.includes(src), '原草稿的素材删了，打包前没列出来：' + miss);
    await click('打开打包的草稿');
    ok(await run(`return !!B('选 zip 文件') && !!B('选文件夹')`), '打开包的框不对'); await run(`esc()`);
    const o = await run(`return await inv('pack_open', { path: ${J(p1.path)} })`, 180);
    ok(o.name === 'G2搬家 2' && !o.missing.length, '打开的不对：' + JSON.stringify(o));
    const nd = await dirOf(o.id); const p = await project(o.id);
    const paths = p.tracks.flatMap((t) => t.clips).map((c) => c.source.path).filter(Boolean);
    ok(paths.length && paths.every((x) => !path.isAbsolute(x) && fs.existsSync(path.resolve(nd, x))), '包里的素材找不到：' + paths);
    const media = await run(`return (await inv('media_list', { id: ${J(o.id)} })).map((m) => m.path)`);
    ok(media.length === 1 && media[0].startsWith(nd) && fs.existsSync(media[0]), '素材栏没换成新位置：' + media);
    const cover = await run(`return await inv('export_cover', { id: ${J(o.id)}, t_us: 2000000, path: ${J(path.join(WORK, '搬家一帧.jpg'))} })`, 120);
    exists(cover, 5000);
    const yavg = (f) => Number(/YAVG=([\d.]+)/.exec(spawnSync(FF('ffmpeg'), ['-v', 'error', '-i', f, '-frames:v', '1', '-vf', 'signalstats,metadata=print:file=-', '-f', 'null', '-'], { encoding: 'utf8' }).stdout || '')?.[1] ?? 0);
    const y = yavg(cover);
    const dark = await run(`try { return await inv('export_cover', { id: ${J(id)}, t_us: 2000000, path: ${J(path.join(WORK, '原草稿一帧.jpg'))} }) } catch (e) { return '' }`, 120);
    const yd = dark ? yavg(dark) : 0;
    ok(y > 30 && y > yd + 20, `导出的一帧像是没找到素材：打开的包 YAVG ${y}，素材没了的原草稿 ${yd}`);
    const o2 = await run(`return await inv('pack_open', { path: ${J(p1.path)}, name: '搬过来的' })`, 180);
    ok(o2.name === '搬过来的' && o2.id !== o.id, '换名字打开不对：' + JSON.stringify(o2));
    return `包 ${(fs.statSync(p1.path).size / 1e6).toFixed(1)} MB；${paths.join('、')}；一帧平均亮度 ${y.toFixed(0)}（素材没了的原草稿 ${yd.toFixed(0)}）`;
  });

  await check('存储空间：每项写着多大；清掉只动缓存（素材、草稿不动）；开着的草稿跳过并说一声；历史版本要确认两次；清完还能重新做', async () => {
    const a = await newDraft('G2缓存', true), b = await newDraft('G2开着的', false);
    const [da, db] = [await dirOf(a), await dirOf(b)];
    const put = (f, n) => { fs.mkdirSync(path.dirname(f), { recursive: true }); fs.writeFileSync(f, Buffer.alloc(n, 1)); };
    for (const d of [da, db]) { put(path.join(d, '.yunxin/proxy/x.mp4'), 300000); put(path.join(d, '.yunxin/matte/m.mp4'), 20000); put(path.join(d, '.yunxin/try/t.wav'), 5000); }
    ok(await run(`return await inv('history_snapshot', { id: ${J(a)}, reason: '测试' })`), '历史版本没存上');
    const half = path.join(HOME, 'data/movies/导出/.半截.mp4.yx-parts/c000000000.mp4'); put(half, 40000);
    fs.writeFileSync(path.join(path.dirname(half), 'signature.txt'), 'yunxin-export 1\nVideoSettings { test }\nframes=1\nkey=test\n');
    await nav('#/home'); await nav(`#/edit/${b}?chat=0&settings=storage`); await ready();
    const page = await until(`const t = dlg()?.innerText || ''; return /低清代理/.test(t) && /历史版本/.test(t) && /模型包/.test(t) && t`, 15000);
    ok(/低清代理\s*\d+ KB/.test(page) && /素材和草稿本身不会动/.test(page), '没写多大：' + page.slice(0, 300));
    await click('清掉低清代理'); await clickTop('清掉');
    const said = await until(`return document.querySelector('[data-testid=storage-said]')?.innerText`, 15000);
    ok(/已跳过\s*「G2开着的」/.test(said), '开着的草稿没说：' + said);
    ok(!fs.existsSync(path.join(da, '.yunxin/proxy')) && fs.existsSync(path.join(db, '.yunxin/proxy/x.mp4')), '代理清得不对');
    ok(fs.existsSync(SAMPLE_COPY) && fs.existsSync(path.join(da, 'project.yxproj')) && fs.existsSync(path.join(da, 'media.json')), '素材或草稿被动了');
    await click('清掉历史版本'); await clickTop('清掉');
    ok(await run(`return [...document.querySelectorAll('[role=dialog]')].at(-1).getAttribute('aria-label')`) === '真的清掉「历史版本」？', '历史版本没问第二次');
    await clickTop('确定清掉'); await sleep(800);
    ok(!fs.existsSync(path.join(da, '.yunxin/versions')), '历史版本没清');
    ok(await run(`return await inv('history_snapshot', { id: ${J(a)}, reason: '清完再存' })`), '清完存不了新版本');
    await click('清掉导出没做完的半截'); await clickTop('清掉'); await sleep(500);
    ok(!fs.existsSync(path.dirname(half)), '半截没清');
    await click('清掉抠像、美型算好的数据'); await clickTop('清掉'); await sleep(500);
    ok(!fs.existsSync(path.join(da, '.yunxin/matte')) && fs.existsSync(path.join(db, '.yunxin/matte/m.mp4')), '算好的数据清得不对');
    await click('清掉缩略图、波形、小封面'); await clickTop('清掉'); await sleep(500);
    const th = await run(`return (await inv('media_thumbs', { path: ${J(SAMPLE_COPY)}, count: 1, maxW: 160, maxH: 160 })).path`, 60);
    exists(th, 500);
    const code = await run(`try { await inv('cache_clear', { cat: 'models' }); return 'ok' } catch (e) { return e.code }`);
    ok(code === 'denied', '模型包不确认两次也清了：' + code);
    const left = await run(`return (await inv('cache_usage')).map((p) => p.id + ' ' + p.bytes).join('，')`);
    await run(`esc()`);
    return said + '｜剩：' + left;
  });

  await check('我的收藏：素材、贴纸、音效都能点☆；「收藏」页签在最前、按种类分组、能加到时间线；重开软件、换个草稿还在；素材文件没了灰着写「找不到了」、能拿掉', async () => {
    const clip = path.join(WORK, '收藏的样片.mp4'); fs.copyFileSync(SAMPLE, clip);
    const id = await run(`return (await inv('project_create', { name: 'G2收藏' })).id`);
    await run(`await inv('media_import', { id: ${J(id)}, paths: [${J(clip)}] })`, 60);
    await openEdit(id);
    const first = await run(`return document.querySelector('[role=tablist] [role=tab]')?.innerText`);
    ok(/收藏/.test(first), '收藏页签不在最前：' + first);
    await click('收藏「收藏的样片」');
    const favCount = () => run(`return (await inv('fav_list')).length`);
    const starOne = async (tab) => {
      await run(`document.querySelector('[data-tab=${tab}]').click()`);
      await soon(`return document.querySelector('[role=tab][data-tab=${tab}]')?.getAttribute('aria-selected') === 'true' && !!document.querySelector('button[aria-label^="收藏「"]')`, 800);
      const had = await favCount();
      const n = await run(`const b = document.querySelector('button[aria-label^="收藏「"]'); if (!b) return ''; b.click(); return b.getAttribute('aria-label').slice(3, -1)`); ok(n, tab + ' 页没有☆');
      await soon(`return (await inv('fav_list')).length > ${had}`, 600);
      return n;
    };
    const sticker = await starOne('sticker'), music = await starOne('audio');
    const favs = await run(`return (await inv('fav_list')).map((f) => f.kind)`);
    ok(favs.join() === 'audio,sticker,media', '收藏的不对：' + favs);
    ok(fs.existsSync(path.join(HOME, 'data/favorites.json')), '收藏没存在软件数据里');
    await restartApp();
    const other = await run(`return (await inv('project_create', { name: 'G2收藏换一个' })).id`);
    await openEdit(other, 'tab=fav&chat=0');
    const groups = await until(`const g = [...document.querySelectorAll('section[aria-label^="收藏的"] h3')].map((h) => h.innerText); return g.length === 3 && g`, 15000);
    ok(['音频', '贴纸', '素材'].every((g) => groups.includes(g)) && (await run(`return T().includes(${J(sticker)}) && T().includes(${J(music)})`)), '重开后收藏页不对：' + groups);
    await click(`「${sticker}」加到播放头`); await soon(`return (await inv('project_snapshot', { id: ${J(other)} })).project.tracks.some((t) => t.kind === 'sticker' && t.clips.length)`, 1200);
    ok((await project(other)).tracks.some((t) => t.kind === 'sticker' && t.clips.length), '从收藏加贴纸没加上');
    fs.rmSync(clip);
    await nav('#/home'); await openEdit(other, 'tab=fav&chat=0');
    ok(await until(`return T().includes('找不到了') && !!B('把「收藏的样片」从收藏里拿掉')`, 10000), '文件没了没显示找不到');
    await click('把「收藏的样片」从收藏里拿掉'); await soon(`return (await inv('fav_list')).length === 2`, 600);
    const after = await run(`return (await inv('fav_list')).map((f) => f.kind)`);
    ok(after.join() === 'audio,sticker', '拿掉以后不对：' + after);
    return `收藏 ${sticker}、${music}、样片；重开后分组 ${groups.join('/')}`;
  });

  const setSel = (sel, v) => run(`const el = document.querySelector(${J(sel)}); if (!el) return false; Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set.call(el, ${J(v)}); el.dispatchEvent(new Event('change', { bubbles: true })); return true`);
  const exportDlg = async (id) => { await nav('#/home'); await nav(`#/edit/${id}?export=1&chat=0`); await ready(); await until(`return !!dlg()?.querySelector('#ex-name')`, 15000); };
  const submitAndWait = async (pat = '/导出好了|没导出来|已经取消/', ms = 180000) => { await run(`dlg().querySelector('button[type=submit]').click()`); await sleep(400); return until(`const t = dlg()?.innerText || ''; return ${pat}.test(t) && t`, ms); };
  const keysRange = async () => { await run(`const k = (code, o = {}) => window.dispatchEvent(new KeyboardEvent('keydown', { code, bubbles: true, ...o })); k('KeyI'); k('ArrowRight', { shiftKey: true }); k('KeyO')`); await sleep(400); };
  const pickNext = (...paths) => fs.writeFileSync(PICK, paths.join('\n'));
  const kindTab = async (label) => { ok(await run(`const b = [...dlg().querySelectorAll('[role=radio]')].find((x) => x.innerText.trim() === ${J(label)}); if (!b) return false; b.click(); return true`), `导出框没有「${label}」`); await sleep(400); };
  const mainOf = async (id) => (await project(id)).tracks.find((t) => t.main).id;
  const addOps = (id, ops) => run(`return (await inv('edit_apply', { id: ${J(id)}, ops: ${J(ops)} })).project`, 60);
  const makePdf = (file, n, heavy = false) => {
    const objs = ['<< /Type /Catalog /Pages 2 0 R >>', '']; const kids = [];
    let dots = ''; if (heavy) for (let k = 0; k < 800; k++) dots += `${(k * 37 % 100) / 100} ${(k * 53 % 100) / 100} ${(k * 71 % 100) / 100} rg ${(k * 13) % 290} ${(k * 29) % 1127} 9 9 re f\n`;
    for (let i = 0; i < n; i++) {
      const c = heavy ? dots : `${i % 3 === 0 ? 1 : 0} ${i % 3 === 1 ? 1 : 0} ${i % 3 === 2 ? 1 : 0} rg 50 50 200 300 re f`;
      kids.push(`${objs.length + 1} 0 R`);
      objs.push(`<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 ${heavy ? 1137 : 400}] /Contents ${objs.length + 2} 0 R >>`, `<< /Length ${c.length} >>\nstream\n${c}\nendstream`);
    }
    objs[1] = `<< /Type /Pages /Kids [${kids.join(' ')}] /Count ${n} >>`;
    let out = '%PDF-1.4\n'; const offs = [];
    objs.forEach((o, i) => { offs.push(out.length); out += `${i + 1} 0 obj\n${o}\nendobj\n`; });
    const xref = out.length;
    out += `xref\n0 ${objs.length + 1}\n0000000000 65535 f \n${offs.map((o) => `${String(o).padStart(10, '0')} 00000 n \n`).join('')}trailer\n<< /Size ${objs.length + 1} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF\n`;
    fs.writeFileSync(file, out);
  };
  let i2 = null;
  const i2Draft = async () => {
    if (i2) return i2;
    const id = await newDraft('I2导出');
    await openEdit(id, 'tab=media&chat=0');
    await run(`[...document.querySelectorAll('button[aria-label$="加到播放头"]')].find((b) => b.getAttribute('aria-label').includes('样片')).click()`); await soon(`return (await inv('project_snapshot', { id: ${JSON.stringify(id)} })).project.tracks.some((t) => t.clips.some((c) => c.source.type === 'video'))`, 1500);
    await addOps(id, [{ op: 'add_track', kind: 'caption', id: 't_cap' }, { op: 'add_cue', track: 't_cap', cue: { start: 0, end: 1500000, text: '你好' } }]);
    return (i2 = id);
  };

  await check('名字（I2）：自用版叫「帧穗 SpicaCut」（app_info、窗口标题）', async () => {
    const r = await run(`return [(await inv('app_info')).name, await window.__TAURI__.window.getCurrentWindow().title()]`);
    ok(r[0] === '帧穗 SpicaCut' && r[1] === '帧穗 SpicaCut', '名字不对：' + r);
    return r.join(' / ');
  });

  await check('导出框（I2）：帧率表照现版 23.976–120；选 23.976、59.94、120 真导出来（ffprobe 量，分数一个数不差）', async () => {
    const id = await i2Draft(); await exportDlg(id);
    const list = await run(`return [...document.querySelectorAll('#ex-fps option')].map((o) => o.value)`);
    ok(list.join() === '23.976,24,25,29.97,30,48,50,59.94,60,120', '帧率表不对：' + list);
    await keysRange();
    const got = [];
    for (const [f, want] of [['23.976', '24000/1001'], ['59.94', '60000/1001'], ['120', '120/1']]) {
      await setSel('#ex-res', '480p'); await setSel('#ex-fps', f);
      const t = await submitAndWait();
      ok(/导出好了/.test(t), `${f}：${t.replace(/\n+/g, ' | ').slice(0, 200)}`);
      const v = probe(pathOf(t)); ok(v.rate === want, `要 ${f}（${want}），量出 ${v.rate}`);
      got.push(`${f}→${v.rate}（${v.w}×${v.h}）`);
      await click('再导一个');
    }
    return got.join('，');
  });

  await check('导出框（I2）：透明视频三种都能选；选 ProRes 先说文件最多多大、编码那格藏起来、存 .mov；真导出来带透明（ffprobe 看像素格式）；乱配的外壳拒', async () => {
    const id = await i2Draft(); await exportDlg(id);
    const opts = await run(`return [...document.querySelectorAll('#ex-alpha option')].map((o) => o.value)`);
    ok(opts.join() === ',prores4444,hevc_alpha,vp9,png', '格式选项不对：' + opts);
    await keysRange();
    await setSel('#ex-res', '480p'); await setSel('#ex-alpha', 'prores4444'); await sleep(300);
    const warn = await run(`return document.querySelector('[data-testid=prores-size]')?.innerText || ''`);
    ok(/最多可能有 [\d.]+ (KB|MB|GB)/.test(warn), 'ProRes 没先说多大：' + warn);
    ok(await run(`return !document.querySelector('#ex-codec')`), '选了透明还能选编码（外壳会拒）');
    ok(await run(`return !!dlg().querySelector('[title$=".mov"]')`), '透明视频的文件名不是 .mov');
    const t = await submitAndWait();
    ok(/导出好了/.test(t), t.replace(/\n+/g, ' | ').slice(0, 200));
    const f = pathOf(t);
    const pf = spawnSync(FF('ffprobe'), ['-v', 'error', '-select_streams', 'v:0', '-show_entries', 'stream=codec_name,pix_fmt', '-of', 'csv=p=0', f], { encoding: 'utf8' }).stdout.trim();
    ok(/^prores,yuva/.test(pf), 'ProRes 没带透明：' + pf);
    await click('再导一个');
    await setSel('#ex-alpha', 'vp9'); await sleep(200);
    ok(await run(`return !!dlg().querySelector('[title$=".webm"]') && !document.querySelector('[data-testid=prores-size]')`), 'VP9 不是 .webm，或者还挂着 ProRes 的提醒');
    const bad = await run(`const out = []; for (const o of [{ alpha: 'vp9', codec: 'h264' }, { alpha: 'prores4444', output: ${J(path.join(WORK, 'x.mp4'))} }, { alpha: 'vp9', output: ${J(path.join(WORK, 'x.mov'))} }]) { try { await inv('export_start', { id: ${J(id)}, options: o }); out.push('收了') } catch (e) { out.push(e.code) } } return out`);
    ok(bad.every((c) => c === 'invalid'), '乱配的没拒：' + bad);
    return `${warn.replace(/\s+/g, '').slice(0, 50)}…｜${path.extname(f)} ${pf}`;
  });

  await check('导出框（I2）：剪辑工程四种纯文字（剪映、Premiere / 达芬奇、Final Cut、OpenTimelineIO，没有别家图标）；各自出文件、写着怎么打开；有打码的醒目提醒；字幕另存', async () => {
    const id = await newDraft('I2工程', false);
    const main = await mainOf(id);
    await addOps(id, [{ op: 'add_clip', track: main, clip: { id: 'c_mask', name: '打了码的', start: 0, src_in: 0, src_out: 2000000, source: { type: 'video', path: SAMPLE_COPY, duration: 41000000 }, face_mask: { from: 0, fps: 30, cell: 0.05, frames: [[{ x: 0.4, y: 0.3, w: 0.2, h: 0.15 }]], ok: true } } },
      { op: 'add_track', kind: 'caption', id: 't_cap' }, { op: 'add_cue', track: 't_cap', cue: { start: 0, end: 1500000, text: '你好' } }]);
    await exportDlg(id);
    await kindTab('剪辑工程');
    const labels = await run(`return [...document.querySelectorAll('#ex-nle option')].map((o) => o.value + '=' + o.textContent)`);
    ok(labels.join('|') === 'jianying=剪映草稿|premiere=Premiere / 达芬奇（XML）|fcpxml=Final Cut Pro（FCPXML）|otio=OpenTimelineIO', '选项不对：' + labels);
    ok(await run(`return dlg().querySelectorAll('form img').length === 0`), '选项里有图片（不放别家图标）');
    const out = [];
    for (const [v, ext, how] of [['premiere', '.xml', '达芬奇点「文件 › 导入 › 时间线」'], ['fcpxml', '.fcpxml', 'Final Cut 点「文件 › 导入 › XML」'], ['otio', '.otio', '「文件 › 导入 › OpenTimelineIO」']]) {
      await setSel('#ex-nle', v); await sleep(200);
      ok((await run(`return dlg().innerText`)).includes(how), `${v} 选的时候没写怎么打开`);
      await run(`dlg().querySelector('button[type=submit]').click()`);
      const ask = await until(`return dlg()?.querySelector('[data-testid=mask-ask]')?.innerText`, 10000);
      ok(ask.includes('打了码的'), `${v} 导之前没点名打了码的片段：` + ask);
      ok(await dlgBtn('知道了，仍然导出'), `${v} 没有「知道了，仍然导出」`);
      const t = await until(`const t = dlg()?.innerText || ''; return /做好了|没导出来/.test(t) && t`, 60000);
      ok(/工程做好了/.test(t), v + '：' + t.replace(/\n+/g, ' | ').slice(0, 200));
      const f = pathOf(t); exists(f, 100); ok(f.endsWith(ext), f);
      ok(t.includes(how) && t.includes('素材文件夹在旁边') && !t.includes('重新链接'), `${v} 做好后没写怎么打开、素材在哪：` + t.replace(/\n+/g, ' | '));
      const mask = await run(`return dlg().querySelector('[data-testid=mask-warning]')?.innerText || ''`);
      ok(/人脸打码带不过去/.test(mask) && /重新打/.test(mask), `${v} 打码没醒目提醒：` + mask);
      ok(v === 'fcpxml' ? !/字幕另存/.test(t) : /字幕另存在旁边/.test(t), `${v} 字幕那句不对`);
      out.push(path.basename(f));
      await click('再导一个');
    }
    return out.join('、');
  });

  await check('导出框（I2）：图片 / PDF / PPT 五种；PDF 真导出来（文件头 %PDF）、PPT 只要播放头一帧（1 张、zip 头）；多页时能停，停了不留半截', async () => {
    const id = await i2Draft(); await exportDlg(id);
    await kindTab('图片');
    const fmts = await run(`return [...document.querySelectorAll('#ex-slide option')].map((o) => o.value)`);
    ok(fmts.join() === 'pdf,pptx,png,jpg,zip', '格式不对：' + fmts);
    const t = await submitAndWait('/导出好了|没导出来|已经停了/', 120000);
    ok(/导出好了，一共 \d+ 张/.test(t), t.replace(/\n+/g, ' | ').slice(0, 200));
    const pdf = pathOf(t); exists(pdf, 500); ok(fs.readFileSync(pdf).subarray(0, 4).toString() === '%PDF', '不是 PDF');
    await click('再导一个');
    await setSel('#ex-slide', 'pptx'); await setSel('#ex-slide-at', 'here'); await sleep(200);
    const t2 = await submitAndWait('/导出好了|没导出来|已经停了/', 120000);
    ok(/一共 1 张/.test(t2), t2.replace(/\n+/g, ' | ').slice(0, 200));
    const ppt = pathOf(t2); ok(ppt.endsWith('.pptx') && fs.readFileSync(ppt).subarray(0, 2).toString() === 'PK', 'PPT 不对：' + ppt);
    const many = await newDraft('I2停', false), main = await mainOf(many);
    const png = path.join(WORK, '一张.png'); spawnSync(FF('ffmpeg'), ['-v', 'error', '-y', '-f', 'lavfi', '-i', 'testsrc2=size=540x960', '-frames:v', '1', png]);
    await addOps(many, Array.from({ length: 40 }, (_, i) => ({ op: 'add_clip', track: main, clip: { id: `c_p${i}`, name: `第${i + 1}张`, start: i * 1000000, src_in: 0, src_out: 1000000, source: { type: 'image', path: png } } })));
    await exportDlg(many); await kindTab('图片');
    await setSel('#ex-slide', 'png'); await setSel('#ex-slide-size', '2160'); await sleep(200);
    const dirBefore = await run(`return (await inv('app_info')).exportsDir`);
    const listed = () => (fs.existsSync(dirBefore) ? fs.readdirSync(dirBefore).filter((x) => x.startsWith('I2停')) : []);
    await run(`dlg().querySelector('button[type=submit]').click()`);
    await until(`return !!B('停')`, 20000); await click('停');
    const t3 = await until(`const t = dlg()?.innerText || ''; return /已经停了|导出好了|没导出来/.test(t) && t`, 120000);
    ok(/已经停了/.test(t3) && /没留下/.test(t3), '没停下来：' + t3.replace(/\n+/g, ' | ').slice(0, 200));
    ok(!listed().length, '停了还留了东西：' + listed());
    return `${path.basename(pdf)}、${path.basename(ppt)}；40 张的点了停`;
  });

  await check('导出框（I2）：两条时间线时选导哪条（默认眼前这条）；导别的那条出来的是那条（横屏、1 秒），文件名带时间线名', async () => {
    const id = await newDraft('I2两条', false);
    await addOps(id, [{ op: 'add_clip', track: await mainOf(id), clip: { id: 'c_v', start: 0, src_in: 0, src_out: 2000000, source: { type: 'video', path: SAMPLE_COPY, duration: 41000000 } } }, { op: 'add_timeline', name: '横版' }]);
    const p = await addOps(id, [{ op: 'set_project', path: '/stage/width', value: 1920 }, { op: 'set_project', path: '/stage/height', value: 1080 }]);
    const wide = p.timelines.find((t) => !t.body).id, first = p.timelines.find((t) => t.body).id;
    await addOps(id, [{ op: 'add_clip', track: p.tracks.find((t) => t.main).id, clip: { id: 'c_s', start: 0, src_in: 0, src_out: 1000000, source: { type: 'solid', color: '#ff3300' } } }, { op: 'switch_timeline', timeline: first }]);
    await exportDlg(id);
    const opts = await run(`return { v: document.querySelector('#ex-tl')?.value, o: [...document.querySelectorAll('#ex-tl option')].map((o) => o.value + '=' + o.textContent) }`);
    ok(opts.v === first && opts.o.length === 2 && opts.o[0].includes('眼前这条'), '时间线那格不对：' + JSON.stringify(opts));
    await setSel('#ex-tl', wide); await setSel('#ex-res', '480p'); await sleep(300);
    ok(await run(`return T().includes('画面 1920×1080')`), '选了横版，左边没换成横版的画面大小');
    const t = await submitAndWait();
    ok(/导出好了/.test(t), t.replace(/\n+/g, ' | ').slice(0, 200));
    const f = pathOf(t); const v = probe(f);
    const secs = Number(spawnSync(FF('ffprobe'), ['-v', 'error', '-show_entries', 'format=duration', '-of', 'csv=p=0', f], { encoding: 'utf8' }).stdout);
    ok(path.basename(f).includes('横版') && v.w > v.h && Math.abs(secs - 1) < 0.2, `导出来的不是横版那条：${path.basename(f)} ${v.w}×${v.h} ${secs} 秒`);
    return `${path.basename(f)}：${v.w}×${v.h}，${secs.toFixed(2)} 秒`;
  });

  await check('导入 PDF / PPT（I2）：素材面板有入口；3 页按顺序放到播放头、每页 2 秒、一步撤销；200 页的能看进度、点停不留东西；Keynote 不收，原因写在素材栏顶上和框里', async () => {
    const id = await newDraft('I2文档', false);
    await openEdit(id, 'tab=media&chat=0');
    ok(await run(`return !!B('导入 PDF / PPT')`), '素材面板没有「导入 PDF / PPT」');
    const pdf = path.join(WORK, '讲稿.pdf'); makePdf(pdf, 3);
    pickNext(pdf);
    await click('导入 PDF / PPT');
    await until(`return dlg()?.getAttribute('aria-label') === '导入 PDF / PPT' || /讲稿\\.pdf/.test(dlg()?.innerText || '')`, 10000);
    await run(`type(dlg().querySelector('input[aria-label=每页放几秒]'), '2')`);
    await run(`dlg().querySelector('button[type=submit]').click()`);
    await until(`return !dlg()`, 60000);
    const items = await run(`return (await inv('media_list', { id: ${J(id)} })).map((m) => m.path)`);
    ok(items.length === 3 && items[0].endsWith('p001.png'), '素材栏不对：' + items);
    const clips = (await project(id)).tracks.find((t) => t.main).clips.map((c) => [c.start, c.src_out - (c.src_in ?? 0)]);
    ok(JSON.stringify(clips) === JSON.stringify([[0, 2000000], [2000000, 2000000], [4000000, 2000000]]), '没按页放好：' + JSON.stringify(clips));
    await run(`await inv('edit_undo', { id: ${J(id)} })`);
    ok((await project(id)).tracks.every((t) => !t.clips.length), '一步撤销没全拿掉');
    const big = path.join(WORK, '厚的.pdf'); makePdf(big, 200);
    pickNext(big); await click('导入 PDF / PPT');
    await run(`dlg().querySelector('button[type=submit]').click()`);
    const prog = await until(`const m = (dlg()?.innerText || '').match(/正在导入… ?\\d+\\/\\d+ 页/); return m && m[0]`, 30000);
    await click('停');
    const said = await until(`const t = dlg()?.querySelector('[role=alert]')?.innerText; return t`, 60000);
    ok(/已经停了/.test(said), '没停：' + said);
    ok((await run(`return (await inv('media_list', { id: ${J(id)} })).length`)) === 3, '停了还多了素材');
    await run(`esc()`); await sleep(300);
    const key = path.join(WORK, '旧的.key'); fs.writeFileSync(key, 'not a real keynote');
    pickNext(key); await click('导入 PDF / PPT');
    await run(`dlg().querySelector('button[type=submit]').click()`);
    const why = await until(`return dlg()?.querySelector('[role=alert]')?.innerText`, 30000);
    ok(/PDF/.test(why), 'Keynote 没说怎么办：' + why);
    await run(`esc()`); await sleep(300);
    pickNext(key); await click('导入');
    const top = await until(`return document.querySelector('[data-testid=media-skipped]')?.innerText`, 30000);
    ok(top.includes('旧的.key') && /PDF/.test(top), '素材栏顶上没写原因：' + top);
    pickNext();
    return `${prog}；Keynote：${why.slice(0, 40)}`;
  });

  await check('多条时间线（I2）：眼前这条空着、别的时间线有东西，打开时照样存历史版本；旧草稿别的时间线上的素材也进素材栏、大视频也排代理', async () => {
    const id = await newDraft('I2历史', false);
    await addOps(id, [{ op: 'add_clip', track: await mainOf(id), clip: { id: 'c_s', start: 0, src_in: 0, src_out: 1000000, source: { type: 'solid', color: '#ff3300' } } }, { op: 'add_timeline', name: '空的' }]);
    await run(`await inv('project_close', { id: ${J(id)} }); await inv('project_open', { id: ${J(id)} })`, 30);
    const h = await until(`const l = await inv('history_list', { id: ${J(id)} }); return l.length && l`, 15000);
    const old0 = path.join(HOME, 'Movies/云鑫剪辑/Projects/I2多条');
    for (const d of ['assets', 'timelines/Big', '.openfilm']) fs.mkdirSync(path.join(old0, d), { recursive: true });
    const old = fs.realpathSync(old0);
    fs.copyFileSync(SAMPLE, path.join(old, 'assets/a.mp4'));
    spawnSync(FF('ffmpeg'), ['-v', 'error', '-y', '-f', 'lavfi', '-i', 'testsrc2=size=1440x2560:rate=30:duration=2', '-pix_fmt', 'yuv420p', path.join(old, 'assets/b.mp4')]);
    exists(path.join(old, 'assets/b.mp4'), 1000);
    const film = (stage, body) => `<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="${stage}"></head><body>${body}</body></html>`;
    fs.writeFileSync(path.join(old, 'film.html'), film('width=1080, height=1920', '<section><video id="a" src="assets/a.mp4#t=0,2"></video></section>'));
    fs.writeFileSync(path.join(old, 'timelines/Big/film.html'), film('width=1440, height=2560', '<section><video id="b" src="../../assets/b.mp4#t=0,2"></video></section>'));
    fs.writeFileSync(path.join(old, '.openfilm/timelines.json'), JSON.stringify({ main: '主', names: { 'timelines/Big': '大的' }, order: ['', 'timelines/Big'] }));
    await run(`ev('media:proxy').length = 0`);
    const got = await run(`return await inv('old_draft_import', { path: ${J(old)} })`, 120);
    const media = await run(`return (await inv('media_list', { id: ${J(got.id)} })).map((m) => m.path)`);
    const b = path.join(old, 'assets/b.mp4');
    ok(media.includes(path.join(old, 'assets/a.mp4')) && media.includes(b), '素材栏少了别的时间线上的：' + media);
    const px = await until(`return ev('media:proxy').find((e) => e.path === ${J(b)})?.state`, 60000);
    return `历史版本 ${h.length} 个（${h[0].reason}）；旧草稿素材 ${media.length} 个，2K 那段代理 ${px}`;
  });

  await check('预览状态（I2）：抠像遮罩没了，preview:state 除了那句中文还按片段 id 给 warnings（kind: matte）；拿掉抠像就空了', async () => {
    const id = await newDraft('I2预览提醒');
    await openEdit(id, 'tab=media&chat=0');
    await run(`[...document.querySelectorAll('button[aria-label$="加到播放头"]')].find((b) => b.getAttribute('aria-label').includes('样片')).click()`); await soon(`return (await inv('project_snapshot', { id: ${JSON.stringify(id)} })).project.tracks.some((t) => t.clips.some((c) => c.source.type === 'video'))`, 1500);
    const clip = (await project(id)).tracks.flatMap((t) => t.clips).find((c) => c.source.type === 'video');
    ok(clip, '样片没在时间线上');
    await addOps(id, [{ op: 'set', clip: clip.id, path: '/matte', value: [{ from: 0, to: 3000000, file: '.yunxin/matte/没了/0-3000000.mp4' }] }, { op: 'set', clip: clip.id, path: '/visual/effects', value: [{ name: 'cutout', params: {} }] }]);
    await attach(id);
    await run(`await inv('preview_seek', { id: ${J(id)}, at: 500000 })`);
    const st = await until(`return ev('preview:state').filter((s) => s.id === ${J(id)} && (s.warnings || []).length).at(-1)`, 30000);
    ok(st.warnings.some((w) => w.clip === clip.id && w.kind === 'matte') && /抠像数据找不到/.test(st.error || ''), '不对：' + JSON.stringify(st.warnings) + ' ' + st.error);
    await addOps(id, [{ op: 'set', clip: clip.id, path: '/visual/effects', value: [] }]);
    await run(`ev('preview:state').length = 0; await inv('preview_seek', { id: ${J(id)}, at: 600000 })`);
    await until(`const s = ev('preview:state').filter((s) => s.id === ${J(id)}).at(-1); return s && Array.isArray(s.warnings) && !s.warnings.length && !s.error`, 30000);
    return JSON.stringify(st.warnings);
  });

  await check('字体包（I2、K4）：走软件自己的路装进隔离的数据目录——先装其余 7 款（在线下载装出来的就是这样），设置里那一行点名「得意黑、站酷快乐体没装上（没有下载地址）」，在那一行「从文件装」（假选文件框）补上；字体列表有它俩；封面用它俩的样式真换了字（装前装后对比，出对照图）', async () => {
    const src = process.env.YX_FONT_DIR;
    ok(src, '请用 YX_FONT_DIR 指定验收字体和许可文件目录');
    const files = fs.existsSync(src) ? fs.readdirSync(src).filter((f) => !f.startsWith('.')).map((f) => path.join(src, f)) : [];
    ok(files.length >= 18, '这台电脑上没有字体文件：' + src);
    const id = await newDraft('I2字体', false);
    await addOps(id, [{ op: 'add_clip', track: await mainOf(id), clip: { id: 'c_bg', start: 0, src_in: 0, src_out: 3000000, source: { type: 'solid', color: '#2b6cb0' } } }]);
    const cover = (style, tag) => run(`return await inv('export_cover', { id: ${J(id)}, t_us: 1000000, title: '得意黑 门店开业', sub: '站酷快乐体 欢迎光临', style: ${J(style)}, path: ${J(path.join(WORK, `封面-${tag}.png`))} })`, 120);
    const packed = () => run(`return (await inv('fonts_list')).filter((f) => f.pack).map((f) => f.family + '=' + f.name)`);
    ok(!(await packed()).some((x) => x.startsWith('Smiley Sans')), '还没装就有得意黑了（数据目录没隔离？）');
    const before = [await cover('outline', '装前-得意黑'), await cover('cute', '装前-快乐体')];
    const late = files.filter((f) => /^(SmileySans|ZCOOLKuaiLe)/.test(path.basename(f)));
    ok(late.length === 4, '得意黑、站酷快乐体的文件不全：' + late);
    await run(`await inv('models_install_file', { id: 'fonts-cn-1', paths: ${J(files.filter((f) => !late.includes(f)))} })`, 120);
    ok(!(await packed()).some((x) => x.startsWith('Smiley Sans')), '只装其余 7 款就有得意黑了');
    await nav('#/templates'); await nav('#/home?settings=models'); await sleep(800);
    const said = await until(`return document.querySelector('[data-pack="fonts-cn-1"]')?.innerText`, 10000);
    ok(said.includes('得意黑、站酷快乐体没装上（没有下载地址）'), '字体包那一行没点名两款没装上：' + said);
    pickNext(...late);
    ok(await run(`const b = document.querySelector('[data-testid="from-file-fonts-cn-1"]'); if (!b) return false; b.click(); return true`), '字体包那一行没有「从文件装」');
    const filled = await until(`const t = document.querySelector('[data-pack="fonts-cn-1"]')?.innerText ?? ''; return /装好了/.test(t) && t`, 60000);
    ok(!filled.includes('没装上'), '补上以后还说没装上：' + filled);
    await run(`esc()`); await sleep(300);
    const list = await packed();
    ok(list.includes('Smiley Sans=得意黑') && list.includes('ZCOOL KuaiLe=站酷快乐体') && list.length >= 9, '字体列表不对：' + list);
    const after = [await cover('outline', '装后-得意黑'), await cover('cute', '装后-快乐体')];
    const diff = (a, b) => { const x = gray(a), y = gray(b); ok(x.w === y.w && x.h === y.h, '两张封面不一样大'); let d = 0; for (let i = 0; i < x.px.length; i++) if (Math.abs(x.px[i] - y.px[i]) > 24) d++; return d / x.px.length; };
    const d = [diff(before[0], after[0]), diff(before[1], after[1])];
    ok(d.every((x) => x > 0.002), `装前装后封面几乎一样（得意黑 ${d[0]}，快乐体 ${d[1]}）：字体没用上`);
    fs.mkdirSync(SHOTS, { recursive: true });
    const sheet = path.join(SHOTS, '字体包-装前装后封面.png');
    spawnSync(FF('ffmpeg'), ['-v', 'error', '-y', '-i', before[0], '-i', after[0], '-i', before[1], '-i', after[1], '-filter_complex', '[0][1][2][3]hstack=inputs=4,scale=iw/3:-2', '-frames:v', '1', sheet]);
    exists(sheet, 1000);
    return `设置里先说「${said.match(/[^\n]*没装上[^\n]*/)?.[0]}」、补上后「${filled.match(/[^\n]*装好了[^\n]*/)?.[0]}」；字体包 ${list.length} 款；装前装后变了的点：得意黑 ${(d[0] * 100).toFixed(1)}%、快乐体 ${(d[1] * 100).toFixed(1)}%；对照图（左起：装前得意黑样式、装后、装前快乐体样式、装后）${sheet}`;
  });

  await check('导出框（K4）：视频页编码多了 ProRes 422 HQ（只出 .mov、先说最多多大、码率那格藏起来），格式多了 PNG 序列（.zip、明说很大、没有声音、编码那格藏起来）；真导出来 ffprobe 是 ProRes HQ，zip 里一帧一张 PNG、没有声音', async () => {
    const id = await i2Draft(); await exportDlg(id);
    const codecs = await run(`return [...document.querySelectorAll('#ex-codec option')].map((o) => o.value)`);
    ok(codecs.join() === 'h264,hevc,prores422hq', '编码选项不对：' + codecs);
    await keysRange();
    await setSel('#ex-res', '480p'); await setSel('#ex-codec', 'prores422hq'); await sleep(300);
    const warn = await run(`return document.querySelector('[data-testid=prores-size]')?.innerText || ''`);
    ok(/ProRes 422 HQ/.test(warn) && /最多可能有 [\d.]+ (KB|MB|GB)/.test(warn), 'ProRes 422 HQ 没先说多大：' + warn);
    ok(await run(`return !document.querySelector('#ex-q') && !!dlg().querySelector('[title$=".mov"]')`), 'ProRes 422 HQ 不是 .mov，或者还能选码率');
    let t = await submitAndWait();
    ok(/导出好了/.test(t), t.replace(/\n+/g, ' | ').slice(0, 200));
    const hq = pathOf(t);
    const pf = spawnSync(FF('ffprobe'), ['-v', 'error', '-select_streams', 'v:0', '-show_entries', 'stream=codec_name,profile', '-of', 'csv=p=0', hq], { encoding: 'utf8' }).stdout.trim();
    ok(/^prores,HQ/.test(pf), 'ProRes 422 HQ 不对：' + pf);
    await click('再导一个');
    await setSel('#ex-alpha', 'png'); await sleep(300);
    const pw = await run(`return document.querySelector('[data-testid=png-size]')?.innerText || ''`);
    ok(/1–4 MB/.test(pw) && /没有声音/.test(pw) && /\d+ 帧/.test(pw), 'PNG 序列没明说很大、没有声音：' + pw);
    ok(await run(`return !document.querySelector('#ex-codec') && !document.querySelector('#ex-q') && !!dlg().querySelector('[title$=".zip"]')`), 'PNG 序列还能选编码码率，或者不是 .zip');
    t = await submitAndWait();
    ok(/导出好了/.test(t), t.replace(/\n+/g, ' | ').slice(0, 200));
    const zip = pathOf(t); ok(zip.endsWith('.zip'), zip);
    const names = spawnSync('unzip', ['-Z1', zip], { encoding: 'utf8' }).stdout.trim().split('\n').filter(Boolean);
    ok(names.length >= 20 && names.every((n) => /_\d{6}\.png$/.test(n)) && names.some((n) => /_000000\.png$/.test(n)), 'zip 里不是一帧一张 PNG：' + names.slice(0, 3) + `（${names.length} 个）`);
    const one = path.join(WORK, 'png-frames'); fs.mkdirSync(one, { recursive: true });
    const uz = spawnSync('unzip', ['-o', '-q', zip, '-d', one], { encoding: 'utf8' });
    const first = fs.readdirSync(one, { recursive: true }).map(String).filter((f) => f.endsWith('.png')).sort()[0];
    ok(first, '解不开 zip：' + (uz.stderr || uz.stdout).slice(0, 200));
    const pix = spawnSync(FF('ffprobe'), ['-v', 'error', '-show_entries', 'stream=pix_fmt', '-of', 'csv=p=0', path.join(one, first)], { encoding: 'utf8' }).stdout.trim();
    ok(/rgba/.test(pix), 'PNG 不带透明：' + pix);
    await run(`esc()`);
    return `${pf}；PNG 序列 ${names.length} 张（${pix}），提醒「${pw.replace(/\s+/g, '').slice(0, 40)}…」`;
  });

  await check('导出框（K4）：剪辑工程页 Premiere / Final Cut / OTIO 多两个勾「接不住的层画成透明视频带过去」「把素材拷到工程旁边」、默认勾着；做好后写着素材文件夹在旁边、里面有拷的素材和画出来的层；同名再导接着用我们的素材文件夹（不再拷），别人的同名文件夹照外壳原话说；画的时候有进度、点「停」不留半截', async () => {
    const id = await newDraft('K4工程');
    const m = (await run(`return (await inv('media_list', { id: ${J(id)} }))[0]`));
    const main = await mainOf(id);
    await addOps(id, [{ op: 'add_clip', track: main, clip: { id: 'c_v', start: 0, src_in: 0, src_out: 1000000, source: { type: 'video', path: m.path, duration: m.duration } } },
      { op: 'add_clip', track: main, clip: { id: 'c_bg', start: 1000000, src_in: 0, src_out: 1000000, source: { type: 'solid', color: '#2b6cb0' } } }]);
    await exportDlg(id);
    await kindTab('剪辑工程'); await setSel('#ex-nle', 'premiere'); await sleep(300);
    const boxes = await run(`return [...document.querySelectorAll('[data-testid=nle-extras] [role=checkbox], [data-testid=nle-extras] input[type=checkbox]')].map((b) => (b.getAttribute('aria-checked') ?? String(b.checked)) + ':' + (b.closest('label')?.innerText || b.getAttribute('aria-label') || b.parentElement.innerText).trim())`);
    ok(boxes.length === 2 && boxes.every((b) => b.startsWith('true:')) && /接不住的层画成透明视频带过去/.test(boxes[0]) && /把素材拷到工程旁边/.test(boxes[1]), '两个勾不对：' + boxes);
    ok(await run(`return !!dlg().querySelector('[title$=".xml"]')`), '工程存哪没写出 .xml 的完整路径');
    const t = await submitAndWait('/做好了|没导出来/', 180000);
    ok(/工程做好了/.test(t) && t.includes('素材文件夹在旁边') && !t.includes('重新链接'), '做好后：' + t.replace(/\n+/g, ' | ').slice(0, 240));
    const xml = pathOf(t); exists(xml, 100);
    const media = path.join(path.dirname(xml), path.basename(xml, '.xml') + ' 素材');
    const inside = fs.readdirSync(media, { recursive: true }).map(String);
    ok(inside.some((f) => path.basename(f) === path.basename(m.path)) && inside.some((f) => /\.mov$/i.test(f)), '素材文件夹里没有拷的素材或画出来的层：' + inside.join('、'));
    const xmlText = fs.readFileSync(xml, 'utf8');
    ok(decodeURIComponent(xmlText.replace(/%(?![0-9A-Fa-f]{2})/g, '%25')).includes(media.split('/').pop() + '/'), '工程没指着拷过去的素材');
    const copied = path.join(media, path.basename(m.path));
    const copiedAt = fs.statSync(copied).mtimeMs;
    fs.rmSync(xml); for (const f of fs.readdirSync(path.dirname(xml))) if (f.startsWith(path.basename(xml, '.xml')) && f.endsWith('.srt')) fs.rmSync(path.join(path.dirname(xml), f));
    await click('再导一个'); await kindTab('剪辑工程'); await setSel('#ex-nle', 'premiere'); await sleep(200);
    const again = await submitAndWait('/做好了|没导出来/', 180000);
    ok(/工程做好了/.test(again) && again.includes('素材文件夹在旁边'), '同名再导（素材文件夹是我们的）没做好：' + again.replace(/\n+/g, ' | ').slice(0, 200));
    ok(fs.statSync(copied).mtimeMs === copiedAt, '拷过的素材又拷了一遍');
    ok(fs.existsSync(path.join(media, '.yunxin-media.json')) && inside.filter((f) => !f.includes('/')).every((f) => fs.existsSync(path.join(media, f))), '素材文件夹里少了东西');
    const foreign = path.join(path.dirname(xml), 'K4外人 素材');
    fs.mkdirSync(foreign, { recursive: true }); fs.writeFileSync(path.join(foreign, '别人的.txt'), '别人的');
    await click('再导一个'); await kindTab('剪辑工程'); await setSel('#ex-nle', 'premiere'); await sleep(200);
    await run(`const i = document.querySelector('#ex-name'); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(i, 'K4外人'); i.dispatchEvent(new Event('input', { bubbles: true }))`); await sleep(200);
    const err = await submitAndWait('/做好了|没导出来/', 60000);
    ok(/没导出来/.test(err) && /素材/.test(err) && /已经有了/.test(err), '别人的素材文件夹没说：' + err.replace(/\n+/g, ' | ').slice(0, 200));
    ok(fs.readdirSync(foreign).join() === '别人的.txt' && !fs.existsSync(path.join(path.dirname(xml), 'K4外人.xml')), '别人的素材文件夹被动了');
    await click('再试一次'); await sleep(300);
    await addOps(id, [{ op: 'add_clip', track: main, clip: { id: 'c_long', start: 2000000, src_in: 0, src_out: 30000000, source: { type: 'solid', color: '#c05621' } } }]);
    await kindTab('剪辑工程'); await setSel('#ex-nle', 'otio'); await sleep(200);
    await run(`const i = document.querySelector('#ex-name'); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(i, 'K4停一下'); i.dispatchEvent(new Event('input', { bubbles: true }))`); await sleep(200);
    await run(`dlg().querySelector('button[type=submit]').click()`);
    const prog = await until(`const t = dlg()?.innerText || ''; return /正在画接不住的层… ?\\d+\\/\\d+/.test(t) && t.match(/正在画接不住的层… ?\\d+\\/\\d+/)[0]`, 60000);
    await click('停');
    const stopped = await until(`const t = dlg()?.innerText || ''; return /已经停了|做好了/.test(t) && t`, 60000);
    ok(/已经停了/.test(stopped) && /没留下做了一半的文件/.test(stopped), '没停下：' + stopped.replace(/\n+/g, ' | ').slice(0, 160));
    const left = fs.readdirSync(path.dirname(xml)).filter((f) => f.startsWith('K4停一下'));
    ok(!left.length, '停了还留着：' + left);
    await run(`esc()`);
    return `两个勾默认开；${path.basename(xml)} 旁边「${path.basename(media)}」${inside.length} 个文件；同名再导接着用、素材没再拷；别人的文件夹：${err.match(/[^\n]*已经有了[^\n]*/)?.[0]?.slice(0, 60)}；停之前看到「${prog}」`;
  });

  const FACE = { from: 0, fps: 30, cell: 0.05, frames: [[]], ok: true, faces: true };
  const maskedDraft = async (name) => {
    const id = await newDraft(name);
    const m = await run(`return (await inv('media_list', { id: ${J(id)} }))[0]`);
    await addOps(id, [{ op: 'add_clip', track: await mainOf(id), clip: { id: 'c_m', name: '街拍', start: 0, src_in: 0, src_out: 1000000, source: { type: 'video', path: m.path, duration: m.duration }, face_mask: FACE } }]);
    return id;
  };
  await check('导剪辑工程前的打码确认（#22）：有打了码的片段时，外壳没点头不导；导出框先点名哪几段打了码、那边会露脸，「先不导」不出文件，「知道了，仍然导出」才导', async () => {
    const id = await maskedDraft('打码工程');
    const direct = path.join(WORK, '打码直接导.xml');
    const raw = await run(`try { await inv('export_premiere', { id: ${J(id)}, path: ${J(direct)} }); return 'ok' } catch (e) { return e.message || JSON.stringify(e) }`, 60);
    ok(raw !== 'ok' && raw.includes('街拍') && !fs.existsSync(direct), '没点头外壳也导了：' + raw);
    await exportDlg(id);
    await kindTab('剪辑工程'); await setSel('#ex-nle', 'premiere'); await sleep(300);
    const target = await run(`return dlg().querySelector('[title$=".xml"]')?.title`);
    await run(`dlg().querySelector('button[type=submit]').click()`);
    const ask = await until(`return dlg()?.querySelector('[data-testid=mask-ask]')?.innerText`, 10000);
    ok(ask.includes('街拍'), '没点名打了码的那段：' + ask);
    ok(await dlgBtn('先不导'), '没有「先不导」'); await sleep(600);
    ok(!target || !fs.existsSync(target), '点了先不导还是导出来了：' + target);
    await run(`dlg().querySelector('button[type=submit]').click()`);
    await until(`return !!dlg()?.querySelector('[data-testid=mask-ask]')`, 10000);
    ok(await dlgBtn('知道了，仍然导出'), '没有「知道了，仍然导出」');
    const done = await until(`const t = dlg()?.innerText || ''; return /做好了|没导出来/.test(t) && t`, 180000);
    ok(/工程做好了/.test(done), '点了仍然导出没导好：' + done.replace(/\n+/g, ' | ').slice(0, 200));
    exists(pathOf(done), 100);
    await run(`esc()`);
    return `外壳原话：${raw.slice(0, 50)}…；框里：${ask.slice(0, 40)}…`;
  });
  await check('打包框的打码确认：有打了码的片段时打包框点名哪几段、说原视频会原样进包；不勾「仍然打包」开始键是灰的、外壳也拦；勾了才打', async () => {
    const id = await maskedDraft('打码打包');
    await home();
    await click('「打码打包」更多操作'); await click('打包这个草稿');
    const warn = await until(`return document.querySelector('[data-testid=pack-masked]')?.innerText`, 20000);
    ok(warn.includes('街拍') && warn.includes('原视频'), '打包框没点名：' + warn);
    ok(await run(`return B('选放哪，开始打包')?.disabled === true`), '没勾「仍然打包」也能开始打包');
    ok(await run(`const l = [...dlg().querySelectorAll('label')].find((x) => x.innerText.includes('仍然打包')); if (!l) return false; l.querySelector('input').click(); return true`), '没有「仍然打包」的勾'); await sleep(300);
    ok(await run(`return B('选放哪，开始打包')?.disabled === false`), '勾了开始键还是灰的');
    await run(`esc()`); await sleep(400);
    const into = path.join(WORK, '打码包'); fs.mkdirSync(into, { recursive: true });
    const no = await run(`try { await inv('pack_start', { id: ${J(id)}, dir: ${J(into)}, zip: true }); return 'ok' } catch (e) { return e.message || JSON.stringify(e) }`, 120);
    ok(no !== 'ok' && fs.readdirSync(into).length === 0, '没点头外壳也打了包：' + no);
    const yes = await run(`return await inv('pack_start', { id: ${J(id)}, dir: ${J(into)}, zip: true, masksOk: true })`, 180);
    ok(fs.existsSync(yes.path), '点了头也没打出来');
    return `外壳原话：${no.slice(0, 50)}…；点头后 ${path.basename(yes.path)}`;
  });
  await check('素材详情：素材右键「详细信息」列大小、分辨率、帧率、时长、改动时间、位置，跟文件对得上', async () => {
    const id = await newDraft('素材详情');
    const m = await run(`return (await inv('media_list', { id: ${J(id)} }))[0]`);
    await openEdit(id, 'tab=media&chat=0');
    ok(await run(`const c = [...document.querySelectorAll('[data-media-path]')].find((x) => x.dataset.mediaPath === ${J(m.path)}); if (!c) return false; const r = c.getBoundingClientRect(); return !c.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, button: 2, clientX: r.left + 8, clientY: r.top + 8 })) || true`), '素材栏里没有这个素材的卡片');
    await sleep(400); await click('详细信息');
    const rows = await until(`const d = document.querySelector('[data-testid=media-details]'); if (!d) return null; const dt = [...d.querySelectorAll('dt')].map((x) => x.innerText.trim()), dd = [...d.querySelectorAll('dd')].map((x) => x.innerText.trim()); return Object.fromEntries(dt.map((k, i) => [k, dd[i]]))`, 8000);
    const v = probe(m.path);
    ok(rows['分辨率'] === `${v.w}×${v.h}`, '分辨率不对：' + JSON.stringify(rows));
    ok(rows['位置'] === m.path && rows['大小'] && rows['时长'] && rows['帧率']?.includes(String(Math.round(v.fps))) && rows['改动时间'], '详情缺行或对不上：' + JSON.stringify(rows));
    await run(`esc()`);
    return Object.entries(rows).filter(([k]) => k !== '位置').map(([k, x]) => `${k} ${x}`).join('，');
  });
  await check('AI 能用的文件夹：设置 → 连接 AI 加一个文件夹（选文件夹框）、列出来、存进外壳；点撤掉就没了', async () => {
    const folder = path.join(WORK, '给AI的门店素材'); fs.mkdirSync(folder, { recursive: true });
    fs.writeFileSync(PICK, folder);
    await nav('#/templates'); await nav('#/home?settings=connect'); await sleep(800);
    const { clients, server, launcher, ready } = await run(`return await inv('ai_clients_list')`);
    ok(ready && clients.length === 1 && clients[0].id === 'stdio', '未提供唯一的本地 MCP 配置');
    const config = await until(`return dlg()?.querySelector('pre[aria-label="MCP 配置"]')?.textContent`);
    const services = JSON.parse(config).mcpServers;
    ok(config === clients[0].config && Object.keys(services).length === 1 && services[server]?.command === launcher && J(services[server].args) === '[]', '手动配置与实际启动命令不符');
    ok(await run(`try { await inv('ai_clients_connect', { client: 'stdio', on: true }); return false } catch (e) { return e.code === 'denied' }`), '外壳未拒绝自动写入客户端配置');
    await until(`return !!document.querySelector('[data-testid=ai-folders-add]')`, 8000);
    await run(`document.querySelector('[data-testid=ai-folders-add]').click()`);
    const shown = await until(`const t = document.querySelector('[data-testid=ai-folders]')?.innerText || ''; return t.includes(${J(path.basename(folder))}) && t`, 8000);
    const list = await run(`return await inv('ai_folders_list')`);
    ok(list.length === 1 && fs.realpathSync(list[0]) === fs.realpathSync(folder), '外壳里的单子不对：' + list);
    ok(await run(`const b = [...document.querySelectorAll('[data-testid=ai-folders] button')].find((x) => (x.getAttribute('aria-label') || '').startsWith('撤掉')); if (!b) return false; b.click(); return true`), '没有撤掉的按钮');
    await until(`return (await inv('ai_folders_list')).length === 0 && (document.querySelector('[data-testid=ai-folders]')?.innerText || '').includes('还没加文件夹')`, 8000);
    fs.writeFileSync(PICK, '');
    await run(`esc()`);
    return '加上：' + shown.split('\n').find((x) => x.includes(path.basename(folder)));
  });
  await check('没填 Key 的快捷句（总控第 4 条）：清除自定义接口的 Key，对话框上方提示去填 Key；点快捷句直接打开设置的 AI 页，一句也不白发', async () => {
    const id = await newDraft('没填Key', false);
    await run(`await inv('settings_set', { patch: { ai: { provider: 'custom', baseUrl: 'http://127.0.0.1:${FP}/v1', model: 'fake', keys: { custom: null } } } })`);
    try {
      await openEdit(id, 'chat=1');
      await until(`return !!document.querySelector('[data-testid=chat-no-key]')`, 8000);
      await run(`ev('ai:event').length = 0`);
      await click('一键成片');
      const opened = await until(`return !!dlg() && !!document.querySelector('[data-testid=clone-voice]')`, 8000).catch(() => false);
      ok(opened, '点快捷句没打开设置的 AI 页');
      ok(await run(`return document.querySelectorAll('aside [data-msg]').length === 0 && ev('ai:event').length === 0`), '没填 Key 也白发了一句');
      await run(`esc()`);
    } finally { await fakeAi(); }
    return '提示在、点快捷句进了设置的 AI 页、没发';
  });

  await check('导出框（M6）：29.97 跟草稿，方形、母版、静音、字幕和封面一起出，播放交给隔离的假播放器，记住设置', async () => {
    const id = await newDraft('M6跟草稿', false);
    const main = await mainOf(id);
    await addOps(id, [
      { op: 'set_project', path: '/stage/fps', value: { num: 30000, den: 1001 } },
      { op: 'add_clip', track: main, clip: { id: 'm6_main', start: 0, src_in: 0, src_out: 1001000, source: { type: 'solid', color: '#334455' } } },
      { op: 'add_track', kind: 'caption', id: 'm6_cap' },
      { op: 'add_cue', track: 'm6_cap', cue: { start: 0, end: 750000, text: '分数帧率' } },
    ]);
    const previous = await run(`return await inv('settings_get').then((s) => ({ export: s.export, ui: { export: s.ui?.export ?? null } }))`);
    try {
      await exportDlg(id);
      await until(`return document.querySelector('#ex-fps')?.value === '29.97'`);
      await setSel('#ex-res', '480p'); await setSel('#ex-frame', '1:1'); await setSel('#ex-fill', 'cover'); await setSel('#ex-q', 'master');
      await run(`dlg().querySelector('summary').click()`);
      await setSel('#ex-sidecar', 'txt'); await setSel('#ex-workers', '1');
      for (const label of ['带上声音', '同时导出封面图', '把封面当作视频第一帧']) {
        ok(await run(`const c = [...dlg().querySelectorAll('label')].find((l) => l.textContent.trim() === ${J(label)})?.querySelector('input'); if (!c) return false; c.click(); return true`), label);
      }
      const done = await submitAndWait();
      ok(done.includes('导出好了'), done.slice(0, 400));
      const file = pathOf(done); exists(file, 100);
      const v = probe(file);
      ok(v.w === 480 && v.h === 480 && v.rate === '30000/1001', JSON.stringify(v));
      const sound = spawnSync(FF('ffprobe'), ['-v', 'error', '-select_streams', 'a', '-show_entries', 'stream=index', '-of', 'csv=p=0', file], { encoding: 'utf8' });
      ok(sound.status === 0 && !sound.stdout.trim(), '静音视频仍有音轨');
      exists(file.replace(/\.mp4$/, '-封面.jpg'), 100);
      ok(fs.readFileSync(file.replace(/\.mp4$/, '.txt'), 'utf8').trim() === '分数帧率', '文字稿不对');
      await run(`[...dlg().querySelectorAll('button')].find((b) => b.innerText.trim() === '播放').click()`);
      await sleep(500);
      ok(fs.readFileSync(path.join(WORK, '播放记录.txt'), 'utf8').trimEnd().endsWith(file), '播放交给了别的文件');
      await run('esc()'); await exportDlg(id);
      await until(`return document.querySelector('#ex-frame')?.value === '1:1' && document.querySelector('#ex-sidecar')?.value === 'txt' && document.querySelector('#ex-workers')?.value === '1'`);
      await run('esc()');
      return `${v.w}×${v.h}，${v.rate}，无音轨，TXT 和封面已读回`;
    } finally {
      await run(`await inv('settings_set', { patch: { ui: { export: null } } }); await inv('settings_set', { patch: ${J(previous)} })`);
    }
  });

  await check('导出框（M6）：多时间线各用自己的帧率，排队出两个文件，工程页能选全部时间线和透明层编码', async () => {
    const id = await newDraft('M6队列', false);
    const solid = (track, key) => ({ op: 'add_clip', track, clip: { id: key, start: 0, src_in: 0, src_out: 800000, source: { type: 'solid', color: '#226644' } } });
    const p = await addOps(id, [{ op: 'set_project', path: '/stage/fps', value: { num: 25, den: 1 } }, solid(await mainOf(id), 'm6_first'), { op: 'add_timeline', name: '第二条' }]);
    await addOps(id, [{ op: 'set_project', path: '/stage/fps', value: { num: 50, den: 1 } }, solid(p.tracks.find((t) => t.main).id, 'm6_second')]);
    await exportDlg(id); await setSel('#ex-res', '480p');
    await run(`[...dlg().querySelectorAll('label')].find((l) => l.textContent.includes('一次导出多条时间线')).querySelector('input').click()`);
    await run(`dlg().querySelector('button[type=submit]').click()`);
    await until(`return dlg()?.querySelectorAll('[data-testid=ex-queue] [data-state=done]').length === 2`, 120000);
    const files = await run(`return (await inv('export_jobs')).filter((j) => j.id === ${J(id)}).map((j) => j.output)`);
    ok(files.length === 2 && files.some((f) => f.includes('第二条')) && files.map((f) => probe(f).fps).sort().join() === '25,50', JSON.stringify(files));
    await click('再导一个'); await kindTab('剪辑工程');
    ok(await run(`return dlg().textContent.includes('把全部时间线放进一个工程') && dlg().querySelectorAll('[data-testid=nle-extras] input:checked').length === 2`), '工程选项不全');
    await setSel('#ex-nle', 'premiere'); await setSel('#ex-nle-fps', '25'); await setSel('#ex-nle-alpha', 'png');
    await run(`[...dlg().querySelectorAll('label')].find((l) => l.textContent.includes('把全部时间线放进一个工程')).querySelector('input').click()`);
    const done = await submitAndWait('/做好了|没导出来/');
    ok(done.includes('工程做好了'), done.slice(0, 300));
    const xml = fs.readFileSync(pathOf(done), 'utf8');
    ok(xml.includes('第二条') && xml.includes('<timebase>25</timebase>'), '工程未带多时间线或指定的帧率');
    await run('esc()');
    return files.map((f) => path.basename(f)).join('、');
  });

  const PACKS = path.join(HOME, 'data/models/packs');
  const MESH = process.env.YX_MESH_MODEL || path.join(ROOT, 'crates/vision/tools/tflite2onnx/face_mesh_478.onnx');
  const MESH_LICENSE = process.env.YX_MESH_LICENSE;
  const YUNET = process.env.YX_FACE_MODEL || path.join(ROOT, 'target/slow-models/packs/face-yunet/2023mar/face_detection_yunet_2023mar.onnx');
  const ORT = path.join(process.env.YX_E2E_MODELS || path.join(ROOT, 'tests-e2e/.models-cache'), 'packs/asr-runtime-macos');
  const packRow = (id) => run(`return document.querySelector('[data-pack=${J(id)}]')?.innerText ?? null`);
  const fromFile = async (id) => ok(await run(`const b = document.querySelector('[data-testid=${J('from-file-' + id)}]'); if (!b) return false; b.click(); return true`), `「${id}」那一行没有「从文件装」`);
  const rowSays = (id, re, ms = 60000) => until(`const t = document.querySelector('[data-pack=${J(id)}]')?.innerText ?? ''; return ${re}.test(t) && t`, ms);
  const openModels = async () => { await nav('#/templates'); await nav('#/home?settings=models'); await sleep(800); };
  const ED = `
const P = () => document.querySelector('[data-testid=props]');
const tab = (name) => { const b = [...P().querySelectorAll('[role=tab]')].find((x) => x.textContent.trim() === name); if (!b) throw new Error('属性面板没有「' + name + '」'); b.click(); };
const packAsk = () => [...document.querySelectorAll('[role=dialog]')].find((x) => /要先下载一下/.test(x.textContent));
`;
  const toBeauty = async (id, clipId) => {
    await openEdit(id);
    await tapClip(clipId); await sleep(700);
    await run(ED + `tab('画面')`); await sleep(300); await run(ED + `tab('美颜')`); await sleep(400);
  };

  await check('模型从文件装（K4）：人脸关键点那行没「下载」、直说「这个还没有下载地址，先用「从文件装」」并列出要哪几个文件；假选文件框给不全、给别的包的、给错的都说人话；给对了（本机转好的 ONNX + 目录要的许可原文）装进隔离的数据目录；美颜页先问（框里也没「下载」），装好后不再问、识别人脸做得出 478 点', async () => {
    ok(MESH_LICENSE, '请用 YX_MESH_LICENSE 指定 MediaPipe-LICENSE.txt');
    exists(MESH, 1e6); exists(MESH_LICENSE, 1000);
    const notes = [];
    const beauty = fs.existsSync(YUNET) && fs.existsSync(ORT);
    if (beauty && !fs.existsSync(path.join(PACKS, 'asr-runtime-macos'))) { fs.mkdirSync(PACKS, { recursive: true }); fs.symlinkSync(ORT, path.join(PACKS, 'asr-runtime-macos')); }
    await openModels();
    const row = await packRow('face-mesh-478');
    ok(row && row.includes('这个还没有下载地址，先用「从文件装」'), '人脸关键点那行没说没有下载地址：' + row);
    ok(row.includes('face_mesh_478.onnx') && row.includes('MediaPipe-LICENSE.txt'), '没列要哪几个文件：' + row);
    ok(!(await run(`return [...document.querySelectorAll('[data-pack="face-mesh-478"] button')].some((b) => b.innerText.trim() === '下载')`)), '没地址的还给「下载」');
    const found = row.match(/这台电脑上有：[^\n]*/)?.[0];
    if (found) notes.push('聚焦找到：' + found.slice(0, 80));
    if (beauty) { pickNext(YUNET); await fromFile('face-yunet'); await rowSays('face-yunet', '/装好了/'); notes.push('人脸检测模型也从文件装上'); }
    await run(`esc()`); await sleep(300);

    const id = await newDraft('K4美颜');
    const m = (await run(`return (await inv('media_list', { id: ${J(id)} }))[0]`));
    await addOps(id, [{ op: 'add_clip', track: await mainOf(id), clip: { id: 'c_face', start: 0, src_in: 0, src_out: 2000000, source: { type: 'video', path: m.path, duration: m.duration } } }]);
    if (beauty) {
      await toBeauty(id, 'c_face');
      await run(ED + `const c = P().querySelector('[role=checkbox][aria-label="美颜开关"]'); if (!c) throw new Error('没有美颜开关'); if (c.getAttribute('aria-checked') !== 'true') c.click();`);
      const ask = await until(ED + `const d = packAsk(); return d?.querySelector('[data-pack], [role=alert]') && d.innerText`, 60000);
      ok(/人脸关键点/.test(ask) && ask.includes('这个还没有下载地址，先用「从文件装」') && /从文件装/.test(ask), '美颜页弹的框不对：' + ask.replace(/\s+/g, ' ').slice(0, 160));
      ok(!/下载（共/.test(ask), '框里还给「下载」：' + ask.replace(/\s+/g, ' ').slice(0, 160));
      await run(ED + `[...packAsk().querySelectorAll('button')].find((b) => b.innerText.trim() === '算了').click()`);
      await until(ED + `return !packAsk()`, 5000);
      notes.push('美颜页先问：' + ask.replace(/\s+/g, ' ').slice(0, 60));
    }

    await openModels();
    pickNext(MESH); await fromFile('face-mesh-478');
    const lack = await rowSays('face-mesh-478', '/还缺/');
    ok(lack.includes('还缺：MediaPipe-LICENSE.txt'), '给不全没说缺哪个：' + lack);
    if (beauty) {
      pickNext(MESH, YUNET); await fromFile('face-mesh-478');
      const other = await rowSays('face-mesh-478', '/是「[^」]+」的文件/');
      ok(/「face_detection_yunet_2023mar\.onnx」是「[^」]+」的文件.*那一行装/.test(other), '给了别的包的文件没说是谁的：' + other);
    }
    const junk = path.join(WORK, '随便.txt'); fs.writeFileSync(junk, 'x');
    pickNext(MESH, junk); await fromFile('face-mesh-478');
    const wrong = await rowSays('face-mesh-478', '/不是「/');
    ok(wrong.includes('「随便.txt」不是「人脸关键点模型（478 点）」要的文件'), '给错的没说人话：' + wrong);
    ok((await run(`return await inv('models_missing', { feature: 'face-mesh' })`)).includes('face-mesh-478'), '给错了也装上了');
    pickNext(MESH, MESH_LICENSE); await fromFile('face-mesh-478');
    const done = await rowSays('face-mesh-478', '/装好了/');
    ok(!done.includes('没有下载地址'), '装好了还说没有下载地址：' + done);
    ok(!(await run(`return await inv('models_missing', { feature: 'face-mesh' })`)).length, '装了还说缺');
    exists(path.join(PACKS, 'face-mesh-478'), 1);
    ok(fs.readdirSync(path.join(PACKS, 'face-mesh-478')).some((v) => fs.existsSync(path.join(PACKS, 'face-mesh-478', v, 'MediaPipe-LICENSE.txt'))), '许可原文没跟着装');
    await run(`esc()`); await sleep(300);
    notes.push('给不全：' + lack.match(/还缺：[^\n]*/)[0] + '；给错：' + wrong.match(/「随便[^\n]*/)[0]);

    if (beauty) {
      await toBeauty(id, 'c_face');
      await run(ED + `const b = [...(document.querySelector('[data-testid=feat-face]')?.querySelectorAll('button') ?? [])].find((x) => x.textContent.trim() === '识别人脸'); if (!b) throw new Error('没有「识别人脸」'); b.click()`);
      const stop = Date.now() + 120000; let c = null;
      while (Date.now() < stop) {
        ok(!(await run(ED + `return !!packAsk()`)), '装好了美颜页还在问要下载');
        c = (await project(id)).tracks.flatMap((t) => t.clips).find((x) => x.id === 'c_face');
        if (c?.face_points) break;
        await sleep(500);
      }
      ok(c?.face_points, '识别人脸没做完（2 分钟）');
      const dir = await run(`return (await inv('project_list', { covers: false })).find((x) => x.id === ${J(id)}).dir`);
      ok(/"mesh"\s*:\s*true/.test(fs.readFileSync(path.join(dir, c.face_points), 'utf8')), '人脸点里没有 478 点');
      notes.push('装好后美颜页不再问，识别人脸记上了 478 点');
    } else notes.push('这台电脑没有人脸检测模型或 ONNX Runtime，美颜页那一半没跑');
    return notes.join('；');
  });

  await check('文字 PPT（这一轮：直接画字）：素材面板「导入 PDF / PPT」导一份带母版、版式、图表的两页 PPT → 两页都进了时间线；素材栏顶上「1 个没导进来或没导全」写着第 2 页的图表；英文界面同一步写「1 not imported or only partly imported:」', async () => {
    const deck = writeTextPptx(path.join(WORK, '年度总结.pptx'), path.join(WORK, 'text-pptx'));
    const once = async (name) => {
      const id = await newDraft(name, false);
      await openEdit(id, 'tab=media&chat=0');
      pickNext(deck);
      await run(`const k = ['导入 PDF / PPT', 'Import PDF / PPT']; const b = [...document.querySelectorAll('button')].find((x) => k.includes(x.innerText.trim()) || k.includes(x.getAttribute('aria-label') || '')); b.click()`); await sleep(400);
      await until(`return !!dlg()?.querySelector('button[type=submit]')`, 10000);
      await run(`dlg().querySelector('button[type=submit]').click()`);
      await until(`return !dlg() || /没带过来|not brought|not imported/i.test(dlg()?.innerText || '')`, 60000);
      const pages = await until(`const m = (await inv('project_snapshot', { id: ${JSON.stringify(id)} })).project.tracks.find((t) => t.main).clips; return m.length >= 2 && m.length`, 20000);
      if (await run(`return !!dlg()`)) { await run(`esc()`); await sleep(300); }
      const top = await until(`return document.querySelector('[data-testid=media-skipped]')?.innerText`, 15000);
      pickNext();
      return { pages, top };
    };
    const zh = await once('文字PPT中文');
    ok(zh.pages === 2, `页数不对：${zh.pages}`);
    ok(zh.top.includes('1 个没导进来或没导全') && /第 2 页的图表/.test(zh.top), '素材栏顶上没说图表没带过来：' + zh.top);
    await run(`await inv('settings_set', { patch: { ui: { lang: 'en' } } })`);
    let en;
    try {
      await until(`return document.documentElement.lang === 'en-US'`, 8000);
      en = await once('文字PPT英文');
    } finally { await run(`await inv('settings_set', { patch: { ui: { lang: 'zh' } } })`); await until(`return document.documentElement.lang === 'zh-CN'`, 8000).catch(() => {}); }
    ok(en.pages === 2 && en.top.includes('1 not imported or only partly imported:'), '英文界面的提示框标题不对：' + en.top);
    return `中文：${zh.top.replace(/\s+/g, ' ').slice(0, 60)}；英文：${en.top.replace(/\s+/g, ' ').slice(0, 60)}`;
  });

  const startMcp = (MCPBIN) => {
    const env = { ...process.env, YUNXIN_DATA_DIR: path.join(HOME, 'data'), HOME }; delete env.YUNXIN_APP; delete env.YUNXIN_EDITION;
    const mcp = spawn(MCPBIN, [], { env, stdio: ['pipe', 'pipe', 'ignore'] });
    const replies = new Map(); let buf = '';
    mcp.stdout.on('data', (d) => { buf += d; let i; while ((i = buf.indexOf('\n')) >= 0) { const l = buf.slice(0, i); buf = buf.slice(i + 1); try { const v = JSON.parse(l); if (v.id != null) replies.set(v.id, v); } catch {} } });
    const send = (v) => mcp.stdin.write(JSON.stringify(v) + '\n');
    const reply = async (n, ms) => { const stop = Date.now() + ms; while (!replies.has(n)) { if (Date.now() > stop) throw new Error(`MCP 第 ${n} 句 ${ms / 1000} 秒没回`); await sleep(200); } return replies.get(n); };
    const initialize = async () => {
      send({ jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: '2024-11-05', capabilities: {}, clientInfo: { name: 'real-check', version: '0' } } });
      ok((await reply(1, 30000)).result?.protocolVersion, 'MCP 初始化失败');
      send({ jsonrpc: '2.0', method: 'notifications/initialized' });
    };
    return { mcp, send, reply, replies, initialize };
  };

  const activityList = byTest('activity-list');
  const openActivity = async () => {
    await clickNode(byTest('assistant-activity'));
    await until(`return ${byTest('assistant-activity')}?.getAttribute('aria-pressed') === 'true' && !!${activityList}?.getClientRects().length`);
  };
  const closeChatConnection = async () => {
    await run('esc()');
    await until(`return !dlg() && ${byTest('assistant-chat')}?.getAttribute('aria-pressed') === 'true' && !!document.querySelector('aside textarea')?.getClientRects().length`);
    ok(await run(`const buttons = document.querySelectorAll('[data-testid=activity-connect]');
      return buttons.length === 1 && buttons[0] === document.activeElement && !!buttons[0].getClientRects().length`), 'Esc 后焦点没有回到对话页唯一可见的外部助手入口');
  };

  await check('对话剪辑：首页新建草稿，输入指令，聊天卡片、操作记录和草稿标记一致', async () => {
    await fakeAi();
    await home();
    await clickNode(byTest('chat-start'));
    const hash = await until(`return location.hash.startsWith('#/edit/') && location.hash`, 30000);
    const id = hash.split('/')[2].split('?')[0];
    await ready();
    await until(`return ${byTest('assistant-chat')}?.getAttribute('aria-pressed') === 'true' && !!document.querySelector('aside textarea')?.getClientRects().length`);
    ok(await markersOf(id) === 0, '新草稿已有标记');
    ok(await run(`const buttons = document.querySelectorAll('[data-testid=activity-connect]');
      const b = buttons[0], r = b?.getBoundingClientRect();
      return buttons.length === 1 && !b.disabled && b.innerText.includes('外部助手') &&
        b.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2))`), '对话页缺少唯一可点的外部助手入口');
    await clickNode(byTest('activity-connect'));
    await until(`return dlg()?.querySelector('[data-testid=mep-state]')?.dataset.state === 'stopped'`);
    ok(await run(`const d = dlg(); return d.innerText.includes('MEP 文件协作') && !!d.querySelector('[data-testid=mep-start]:enabled') && !!d.querySelector('[data-testid=assistant-mcp]:enabled')`), '外部助手弹窗缺少 MEP 文件协作或 MCP 设置入口');
    await closeChatConnection();
    await run(`ev('ai:event').length = 0`);
    await setField(`document.querySelector('aside textarea')`, '在第一秒打个标记');
    await clickNode(`document.querySelector('aside form button[type=submit]')`);
    await chatDone(id);
    await chatIdle(id);
    ok(await run(`return ev('ai:event').some(e => e.id === ${J(id)} && e.event.type === 'tool_result' && e.event.ok)`), '未收到成功的工具结果');
    const { project: p, revision } = await snap(id);
    ok(p.markers?.length === 1 && p.markers[0].at === 1000000 && p.markers[0].label === '看这里', '第一秒没有正确落下标记');
    await until(`return document.querySelector('aside [data-live-tool=done]')?.innerText.includes('打标记') && document.querySelector('aside').innerText.includes('好了，加了个标记。')`);
    await openActivity();
    const row = `[data-source=ai][data-state=done][data-revision="${revision}"]`;
    ok(await run(`return document.querySelectorAll('[data-testid=activity-connect]').length === 1 && !!${byTest('activity-connect')}?.getClientRects().length`), '操作记录页外部助手入口丢失或重复');
    await until(`return ${activityList}.querySelectorAll('${row}').length === 1`);
    ok(await run(`const s = ${activityList}.querySelector('${row}').innerText; return s.includes('打标记') && s.includes('对话剪辑') && s.includes('已完成') && !/add_marker|看这里|sk-/.test(s)`), '内置操作的来源、状态或脱敏不正确');
    await clickNode(byTest('assistant-chat'));
    await until(`return ${byTest('assistant-chat')}?.getAttribute('aria-pressed') === 'true' && document.querySelector('aside').innerText.includes('好了，加了个标记。')`);
  });

  await check('对话剪辑：外部 MCP 记录定位片段，手动修改后拒绝旧版撤销，只撤销最新外部操作', async () => {
    const MCPBIN = FF('yunxin-mcp'); exists(MCPBIN, 1000);
    const id = await newDraft('外部操作定位', false);
    await openEdit(id, 'chat=1');
    await openActivity();
    ok(await run(`return !${activityList}.children.length`), '新草稿混入其他草稿的记录');
    const { mcp, send, reply, initialize } = startMcp(MCPBIN);
    const applied = '[data-source=mcp][data-mcp-action=apply][data-state=done]';
    const timeline = async (n, ops) => {
      send({ jsonrpc: '2.0', id: n, method: 'tools/call', params: { name: 'jianji_timeline', arguments: { project: id, ops } } });
      return (await reply(n, 30000)).result;
    };
    const apply = async (n, ops) => {
      const result = await timeline(n, ops);
      ok(result && !result.isError, `外部时间线操作 ${n} 失败`);
      const { revision } = await snap(id);
      const row = `${activityList}?.querySelector('${applied}[data-revision="${revision}"]')`;
      await until(`return !!${row}?.querySelector('[data-testid=activity-undo]:enabled')`);
      ok(await run(`const s = ${row}.innerText; return s.includes('外部助手') && s.includes('已完成') && !/add_clip|add_track|add_marker|仅在画面显示|外部标记|sk-/.test(s)`), '外部操作的来源、状态或脱敏不正确');
      return { revision, row };
    };
    try {
      await initialize();
      const first = await apply(2, [
        { op: 'add_track', kind: 'text', id: 't_external' },
        { op: 'add_clip', track: 't_external', clip: { id: 'c_external', start: 2000000, src_in: 0, src_out: 1000000, source: { type: 'text', text: '仅在画面显示' } } },
      ]);
      ok(await run(`const s = ${first.row}.innerText; return s.includes('加轨道') && s.includes('放素材')`), '没有列出两项操作');
      await clickNode(`${first.row}?.querySelector('[data-testid=activity-locate]')`);
      await until(`return !!document.querySelector('[data-clip-id=c_external][data-selected]') && Math.abs(Number(${byTest('playhead')}?.dataset.t) - 2000000) < 50000`);
      await addOps(id, [{ op: 'add_marker', at: 500000, label: '手动保留' }]);
      const manual = await snap(id);
      ok(manual.revision > first.revision && manual.project.markers?.[0]?.label === '手动保留', '手动修改未生效');
      ok(clipItems(manual.project).some(c => c.id === 'c_external' && c.start === 2000000 && c.source.text === '仅在画面显示'), '外部文字片段未写入当前草稿');
      await until(`return !!${first.row} && !${first.row}.querySelector('[data-testid=activity-undo]')`);
      ok(await run(`try { await inv('edit_undo', { id: ${J(id)}, expectedRevision: ${first.revision} }); return false } catch (e) { return e.code === 'stale' }`), '旧版撤销未被拒绝');
      await sameDraft(id, manual, '旧版撤销误改了草稿');
      const latest = await apply(3, [{ op: 'add_marker', at: 1500000, label: '外部标记' }]);
      ok((await snap(id)).project.markers.some(m => m.label === '外部标记'), '外部标记没有写入');
      ok(await run(`return ${activityList}.querySelectorAll('${applied}').length === 2 && ${latest.row}.innerText.includes('打标记') && ${activityList}.querySelectorAll('[data-testid=activity-undo]').length === 1`), '操作记录重复或撤销入口不唯一');
      ok(await run(`const rows = (await inv('mcp_activity')).filter(r => r.project === ${J(id)} && r.action === 'apply' && r.state === 'done'); return rows.length === 2 && !/仅在画面显示|外部标记|src_out|sk-/.test(JSON.stringify(rows))`), '外部操作历史数量错误或包含原始参数');
      await clickNode(`${latest.row}?.querySelector('[data-testid=activity-undo]')`);
      await until(`return !${activityList}?.querySelector('[data-testid=activity-undo]') && (await inv('project_snapshot', { id: ${J(id)} })).revision > ${latest.revision}`);
      const undone = await snap(id);
      ok(J(undone.project) === J(manual.project), '撤销后没有完整保留文字片段和手动标记');
      ok((await timeline(4, [{ op: 'split', clip: 'c_missing_external', at: 2500000 }]))?.isError, '外部切分不存在的片段没有报错');
      const failed = `${activityList}?.querySelector('[data-mcp-action=apply][data-state=failed]')`;
      await until(`return ${failed}?.innerText.includes('执行失败')`);
      ok(await run(`return !${failed}.querySelector('button') && !${failed}.innerText.includes('c_missing_external')`), '失败记录显示原始参数或可以误撤销');
      await sameDraft(id, undone, '外部失败操作误改了草稿');
      await openEdit(await newDraft('外部操作隔离', false), 'chat=1');
      await openActivity();
      ok(await run(`return !${activityList}.children.length`), '切换草稿后仍显示上一份草稿的外部记录');
    } finally { mcp.kill(); }
  });

  await check('对话剪辑：MEP 手动开启，按秒切分、取帧、定位，旧版和停止后的请求不能改草稿，可撤销', async () => {
    const id = await run(`return (await inv('project_create', { temporary: true })).id`);
    await openEdit(id, 'chat=1');
    const track = await mainOf(id);
    await addOps(id, [0, 1].map(i => ({ op: 'add_clip', track, clip: {
      id: 'c_mep_' + i, start: i * 1000000, src_in: 0, src_out: i ? 2000000 : 1000000,
      source: { type: 'solid', color: i ? '#145199' : '#ff3300' },
    } })));
    const before = await snap(id);
    await openActivity();
    await clickNode(byTest('activity-connect'));
    const state = `${byTest('mep-state')}?.dataset.state`;
    await until(`return ${state} === 'stopped' && !!${byTest('mep-start')}`);
    ok(await run(`return !!${byTest('assistant-mcp')}?.matches(':enabled') && !${byTest('mep-stop-inline')}`), '外部助手入口没有提供 MCP 设置或已自动开启协作');
    await run(`const original = Object.getOwnPropertyDescriptor(navigator, 'clipboard');
      const mock = { async writeText(text) {
        mock.dir = /目录「([^」]+)」/.exec(text)?.[1];
        mock.key = /口令「([a-f0-9]+)」/.exec(text)?.[1];
      } };
      Object.defineProperty(navigator, 'clipboard', { configurable: true, value: mock });
      window.__mepCheck = { mock, restore() {
        if (original) Object.defineProperty(navigator, 'clipboard', original); else delete navigator.clipboard;
        delete window.__mepCheck;
      } };`);
    let stopped = false;
    const startMep = async () => {
      stopped = false;
      await clickNode(`window.__mepCheck && navigator.clipboard === window.__mepCheck.mock && ${byTest('mep-start')}`);
      await until(`return ${state} === 'open' && !!navigator.clipboard.key && !!navigator.clipboard.dir`);
      ok(await run(`return !!${byTest('mep-stop-inline')} && !!${byTest('mep-stop')}`), '协作开启后没有同时提供侧栏和弹窗停止入口');
    };
    try {
      await startMep();
      const { dir, key } = await run(`const { dir, key } = navigator.clipboard; return { dir, key }`);
      ok(fs.realpathSync(dir).startsWith(fs.realpathSync(path.join(HOME, 'data')) + path.sep), '协作目录不在隔离环境内');
      const read = (file) => {
        try { return JSON.parse(fs.readFileSync(file, 'utf8')); }
        catch { throw new Error('协作文件未生成或格式有误'); }
      };
      const request = async (name, base, action) => {
        const input = path.join(dir, 'requests', name);
        const output = path.join(dir, 'results', name + '.json');
        fs.writeFileSync(input + '.tmp', J({ mep: 1, key, who: 'Test', base, ...action }), { flag: 'wx', mode: 0o600 });
        try {
          fs.renameSync(input + '.tmp', input + '.json');
          ok(await soonNode(() => fs.existsSync(output), 30000), `MEP ${name} 未返回`);
          const reply = read(output);
          ok(!J(reply).includes(key), '协作结果包含口令');
          return reply;
        } finally {
          fs.rmSync(input + '.tmp', { force: true });
          fs.rmSync(input + '.json', { force: true });
        }
      };
      const initial = read(path.join(dir, 'project.json'));
      const clip = initial.clips.find(c => c.start === 1 && c.end === 3);
      ok(clip && initial.revision && !J(initial).includes(key) && !J(initial).includes('c_mep_'), '协作草稿的片段、版本或脱敏不正确');
      const edit = { ops: [{ op: 'cut', clip: clip.id, at: 2 }] };
      const cut = await request('r1', initial.revision, edit);
      ok(cut.ok && cut.revision && cut.revision !== initial.revision, '协作切分未产生新版本');
      const updated = read(path.join(dir, 'project.json'));
      ok(updated.revision === cut.revision && updated.clips.some(c => c.start === 2 && c.end === 3 && cut.changes?.created?.includes(c.id)), '协作回执与最新草稿中的切口不一致');
      const split = await snap(id);
      const parts = clipItems(split.project).filter(c => c.start >= 1000000);
      ok(parts.length === 2 && parts.some(c => c.start === 2000000) && parts.every(c => c.src_out - c.src_in === 1000000), '第二秒没有切成两段');
      const stale = await request('r2', initial.revision, edit);
      ok(!stale.ok && stale.error?.code === 'conflict', '旧版本协作请求没有被拒绝');
      const look = await request('r3', cut.revision, { look: { times: [0.5, 2.5], width: 540 } });
      ok(look.ok && look.result?.files?.length === 2, '按秒取帧没有返回两张图片');
      const frames = look.result.files.map(file => {
        const png = fs.realpathSync(path.join(dir, file));
        ok(png.startsWith(fs.realpathSync(path.join(dir, 'looks')) + path.sep), '取帧文件不在协作目录内');
        const bytes = fs.readFileSync(png);
        ok(bytes.length > 100 && bytes.subarray(0, 8).toString('hex') === '89504e470d0a1a0a', '取帧结果不是有效的 PNG');
        ok(bytes.readUInt32BE(16) === 540, '没有按指定宽度取帧');
        return bytes;
      });
      ok(!frames[0].equals(frames[1]), '两个颜色不同的时间点取回了同一帧');
      await sameDraft(id, split, '旧版本请求或取帧改动了草稿');
      ok(await run(`const {key} = navigator.clipboard; return !document.body.textContent.includes(key) && !JSON.stringify(await inv('mcp_activity')).includes(key)`), '界面或操作历史包含协作口令');
      await clickNode(byTest('mep-stop'));
      await until(`return ${state} === 'stopped' && !${byTest('mep-stop-inline')}`);
      stopped = true;
      ok(read(path.join(dir, 'status.json')).state === 'stopped' && !fs.existsSync(path.join(dir, 'project.json')) && look.result.files.every(file => !fs.existsSync(path.join(dir, file))), '停止后协作状态、草稿镜像或预览帧未清理');
      const closed = await request('r4', cut.revision, { ops: [{ op: 'cut', clip: clip.id, at: 1.5 }] });
      ok(!closed.ok && closed.error?.code === 'order_closed', '停止协作后旧指令仍然有效');
      await sameDraft(id, split, '停止协作后草稿被修改');
      await run('esc()');
      await until('return !dlg()');
      const row = `${activityList}?.querySelector('[data-source=mep][data-mcp-action=apply][data-state=done][data-revision="${split.revision}"]')`;
      await until(`return ${row}?.innerText.includes('分割') && ${row}.innerText.includes('文件协作')`);
      await until(`return ${activityList}?.querySelector('[data-source=mep][data-mcp-action=frames][data-state=done]')?.innerText.includes('查看画面 ×2')`);
      await clickNode(`${row}?.querySelector('[data-testid=activity-locate]')`);
      await until(`const selected = document.querySelector('[data-clip-id][data-selected]')?.dataset.clipId;
        return ${J(parts.map(c => [c.id, c.start]))}.some(([id, start]) => selected === id && Math.abs(Number(${byTest('playhead')}?.dataset.t) - start) < 50000)`);
      await clickNode(`${row}?.querySelector('[data-testid=activity-undo]')`);
      await until(`return (await inv('project_snapshot', { id: ${J(id)} })).revision > ${split.revision}`);
      ok(J((await snap(id)).project) === J(before.project), '撤销协作切分没有恢复原草稿');
      await clickNode(byTest('assistant-chat'));
      await until(`return ${byTest('assistant-chat')}?.getAttribute('aria-pressed') === 'true'`);
      await clickNode(byTest('activity-connect'));
      await until(`return ${state} === 'stopped'`);
      await run(`delete window.__mepCheck.mock.key; delete window.__mepCheck.mock.dir`);
      await startMep();
      await closeChatConnection();
      await clickNode(byTest('activity-connect'));
      await until(`return ${state} === 'open'`);
      await clickNode(byTest('mep-stop'));
      await until(`return ${state} === 'stopped' && !${byTest('mep-stop-inline')}`);
      stopped = true;
      await closeChatConnection();
    } finally {
      await run(`try { if (!${stopped}) await inv('mep_stop', { id: ${J(id)} }) } finally { window.__mepCheck?.restore(); esc(); }`);
    }
  });

  await check('外面的 AI 跑长活（K4）：真的 yunxin-mcp 跑 200 页的「导入 PDF / PPT」时，顶栏亮「外面的 AI 正在…」和「停」；用户点功能马上回在忙、点名是哪个、谁叫的；这时打开草稿不等（project_open 一秒多内回）；点顶栏「停」，MCP 那头说停了、顶栏灭', async () => {
    const MCPBIN = FF('yunxin-mcp'); exists(MCPBIN, 1000);
    const id = await newDraft('K4外面的AI', false);
    await openEdit(id);
    const thick = path.join(WORK, '外面的AI用的', '很厚.pdf'); fs.mkdirSync(path.dirname(thick), { recursive: true }); makePdf(thick, 200, true);
    fs.writeFileSync(PICK, path.dirname(thick));
    const allowed = await run(`return await inv('ai_folders_add')`); fs.writeFileSync(PICK, '');
    ok(allowed?.length === 1, '加不上 AI 能用的文件夹：' + JSON.stringify(allowed));
    const { mcp, send, reply, replies, initialize } = startMcp(MCPBIN);
    try {
      await initialize();
      send({ jsonrpc: '2.0', id: 2, method: 'tools/call', params: { name: 'jianji_run', arguments: { project: id, name: 'yunxin.docs-import', input: { path: thick, at: 0 } } } });
      const pill = await until(`return document.querySelector('[data-testid=other-job]')?.innerText`, 30000).catch((e) => { throw new Error(e.message + (replies.has(2) ? '；MCP 先回了：' + JSON.stringify(replies.get(2)).slice(0, 200) : '')); });
      ok(pill.includes('外面的 AI 正在「导入 PDF / PPT」') && /停/.test(pill), '顶栏：' + pill);
      const t1 = Date.now();
      const e = await run(`try { await inv('feature_run', { id: ${J(id)}, name: 'yunxin.auto-clean', input: { what: 'music' } }); return null } catch (e) { return e }`, 30);
      const waited = Date.now() - t1;
      ok(e && e.code === 'busy' && e.message.includes('「导入 PDF / PPT」') && e.message.includes('外面的 AI'), '用户点功能：' + JSON.stringify(e));
      ok(waited < 1500, `用户点功能干等了 ${waited}ms`);
      const t0 = Date.now();
      const by = await run(`return (await inv('project_open', { id: ${J(id)} })).by`, 30);
      const ms = Date.now() - t0;
      ok(by === 'open' && ms < 1500, `长活跑着时打开草稿等了 ${ms}ms`);
      ok(!replies.has(2), 'MCP 的活已经做完了，没测到「停」（PDF 不够厚）');
      await run(`document.querySelector('[data-testid=other-job] button').click()`);
      const r = await reply(2, 60000);
      const text = (r.result?.content ?? []).map((c) => c.text ?? '').join(' ');
      ok(r.result?.isError && /取消|停/.test(text), 'MCP 那头没说停了：' + JSON.stringify(r).slice(0, 200));
      await until(`return !document.querySelector('[data-testid=other-job]')`, 10000);
      return `顶栏「${pill.replace(/\s+/g, ' ')}」；用户点功能 ${waited}ms 回「${e.message}」；打开草稿 ${ms}ms；MCP 回「${text.slice(0, 40)}」`;
    } finally { mcp.kill(); await run(`for (const f of await inv('ai_folders_list')) await inv('ai_folders_remove', { path: f })`).catch(() => {}); }
  });

  await check('深浅色（I3）：设置 → 通用「外观」点了马上换（<html data-theme>、面板颜色变量跟着变），存进设置；跟随系统照系统；切回深色', async () => {
    await nav('#/templates'); await nav('#/home?settings=general'); await sleep(600);
    const a = await rootState(); ok(a.theme === 'dark' && a.panelVar === '#1b1b1d', '一开始不是深色：' + JSON.stringify(a));
    await pickSeg(I3_THEME, '浅色', 'light');
    const b = await rootState(); ok(b.theme === 'light' && b.panelVar === '#f9fafb' && b.bg !== a.bg, '点了浅色没换：' + JSON.stringify(b));
    ok((await run(`return (await inv('settings_get')).ui.theme`)) === 'light', '浅色没存进设置');
    ok((await run(`return localStorage.getItem('yx.theme')`)) === 'light', '第一帧用的影子没记');
    await pickSeg(I3_THEME, '跟随系统');
    const c = await rootState(); ok(c.theme === (c.dark ? 'dark' : 'light'), '跟随系统没照系统：' + JSON.stringify(c));
    await pickSeg(I3_THEME, '深色', 'dark');
    const d = await rootState(); ok(d.theme === 'dark' && d.panelVar === '#1b1b1d', '切回深色不对：' + JSON.stringify(d));
    await run(`esc()`);
    return `深色 ${a.bg} → 浅色 ${b.bg}；跟随系统（系统${c.dark ? '深' : '浅'}）= ${c.theme}`;
  });

  const checkLanguage = async () => {
    const notes = [];
    await nav('#/templates'); await nav('#/home?settings=general');
    await soon(`return [...document.querySelectorAll('[role=radiogroup]')].some((x) => ${JSON.stringify(I3_LANG)}.includes(x.getAttribute('aria-label')))`, 600);
    ok((await run(`return document.documentElement.lang`)) === 'zh-CN', '一开始不是中文');
    const zhMenu = await run(`return await inv('debug_menu_text')`);
    ok(zhMenu.lines.some((l) => l.startsWith('文件 > 新建草稿')) && !zhMenu.en, '中文菜单不对：' + zhMenu.lines.slice(0, 4));
    ok(await run(`return [...document.querySelectorAll('nav[aria-label=主导航] a')].some((x) => x.innerText.trim() === '首页')`), '中文首页导航不对');
    await pickSeg(I3_LANG, 'English');
    ok((await run(`return document.documentElement.lang`)) === 'en-US', '<html lang> 没换成 en-US');
    const live = await run(`return { h: [...document.querySelectorAll('[role=dialog] h3')].map((x) => x.innerText), nav: [...document.querySelectorAll('nav[aria-label="Settings sections"] button, [role=dialog] nav button')].map((b) => b.innerText.trim()).filter(Boolean), home: [...document.querySelectorAll('nav[aria-label="Main navigation"] a')].some((x) => x.innerText.trim() === 'Home') }`);
    ok(live.h.includes('General') && live.nav.includes('Storage') && live.home, '界面没马上换成英文：' + JSON.stringify(live));
    const enMenu = await until(`const m = await inv('debug_menu_text'); return m.en && m`, 8000);
    const want = ['File > New Project|new_project', 'Edit > Undo', 'Clip > Split|split', 'Help > Export Diagnostics…|diagnose'];
    ok(want.every((w) => enMenu.lines.includes(w)) && !enMenu.lines.some((l) => /[一-鿿]/.test(l)), '菜单没重造成英文：' + enMenu.lines.join(' / '));
    ok(enMenu.title === 'SpicaCut' && (await run(`return (await inv('app_info')).name`)) === 'SpicaCut', '窗口标题不对：' + enMenu.title);
    notes.push(`菜单 ${enMenu.lines.length} 项都是英文（${enMenu.lines.slice(0, 3).join('、')}…）`);
    ok((await run(`return (await inv('settings_get')).ui.lang`)) === 'en', 'English 没存进设置');
    const leftSettings = await leftCjk(`document.querySelector('[role=dialog]')`, ['中文']);
    ok(Array.isArray(leftSettings) && !leftSettings.length, '设置 → 通用里还有中文：' + leftSettings);
    const setOver = []; for (const sec of ['General', 'Models', 'Storage', 'AI models & keys', 'Connect AI', 'About']) { await click(sec); await sleep(500); setOver.push(...(await overflowIn(`document.querySelector('[role=dialog]')`)).map((x) => `${sec}: ${x}`)); }
    ok(!setOver.length, '英文设置里字撑出去了：' + setOver.join(' | '));
    await click('General'); await sleep(300);
    await pickSeg(I3_THEME, 'Light');
    await run(`esc()`); await sleep(400);
    await restartApp();
    const after = await rootState();
    ok(after.theme === 'light' && after.lang === 'en-US', '重开以后没记住：' + JSON.stringify(after));
    const reMenu = await until(`const m = await inv('debug_menu_text'); return m.en && m`, 8000);
    ok(reMenu.lines.includes('File > New Project|new_project'), '重开以后菜单不是英文');
    notes.push('重开软件：浅色 + 英文 + 英文菜单');
    await run(`await inv('project_create', { name: 'I3en' })`); await home();
    const homeLeft = await leftCjk(`document.querySelector('nav[aria-label="Main navigation"]')?.parentElement`, (await run(`return [...(await inv('project_list', { covers: false })).map((x) => x.name), ...(await inv('folders_list').catch(() => [])).map?.((f) => f.name) ?? []]`)).concat(['副本']));
    ok(Array.isArray(homeLeft) && !homeLeft.length, '英文首页上还有中文：' + homeLeft);
    const homeOver = await overflowIn(`document.querySelector('nav[aria-label="Main navigation"]')?.parentElement`);
    ok(!homeOver.length, '英文首页字撑出去了：' + homeOver);
    await click('“I3en” actions'); await click('Duplicate'); await soon(`return (await inv('project_list', { covers: false })).some((x) => x.name.startsWith('I3en '))`, 800);
    ok((await run(`return (await inv('project_list', { covers: false })).map((x) => x.name)`)).some((n) => n.startsWith('I3en ')), '英文里复制没成');
    await click('“I3en” actions');
    const menu = await run(`return [...document.querySelectorAll('[role=menuitem],[role=menu] button')].map((b) => b.innerText.trim())`);
    ok(menu.includes('Delete'), '英文草稿菜单：' + menu);
    await click('Delete');
    const ask = await run(`return dlg()?.innerText`); ok(/Trash/.test(ask || ''), '英文删除没问一句：' + ask);
    await run(`[...dlg().querySelectorAll('button')].find((b) => b.innerText.trim() === 'Delete').click()`); await soon(`return (await inv('project_trash_list')).some((x) => x.name === 'I3en')`, 800);
    ok((await run(`return (await inv('project_trash_list')).map((x) => x.name)`)).includes('I3en'), '英文里删了没进回收站');
    notes.push('首页：复制、删除、回收站');
    const id = await newDraft('I3en剪辑');
    await openEdit(id);
    const tabs = await run(`return [...document.querySelectorAll('[role=tab]')].map((x) => x.innerText.trim()).filter(Boolean)`);
    ok(tabs.includes('Media') && tabs.includes('Audio'), '素材页签不是英文：' + tabs);
    const edOver = [...await overflowIn(`document.querySelector('[role=tablist]')`), ...await overflowIn(`document.querySelector('header')`)];
    ok(!edOver.length, '英文剪辑页（素材页签、顶栏）字撑出去了：' + edOver);
    await run(`[...document.querySelectorAll('button[aria-label^="Add at playhead: "]')][0].click()`); await soon(`return (await inv('project_snapshot', { id: ${JSON.stringify(id)} })).project.tracks.some((t) => t.clips.length)`, 1500);
    ok((await project(id)).tracks.some((t) => t.clips.length), '英文里「Add at playhead」没放上时间线');
    notes.push('剪辑页：页签 ' + tabs.slice(0, 4).join(' / ') + '，加到播放头');
    const libLeft = [];
    for (const tabId of ['audio', 'text', 'sticker', 'effect', 'transition', 'filter', 'animation', 'template']) {
      if (!(await run(`const b = document.querySelector('[role=tablist] [data-tab=${tabId}]'); if (!b) return false; b.click(); return true`))) { libLeft.push(`${tabId}：没有这个页签`); continue; }
      const panel = `document.querySelector('[data-tab=media]').closest('[role=tablist]').parentElement`;
      await until(`return ${panel}.querySelectorAll('li').length > 0`, 10000);
      const left = await leftCjk(panel, []);
      if (!Array.isArray(left) || left.length) libLeft.push(`${tabId}：${(left ?? ['找不到素材栏']).slice(0, 8).join(' ')}`);
    }
    ok(!libLeft.length, '英文素材栏的自带素材里还有中文：' + libLeft.join(' | '));
    await run(`document.querySelector('[role=tablist] [data-tab=media]').click()`); await sleep(300);
    notes.push('素材栏 8 个自带页签没有中文');
    await nav('#/home'); await nav(`#/edit/${id}?export=1&chat=0`); await ready();
    const ex = await run(`return { label: dlg()?.getAttribute('aria-label'), go: [...dlg().querySelectorAll('button')].some((b) => b.innerText.trim() === 'Export') }`);
    ok(ex.label === 'Export' && ex.go, '导出框不是英文：' + JSON.stringify(ex));
    const exOver = await overflowIn(`dlg()`);
    ok(!exOver.length, '英文导出框字撑出去了：' + exOver);
    const exLeft = await leftCjk(`dlg()`, ['I3en剪辑', '导出']);
    ok(Array.isArray(exLeft) && !exLeft.length, '英文导出框里还有中文：' + exLeft);
    await run(`esc()`); await sleep(300);
    notes.push('导出框英文');
    await nav('#/templates'); await nav('#/home?settings=general');
    await soon(`return [...document.querySelectorAll('[role=radiogroup]')].some((x) => ${JSON.stringify(I3_LANG)}.includes(x.getAttribute('aria-label')))`, 600);
    await pickSeg(I3_LANG, '中文'); await pickSeg(I3_THEME, '深色');
    const back = await rootState(); ok(back.lang === 'zh-CN' && back.theme === 'dark', '切不回中文深色：' + JSON.stringify(back));
    const zh2 = await until(`const m = await inv('debug_menu_text'); return !m.en && m`, 8000);
    ok(zh2.title === '帧穗 SpicaCut' && zh2.lines.some((l) => l.startsWith('文件 > 新建草稿')), '菜单没换回中文');
    await run(`esc()`);
    return notes.join('；');
  };
  await check('语言（I3）：点 English 马上换（<html lang>、首页导航、设置的字），菜单整个重造成英文（外壳 debug_menu_text）、窗口标题切换为 SpicaCut；存进设置；重开软件还是英文和浅色；英文里走一遍首页草稿、剪辑页素材、导出框、设置；切回中文', async () => {
    try {
      return await checkLanguage();
    } catch (error) {
      try {
        await restartApp();
        await run('await inv("settings_set", { patch: { ui: { lang: "zh", theme: "dark" } } })');
        await until('return document.documentElement.lang === "zh-CN" && document.documentElement.dataset.theme === "dark"');
      } catch (cleanupError) {
        throw new Error(String(error.message) + "。恢复测试界面失败：" + String(cleanupError.message));
      }
      throw error;
    }
  });
}

const section = `document.querySelector('section[aria-labelledby=drafts-title]')`;
const draftCard = (id) => select('data-draft-id', id);
const draftBox = (id) => `${draftCard(id)}?.querySelector('input[type=checkbox]')`;
const checkedDrafts = `[...document.querySelectorAll('[data-draft-id]')].filter(x => x.querySelector('input[type=checkbox]')?.checked).map(x => x.dataset.draftId)`;
async function withPicker(paths, action) {
  const previous = fs.existsSync(PICK) ? fs.readFileSync(PICK) : undefined;
  try {
    fs.writeFileSync(PICK, paths.join('\n') + '\n');
    return await action();
  } finally {
    if (previous) fs.writeFileSync(PICK, previous);
    else fs.rmSync(PICK, { force: true });
  }
}
const readyHome = async () => {
  await run('esc()');
  await home();
  await until(`return !!B('开始创作') && !!${section}`);
};
const returnHome = async () => {
  await click('回首页');
  await until(`return location.hash === '#/home' && !!${section}`);
};

await check('0.6.1-基础回归 首页草稿：置顶回到首页仍在、取消置顶、Shift 范围选择和当前列表全选', async () => {
  const a = await newDraft('验收组甲', false);
  const b = await newDraft('验收组乙', false);
  const c = await newDraft('验收组丙', false);
  const other = await newDraft('验收筛选外', false);
  await readyHome();
  await until(`return !!${draftCard(a)} && !!${draftCard(other)}`);
  await click('「验收组甲」更多操作');
  await click('置顶');
  await until(`return document.querySelector('[data-draft-id]')?.dataset.draftId === '${a}'`);
  ok(await run(`return (await inv('settings_get')).ui.pinnedDrafts.includes('${a}')`), '置顶未保存到设置');
  await readyHome();
  await until(`return document.querySelector('[data-draft-id]')?.dataset.draftId === '${a}'`);
  await click('「验收组甲」更多操作');
  await click('取消置顶');
  await until(`return document.querySelector('[data-draft-id]')?.dataset.draftId !== '${a}' && !!${draftCard(a)}`);
  ok(await run(`return !(await inv('settings_get')).ui.pinnedDrafts.includes('${a}')`), '取消置顶未保存到设置');

  const search = `${section}.querySelector('input[type=search]')`;
  await setField(search, '验收组');
  const order = await until(`const rows = [...document.querySelectorAll('[data-draft-id]')]; return rows.length === 3 && rows.map(x => x.dataset.draftId)`);
  ok([a, b, c].every(id => order.includes(id)), '筛选显示了组外草稿或少了草稿');
  await clickNode(draftBox(order[0]));
  await run(`${select('data-draft-hit', order[2])}.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, shiftKey: true }))`);
  await until(`const selected = ${checkedDrafts}; return selected.length === 3 && location.hash === '#/home'`);
  await run(`document.activeElement.blur(); window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))`);
  await until(`return ${checkedDrafts}.length === 0`);
  await click('全选当前列表');
  await until(`return ${checkedDrafts}.length === 3 && !!B('删除选中的 3 个')`);
  await click('取消');
  await run(`window.dispatchEvent(new KeyboardEvent('keydown', { key: 'a', metaKey: true, bubbles: true, cancelable: true }))`);
  await until(`return ${checkedDrafts}.length === 3 && !!B('删除选中的 3 个')`);
  await click('取消');
  await setField(search, '');
  await until(`return ${checkedDrafts}.length === 0 && !!${draftCard(other)} && !${draftBox(other)}.checked`);
});

await check('0.6.1-基础回归 首页草稿：批量移动、拖动多选草稿及目录内核对', async () => {
  const ids = [];
  for (const n of ['甲', '乙', '丙', '丁', '留在首页']) ids.push(await newDraft(`验收移动${n}`, false));
  const [a, b, c, d, untouched] = ids;
  await run(`await inv('folder_create', { name: '验收移动组' }); await inv('folder_create', { name: '验收拖放组' })`);
  const { folders } = await run(`return await inv('folder_list')`);
  const move = folders.find((f) => f.name === '验收移动组')?.id;
  const drag = folders.find((f) => f.name === '验收拖放组')?.id;
  ok(move && drag, '测试文件夹未建立');
  await readyHome();
  await clickNode(draftBox(a)); await clickNode(draftBox(b));
  await click('移到…');
  await until(`return dlg()?.innerText.includes('验收移动组')`);
  ok(await dlgBtn('验收移动组'), '批量移动弹窗没有目标文件夹');
  const inFolder = (first, second, folder) => until(`const { placed } = await inv('folder_list');
    return placed['${first}'] === '${folder}' && placed['${second}'] === '${folder}' && !placed['${untouched}']`);
  await inFolder(a, b, move);
  await until(`return !${draftCard(a)} && !${draftCard(b)} && ${checkedDrafts}.length === 0`);

  await clickNode(draftBox(c)); await clickNode(draftBox(d));
  await run(`const source = ${draftCard(c)}.querySelector('[data-draft-hit], a');
    const target = ${select('data-folder-id', drag)};
    if (!source || !target) throw Error('找不到可拖卡片或文件夹');
    const a = source.getBoundingClientRect(), b = target.getBoundingClientRect();
    const x = a.left + a.width / 2, y = a.top + a.height / 2;
    const tx = b.left + b.width / 2, ty = b.top + b.height / 2;
    const emit = (type, x, y) => source.dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true, composed: true,
      clientX: x, clientY: y, pointerType: 'mouse', pointerId: 1, isPrimary: true, button: 0, buttons: type === 'pointerup' ? 0 : 1 }));
    emit('pointerdown', x, y); emit('pointermove', tx, ty); emit('pointerup', tx, ty)`);
  await inFolder(c, d, drag);
  await inFolder(a, b, move);
  await until(`return !${draftCard(c)} && !${draftCard(d)} && !!${draftCard(untouched)} && location.hash === '#/home'`);
  await click('打开文件夹「验收拖放组」');
  const contents = await until(`const rows = [...document.querySelectorAll('[data-draft-id]')]; return rows.length === 2 && rows.map(x => x.dataset.draftId)`);
  ok(contents.includes(c) && contents.includes(d), '拖入文件夹的草稿不对：' + contents);
  await click('回到本地草稿');
});

await check('0.6.1-基础回归 回收站：清空确认后新入回收站的草稿保留并可恢复', async () => {
  const old = await newDraft('验收清空已列出', false);
  const later = await newDraft('验收清空稍后加入', false);
  await readyHome();
  await run(`await inv('project_delete', { id: '${old}' })`);
  await nav('#/trash');
  const oldRow = select('data-trashed', '验收清空已列出'), laterRow = select('data-trashed', '验收清空稍后加入');
  await until(`return !!${oldRow}`);
  await click('清空回收站');
  await until(`return dlg()?.innerText.includes('验收清空已列出')`);
  await run(`await inv('project_delete', { id: '${later}' })`);
  ok(await dlgBtn('清空回收站'), '没有清空回收站确认按钮');
  await until(`const list = await inv('project_trash_list');
    return !list.some(p => p.id === '${old}') && list.some(p => p.id === '${later}') && !!${laterRow}`);
  await clickNode(`[...(${laterRow}?.querySelectorAll('button') || [])].find(b => b.innerText.trim() === '恢复')`);
  await until(`return !${laterRow} && (await inv('project_list', { covers: false })).some(p => p.id === '${later}')`);
});

await check('0.6.1-基础回归 首页开始创作：未修改空稿返回不残留，导入后返回和再次打开仍有素材', async () => {
  await readyHome();
  const existing = await run(`return (await inv('project_list', { covers: false })).map(p => p.id).sort()`);
  const editing = async () => {
    const hash = await until(`return location.hash.startsWith('#/edit/') && location.hash`);
    await ready();
    return hash.split('/')[2].split('?')[0];
  };
  await click('开始创作');
  const blank = await editing();
  await returnHome();
  await until(`const ids = (await inv('project_list', { covers: false })).map(p => p.id).sort(); return JSON.stringify(ids) === ${JSON.stringify(JSON.stringify(existing))}`);
  ok(await run(`return !${draftCard(blank)} && !(await inv('project_trash_list')).some(p => p.id === '${blank}')`), '未修改空稿仍在首页或进了回收站');
  ok(await dropOn([SAMPLE_COPY], `document.querySelector('#start-title + button')`), '开始创作丢失文件拖放入口');
  const imported = await editing();
  ok(blank !== imported, '重复使用了被放弃草稿的 ID');
  await returnHome();
  await until(`return !!${draftCard(imported)} && (await inv('project_list', { covers: false })).some(p => p.id === '${imported}')`);
  await clickNode(`${draftCard(imported)}?.querySelector('a[href^="#/edit/"]')`);
  ok(await editing() === imported, '重新打开的不是导入草稿');
  const media = await run(`return await inv('media_list', { id: '${imported}' })`);
  ok(media.length === 1 && fs.realpathSync(media[0].path) === fs.realpathSync(SAMPLE_COPY), '重新打开后导入素材不对');
  await returnHome();
});

await check('0.6.1-基础回归 保存失败：回首页时保护未保存内容，修复写入条件后可重试', async () => {
  await readyHome();
  const d = await run(`return await inv('project_create', {name:'隔离写入重试'})`);
  await openEdit(d.id);
  const root = fs.realpathSync(WORK) + path.sep;
  const dir = fs.realpathSync(d.dir);
  ok(dir.startsWith(root) && path.basename(dir) === d.id, '只允许在本次临时草稿里模拟写入错误');
  const mode = fs.statSync(dir).mode & 0o7777;
  const file = path.join(dir, 'project.yxproj');
  const tracks = () => JSON.parse(fs.readFileSync(file, 'utf8')).tracks.length;
  const n = tracks();
  const saved = fs.readFileSync(file);
  try {
    fs.chmodSync(dir, mode & ~0o222);
    const failed = await run(`try {
      await inv('edit_apply', {id:'${d.id}', ops:[{op:'add_track', kind:'audio'}]}); return false;
    } catch (e) { return e.code === 'io'; }`);
    ok(failed && tracks() === n, '模拟写入失败没有生效');
    await until(`return !!B('未保存，点此重试')`);
    await click('回首页');
    await until(`return location.hash === '#/edit/${d.id}' && !!B('未保存，点此重试')`);
    ok(await run(`const current=await inv('project_snapshot',{id:'${d.id}'});return current.unsaved && current.project.tracks.length===${n+1}`), '重新打开后内存改动丢失');
    ok(fs.readFileSync(file).equals(saved), '保存失败后原工程内容发生变化');
  } finally { fs.chmodSync(dir, mode); }
  await click('未保存，点此重试');
  await until(`return !B('未保存，点此重试') && !(await inv('project_snapshot',{id:'${d.id}'})).unsaved`);
  ok(tracks() === n + 1, '重试后磁盘上的工程未更新');
  await returnHome();
});

await check('0.6.1-基础回归 编辑工作区：键盘调整时间线高度、切草稿保留、菜单复位', async () => {
  await readyHome();
  const a = await newDraft('验收工作区甲', false);
  const b = await newDraft('验收工作区乙', false);
  await openEdit(b);
  await openEdit(a);
  const separator = `document.querySelector('[role=separator][data-resize=timelineH]')`;
  const height = `Number(${separator}?.getAttribute('aria-valuenow'))`;
  const menu = () => clickNode(byTest('workspace-menu'));
  const reset = async () => { await menu(); await clickNode(byTest('workspace-reset')); };
  await reset();
  const start = await until(`return ${height}`);
  const limits = await run(`return ['aria-valuemin', 'aria-valuemax'].map(a => Number(${separator}.getAttribute(a)))`);
  const key = start + 12 <= limits[1] ? 'ArrowUp' : 'ArrowDown';
  const expected = start + (key === 'ArrowUp' ? 12 : -12);
  ok(expected >= limits[0] && expected <= limits[1], '验收窗口的工作区没有调整空间');
  await run(`const bar = ${separator}; bar.focus(); bar.dispatchEvent(new KeyboardEvent('keydown', { key: '${key}', bubbles: true, cancelable: true }))`);
  await until(`return ${height} === ${expected}`);
  await menu();
  await clickNode(select('data-panel', 'media'));
  await until(`return !document.querySelector('[role=separator][data-resize=materialW]')?.getClientRects().length`);
  await menu();
  await clickNode(select('data-panel', 'media'));
  await until(`return !!document.querySelector('[role=separator][data-resize=materialW]')?.getClientRects().length`);
  await openEdit(b);
  await until(`return ${height} === ${expected}`);
  await reset();
  await until(`return ${height} === ${start}`);
  ok(await run(`return !!document.querySelector('[data-testid=stage]') && !!document.querySelector('[data-testid=ruler]')`), '复位后预览或时间线消失');
  await returnHome();
});

const studioLabels = {
  highlights: '长片拆条', batch: '批量成片', broll: '按字幕补画面', brand: '品牌库',
  platforms: '多平台适配', preflight: '导出前检查', publish: '发布文案', jobs: '导出任务',
};
const studioBody = (name) => select('data-studio', name);
const openStudioEntry = async (name) => {
  await clickNode(`document.querySelector('button[aria-label="创作工具"]')`);
  await clickNode(select('data-studio-tool', name));
  await until(`return dlg()?.getAttribute('aria-label') === ${JSON.stringify(studioLabels[name])}`);
};
const openStudioTool = async (name) => {
  await openStudioEntry(name);
  await until(`return !!${studioBody(name)}`);
};
const closeStudio = async () => { await run('esc()'); await until('return !dlg()').catch(async (e) => { throw new Error(e.message + '；框里：' + await run(`return (dlg()?.innerText || '').replace(/\\n+/g, ' | ').slice(0, 240)`)); }); };

const addFixtureOps = (id, ops) => run(`await inv('edit_apply', { id: '${id}', ops: ${JSON.stringify(ops)} })`);
const studioDraft = async (name, mediaPath, start = 0, caption = '', length = 1_200_000) => {
  const id = await newDraft(name, false);
  let source;
  if (mediaPath) await withPicker([mediaPath], async () => {
    source = await run(`const paths = await inv('dialog_pick_media');return (await inv('media_import', { id: '${id}', paths }))[0]`, 60);
  });
  if (mediaPath) ok(source?.path && source.duration > 0, '不能导入测试样片');
  const p = await project(id);
  const duration = source ? Math.min(source.duration, length) : length;
  const ops = [{
    op: 'add_clip', track: p.tracks.find(t => t.main).id,
    clip: { id: 'c_studio_check', name, start, src_in: 0, src_out: duration,
      source: source ? { type: 'video', path: source.path, duration: source.duration } : { type: 'solid', color: '#265066' } },
  }];
  if (start > 0) ops.unshift({ op: 'set_project', path: '/settings/magnet', value: false });
  if (caption) ops.push(
    { op: 'add_track', kind: 'caption', id: 't_studio_check' },
    { op: 'add_cue', track: 't_studio_check', cue: { start, end: start + duration, text: caption } },
  );
  await addFixtureOps(id, ops);
  return id;
};

const STAGE_W = 270, STAGE_H = 480;
const stageRgb = (shot) => {
  const r = spawnSync(FF('ffprobe'), ['-v', 'error', '-show_entries', 'stream=width,height', '-of', 'csv=p=0', shot.file], { encoding: 'utf8' });
  const [pw, ph] = (r.stdout || '').trim().split(',').map(Number);
  const [vw, vh] = shot.geometry.view;
  const [l, t, ri, b] = shot.geometry.stage;
  const s = pw / vw;
  const topOff = ph - vh * s;
  const cx = Math.max(0, Math.round(l * s));
  const cy = Math.max(0, Math.round(topOff + t * s));
  const cw = Math.min(pw - cx, Math.max(1, Math.round((ri - l) * s)));
  const ch = Math.min(ph - cy, Math.max(1, Math.round((b - t) * s)));
  const d = spawnSync(FF('ffmpeg'), ['-v', 'error', '-i', shot.file, '-vf', `crop=${cw}:${ch}:${cx}:${cy},scale=${STAGE_W}:${STAGE_H}:flags=area`, '-frames:v', '1', '-f', 'rawvideo', '-pix_fmt', 'rgb24', '-'], { maxBuffer: 1 << 26 });
  ok(d.stdout?.length === STAGE_W * STAGE_H * 3, '裁不出舞台画面 ' + shot.file);
  return d.stdout;
};
const videoFrameRgb = (file, sec) => {
  const d = spawnSync(FF('ffmpeg'), ['-v', 'error', '-ss', String(sec), '-i', file, '-vf', `scale=${STAGE_W}:${STAGE_H}:flags=area`, '-frames:v', '1', '-f', 'rawvideo', '-pix_fmt', 'rgb24', '-'], { maxBuffer: 1 << 26 });
  ok(d.stdout?.length === STAGE_W * STAGE_H * 3, '抽不出导出帧 ' + file);
  return d.stdout;
};
const whiteDelta = (rgb, base, [x0, y0, x1, y1]) => {
  let n = 0;
  for (let y = y0; y < y1; y++) {
    for (let x = x0; x < x1; x++) {
      const o = (y * STAGE_W + x) * 3;
      const r = rgb[o], g = rgb[o + 1], b = rgb[o + 2];
      if (r < 210 || g < 210 || b < 210) continue;
      let bm = 0;
      for (let dy = -1; dy <= 1; dy++) {
        const yy = Math.max(0, Math.min(STAGE_H - 1, y + dy));
        for (let dx = -1; dx <= 1; dx++) {
          const xx = Math.max(0, Math.min(STAGE_W - 1, x + dx));
          const bo = (yy * STAGE_W + xx) * 3;
          const s = base[bo] + base[bo + 1] + base[bo + 2];
          if (s > bm) bm = s;
        }
      }
      if (r + g + b - bm >= 120) n++;
    }
  }
  return n;
};
const regionMad = (a, b, [x0, y0, x1, y1]) => {
  let sum = 0, n = 0;
  for (let y = y0; y < y1; y++) {
    for (let x = x0; x < x1; x++) {
      const o = (y * STAGE_W + x) * 3;
      sum += Math.abs(a[o] - b[o]) + Math.abs(a[o + 1] - b[o + 1]) + Math.abs(a[o + 2] - b[o + 2]);
      n += 3;
    }
  }
  return sum / Math.max(1, n);
};
const snapShot = async (name, geometry) => {
  const file = path.join(HOME, name + '.png');
  await run(`await inv('debug_snapshot', { path: ${JSON.stringify(file)} })`);
  exists(file, 1000);
  if (process.env.SHOTS_DIR) {
    fs.mkdirSync(SHOTS, { recursive: true });
    fs.copyFileSync(file, path.join(SHOTS, name + '.png'));
  }
  return { file, geometry };
};

const capture = async (name) => {
  let previous, geometry, alignedSince;
  const stable = await soonNode(async () => {
    geometry = await run(`const stage = document.querySelector('.ed-stage')?.getBoundingClientRect();
      const wrap = document.querySelector('.ed-stage-wrap')?.getBoundingClientRect();
      const hole = document.querySelector('.ed-backdrop')?.getBoundingClientRect();
      if (!stage || !wrap || !hole) return null;
      const edges = r => [r.left, r.top, r.right, r.bottom];
      const visible = [Math.max(stage.left, wrap.left), Math.max(stage.top, wrap.top), Math.min(stage.right, wrap.right), Math.min(stage.bottom, wrap.bottom)];
      return { stage: edges(stage), hole: edges(hole), visible, view: [innerWidth, innerHeight], centered: Math.abs(stage.left + stage.right - wrap.left - wrap.right) <= 2 &&
        Math.abs(stage.top + stage.bottom - wrap.top - wrap.bottom) <= 2 }`, 5);
    const aligned = geometry?.centered && geometry.hole[2] > geometry.hole[0] + 1 && geometry.hole[3] > geometry.hole[1] + 1 &&
      geometry.visible.every((v, i) => Math.abs(v - geometry.hole[i]) <= 1);
    const same = aligned && previous && geometry.stage.every((v, i) => Math.abs(v - previous.stage[i]) <= 1 && Math.abs(geometry.hole[i] - previous.hole[i]) <= 1);
    if (!same) alignedSince = Date.now();
    previous = aligned ? geometry : null;
    return same && Date.now() - alignedSince >= 400;
  }, 5000);
  ok(stable, name + '舞台和透明区域没有稳定对齐：' + JSON.stringify(geometry));
  return snapShot(name, geometry);
};

const captureMatch = async (name, verify, ms = 6000) => {
  let shot = await capture(name);
  let last = verify(shot);
  if (last.ok) return shot;
  const matched = await soonNode(async () => {
    shot = await snapShot(name, shot.geometry);
    last = verify(shot);
    return last.ok;
  }, ms);
  ok(matched, `${name} 画面像素不符：${last.reason}`);
  return shot;
};

await check('项目设置：空选扩大预览，弹窗独立改帧率、写盘和撤销，保留视频和文字选择', async () => {
  await readyHome();
  const id = await studioDraft('沿海公路', SAMPLE_COPY, 0, '', 4e6);
  await addFixtureOps(id, [
    { op: 'add_track', kind: 'text', id: 'titles' },
    { op: 'add_clip', track: 'titles', clip: { id: 'title', start: 1e6, src_in: 0, src_out: 2e6, source: { type: 'text', text: '沿海公路' } } },
  ]);
  const drafts = () => run(`return (await inv('project_list', { covers: false })).map(p => p.id).sort()`);
  const ids = await drafts();
  const dir = await run(`return (await inv('project_list', { covers: false })).find(p => p.id === '${id}').dir`);
  ok(fs.realpathSync(dir).startsWith(fs.realpathSync(HOME) + path.sep), '未使用隔离草稿');
  const onDisk = () => JSON.parse(fs.readFileSync(path.join(dir, 'project.yxproj'), 'utf8')).stage.fps;
  const before = await snap(id);
  const selected = `[...document.querySelectorAll('.ed-row [data-clip-id][data-selected]')].map(el => el.dataset.clipId).join()`;
  const chat = `document.querySelector('aside[data-live-source=panel] textarea')?.getClientRects().length`;
  const emptyWidth = () => until(`return !${selected} && !document.querySelector('.ed-workspace-props, [data-testid=viewer-props], [data-testid=props], [data-section=draft]') &&
    ${chat} && ${byTest('player')}?.getBoundingClientRect().width`, 5000);
  const open = async () => {
    await clickNode(`document.querySelector('header [data-testid=project-settings]')`);
    await until(`return dlg()?.getAttribute('aria-label') === '项目设置' && !!dlg().querySelector('[data-testid=project-properties] [data-testid=draft-fps]')?.getClientRects().length`);
    ok(await run(`const r = dlg().getBoundingClientRect();
      return r.left >= 0 && r.top >= 0 && r.right <= innerWidth && r.bottom <= innerHeight &&
        document.querySelectorAll('[data-section=draft]').length === 1 && !!dlg().querySelector('[data-testid=draft-ratio]') &&
        !!dlg().querySelector('[data-section=motion-blur] [role=checkbox]') && !dlg().querySelector('[data-testid=props]')`), '项目设置越界、控件不全或重复显示草稿属性');
  };
  const close = async (clip, escape = false) => {
    if (escape) await run('esc()');
    else await clickNode(`dlg()?.querySelector('button[aria-label="关闭"]')`);
    await until(`return !dlg() && !${byTest('project-properties')} && !${byTest('draft-fps')}`);
    ok(await run(`return ${selected} === '${clip}' && !!${chat}`), '关闭项目设置改变了片段选择或助手');
  };
  await openEdit(id, 'tab=media&chat=1');
  const wide = await emptyWidth();
  await capture('未选中');
  await open();
  await capture('项目设置');
  await close('', true);
  await sameDraft(id, before, '仅打开项目设置就更改了草稿');
  await tapClip('c_studio_check');
  await until(`return !!document.querySelector('.ed-workspace-props [data-kind=video] [data-section=transform]')?.getClientRects().length && ${chat}`);
  await capture('视频恢复');
  const narrow = await run(`return ${byTest('player')}.getBoundingClientRect().width`);
  ok(narrow > 0 && wide > narrow, '空选时预览没有扩大：' + wide + ' / ' + narrow);
  await run(`const stage = ${byTest('stage')}, r = stage.getBoundingClientRect();
    stage.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, button: 2, clientX: r.left + r.width / 2, clientY: r.top + r.height / 2 }))`);
  await clickNode(`document.querySelector('[data-testid=stage-menu] [data-item=crop]')`);
  await until(`const full = ${byTest('crop-full')}?.getBoundingClientRect(); if (!full?.width) return false;
    const ratio = full.width > full.height ? '9:16' : '16:9';
    ${byTest('crop-bar')}.querySelector('[data-aspect="' + ratio + '"]').click(); return true`);
  const pendingCrop = `const full = ${byTest('crop-full')}?.getBoundingClientRect(), rect = ${byTest('crop-rect')}?.getBoundingClientRect();
    return rect?.width > 0 && rect.height > 0 && (rect.width < full.width - 1 || rect.height < full.height - 1)`;
  await until(pendingCrop, 5000);
  await open();
  await run(`const fps = dlg().querySelector('[data-testid=draft-fps]'); fps.focus();
    fps.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true }))`);
  ok(await run(pendingCrop) && await run('return !!dlg()'), '项目设置中的回车提交了背景裁剪或关闭了弹窗');
  await close('c_studio_check', true);
  ok(await run(pendingCrop), 'Esc 关闭项目设置时丢失了未完成的裁剪');
  await clickNode(byTest('crop-cancel'));
  await until(`return !${byTest('crop-rect')} && ${selected} === 'c_studio_check'`);
  await sameDraft(id, before, '取消裁剪后原草稿发生变化');
  await open();
  const original = before.project.stage.fps;
  const fps = original.num === 50 * original.den ? 25 : 50;
  await run(`const s = dlg().querySelector('[data-testid=draft-fps]'); s.value = '${fps}/1'; s.dispatchEvent(new Event('change', { bubbles: true }))`);
  await until(`const f = (await inv('project_snapshot', { id: '${id}' })).project.stage.fps; return f.num === ${fps} && f.den === 1`);
  await close('c_studio_check');
  ok(await soonNode(() => { const f = onDisk(); return f.num === fps && f.den === 1; }, 5000), '新帧率未写入草稿文件');
  await tapClip('title');
  await until(`return !!document.querySelector('.ed-workspace-media [data-kind=text] [data-testid=text-panel-edit][aria-selected=true]')?.getClientRects().length && !document.querySelector('.ed-workspace-props')`);
  await open();
  ok(await run(`return ${byTest('draft-fps')}.value === '${fps}/1'`), '重开设置没保留新帧率');
  await close('title', true);
  await click('撤销（⌘Z）');
  await until(`const f = (await inv('project_snapshot', { id: '${id}' })).project.stage.fps; return f.num === ${original.num} && f.den === ${original.den}`);
  ok(JSON.stringify((await snap(id)).project) === JSON.stringify(before.project), '一步撤销没有完整恢复原草稿');
  await run(`window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape', bubbles: true, cancelable: true }))`);
  ok(Math.abs(await emptyWidth() - wide) <= 1, '再次取消选择后预览没有恢复原宽度');
  ok(JSON.stringify(await drafts()) === JSON.stringify(ids), '项目设置产生了额外草稿');
  await returnHome();
  return '预览宽度 ' + wide + ' → ' + narrow + ' → ' + wide + '，帧率 ' + fps + ' 已写盘并撤销';
});

await check('左侧文本：选文字或字幕自动编辑，切换模板、改字、撤销，再选视频恢复画面属性', async () => {
  await readyHome();
  let coastId = await run(`return (await inv('project_list', { covers: false })).find(p => p.name === '沿海公路')?.id || ''`);
  if (!coastId) {
    coastId = await studioDraft('沿海公路', SAMPLE_COPY, 0, '', 4e6);
    await addFixtureOps(coastId, [
      { op: 'add_track', kind: 'text', id: 'titles' },
      { op: 'add_clip', track: 'titles', clip: { id: 'title', start: 1e6, src_in: 0, src_out: 2e6, source: { type: 'text', text: '沿海公路' } } },
    ]);
  }
  const id = await studioDraft('周末出发', SAMPLE_COPY, 0, '', 4e6);
  await addFixtureOps(id, [
    { op: 'add_track', kind: 'caption', id: 'captions' },
    { op: 'add_cue', track: 'captions', id: 'coast', cue: { start: 0, end: 2e6, text: '沿着海岸线出发' } },
    { op: 'add_cue', track: 'captions', id: 'sunset', cue: { start: 2e6, end: 4e6, text: '去看日落' } },
    { op: 'add_track', kind: 'text', id: 'titles' },
    { op: 'add_clip', track: 'titles', clip: { id: 'title', start: 0, src_in: 0, src_out: 3e6, source: { type: 'text', text: '周末自驾' } } },
  ]);
  const before = await snap(id);
  const TITLE_BOX = [90, 200, 180, 260];
  const CAP_MID = [108, 372, 162, 412];
  const CAP_LEFT = [78, 372, 105, 412];
  const CAP_RIGHT = [165, 372, 198, 412];
  const CAP_ALL = [70, 372, 205, 412];
  const INNER = [12, 12, 258, 468];
  const raw0 = videoFrameRgb(SAMPLE_COPY, 0);
  const raw2 = videoFrameRgb(SAMPLE_COPY, 2);
  const checkT0Clean = (shot) => {
    const rgb = stageRgb(shot);
    const tw = whiteDelta(rgb, raw0, TITLE_BOX);
    const cm = whiteDelta(rgb, raw0, CAP_MID);
    const cl = whiteDelta(rgb, raw0, CAP_LEFT);
    const cr = whiteDelta(rgb, raw0, CAP_RIGHT);
    const okAll = tw >= 20 && cm >= 60 && cl >= 15 && cr >= 15;
    return { ok: okAll, reason: `t=0 title=${tw} capMid=${cm} capL=${cl} capR=${cr}` };
  };
  const checkT2Clean = (shot) => {
    const rgb = stageRgb(shot);
    const tw = whiteDelta(rgb, raw2, TITLE_BOX);
    const cm = whiteDelta(rgb, raw2, CAP_MID);
    const cl = whiteDelta(rgb, raw2, CAP_LEFT);
    const cr = whiteDelta(rgb, raw2, CAP_RIGHT);
    const okAll = tw >= 20 && cm >= 50 && cl <= 10 && cr <= 10;
    return { ok: okAll, reason: `t=2 title=${tw} capMid=${cm} capL=${cl} capR=${cr}` };
  };
  await openEdit(id, 'tab=media&chat=1');
  const shotT0Init = await captureMatch('周末出发初始', checkT0Clean);
  const box = `document.querySelector('.ed-workspace-media [data-testid=props] [data-section=text] textarea')`;
  const propsButton = byTest('viewer-props');
  const showMedia = async () => {
    await clickNode(select('data-tab', 'media'));
    await until(`return !!document.querySelector('.ed-workspace-media [data-tab=media][aria-selected=true]') &&
      !${box} && !!document.querySelector('.ed-row [data-clip-id=title][data-selected]') &&
      ${propsButton}?.getAttribute('aria-pressed') === 'false'`);
  };
  const showTemplates = async () => {
    await clickNode(byTest('text-panel-templates'));
    await until(`return ${byTest('text-panel-templates')}?.getAttribute('aria-selected') === 'true' &&
      !!B('「竖条标题」加到播放头')?.getClientRects().length && !${box}?.getClientRects().length`);
  };
  const checkLayout = async (kind) => {
    await until(`return !!document.querySelector('.ed-workspace-media [data-tab=text][aria-selected=true]') &&
      !!document.querySelector('.ed-workspace-media [data-testid=props][data-kind=${kind}] [data-testid=text-panel-edit][aria-selected=true]') &&
      ${propsButton}?.getAttribute('aria-pressed') === 'true' && !!${box}?.getClientRects().length`);
    ok(await run(`const stage = ${byTest('player')}.getBoundingClientRect(), chat = document.querySelector('aside[data-live-source=panel] textarea')?.getBoundingClientRect();
      return !document.querySelector('.ed-workspace-props') && document.querySelectorAll('[data-testid=props]').length === 1 &&
        ${box}.getBoundingClientRect().right <= stage.left && stage.width > 0 && chat?.width > 0 && chat.left >= stage.right`), '编辑框、预览和助手没有从左到右分开显示');
  };
  const captionScript = `[...document.querySelectorAll('.ed-workspace-media:has([data-tab=caption][aria-selected=true]) form textarea[placeholder^="字用稿子上的"]')].find(el => el.getClientRects().length)`;
  const openCaption = async () => {
    await clickNode(`document.querySelector('.ed-workspace-media [data-tab=caption]')`);
    await until(`return !!${captionScript}`);
  };
  const unsent = '天还没亮就出发\n到海边看日出';
  await openCaption();
  await run(`${captionScript}.focus()`);
  await setField(captionScript, unsent);
  await until(`return ${captionScript}?.value === ${JSON.stringify(unsent)} && ${captionScript}.form.innerText.includes('照稿子出字幕')`);
  for (const [kind, type, shot] of [['text', 'text', '左侧文本'], ['caption', 'cue', '左侧字幕']]) {
    const clip = clipItems(before.project).find(c => c.source.type === type);
    await tapClip(clip.id);
    await checkLayout(kind);
    const original = JSON.stringify(clip.source.text);
    await until(`return ${box}?.value === ${original}`);
    await captureMatch(shot, (s) => {
      const rgb = stageRgb(s);
      if (kind === 'text') {
        const cm = whiteDelta(rgb, raw0, CAP_MID), cl = whiteDelta(rgb, raw0, CAP_LEFT), cr = whiteDelta(rgb, raw0, CAP_RIGHT);
        return { ok: cm >= 60 && cl >= 15 && cr >= 15, reason: `左侧文本字幕像素 capMid=${cm} capL=${cl} capR=${cr}` };
      }
      const tw = whiteDelta(rgb, raw0, TITLE_BOX);
      return { ok: tw >= 20, reason: `左侧字幕标题像素 title=${tw}` };
    });
    if (kind === 'text') {
      await openCaption();
      ok(await run(`return ${captionScript}.value === ${JSON.stringify(unsent)}`), '切到文字编辑后丢失尚未应用的字幕稿');
      await sameDraft(id, before, '尚未应用的字幕稿改动了时间线');
      await tapClip(clip.id);
      await checkLayout(kind);
      await showTemplates();
      await capture('文字模板');
      await clickNode(byTest('text-panel-edit'));
      await checkLayout(kind);
      await sameDraft(id, before, '切换模板改动了草稿');
      await showMedia();
      await tapClip(clip.id);
      await checkLayout(kind);
      ok(await run(`return ${box}.value === ${original}`), '重选同一文字后未回到原文');
      await showMedia();
      await run(`const st = ${byTest('stage')}, r = st.getBoundingClientRect(), x = r.left + r.width / 2, y = r.top + r.height / 2;
        const p = (t, btns) => st.dispatchEvent(new PointerEvent(t, { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: btns, pointerId: 1, isPrimary: true, pointerType: 'mouse' }));
        p('pointerdown', 1); p('pointerup', 0);`);
      await checkLayout(kind);
      await showMedia();
      await clickNode(byTest('viewer-layers'));
      await clickNode(`document.querySelector('[data-testid=layer-list] [data-layer-id=title] button')`);
      await checkLayout(kind);
      await clickNode(propsButton);
      await until(`return ${propsButton}?.getAttribute('aria-pressed') === 'false' && !${box}?.getClientRects().length`);
      await clickNode(propsButton);
      await checkLayout(kind);
      ok(await run(`return ${box}.value === ${original}`), '收起并重新打开属性后未回到原文');
      await run(`${box}.focus()`);
      await setField(box, '   ');
      await run(`${box}.blur()`);
      await until(`return ${box}?.value === ${original}`);
      await sameDraft(id, before, '切换素材和文字属性改动了草稿');
      await addFixtureOps(id, [{ op: 'set_track', track: 'titles', path: '/locked', value: true }]);
      await until(`return ${box}?.disabled === true`);
      await showMedia();
      await tapClip(clip.id);
      await checkLayout(kind);
      await addFixtureOps(id, [{ op: 'set_track', track: 'titles', path: '/locked', value: false }]);
      await until(`return ${box}?.disabled === false`);
      await click('撤销（⌘Z）');
      await click('撤销（⌘Z）');
    }
    await run(`${box}.focus()`);
    const edited = clip.source.text + '！';
    await setField(box, edited);
    await run(`${box}.blur()`);
    const saved = `(await inv('project_snapshot', { id: '${id}' })).project.tracks.flatMap(t => t.clips).find(c => c.id === ${JSON.stringify(clip.id)})?.source.text`;
    await until(`return ${saved} === ${JSON.stringify(edited)}`);
    await click('撤销（⌘Z）');
    await until(`return ${saved} === ${original} && ${box}?.value === ${original}`);
    if (kind === 'text') await showTemplates();
  }
  await tapClip('c_studio_check');
  await until(`return !!document.querySelector('.ed-workspace-props [data-testid=props][data-kind=video]')?.getClientRects().length`);
  const shotT0Undo = await captureMatch('撤销后原帧', checkT0Clean);
  const noHole = await run(`const el = document.querySelector('.ed-row [data-clip-id=title]');
    const r = el.getBoundingClientRect(), x = r.left + 12, y = r.top + r.height / 2;
    const ptr = (t, btns) => el.dispatchEvent(new PointerEvent(t, { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: btns, pointerId: 1, isPrimary: true, pointerType: 'mouse' }));
    ptr('pointerdown', 1);
    await new Promise(k => setTimeout(k, 80));
    const keep = !!document.querySelector('.ed-workspace-props [data-testid=props]')?.getClientRects().length;
    ptr('pointerup', 0);
    return keep;`);
  ok(noHole, '按住拖动文字时右侧属性栏出现空白洞');
  await openEdit(coastId, 'tab=media&chat=1');
  await captureMatch('切草稿沿海公路', (s) => {
    const rgb = stageRgb(s);
    const cw = whiteDelta(rgb, raw0, CAP_ALL);
    return { ok: cw <= 15, reason: `切草稿沿海公路残留字幕像素 cap=${cw}` };
  });
  await openEdit(id, 'tab=media&chat=1');
  const shotT0Back = await captureMatch('切回周末出发', checkT0Clean);
  await tapClip('coast');
  await checkLayout('caption');
  await click('逐句改');
  await clickNode(`document.querySelector('.ed-workspace-media .ed-cues [data-cue-id=sunset]')?.closest('li').querySelector('.ed-cue-time')`);
  await until(`return !!document.querySelector('.ed-row [data-clip-id=sunset][data-selected]') && Number(${byTest('playhead')}?.dataset.t) === 2e6`);
  ok(await run(`return B('逐句改')?.getAttribute('aria-selected') === 'true' &&
    document.querySelector('.ed-workspace-media .ed-cues li[data-on] textarea')?.value === '去看日落'`), '选中第二句后没有留在逐句改');
  await tapClip('c_studio_check');
  await until(`return !!document.querySelector('.ed-workspace-props [data-testid=props][data-kind=video] [data-section=transform]')?.getClientRects().length &&
    !document.querySelector('.ed-workspace-media [data-testid=props]') && !!document.querySelector('aside[data-live-source=panel] textarea')?.getClientRects().length`);
  const shotT2 = await captureMatch('恢复视频属性', checkT2Clean);
  const w0 = await run('return innerWidth');
  let shotT2Zoom = null;
  try {
    await run(`await window.__TAURI__.event.emit('menu', { action: 'ui_larger' })`);
    await until(`return innerWidth < ${w0} && localStorage.getItem('yx.interfaceZoom') === '110'`);
    shotT2Zoom = await captureMatch('缩放后恢复视频', checkT2Clean);
  } finally {
    await run(`await window.__TAURI__.event.emit('menu', { action: 'ui_actual' })`);
    await until(`return (localStorage.getItem('yx.interfaceZoom') || '100') === '100'`);
  }
  {
    const mp4 = path.join(WORK, 'weekend-check.mp4');
    await doExport(id, { output: mp4, range: [0, 2_500_000] });
    exists(mp4, 1000);
    const exp0 = videoFrameRgb(mp4, 0);
    const exp2 = videoFrameRgb(mp4, 2);
    for (const [label, shot] of [['初始t=0', shotT0Init], ['撤销t=0', shotT0Undo], ['切回t=0', shotT0Back]]) {
      const rgb = stageRgb(shot);
      const mad = regionMad(rgb, exp0, INNER), capMad = regionMad(rgb, exp0, CAP_ALL);
      ok(mad < 14 && capMad < 25, `${label}与导出第 0 秒不一致：mad=${mad.toFixed(1)} capMad=${capMad.toFixed(1)}`);
    }
    for (const [label, shot] of [['跳2s', shotT2], ['缩放2s', shotT2Zoom]]) {
      const rgb = stageRgb(shot);
      const mad = regionMad(rgb, exp2, INNER), capMad2 = regionMad(rgb, exp2, CAP_ALL), capMad0 = regionMad(rgb, exp0, CAP_ALL);
      ok(mad < 14 && capMad2 < 25 && capMad2 + 6 < capMad0, `${label}与导出第 2 秒不一致：mad=${mad.toFixed(1)} capMad2=${capMad2.toFixed(1)} capMad0=${capMad0.toFixed(1)}`);
    }
  }
  await returnHome();
});

await check('0.6.1-基础回归 创作工具：菜单完整，首页单草稿工具先选草稿，编辑器可直接打开', async () => {
  const id = await newDraft('验收工具选择', false);
  await readyHome();
  await clickNode(`document.querySelector('button[aria-label="创作工具"]')`);
  const entries = await until(`const rows = [...document.querySelectorAll('[data-studio-tool]')]; return rows.length && rows.map(x => x.dataset.studioTool)`);
  ok(entries.length === Object.keys(studioLabels).length && Object.keys(studioLabels).every(n => entries.includes(n)), '首页创作工具有重项或缺项：' + entries);
  await clickNode(select('data-studio-tool', 'highlights'));
  await until(`return dlg()?.getAttribute('aria-label') === '${studioLabels.highlights}' && !!${select('data-studio-draft', id)}`);
  ok(await run(`return !${studioBody('highlights')} && location.hash === '#/home'`), '首页工具选草稿前就打开了草稿');
  await clickNode(select('data-studio-draft', id));
  await until(`return !!${studioBody('highlights')}`);
  await closeStudio();
  await openEdit(id);
  await openStudioTool('preflight');
  ok(await run(`return location.hash.startsWith('#/edit/${id}?') && !document.querySelector('[data-studio-draft]')`), '编辑器创作工具没有使用当前草稿');
  await closeStudio();
  await returnHome();
});

await check('0.6.1-基础回归 语句创建：本地预填十组，不发消息、不提前生成草稿', async () => {
  const id = await newDraft('测试本机指令', false);
  await readyHome();
  await openEdit(id, 'tab=media&chat=1');
  const message = '把今天拍的十台车剪成十条抖音视频，每条30秒，自动配音，价格放在最后，全部导出';
  const drafts = await run(`return (await inv('project_list', { covers: false })).length`);
  const input = 'document.querySelector(\'textarea[aria-label="跟 AI 说"]\')';
  await until(`return !!${input}`);
  await run(`ev('ai:event').length = 0`);
  await setField(input, message);
  await clickNode(byTest('local-batch'));
  await until(`const p=${studioBody('batch')};return p && p.querySelectorAll('[data-batch-row]').length === 10 && p.querySelector('input[type=number]')?.value === '30'`);
  await closeStudio();
  ok(await run(`return ev('ai:event').length === 0 && ${input}?.value === ${JSON.stringify(message)} && (await inv('project_list', { covers: false })).length === ${drafts}`), '本地打开向导产生了多余操作');
  await returnHome();
});

await check('0.6.1-基础回归 品牌库：保存两份品牌、重新打开仍能选用，并应用到隔离草稿后撤销', async () => {
  const id = await studioDraft('验收品牌草稿');
  await readyHome();
  await openStudioTool('brand');
  const company = byTest('brand-company'), contact = byTest('brand-contact'), picker = byTest('brand-select');
  const save = async (name, number) => {
    await until(`return !!${company} && !!${contact}`);
    await setField(company, name); await setField(contact, number);
    await clickNode(byTest('brand-save'));
    await until(`const picked = ${picker}?.selectedOptions[0]; return picked?.textContent.includes(${JSON.stringify(name)}) && picked.textContent.includes('使用中')`);
  };
  await save('验收品牌甲', '联系方式甲');
  await clickNode(byTest('brand-new'));
  await save('验收品牌乙', '联系方式乙');
  await closeStudio();
  await openEdit(id);
  await openStudioTool('brand');
  await until(`return ${company}?.value === '验收品牌乙' && ${contact}?.value === '联系方式乙'`);
  await run(`const s = ${picker}; const option = [...s.options].find(o => o.textContent === '验收品牌甲');
    if (!option) throw Error('重新打开后少了第一份品牌');
    s.value = option.value; s.dispatchEvent(new Event('change', { bubbles: true }))`);
  await until(`return ${company}?.value === '验收品牌甲' && ${contact}?.value === '联系方式甲'`);
  await save('验收品牌甲', '联系方式甲');
  await clickNode(byTest('brand-apply'));
  const brandTracks = `const p = (await inv('project_open', { id: '${id}' })).project;
    const branded = p.tracks.filter(t => t.id.startsWith('yx-brand-') && t.clips.length);`;
  await until(`${brandTracks} return branded.length && JSON.stringify(branded).includes('验收品牌甲')`);
  await until(`return !!${studioBody('brand')}?.querySelector('fieldset:not([disabled])')`);
  await closeStudio();
  await clickNode(`document.querySelector('header button[aria-label="撤销（⌘Z）"]')`);
  await until(`${brandTracks} return !branded.length && p.tracks.some(t => t.clips.some(c => c.id === 'c_studio_check'))`);
  await returnHome();
  await run(`const a=await inv('app_info'), key='yx.brands.v1.' + JSON.stringify([a.edition,a.dataDir]);
    const lib=JSON.parse(localStorage.getItem(key));
    const profile=lib.profiles.find(p=>p.company==='验收品牌乙');
    if (!profile) throw Error('找不到测试品牌');
    profile.scripts='密码：' + '虚构占位文本';
    localStorage.setItem(key,JSON.stringify(lib));`);
  await openStudioTool('brand');
  await clickNode(byTest('brand-cleanup'));
  await click('取消');
  await until(`return !!${byTest('brand-cleanup')} && !dlg().textContent.includes('虚构占位文本')`);
  await clickNode(byTest('brand-cleanup'));
  await clickNode(byTest('brand-remove-confirm'));
  await until(`return !${byTest('brand-cleanup')} && ${picker}?.querySelectorAll('option').length>=2`);
  ok(await run(`const a=await inv('app_info'), key='yx.brands.v1.' + JSON.stringify([a.edition,a.dataDir]);
    const lib=JSON.parse(localStorage.getItem(key));
    return lib.profiles.some(p=>p.company==='验收品牌甲' && p.contact==='联系方式甲')
      && lib.profiles.some(p=>p.company==='验收品牌乙' && p.contact==='联系方式乙' && !p.scripts);`), '清理越过了问题字段');
  await closeStudio();
});

await check('品牌库给 AI 对话：存一个品牌（店名、片头口号），在对话里说一句（本机假模型）→ 发给模型的系统提示里带着店名和口号', async () => {
  await fakeAi();
  const id = await studioDraft('品牌给AI草稿');
  await readyHome();
  await openStudioTool('brand');
  await until(`return !!${byTest('brand-company')} && !!${byTest('brand-intro')}`);
  await run(`const b = ${byTest('brand-new')}; if (b && !b.disabled) b.click(); return true`); await sleep(300);
  await setField(byTest('brand-company'), '验收AI品牌店'); await setField(byTest('brand-intro'), '租车就找验收店');
  await clickNode(byTest('brand-save'));
  await until(`return (await inv('settings_get')).ui?.brandLibrary?.includes('验收AI品牌店')`, 10000);
  await closeStudio();
  lastSystem = '';
  await openEdit(id, 'chat=1');
  await run(`ev('ai:event').length = 0; inv('ai_chat_send', { id: '${id}', text: '在第一秒打个标记' })`);
  await until(`return ev('ai:event').some((e) => e.event.type === 'done' || e.event.type === 'error')`, 60000);
  ok(lastSystem.includes('验收AI品牌店') && lastSystem.includes('租车就找验收店'), '系统提示里没有品牌资料：' + lastSystem.slice(-300));
  await returnHome();
  return '系统提示里：' + (lastSystem.match(/店名\/品牌：[^\n]*/)?.[0] ?? '') + ' / ' + (lastSystem.match(/片头口号：[^\n]*/)?.[0] ?? '');
});

await check('0.6.1-基础回归 发布文案：预览和切换平台不写剪贴板，主动复制才写入预览文案', async () => {
  const id = await studioDraft('验收发布文案', undefined, 0, '自驾前先检查胎压');
  await readyHome();
  await openEdit(id);
  await run(`const writes = [], clipboard = navigator.clipboard, exec = document.execCommand;
    const hooks = clipboard ? ['writeText', 'write'].map(name => [name, Object.getOwnPropertyDescriptor(clipboard, name)]) : [];
    for (const [name] of hooks) Object.defineProperty(clipboard, name, { configurable: true, value: async (text) => { writes.push(name === 'writeText' ? text : '[write]') } });
    document.execCommand = function(command, ...args) {
      if (command.toLowerCase() === 'copy') {
        const selected = document.querySelector('textarea[readonly][tabindex="-1"]');
        writes.push(selected instanceof HTMLTextAreaElement ? selected.value : document.getSelection()?.toString() ?? '');
        return true;
      }
      return exec.call(this, command, ...args);
    };
    window.__publishClipboard = { writes, restore() {
      for (const [name, original] of hooks) { if (original) Object.defineProperty(clipboard, name, original); else delete clipboard[name]; }
      document.execCommand = exec;
    } };`);
  try {
    await openStudioTool('publish');
    const topic = byTest('publish-topic'), points = byTest('publish-points'), caption = byTest('publish-caption');
    await until(`return !!${topic} && !!${points}`);
    await setField(topic, '周末自驾租车');
    await setField(points, '取车前检查胎压\n拍照记录车况');
    await fakeAi();
    await click('生成文案');
    await until(`return ${caption}?.value.includes('检查胎压')`);
    await click('小红书');
    await until(`return B('小红书')?.getAttribute('aria-checked') === 'true'`);
    const preview = await until(`const text = ${caption}?.value; return text?.includes('检查胎压') && text`);
    ok(await run(`return window.__publishClipboard.writes.length === 0`), '预览或切换平台已经写入剪贴板');
    await clickNode(byTest('publish-copy-all'));
    const writes = await until(`return window.__publishClipboard.writes.length && window.__publishClipboard.writes`);
    ok(writes.length === 1 && writes[0].includes('周末自驾租车') && writes[0].includes(preview.trim()), '复制的整组文案和当前预览不符');
    await closeStudio();
  } finally {
    await run(`window.__publishClipboard.restore(); delete window.__publishClipboard`);
  }
  await returnHome();
});

await check('0.6.1-基础回归 导出任务：从首页批量加入两份草稿，各自生成真实视频并显示完成', async () => {
  const a = await studioDraft('验收队列甲', SAMPLE_COPY);
  const b = await studioDraft('验收队列乙');
  await readyHome();
  await clickNode(draftBox(a)); await clickNode(draftBox(b));
  await click('批量导出');
  await until(`const p = ${byTest('jobs-batch')}; return dlg()?.getAttribute('aria-label') === '${studioLabels.jobs}'
    && p?.innerText.includes('验收队列甲') && p.innerText.includes('验收队列乙')`);
  const folder = path.join(WORK, '验收队列输出');
  fs.mkdirSync(folder);
  await withPicker([folder], async () => {
    await clickNode(byTest('jobs-folder'));
    await until(`return !!${byTest('jobs-batch')}?.querySelector(${JSON.stringify(`[title="${folder}"]`)})`);
  });
  await clickNode(byTest('jobs-submit'));
  const done = await until(`const jobs = (await inv('export_jobs')).filter(j => j.id === '${a}' || j.id === '${b}');
    return jobs.length === 2 && jobs.every(j => !['running','queued'].includes(j.state)) && jobs`, 180000);
  for (const j of done) {
    ok(j.state === 'done', `队列导出 ${j.state}：${j.error || j.id}`);
    exists(j.output, 1000);
    ok(path.dirname(fs.realpathSync(j.output)) === fs.realpathSync(folder), '导出没有写到隔离的所选文件夹');
    const { w, h } = probe(j.output);
    ok(w > 0 && h > 0, '导出的文件不是可播放的视频');
    await until(`return ${select('data-job', j.job)}?.dataset.state === 'done'`);
  }
  ok(done[0].output !== done[1].output, '批量导出了同一个文件');
  await closeStudio();
  await openStudioTool('jobs');
  await until(`return !!${byTest('jobs-center')} && ${done.map(j => `${select('data-job', j.job)}?.dataset.state === 'done'`).join(' && ')}`);
  await closeStudio();
  await openEdit(a);
  await click('导出');
  await until(`return ${byTest('export-poster')}?.querySelector('img')?.naturalWidth > 0`);
  const tools = await until(`const bar = ${byTest('export-tools')}; return bar && [...bar.querySelectorAll('button')].map(b => b.innerText.trim())`);
  ok(['导出前检查', '平台适配', '发布文案', '任务中心'].every(x => tools.includes(x)), '导出框工具入口缺失：' + tools);
  await click('任务中心');
  await until(`return dlg()?.getAttribute('aria-label') === '${studioLabels.jobs}' && !!${byTest('jobs-center')}`);
  await closeStudio();
  await returnHome();
});

await check('0.6.1-基础回归 导出前检查：正常样片没有缺失，移走真实素材后定位到问题时间', async () => {
  const sample = path.join(WORK, '预检样片.mp4');
  fs.copyFileSync(SAMPLE_COPY, sample);
  const at = 800000;
  const id = await studioDraft('验收预检草稿', sample, at);
  ok((await project(id)).tracks.find(t => t.main).clips[0]?.start === at, '预检样片没有保留片头空隙');
  await readyHome();
  await openEdit(id);
  const scan = async () => {
    await openStudioTool('preflight');
    await clickNode(select('data-preflight', 'scan'));
    await until(`return !!${select('data-preflight', 'result')}`, 90000);
  };
  const missing = select('data-preflight-kind', 'missing');
  await scan();
  ok(await run(`return !${missing}`), '正常隔离样片被报为缺失');
  await closeStudio();
  fs.renameSync(sample, sample + '.隔离');
  await scan();
  await until(`return !!${missing}`);
  await clickNode(missing);
  await until(`const at = Number(document.querySelector('[data-testid=playhead]')?.dataset.t);
    return !dlg() && location.hash.startsWith('#/edit/${id}') && Math.abs(at - ${at}) < 50000`);
  await returnHome();
});

const makeFixture = (name, args) => {
  const output = path.join(WORK, name);
  fs.mkdirSync(path.dirname(output), { recursive: true });
  const ff = spawnSync(FF('ffmpeg'), ['-v', 'error', '-y', ...args, output], { encoding: 'utf8', timeout: 90000 });
  ok(ff.status === 0, '生成隔离样片失败：' + (ff.error?.message || ff.stderr?.trim().split('\n')[0] || ff.status));
  exists(output);
  return output;
};
const movingFixture = (name, seconds, size = '320x180') => makeFixture(name, [
  '-f', 'lavfi', '-i', `testsrc2=size=${size}:rate=24:duration=${seconds}`, '-an',
  '-c:v', 'libx264', '-preset', 'ultrafast', '-crf', '27', '-pix_fmt', 'yuv420p',
]);
await check('多轨剪辑演示：对话分镜、标题和字幕同时落位，本机配音带字幕，跳过不撤销', async () => {
  const media = path.join(UI, 'src/api/mock-media');
  const file = makeFixture('周末出行.mp4', ['-stream_loop', '5', '-i', path.join(UI, 'src/api/mock-media/clip1.mp4'), '-c', 'copy']);
  const id = await studioDraft('周末试驾', file, 0, '', 18e6);
  const dir = await run(`return (await inv('project_list', { covers:false })).find(p=>p.id==='${id}').dir`);
  ok(fs.realpathSync(dir).startsWith(fs.realpathSync(HOME) + path.sep), '素材应在隔离草稿内');
  fs.mkdirSync(path.join(dir, 'assets'), { recursive:true });
  fs.copyFileSync(path.join(media, 'music1.mp3'), path.join(dir, 'assets/试驾配乐.mp3'));
  const before = await snap(id);
  await fakeAi();
  await openEdit(id, 'chat=1');
  const panel = select('data-live-source', 'panel');
  await until(`return !!${panel}?.querySelector('textarea') && !!document.querySelector('[data-clip-id=c_studio_check]')`);
  const reduced = await run(`return matchMedia('(prefers-reduced-motion: reduce)').matches`);
  const overlay = byTest('live-flights');
  const snapshot = `const a=${overlay};if(!a)return false;
    const cursors=[...a.querySelectorAll('[data-track]')].filter(c=>Number(c.style.opacity)>0.15);
    const paths=[...a.querySelectorAll('.ed-live-trail')].filter(x=>Number(x.style.opacity)>0.1);
    return cursors.length>1 && paths.length>1 && { tracks:[...new Set(cursors.map(c=>c.dataset.track))],
      labels:cursors.map(c=>c.textContent), count:cursors.length, paths:paths.length };`;
  const sequence = {
    ops: [
      {op:'split',clip:'c_studio_check',at:12e6},
      {op:'add_track',kind:'text',id:'titles'},
      {op:'add_clip',track:'titles',clip:{id:'intro',name:'周末试驾',start:0,src_in:0,src_out:4e6,source:{type:'text',text:'周末试驾'}}},
      {op:'add_track',kind:'caption',id:'captions'},
      {op:'add_cue',track:'captions',cue:{start:4e6,end:7e6,text:'出发去看风景'}},
      {op:'add_track',kind:'audio',id:'music1',at:0,name:'配乐'},
      {op:'add_clip',track:'music1',clip:{id:'bed',name:'试驾配乐',start:0,src_in:0,src_out:4e6,source:{type:'audio',path:'assets/试驾配乐.mp3',duration:4e6}}},
      {op:'split',clip:'c_studio_check',at:6e6},
      {op:'add_cue',track:'captions',cue:{start:8e6,end:10e6,text:'城市漫游'}},
      {op:'add_clip',track:'music1',clip:{id:'bed-end',name:'收尾配乐',start:14e6,src_in:0,src_out:4e6,source:{type:'audio',path:'assets/试驾配乐.mp3',duration:4e6}}},
      {op:'add_cue',track:'captions',cue:{start:12e6,end:17e6,text:'下一站见'}},
    ],
  };
  try {
    editSequence = sequence;
    await setField(`${panel}.querySelector('textarea')`, '把试驾视频剪成三段，配上标题、三句字幕，片头和片尾加音乐。');
    await clickNode(`${panel}.querySelector('button[type=submit]')`);
    if (!reduced) {
      const frame = await until(snapshot.replace('cursors.length>1', 'cursors.length>=5'), 8000);
      ok(frame.tracks.length >= 4 && frame.labels.includes('分割') && frame.labels.includes('排字幕') && frame.labels.includes('配乐'), '没有按操作显示多轨标签');
    }
    await until(`return !${overlay} && document.querySelectorAll('.ed-row[data-main] [data-clip-id]').length===3`);
  } finally { editSequence = undefined; }
  const after = await snap(id);
  ok(after.revision === before.revision + 1 && after.project.tracks.find(t=>t.id==='captions')?.clips.length===3, '动画重复写入或漏了字幕');
  ok(after.project.tracks.find(t=>t.id==='music1')?.clips.length===2, '配乐没有放在首尾');
  const details = `${panel}.querySelector('[data-live-tool="done"] details')`;
  await clickNode(`${details}?.querySelector('summary')`);
  await until(`return ${details}?.open && ${details}.querySelector('p')?.innerText.length>120`);
  await clickNode(`${details}.querySelector('summary')`);
  await run(`await inv('edit_undo', { id: '${id}' })`);
  await until(`return document.querySelectorAll('.ed-row[data-main] [data-clip-id]').length===1 && !${overlay}`);
  await run(`await inv('voice_speak', { id:'${id}', text:'周末出发。一起看风景。下一站见。', captions:true, at:0 })`, 60);
  if (!reduced) {
    const frame = await until(snapshot, 6000);
    ok(frame.labels.includes('配音') && frame.labels.includes('排字幕'), '自动配音没有两个任务标签');
    await clickNode(byTest('live-skip'));
  }
  await until(`return !${overlay} && !${byTest('live-skip')}`);
  const made = (await snap(id)).project;
  for (const kind of ['audio','caption']) ok(made.tracks.some(t=>t.kind===kind && t.clips.length), '跳过丢了轨道 '+kind);
  await returnHome();
  return reduced ? '系统减少动态效果，已验证数据' : '分镜、字幕、文字、配乐四轨并发，跳过配音演示后仍保留音频和字幕';
});

async function createBatch(count, timeout) {
  const projects = () => run(`return (await inv('project_list', { covers: false })).map(p => p.id)`);
  const before = new Set(await projects());
  const rows = `const rows = [...document.querySelectorAll('[data-batch-row]')];
    if (rows.some(r => r.textContent.includes('失败'))) throw Error('批量生成时一组或多组失败');
    const ids = rows.map(r => r.dataset.draftId);`;
  await clickNode(select('data-batch', 'create'));
  const first = await until(`${rows}
    return rows.length === ${count} && rows[0].dataset.batchRow === '0' && ids.filter(Boolean).length === 1 &&
      document.querySelector('[data-batch=continue]:enabled') && ids[0]`, timeout);
  const added = (await projects()).filter(id => !before.has(id));
  ok(added.length === 1 && added[0] === first, '试剪没有只生成首条草稿');
  await clickNode(select('data-batch', 'continue'));
  const ids = await until(`${rows}
    return rows.length === ${count} && ids.every(Boolean) && document.querySelector('[data-batch=export]:enabled') && ids`, timeout);
  const created = (await projects()).filter(id => !before.has(id));
  ok(ids[0] === first && new Set(ids).size === count && created.length === count && ids.every(id => created.includes(id)), '继续生成后重复创建或遗漏了草稿');
  return ids;
}

if (process.env.ONLY === '门店十组实测') await check('门店十组实测：中文指令、二十张图片、品牌与报价表，逐文件核验成片', async () => {
  const folder = path.join(WORK, '门店素材');
  const output = path.join(WORK, '门店成片');
  fs.mkdirSync(output);
  const names = Array.from({length: 10}, (_, i) => '测试车型' + (i + 1));
  for (const [i, name] of names.entries()) {
    const group = path.join(folder, name);
    fs.mkdirSync(group, { recursive: true });
    for (const n of [7, 8]) {
      fs.copyFileSync(path.join(UI, 'src/api/mock-media/t' + n + '.jpg'), path.join(group, name + '-' + n + '.jpg'));
    }
    ok(i === names.indexOf(name), '分组名称重复');
  }
  const action = (key) => select('data-batch', key);
  await readyHome();
  await openStudioTool('brand');
  await setField(byTest('brand-company'), '试驾中心');
  await setField(byTest('brand-intro'), '本周试驾');
  await setField(byTest('brand-outro'), '欢迎预约');
  const logo = path.join(WORK, '标志.png');
  fs.copyFileSync(path.join(ROOT, 'app/src-tauri/icons/icon.png'), logo);
  await withPicker([logo], async () => {
    await clickNode(byTest('brand-logo'));
    await until(`return ${byTest('brand-logo')}?.title.includes('标志.png')`);
  });
  await clickNode(byTest('brand-save'));
  await until(`return !${byTest('brand-save')} && !!${byTest('brand-new')}?.matches(':enabled')`);
  await closeStudio();
  await click('批量成片');
  await until(`return !!${action('parse')}`);
  await setField(`${byTest('batch')}.querySelector('input[data-autofocus]')`, '十台车剪成十条抖音视频，每条30秒，自动配音，带上门店信息，价格放在最后，全部导出');
  await clickNode(action('parse'));
  await until(`return document.querySelectorAll('[data-batch-row]').length === 10`);
  await clickNode(action('keep-frame'));
  await until(`return ${action('keep-frame')}?.checked`);
  await clickNode(action('brand'));
  await withPicker([MUSIC], async () => {
    await click('本地配乐');
    await until(`return document.querySelector('select[aria-label="背景音乐"]')?.value === ${JSON.stringify(MUSIC)}`);
  });
  await withPicker([folder], async () => {
    await clickNode(action('folder'));
    await until(`return [...document.querySelectorAll('[data-batch-row]')].every(el => el.textContent.includes('2 个画面'))`);
  });
  await clickNode(action('table'));
  await setField(action('csv'), ['文件夹,车型,价格,卖点', ...names.map((n, i) => n + ',' + n + ',' + (201 + i) + '元,全景天窗')].join('\n'));
  await clickNode(action('fill'));
  const ids = await createBatch(10, 300000);
  ok(ids.length === 10 && new Set(ids).size === 10, '十组素材未各自生成草稿');
  for (const [i,id] of ids.entries()) {
    const p = (await snap(id)).project;
    const main = p.tracks.find(t => t.main), caps = p.tracks.find(t => t.kind === 'caption').clips;
    ok(p.name === names[i] && main.clips.every(c => path.basename(c.source.path).startsWith(names[i] + '-')), '画面与车型没有一一对应');
    ok(main.clips.length > 0 && main.clips.every(c => !Object.keys(c.keyframes ?? {}).length), '保留全图时仍在平移或放大海报');
    ok(caps.at(-1).source.text.includes(String(201 + i)) && caps.at(-1).start > 20e6, '报价没有放在最后一句');
    ok(['yx-brand-shop','yx-brand-logo','yx-brand-bed','voice'].every(k => p.tracks.some(t=>t.id === k && t.clips.length)), '缺少门店、标志、配乐或配音');
    ok(!!p.cover, '缺少封面');
  }
  await clickNode(action('export'));
  await until(`return ${byTest('jobs-batch')}?.querySelectorAll('li').length === 10`);
  console.log('十份草稿均已核验，导出清单与草稿一一对应');
  await run(`const s=${byTest('jobs-batch')}.querySelector('select');s.value='720p';s.dispatchEvent(new Event('change',{bubbles:true}));`);
  await withPicker([output], async () => {
    await clickNode(byTest('jobs-folder'));
    await until(`return !!${byTest('jobs-batch')}?.querySelector(${JSON.stringify('[title="' + output + '"]')})`);
  });
  await clickNode(byTest('jobs-submit'));
  await until(`return ${byTest('jobs-center')}?.querySelectorAll('li[data-job]').length === 10`, 60000);
  console.log('十项任务均已入队');
  const files = new Set();
  for (const [i,id] of ids.entries()) {
    const job = await until(`const j=(await inv('export_jobs')).find(j=>j.id==='${id}');
      if(!j || j.state==='running')return false;
      const row=document.querySelector('[data-job="'+j.job+'"]');
      return row?.dataset.state===j.state && j;`, 300000);
    ok(job.state === 'done' && path.dirname(fs.realpathSync(job.output)) === fs.realpathSync(output), '成片导出失败或不在测试目录');
    const { w, h } = probe(job.output);
    const check = spawnSync(FF('ffprobe'), ['-v','error','-show_entries','format=duration:stream=codec_type','-of','json',job.output], {encoding:'utf8'});
    const info = JSON.parse(check.stdout);
    ok(w===720 && h===1280 && Math.abs(Number(info.format.duration)-30)<0.12 && info.streams.some(s=>s.codec_type==='audio'), '画幅、时长或音轨不对');
    files.add(job.output);
    console.log('核验成片 ' + (i+1) + '/10，720×1280，视频和声音齐全');
  }
  ok(files.size === 10, '批量生成覆盖了之前的文件');
  await closeStudio();
  const { aabb, boxInside } = await import('../src/editor/player/snap.ts');
  if (process.env.SHOTS_DIR) fs.mkdirSync(SHOTS, { recursive: true });
  for (const [i, file] of [...files].entries()) {
    const id = ids[i], { project: p } = await snap(id);
    const cue = p.tracks.find(t => t.kind === 'caption').clips.at(-1);
    const at = cue.start + Math.floor((cue.src_out - cue.src_in) / 2);
    const poster = p.tracks.find(t => t.main).clips.find(c => c.start <= at && at < c.start + c.src_out - c.src_in);
    ok(poster?.source.type === 'image', p.name + ' 报价时缺少海报');
    if (process.env.SHOTS_DIR) {
      const shot = path.join(SHOTS, `${names[i]}-${id}-报价.png`);
      const frame = spawnSync(FF('ffmpeg'), ['-v', 'error', '-n', '-ss', String(at / 1e6), '-i', file, '-frames:v', '1', shot]);
      ok(frame.status === 0, p.name + ' 报价帧提取失败');
      exists(shot, 100);
    }
    await attach(id);
    const layers = await run(`return await inv('layers_at', { id: ${JSON.stringify(id)}, t_us: ${at} })`);
    const stage = { x: 0, y: 0, w: p.stage.width, h: p.stage.height };
    const bounds = clip => {
      const quad = layers.find(l => l.id === clip.id)?.quad;
      ok(quad?.length === 4, p.name + ' 报价帧缺少图层 ' + clip.id);
      const box = aabb(quad);
      ok(box.w > 0 && box.h > 0 && boxInside(box, stage), p.name + ' 报价帧图层超出画面 ' + clip.id);
      return box;
    };
    const image = bounds(poster), price = bounds(cue);
    const src = probe(path.join(folder, names[i], path.basename(poster.source.path)));
    ok(!poster.visual.mask && !poster.visual.corner_radius && !Object.values(poster.visual.crop).some(Boolean) &&
      Math.abs(image.h - image.w * src.h / src.w) < 2, p.name + ' 海报裁边或比例改变');
    ok(price.y + price.h <= image.y || image.y + image.h <= price.y ||
      price.x + price.w <= image.x || image.x + image.w <= price.x, p.name + ' 报价字幕压住海报');
  }
});

await check('本地拆条听写：原稿无字幕，按实际声音生成可编辑的带字幕短片', async () => {
  linkSpeechPacks();
  const id = await studioDraft('本地拆条原稿', SAMPLE_COPY, 0, '', 120_000_000);
  const before = await snap(id);
  await readyHome();
  await click('长片拆条');
  await clickNode(select('data-studio-draft', id));
  const body = studioBody('highlights');
  await until(`const panel = ${body}; return !!panel?.querySelector('fieldset:not([disabled])') && !panel.innerText.includes('正在本地听写')`, 180000);
  const state = await run(`const panel = ${body}; return { cues: Number(panel.innerText.match(/已按 (\\d+) 句听写/)?.[1]),
    rows: panel.querySelectorAll('[data-testid=highlights-row]').length, missing: panel.innerText.includes('安装语音识别包'),
    error: !!panel.querySelector('[role=alert]') }`);
  ok(state.cues > 1 && state.rows > 0 && !state.missing, '没有从本机听写获得字幕：' + JSON.stringify(state));
  await clickNode(byTest('highlights-create'));
  console.log('自动听写完成，共 ' + state.cues + ' 句，待生成 ' + state.rows + ' 段');
  const ids = [];
  for (let n = 1; n <= state.rows; n++) {
    const next = await until(`const rows = [...document.querySelectorAll('[data-testid=highlights-result]')];
      if (!${body}?.querySelector('fieldset[disabled]') && rows.length < ${n}) throw Error('生成提前结束，成功 ' + rows.length + ' 段');
      return rows[${n - 1}]?.dataset.draftId;`, 180000);
    ids.push(next);
    console.log('已生成短片 ' + n + '/' + state.rows);
  }
  await until(`return ${byTest('highlights-jobs')}?.disabled === false`, 180000);
  ok(new Set(ids).size === state.rows, '生成的短片编号重复');
  const warnings = await run(`return ${body}?.querySelector('[role=alert]')?.innerText || ''`);
  ok(warnings.split('没有可用配乐，保留原声。').length === ids.length + 1, '未逐条提示缺少配乐：' + warnings);
  let captions = 0;
  for (const child of ids) {
    const p = (await snap(child)).project;
    const n = p.tracks.filter(t => t.kind === 'caption').reduce((total,t) => total + t.clips.length, 0);
    ok(child !== id && n > 0 && p.cover?.image && p.tracks.some(t => t.kind === 'text' && t.clips.length), '短片缺少字幕、标题或封面');
    ok(!p.tracks.some(t => t.kind === 'audio' && t.clips.length), '空曲库不应插入配乐');
    ok(p.tracks.some(t => t.main && !t.muted && t.clips.some(c => c.source.type === 'video' && !c.audio?.muted && c.audio?.volume !== 0)), '拆条后原声被静音');
    captions += n;
  }
  await sameDraft(id, before, '自动听写改变了原稿');
  await closeStudio();
  return `本地听写 ${state.cues} 句，生成 ${ids.length} 个带封面并保留原声的副本，共 ${captions} 条字幕`;
});

await check('0.6.1-创作实操 长片拆条：已有字幕推荐三段，修正范围后生成真实短片副本', async () => {
  const file = movingFixture('拆条验收长片.mp4', 340, '160x90');
  const id = await studioDraft('验收长片原稿', file, 0, '', 340_000_000);
  const cues = ['验收续航', '验收空间', '验收定价', '验收动力', '验收售后'].flatMap((subject, group) =>
    Array.from({ length: 12 }, (_, n) => {
      const start = (group * 68 + n * 5) * 1e6;
      return { op: 'add_cue', track: 't_highlights_check', cue: { start, end: start + 4_900_000, text: subject + (n ? '体验' + n : '？') } };
    }));
  await addFixtureOps(id, [{ op: 'add_track', kind: 'caption', id: 't_highlights_check' }, ...cues]);
  await readyHome();
  await openEdit(id);
  const before = await snap(id);
  await openStudioTool('highlights');
  await until(`return document.querySelectorAll('[data-testid=highlights-row]').length === 3 && !${byTest('highlights-create')}?.disabled`);
  await until(`return /${cues.length} 句字幕/.test(${studioBody('highlights')}.innerText)`);
  const choices = await run(`return [...document.querySelectorAll('[data-testid=highlights-row]')].map(r => r.innerText)`);
  ok([15, 30, 60].every(n => choices.some(text => text.includes(n + ' 秒'))), '没有得到三种时长的字幕推荐：' + choices);
  await setField(byTest('highlights-start'), '-1');
  await until(`return ${byTest('highlights-create')}?.disabled === true`);
  await setField(byTest('highlights-start'), '1');
  await setField(byTest('highlights-end'), '12');
  await setField(byTest('highlights-title'), '验收修订短片');
  await clickNode(`[...${studioBody('highlights')}.querySelectorAll('label')].find(b => b.innerText.trim() === '自动配乐')?.querySelector('input[type=checkbox]:checked')`);
  await clickNode(byTest('highlights-create'));
  const children = await until(`const rows = [...document.querySelectorAll('[data-testid=highlights-result]')];
    return rows.length === 3 && ${byTest('highlights-jobs')}?.disabled === false
      && rows.map(r => ({ id: r.dataset.draftId, name: r.querySelector('span')?.textContent }))`, 120000);
  ok(new Set(children.map(c => c.id)).size === 3 && children.every(c => c.id && c.id !== id), '拆条没有生成三个不同副本');
  for (const child of children) {
    const p = (await snap(child.id)).project;
    ok(p.tracks.some(t => t.kind === 'caption' && t.clips.length) && p.tracks.some(t => t.kind === 'text' && t.clips.length),
      '短片没有带入字幕和标题：' + child.name);
    const picture = clipItems(p).find(c => c.source.type === 'video');
    ok(picture?.source.path.endsWith(path.basename(file)) && picture.start === 0, '短片未使用原视频从新时间线起点开始');
    if (child.name === '验收修订短片') {
      ok(Math.abs(picture.src_in - 1_000_000) < 50_000 && Math.abs(picture.src_out - 12_000_000) < 50_000,
        '短片未按人工修订的范围裁剪');
    }
  }
  const revised = children.find(c => c.name === '验收修订短片');
  ok(revised, '手工修订的标题没有保存');
  await sameDraft(id, before, '拆条修改了原草稿');
  await clickNode(`document.querySelector('[data-testid=highlights-result][data-draft-id="${revised.id}"]')`);
  await until(`return !dlg() && location.hash.startsWith('#/edit/${revised.id}')`);
  await ready();
  await returnHome();
});

await check('0.6.1-创作实操 批量成片：门店模板配不同素材组，预览不落稿，生成后准备批量导出', async () => {
  const folder = path.join(WORK, '批量验收组');
  const photo = makeFixture('批量验收组/01展厅/第一组展厅.png', ['-f', 'lavfi', '-i', 'color=c=navy:s=320x180', '-frames:v', '1']);
  const video = movingFixture('批量验收组/02门口/第二组门口.mp4', 5);
  await readyHome();
  await click('批量成片');
  await until(`return dlg()?.getAttribute('aria-label') === '批量成片' && !!${byTest('batch')}`);
  const batch = (action) => select('data-batch', action);
  const row = (index) => select('data-batch-row', index);
  await click('门店探访');
  await until(`return B('门店探访')?.getAttribute('aria-checked') === 'true'`);
  await setField(`${studioBody('batch')}.querySelector('input[type=number]')`, '10');
  await withPicker([folder], async () => {
    await clickNode(batch('folder'));
    await until(`return ${row(0)}?.innerText.includes('第一组展厅') && ${row(1)}?.innerText.includes('第二组门口')`);
  });
  await clickNode(batch('table'));
  await setField(batch('csv'), '文件夹,车型,价格,卖点\n02门口,验收第二门店,9万元,隔离门口\n01展厅,验收第一门店,8万元,隔离展厅');
  await clickNode(batch('fill'));
  await until(`return ${row(0)}?.innerText.includes('验收第一门店') && ${row(1)}?.innerText.includes('验收第二门店')`);
  await run('esc()');
  await until(`return !!${byTest('confirm-leave')}`);
  await click('继续填写');
  await until(`return !${byTest('confirm-leave')} && ${row(1)}?.innerText.includes('验收第二门店')`);
  const before = await run(`return (await inv('project_list', { covers: false })).map(p => p.id).sort()`);
  await clickNode(batch('preview'));
  await until(`return ${studioBody('batch')}?.querySelector('img[alt="预览模板"]')?.naturalWidth > 0`, 60000);
  ok(await run(`return ${batch('keep-frame')}?.checked === false`), '初次使用应保留原来的模板镜头');
  await clickNode(batch('keep-frame'));
  await until(`return ${batch('keep-frame')}?.checked && !${studioBody('batch')}?.querySelector('img[alt="预览模板"]')`);
  await clickNode(batch('preview'));
  await until(`return ${studioBody('batch')}?.querySelector('img[alt="预览模板"]')?.naturalWidth > 0`, 60000);
  ok(await run(`return JSON.stringify((await inv('project_list', { covers: false })).map(p => p.id).sort()) === ${JSON.stringify(JSON.stringify(before))}`), '模板预览留下了草稿');
  const ids = await createBatch(2, 120000);
  ok(ids[0] !== ids[1] && ids.every(id => !before.includes(id)), '两组素材没有各生成一个新草稿');
  for (const [i, file] of [photo, video].entries()) {
    const p = (await snap(ids[i])).project;
    const other = i ? photo : video;
    const clips = clipItems(p);
    ok(p.stage.width === 1080 && p.stage.height === 1920, '门店模板没有按竖屏生成');
    const main = p.tracks.find(t => t.main);
    ok(main?.clips.length && main.clips.every(c => !Object.keys(c.keyframes ?? {}).length), '完整显示时主轨仍有推拉镜头');
    ok(clips.some(c => c.source.path?.endsWith(path.basename(file))) && !clips.some(c => c.source.path?.endsWith(path.basename(other))), '批量成片混用了两个组的素材');
    const data = JSON.stringify(p.tracks);
    ok(data.includes(i ? '9万元' : '8万元') && data.includes(i ? '隔离门口' : '隔离展厅'), '本组表格行没有生成自己的片内文案');
  }
  await clickNode(batch('export'));
  await until(`const batch = ${byTest('jobs-batch')}; return batch?.innerText.includes('验收第一门店') && batch.innerText.includes('验收第二门店')`);
  await closeStudio();
});

await check('0.6.1-创作实操 多平台适配：实际预览差异，生成三个画幅及朋友圈短版副本', async () => {
  const file = movingFixture('平台适配验收.mp4', 24);
  const id = await studioDraft('验收平台原稿', file, 0, '验收源字幕', 24_000_000);
  await readyHome();
  await openEdit(id);
  const before = await snap(id);
  await openStudioTool('platforms');
  await click('居中铺满');
  const preset = (platform) => select('data-platform', platform);
  const poster = (platform) => select('data-platform-poster', platform);
  await clickNode(`${preset('bili')}?.querySelector('button[data-preview]')`);
  await until(`return ${poster('bili')}?.naturalWidth > 0`, 60000);
  for (const platform of ['red', 'bili', 'moments']) {
    await clickNode(`${preset(platform)}?.querySelector('input[type=checkbox]')`);
    await until(`return ${preset(platform)}?.querySelector('input[type=checkbox]')?.checked === true`);
  }
  await until(`return ${poster('moments')}?.naturalWidth > 0`, 60000);
  await sameDraft(id, before, '平台适配的预览修改了原草稿');
  await clickNode(`document.querySelector('[data-platform-create]')`);
  const targets = { douyin: [1080, 1920, 24], red: [1080, 1440, 24], bili: [1920, 1080, 24], moments: [1080, 1920, 15] };
  const ids = [];
  for (const [platform, [width, height, duration]] of Object.entries(targets)) {
    const draft = await until(`return ${preset(platform)}?.querySelector('[data-edit]')?.dataset.draft`, 120000);
    const p = (await snap(draft)).project;
    ok(p.stage.width === width && p.stage.height === height, `平台 ${platform} 副本画布错误`);
    const main = p.tracks.find(t => t.main)?.clips[0];
    ok(main?.source.type === 'video' && Math.abs((main.src_out - (main.src_in || 0)) / 1e6 - duration) < 0.1,
      `平台 ${platform} 未按目标时间保留原片`);
    ids.push(draft);
  }
  ok(new Set(ids).size === 4 && !ids.includes(id), '不同平台的草稿没有分开保存');
  await sameDraft(id, before, '平台适配的生成修改了原草稿');
  await clickNode(`document.querySelector('[data-platform-export]')`);
  await until(`return ${byTest('jobs-batch')}?.querySelectorAll('li').length === 4`);
  await closeStudio();
  await returnHome();
});

await check('0.6.1-创作实操 智能补画面：本地关键词匹配、合成预览不写项目、确认后补轨', async () => {
  const video = movingFixture('补画面验收原片.mp4', 5);
  const image = makeFixture('验收奔驰内饰.png', ['-f', 'lavfi', '-i', 'color=c=gold:s=320x180', '-frames:v', '1']);
  const id = await studioDraft('验收补画面草稿', video, 0, '', 5_000_000);
  await addFixtureOps(id, [
    { op: 'add_track', kind: 'caption', id: 't_broll_check' },
    { op: 'add_cue', track: 't_broll_check', cue: { start: 1000000, end: 2600000, text: '看看奔驰的内饰' } },
  ]);
  await readyHome();
  await openEdit(id);
  await openStudioTool('broll');
  await withPicker([image], async () => {
    await clickNode(`B('导入画面')`);
    await until(`return (await inv('media_list', { id: '${id}' })).some(m => m.path.split('/').pop() === ${JSON.stringify(path.basename(image))})`);
  });
  const row = byTest('broll-row');
  const chosen = await until(`const row = ${row}; return row?.querySelector('select')?.value`);
  ok(path.basename(chosen) === path.basename(image), '关键词匹配到了错误的素材：' + chosen);
  ok(await run(`return ${row}.innerText.includes('内饰') && ${row}.querySelector('input[type=checkbox]').checked`), '没有显示已选中的字幕关键词');
  const before = await snap(id);
  await click('预览合成画面');
  await until(`return ${byTest('broll-preview')}?.naturalWidth > 0`, 60000);
  await sameDraft(id, before, '合成预览修改了草稿');
  await clickNode(byTest('broll-apply'));
  await until(`const at = Number(${byTest('playhead')}?.dataset.t); return !dlg() && Math.abs(at - 1000000) < 50000`);
  const p = (await snap(id)).project;
  const main = p.tracks.findIndex(t => t.main), overlay = p.tracks[main + 1];
  ok(overlay?.kind === 'video' && overlay.name === '补充画面' && overlay.clips.some(c => c.start === 1000000 && c.source.path?.endsWith(path.basename(image)) && c.audio?.muted),
    '确认后没有生成定位正确的静音补画面轨');
  ok(p.tracks[main].clips.some(c => c.id === 'c_studio_check') && p.tracks.some(t => t.id === 't_broll_check' && t.clips.length), '补画面改掉了原视频或字幕');
  await returnHome();
});

await check('0.6.1-创作实操 素材动态试看：视频悬停静音，用滤镜悬停和弹窗播放真实相邻帧', async () => {
  const file = movingFixture('动态试看验收原片.mp4', 5);
  const id = await studioDraft('验收动态试看草稿', file, 0, '', 4_000_000);
  await readyHome();
  await openEdit(id);
  const before = await snap(id);
  const hover = (expr, active) => run(`const card = ${expr}; if (!card) throw Error('找不到要悬停的卡片');
    card.dispatchEvent(new MouseEvent(${JSON.stringify(active ? 'mouseover' : 'mouseout')}, { bubbles: true, relatedTarget: null }))`);
  const card = `[...document.querySelectorAll('[data-media-path]')].find(el => el.dataset.mediaPath.endsWith(${JSON.stringify(path.basename(file))}))`;
  await until(`return !!(${card})`);
  const reduced = await run(`return matchMedia('(prefers-reduced-motion: reduce)').matches`);
  if (reduced) {
    await hover(card, true);
    ok(await run(`return !(${card})?.querySelector('video')`), '减少动态效果时仍开始视频悬停播放');
  } else {
    const playback = await run(`
      const card = ${card};
      if (!card) throw Error('找不到要悬停的卡片');
      card.scrollIntoView({ block: 'nearest', inline: 'nearest' });
      return await new Promise(resolve => {
        const events = ['loadstart', 'loadeddata', 'playing', 'timeupdate', 'ended', 'error'];
        let last = { event: 'waiting' };
        const finish = () => {
          clearTimeout(timer);
          for (const name of events) card.removeEventListener(name, observe, true);
          resolve({ ...last, connected: card.isConnected, hidden: document.hidden });
        };
        const observe = ({ target: v, type }) => {
          if (!(v instanceof HTMLVideoElement)) return;
          last = { event: type, muted: v.muted, inline: v.playsInline, state: v.readyState, time: v.currentTime, error: v.error?.code };
          if (v.muted && v.playsInline && v.readyState >= 2 && v.currentTime > 0) finish();
        };
        const timer = setTimeout(finish, 20000);
        for (const name of events) card.addEventListener(name, observe, true);
        card.dispatchEvent(new MouseEvent('mouseover', { bubbles: true, relatedTarget: null }));
      })`, 25);
    ok(playback.muted && playback.inline && playback.state >= 2 && playback.time > 0 && !playback.error,
      '悬停视频没有静音内联出画并推进：' + JSON.stringify(playback));
  }
  await hover(card, false);
  await until(`return !(${card})?.querySelector('video')`);

  await clickNode(`document.querySelector('[role=tablist] [data-tab=filter]')`);
  const button = `document.querySelector('section[aria-label=素材] button[title="在当前画面上试看"]')`;
  await until(`return !!${button}`);
  const filterCard = `${button}.closest('[data-library-id]')`;
  const advancing = async (testId) => {
    const frame = byTest(testId);
    await until(`const img = ${frame}; if (!img?.naturalWidth || !img.complete) return false;
      window.__auditionFrame = { index: img.dataset.frame, src: img.src }; return true`, 45000);
    await until(`const img = ${frame}; return img?.complete && img.naturalWidth > 0 &&
      img.dataset.frame !== window.__auditionFrame.index && img.src !== window.__auditionFrame.src`, 10000);
    await run(`delete window.__auditionFrame`);
  };
  if (!reduced) {
    await hover(filterCard, true);
    await advancing('material-hover-trial');
    await hover(filterCard, false);
    await until(`return !${byTest('material-hover-trial')}`);
  }
  await clickNode(button);
  if (reduced) await clickNode(`B('播放预览')`);
  await advancing('material-trial');
  await closeStudio();
  await sameDraft(id, before, '试听/试看把素材效果应用到了草稿');
  await returnHome();
});

{
  const durationOf = (file) => Number(spawnSync(FF('ffprobe'), ['-v', 'error', '-show_entries', 'format=duration', '-of', 'csv=p=0', file], { encoding: 'utf8' }).stdout);
  const textOf = (id) => `${byTest(id)}?.innerText`;

  await check('收口 发布文案：带长号码的要点不发出去、说清几句；主题带联系方式出红字，改回来就没了', async () => {
    await fakeAi();
    const id = await newDraft('收口发布', false);
    await readyHome();
    await openEdit(id);
    await openStudioTool('publish');
    await until(`return !!${byTest('publish-topic')} && !!${byTest('publish-points')}`);
    await setField(byTest('publish-topic'), '周末自驾租车');
    await setField(byTest('publish-points'), '到手价 12999 元\n电话 13812345678');
    const said = await until(`return ${textOf('publish-skipped')}`);
    ok(said.includes('有 1 句'), '没说清几句没用上：' + said);
    lastBody = '';
    await click('生成文案');
    ok(await soonNode(async () => lastBody.includes('12999'), 30000), '价格没发给模型');
    ok(!lastBody.includes('13812345678'), '电话号码发给了模型');
    await setField(byTest('publish-topic'), '联系 13812345678');
    await until(`return !!${byTest('publish-subject-private')}`);
    await setField(byTest('publish-topic'), '周末自驾租车');
    await until(`return !${byTest('publish-subject-private')}`);
    await run('esc()');
    await until(`return !!${byTest('confirm-leave')} || !dlg()`);
    if (await run(`return !!${byTest('confirm-leave')}`)) await clickNode(byTest('keep-later'));
    await until('return !dlg()');
    await returnHome();
    return said;
  });

  await check('收口 发布前查错别字：带电话的字幕行没查，并说清几行', async () => {
    await fakeAi();
    const id = await studioDraft('收口查错字', undefined, 0, '电话：13812345678');
    await readyHome();
    await openEdit(id);
    await openStudioTool('preflight');
    await run(`[...document.querySelectorAll('label')].find((x) => x.innerText.includes('再用 AI 查错别字')).click()`);
    lastBody = '';
    await clickNode(select('data-preflight', 'scan'));
    const said = await until(`return ${textOf('preflight-typo-skipped')}`, 90000);
    ok(said.includes('有 1 行'), '没说清几行没查：' + said);
    ok(!lastBody.includes('13812345678'), '电话号码发给了模型');
    await closeStudio();
    await returnHome();
    return said;
  });

  await check('收口 重新链接：同名同大小的文件有两份要说清，换到只有一份的子文件夹接上', async () => {
    const base = path.join(WORK, '重链'), from = path.join(base, '原/片.mp4'), one = path.join(base, '新/一/片.mp4'), two = path.join(base, '新/二/片.mp4');
    for (const f of [from, one, two]) { fs.mkdirSync(path.dirname(f), { recursive: true }); fs.copyFileSync(SAMPLE_COPY, f); }
    const id = await newDraft('收口重链', false);
    await run(`await inv('media_import', { id: ${JSON.stringify(id)}, paths: [${JSON.stringify(from)}] })`, 60);
    fs.rmSync(from);
    await openEdit(id);
    const lost = `document.querySelector('[data-testid=media-lost] button')`;
    fs.writeFileSync(PICK, path.join(base, '新'));
    await clickNode(lost);
    const said = await until(`const m = T().match(/[^\\n]*找到多份[^\\n]*/); return m && m[0]`, 30000);
    fs.writeFileSync(PICK, path.dirname(one));
    await clickNode(lost);
    await until(`return !document.querySelector('[data-testid=media-lost]')`, 30000);
    const paths = await run(`return (await inv('media_list', { id: ${JSON.stringify(id)} })).map((m) => m.path)`);
    fs.writeFileSync(PICK, '');
    ok(paths.length === 1 && fs.realpathSync(paths[0]) === fs.realpathSync(one), '没接到子文件夹那份：' + paths);
    await nav('#/home');
    return said;
  });

  await check('收口 协作目录清理：已经下线的目录重开软件后删掉', async () => {
    const dir = path.join(HOME, 'data/mep', 'o-' + '0123456789abcdef01234567');
    fs.mkdirSync(path.join(HOME, 'data/mep'), { recursive: true, mode: 0o700 });
    fs.mkdirSync(dir, { mode: 0o700 });
    fs.writeFileSync(path.join(dir, 'status.json'), JSON.stringify({ mep: 1, state: 'offline', revision: '0000000000000001' }), { mode: 0o600 });
    await restartApp();
    ok(await soonNode(async () => !fs.existsSync(dir), 10000), '下线的协作目录还在：' + dir);
  });

  await check('收口 老草稿：超范围的字重和换行宽度打开时拉回合法范围', async () => {
    const id = await studioDraft('收口老草稿', undefined, 0, '老草稿字幕');
    const dir = await run(`return (await inv('project_list', { covers: false })).find((p) => p.id === ${JSON.stringify(id)}).dir`);
    await nav('#/home');
    const file = path.join(dir, 'project.yxproj');
    const saved = JSON.parse(fs.readFileSync(file, 'utf8'));
    const track = saved.tracks.find((t) => t.kind === 'caption');
    track.caption_style = { ...track.caption_style, text: { ...track.caption_style?.text, weight: 950 }, max_width: 1.5 };
    fs.writeFileSync(file, JSON.stringify(saved));
    await restartApp();
    const style = (await project(id)).tracks.find((t) => t.kind === 'caption').caption_style;
    ok(style.text.weight === 900 && style.max_width === 1, '没拉回合法范围：' + JSON.stringify({ weight: style.text.weight, max_width: style.max_width }));
    await openEdit(id);
    ok(!(await run(`return T().includes('草稿内容不对')`)), '打开报草稿内容不对');
    await nav('#/home');
    return `字重 ${style.text.weight}，换行宽度 ${style.max_width}`;
  });

  await check('收口 mkv 导出：声音比画面长的素材整段放上时间线能导出', async () => {
    const file = makeFixture('收口.mkv', ['-f', 'lavfi', '-i', 'testsrc=size=360x640:rate=30:duration=2', '-f', 'lavfi', '-i', 'sine=frequency=440:duration=2.5', '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-c:a', 'aac']);
    const id = await studioDraft('收口mkv', file, 0, '', 10_000_000);
    const out = path.join(WORK, '收口-mkv.mp4');
    await doExport(id, { output: out, width: 360, height: 640, fps: 30 });
    exists(out, 1000);
    const seconds = durationOf(out);
    ok(Math.abs(seconds - 2.5) <= 0.15, '成片时长不对：' + seconds);
    return `${seconds} 秒`;
  });

  await check('收口 PPT 整页大图：5334×3200 的单页图片 PPT 能从素材面板导入', async () => {
    const png = makeFixture('收口大图.png', ['-f', 'lavfi', '-i', 'color=c=blue:s=5334x3200', '-frames:v', '1']);
    const work = path.join(WORK, '收口ppt'), deck = path.join(WORK, '收口大图.pptx');
    const put = (rel, data) => { fs.mkdirSync(path.dirname(path.join(work, rel)), { recursive: true }); fs.writeFileSync(path.join(work, rel), data); };
    const ns = 'xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"';
    const rt = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships';
    const rel = (ty, target) => `<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId2" Type="${rt}/${ty}" Target="${target}"/></Relationships>`;
    put('[Content_Types].xml', '<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>');
    put('ppt/presentation.xml', `<?xml version="1.0"?><p:presentation ${ns}><p:sldIdLst><p:sldId id="256" r:id="rId2"/></p:sldIdLst><p:sldSz cx="12192000" cy="6858000"/></p:presentation>`);
    put('ppt/_rels/presentation.xml.rels', rel('slide', 'slides/slide1.xml'));
    put('ppt/slides/slide1.xml', `<?xml version="1.0"?><p:sld ${ns}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:pic><p:nvPicPr><p:cNvPr id="2" name="图"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="12192000" cy="6858000"/></a:xfrm></p:spPr></p:pic></p:spTree></p:cSld></p:sld>`);
    put('ppt/slides/_rels/slide1.xml.rels', rel('image', '../media/image1.png'));
    put('ppt/media/image1.png', fs.readFileSync(png));
    const zip = spawnSync('zip', ['-q', '-r', deck, '.'], { cwd: work });
    ok(zip.status === 0, '打包 PPT 失败');
    const id = await newDraft('收口PPT', false);
    await openEdit(id);
    fs.writeFileSync(PICK, deck);
    await click('导入 PDF / PPT');
    await until(`return !!dlg()?.querySelector('button[type=submit]')`, 10000);
    await run(`dlg().querySelector('button[type=submit]').click()`);
    await until(`return !dlg() || !!dlg()?.querySelector('[role=alert]')`, 60000);
    const why = await run(`return dlg()?.querySelector('[role=alert]')?.innerText || ''`);
    fs.writeFileSync(PICK, '');
    ok(!why, '导入报错：' + why);
    const items = await run(`return (await inv('media_list', { id: ${JSON.stringify(id)} })).map((m) => m.path)`);
    ok(items.length === 1 && items[0].endsWith('p001.png'), '应当得到 1 页：' + items);
    await nav('#/home');
  });
}

await check('工作室自动存：批量成片填了一组不关框直接关软件，品牌库改了没存、发布文案和拆条各填一点（点「留着下次填」），重开都还在；批量成片点「放弃未生成内容」再开是空的，点「留着下次填」再开还在', async () => {
  const tag = path.basename(WORK).slice(-6);
  const group = '自动存门口' + tag, shopName = '自动存没存的店' + tag, topic = '自动存的主题' + tag, title = '自动存的标题' + tag;
  makeFixture(`自动存一组/01门口/${group}.png`, ['-f', 'lavfi', '-i', 'color=c=teal:s=320x180', '-frames:v', '1']);
  const folder = path.join(WORK, '自动存一组');
  const file = movingFixture('自动存长片.mp4', 60, '160x90');
  const id = await studioDraft('自动存原稿', file, 0, '', 60_000_000);
  await addFixtureOps(id, [{ op: 'add_track', kind: 'caption', id: 't_keep' }, ...Array.from({ length: 12 }, (_, n) => ({ op: 'add_cue', track: 't_keep', cue: { start: n * 5e6, end: n * 5e6 + 4.9e6, text: (n < 6 ? '自动存续航' : '自动存空间') + n } }))]);
  const batch = (a) => select('data-batch', a), row0 = select('data-batch-row', 0);
  const keepLater = async () => { await run('esc()'); await until(`return !!${byTest('confirm-leave')} || !dlg()`); if (await run(`return !!${byTest('confirm-leave')}`)) await clickNode(byTest('keep-later')); await until('return !dlg()'); };
  await readyHome();
  await openStudioTool('brand');
  await until(`return !!${byTest('brand-company')}`);
  const brandWas = await run(`return ${byTest('brand-company')}.value`);
  await setField(byTest('brand-company'), shopName);
  await keepLater();
  await openEdit(id);
  await openStudioTool('publish');
  await until(`return !!${byTest('publish-topic')}`);
  await setField(byTest('publish-topic'), topic);
  await keepLater();
  await openEdit(id);
  await openStudioTool('highlights');
  await until(`return !!${byTest('highlights-title')}`, 30000);
  await setField(byTest('highlights-title'), title);
  await keepLater();
  await readyHome();
  await click('批量成片');
  await until(`return dlg()?.getAttribute('aria-label') === '批量成片' && !!${byTest('batch')}`);
  await withPicker([folder], async () => { await clickNode(batch('folder')); await until(`return ${row0}?.innerText.includes(${JSON.stringify(group)})`); });
  await soon(`return (localStorage.getItem('yx.studio.batch.-') || '').includes(${JSON.stringify(group)})`, 800);
  await restartApp();
  const notes = [];
  await readyHome();
  await click('批量成片');
  await until(`return dlg()?.getAttribute('aria-label') === '批量成片' && !!${byTest('batch')}`);
  await until(`return ${row0}?.innerText.includes(${JSON.stringify(group)})`, 8000).catch(() => { throw new Error('重开以后批量成片填的那组没了'); });
  notes.push('批量成片那组在');
  await run('esc()'); await until(`return !!${byTest('confirm-leave')}`);
  await click('放弃未生成内容'); await until('return !dlg()');
  const afterDiscard = await run(`return localStorage.getItem('yx.studio.batch.-') === null`);
  await click('批量成片');
  await until(`return dlg()?.getAttribute('aria-label') === '批量成片' && !!${byTest('batch')}`);
  await soon(`return !!${row0}`, 600);
  ok(await run(`return !${row0}?.innerText.includes(${JSON.stringify(group)})`), '点了放弃再开还有那组：本机存的 ' + await run(`return String(localStorage.getItem('yx.studio.batch.-')).slice(0, 120)`));
  ok(afterDiscard, '点了放弃，本机存的那份没删');
  notes.push('放弃后空了');
  await withPicker([folder], async () => { await clickNode(batch('folder')); await until(`return ${row0}?.innerText.includes(${JSON.stringify(group)})`); });
  await keepLater();
  await click('批量成片');
  await until(`return ${row0}?.innerText.includes(${JSON.stringify(group)})`, 8000).catch(() => { throw new Error('点「留着下次填」再开，那组没了'); });
  await run('esc()'); await until(`return !!${byTest('confirm-leave')}`); await click('放弃未生成内容'); await until('return !dlg()');
  notes.push('留着下次填再开还在');
  await openStudioTool('brand');
  await until(`return ${byTest('brand-company')}?.value === ${JSON.stringify(shopName)}`, 8000).catch(async () => { throw new Error('品牌库没存的改动重开没了：' + await run(`return ${byTest('brand-company')}?.value`)); });
  await run('esc()'); await until(`return !!${byTest('confirm-leave')} || !dlg()`); if (await run(`return !!${byTest('confirm-leave')}`)) await click('放弃修改'); await until('return !dlg()');
  notes.push('品牌库没存的在');
  await openEdit(id);
  await openStudioTool('publish');
  await until(`return ${byTest('publish-topic')}?.value === ${JSON.stringify(topic)}`, 8000).catch(async () => { throw new Error('发布文案填的重开没了：' + await run(`return ${byTest('publish-topic')}?.value`)); });
  await keepLater();
  await openEdit(id);
  await openStudioTool('highlights');
  await until(`return [...document.querySelectorAll('[data-testid=highlights-title]')].some((x) => x.value === ${JSON.stringify(title)})`, 15000).catch(async () => { throw new Error('拆条填的重开没了：' + await run(`return [...document.querySelectorAll('[data-testid=highlights-title]')].map((x) => x.value).join('|')`)); });
  await keepLater();
  notes.push('发布文案、拆条填的在');
  await returnHome();
  return notes.join('；') + `（品牌库原来是「${brandWas}」）`;
});

cleanup();
console.log(`\n通过 ${pass} 条，没过 ${fail} 条`);
if (!pass && !fail) { console.error('ONLY 没有匹配到任何用例'); process.exit(2); }
process.exit(fail ? 1 : 0);
