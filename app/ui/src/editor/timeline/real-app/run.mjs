#!/usr/bin/env node
import { spawn, execFileSync } from 'node:child_process';
import { createServer } from 'node:http';
import { writeTextPptx } from '../../../../scripts/text-pptx.mjs';
import { pageHook } from '../../../../scripts/page-hook.mjs';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, extname, join, resolve } from 'node:path';

const UI = resolve(import.meta.dirname, '../../../..');
const RS = resolve(UI, '../..');
const APP = process.env.YX_APP ?? join(RS, 'target/UI/debug/yunxin-jianji-rs');
const UI_PORT = Number(process.env.YUNXIN_DEV_PORT) || 5193;
const ONLY = process.env.ONLY ? process.env.ONLY.split('|').map((w) => w.trim()).filter(Boolean) : null;
if (ONLY && process.env.EVAL) { console.error('ONLY 和 EVAL 不能同时使用'); process.exit(2); }
const S = 1_000_000;
if (!existsSync(APP)) { console.error(`没有软件：${APP}（先编外壳）`); process.exit(2); }

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const home = mkdtempSync(join(tmpdir(), 'yx-d3-'));
const dist = join(home, 'dist');
mkdirSync(join(home, 'data'), { recursive: true });
writeFileSync(join(home, 'data/settings.json'), JSON.stringify({ preview: { scrubAudio: false } }));
const SAMPLE = join(home, '样片.mp4');
const ffmpeg = existsSync(join(dirname(APP), 'ffmpeg')) ? join(dirname(APP), 'ffmpeg') : 'ffmpeg';
execFileSync(ffmpeg, ['-v', 'error', '-y', '-f', 'lavfi', '-i', 'testsrc2=s=540x960:r=30:d=3', '-f', 'lavfi', '-i', 'smptebars=s=540x960:r=30:d=3', '-f', 'lavfi', '-i', 'anullsrc=r=48000:cl=stereo',
  '-filter_complex', '[0:v][1:v]concat=n=2:v=1:a=0[v]', '-map', '[v]', '-map', '2:a', '-t', '6', '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-c:a', 'aac', SAMPLE]);
const SAMPLE2 = join(home, '样片2.mp4'), SAMPLE3 = join(home, '样片3.mp4');
copyFileSync(SAMPLE, SAMPLE2);
copyFileSync(SAMPLE, SAMPLE3);
const MUSIC = join(home, '配乐.m4a');
execFileSync(ffmpeg, ['-v', 'error', '-y', '-f', 'lavfi', '-i', 'aevalsrc=0.8*sin(2*PI*1000*t)*lt(mod(t\\,0.5)\\,0.05):s=44100:d=12', '-c:a', 'aac', MUSIC]);
const PDF = join(home, '门店介绍.pdf'), PPT = join(home, '有字的.pptx'), TEXT_PPT = join(home, '年度总结.pptx');
{
  const objs = ['<< /Type /Catalog /Pages 2 0 R >>', '<< /Type /Pages /Kids [3 0 R 5 0 R] /Count 2 >>'];
  for (const rgb of ['0.9 0.1 0.1', '0.1 0.2 0.9']) { const c = `${rgb} rg 0 0 540 960 re f`; objs.push(`<< /Type /Page /Parent 2 0 R /MediaBox [0 0 540 960] /Contents ${objs.length + 2} 0 R >>`, `<< /Length ${c.length} >>\nstream\n${c}\nendstream`); }
  let out = '%PDF-1.4\n'; const at = [];
  objs.forEach((o, i) => { at.push(out.length); out += `${i + 1} 0 obj\n${o}\nendobj\n`; });
  const x = out.length;
  out += `xref\n0 ${objs.length + 1}\n0000000000 65535 f \n${at.map((o) => `${String(o).padStart(10, '0')} 00000 n \n`).join('')}trailer\n<< /Size ${objs.length + 1} /Root 1 0 R >>\nstartxref\n${x}\n%%EOF\n`;
  writeFileSync(PDF, out, 'latin1');
  const src = join(home, 'pptx'), P = 'xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"';
  const put = (rel, text) => { mkdirSync(dirname(join(src, rel)), { recursive: true }); writeFileSync(join(src, rel), text); };
  put('[Content_Types].xml', '<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>');
  put('ppt/presentation.xml', `<?xml version="1.0"?><p:presentation ${P}><p:sldIdLst><p:sldId id="256" r:id="rId1"/></p:sldIdLst><p:sldSz cx="12192000" cy="6858000"/></p:presentation>`);
  put('ppt/_rels/presentation.xml.rels', '<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/></Relationships>');
  put('ppt/slides/slide1.xml', `<?xml version="1.0"?><p:sld ${P}><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:t>门店介绍</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>`);
  execFileSync('zip', ['-q', '-r', PPT, '.'], { cwd: src });
  writeTextPptx(TEXT_PPT, join(home, 'text-pptx'));
}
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
const seen = [];
let nextOps = null;
const fakeAi = createServer((q, r) => {
  let b = '';
  q.on('data', (c) => { b += c; });
  q.on('end', () => {
    if (q.url !== '/v1/chat/completions') { r.writeHead(404).end(); return; }
    const body = JSON.parse(b || '{}'), ms = body.messages ?? [];
    if (q.headers.authorization !== 'Bearer sk-test-not-real' || body.model !== 'fake') { r.writeHead(401).end(); return; }
    seen.push(body);
    const after = ms.at(-1)?.role === 'tool';
    const clip = /"clip":"([^"]+)"/.exec(String(ms.filter((m) => m.role === 'user').at(-1)?.content ?? ''))?.[1];
    const plan = !after && nextOps ? nextOps : null;
    if (plan) nextOps = null;
    const msg = plan ? { role: 'assistant', content: '', tool_calls: [{ id: 'call_1', type: 'function', function: { name: 'jianji_timeline', arguments: JSON.stringify(plan) } }] }
      : after || !clip ? { role: 'assistant', content: clip ? '转好了。' : '没看到选中的片段。' }
      : { role: 'assistant', content: '', tool_calls: [{ id: 'call_1', type: 'function', function: { name: 'jianji_timeline', arguments: JSON.stringify({ ops: [{ op: 'rotate', clip, degrees: 90 }], notes: ['转一下'] }) } }] };
    r.writeHead(200, { 'content-type': 'application/json' }).end(JSON.stringify({ id: 'x', object: 'chat.completion', model: 'fake', choices: [{ index: 0, message: msg, finish_reason: plan || !(after || !clip) ? 'tool_calls' : 'stop' }], usage: { prompt_tokens: 10, completion_tokens: 5, total_tokens: 15 } }));
  });
});
await new Promise((ok) => fakeAi.listen(0, '127.0.0.1', ok));
const FP = fakeAi.address().port;
const BOOT = `(()=>{if(window.__boot)return;window.__boot=1;const P='http://127.0.0.1:${HP}';const T=window.__TAURI__;window.__ev={};for(const n of ['project:changed','preview:state','ai:event']){T.event.listen(n,e=>{const a=(window.__ev[n]=window.__ev[n]||[]);a.push(e.payload);if(a.length>2000)a.shift();});}const AF=Object.getPrototypeOf(async function(){}).constructor;const one=async(t)=>{const n=t.indexOf('\\n');const id=t.slice(0,n);let out;try{const v=await new AF('inv','ev',t.slice(n+1))(T.core.invoke,k=>window.__ev[k]||[]);out={ok:v===undefined?null:v};}catch(e){out={err:e?.message||e?.code||e?.name||String(e)};}try{await fetch(P+'/result',{method:'POST',body:id+'\\n'+JSON.stringify(out)});}catch(e){}};(async()=>{try{await fetch(P+'/hello');}catch(e){}for(;;){let t='';try{t=await(await fetch(P+'/next',{cache:'no-store'})).text();}catch(e){await new Promise(r=>setTimeout(r,500));continue;}if(t)void one(t);else await new Promise(r=>setTimeout(r,120));}})();})()`;

const PRELUDE = `
const $ = (s) => document.querySelector(s), $$ = (s) => [...document.querySelectorAll(s)];
const ok = (v, why) => { if (!v) throw new Error(why); };
const proj = async () => (await inv('project_snapshot', { id: ID })).project;
const all = (p) => p.tracks.flatMap((t) => t.clips.map((c) => ({ ...c, track: t.id, kind: t.kind, main: !!t.main, tname: t.name })));
const clipEl = (id) => $('.ed-row [data-clip-id="' + id + '"]');
const mid = (el) => { const r = el.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; };
const ptr = (el, type, x, y, o = {}) => el.dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: type === 'pointerup' ? 0 : 1, pointerId: 1, isPrimary: true, pointerType: 'mouse', ...o }));
const tap = (el, x, y, o = {}) => { if (x === undefined) [x, y] = mid(el); ptr(el, 'pointerdown', x, y, o); ptr(el, 'pointerup', x, y, o); el.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, clientX: x, clientY: y, ...o })); };
const key = (code, o = {}) => { const e = new KeyboardEvent('keydown', { code, key: o.key ?? code, bubbles: true, cancelable: true, ...o }); window.dispatchEvent(e); return e.defaultPrevented; };
const pick = (id, o) => { const el = clipEl(id); ok(el, '时间线上没有片段 ' + id); tap(el, undefined, undefined, o); };
const picked = () => $$('.ed-row [data-clip-id][data-selected]').map((e) => e.dataset.clipId);
const playhead = () => Number($('[data-testid=playhead]').dataset.t);
const zoom = () => 2 * Math.pow(300, Number($('[data-testid=zoom]').value));
const seek = (t) => { const r = $('[data-testid=ruler]'), b = r.getBoundingClientRect(), sc = $('[data-testid=lanes]').scrollLeft; const x = b.left + (t / 1e6) * zoom() - sc; ptr(r, 'pointerdown', x, b.top + 5); ptr(r, 'pointerup', x, b.top + 5); };
const rightClick = (id) => { const el = clipEl(id); ok(el, '时间线上没有片段 ' + id); const [x, y] = mid(el); el.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: x, clientY: y, button: 2 })); };
const menuItem = (item) => $$('[data-testid=clip-menu] [role=menuitem]').find((m) => m.textContent.startsWith(item));
const tbBtn = (label) => { const b = $$('[role=toolbar] button').find((x) => x.getAttribute('aria-label') === label); ok(b, '工具条上没有「' + label + '」'); return b; };
const setVal = (el, v) => { Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), 'value').set.call(el, v); el.dispatchEvent(new Event('input', { bubbles: true })); el.dispatchEvent(new Event('change', { bubbles: true })); };
const toast = () => $('.ed-toast')?.textContent ?? '';
/* 第八波 M1：时刻 → 窗口里的 x；某条轨的 y；把素材栏的一样（Dragged）拖到某个点上放下（真 DragEvent + DataTransfer，走时间线的 onDrop） */
const xAt = (t) => { const s = $('[data-testid=lanes]'); return s.getBoundingClientRect().left + (t / 1e6) * zoom() - s.scrollLeft; };
const rowY = (track, at = 0.5) => { const r = $('.ed-row[data-track="' + track + '"]').getBoundingClientRect(); return r.top + r.height * at; };
const dropItem = (d, x, y) => { const dt = new DataTransfer(); dt.setData('application/x-yunxin-material', JSON.stringify(d)); const el = document.elementFromPoint(x, y); ok(el && el.closest('.ed-tl-scroll'), '落点不在时间线上'); el.dispatchEvent(new DragEvent('drop', { bubbles: true, cancelable: true, clientX: x, clientY: y, dataTransfer: dt })); };
`;

let app = null;
function page(code, ctx = {}, secs = 30) {
  return hook.run(`${PRELUDE}\nconst ID = ${JSON.stringify(ctx.id ?? '')};\n${code}`, secs);
}
const ctx = { title: 'x1' };
const run = (code, secs) => page(code, ctx, secs);
async function until(code, ms = 15000, what = '') {
  const stop = Date.now() + ms;
  for (;;) {
    const v = await run(code);
    if (v) return v;
    if (Date.now() > stop) throw new Error(`等不到${what ? `「${what}」` : `：${code.trim().slice(0, 100)}`}`);
    await sleep(200);
  }
}
const ok = (v, why) => { if (!v) throw new Error(why); };
async function menu(id, item) {
  await run(`rightClick(${JSON.stringify(id)})`);
  const got = await until(`return !!$('[data-testid=clip-menu]') && $$('[data-testid=clip-menu] [role=menuitem]').map((m) => m.textContent)`, 3000, '右键菜单');
  ok(got.some((t) => t.startsWith(item)), `右键菜单里没有「${item}」：${got.join('、')}`);
  await run(`menuItem(${JSON.stringify(item)}).click()`);
}
const near = (a, b, tol) => Math.abs(a - b) <= tol;

const cleanup = () => { try { app?.kill(); } catch {  } ui.close(); hook.close(); fakeAi.close(); };
process.on('SIGINT', () => { cleanup(); rmSync(home, { recursive: true, force: true }); process.exit(130); });

let bad = 0, passed = 0;
async function step(name, fn) {
  if (ONLY && !ONLY.some((w) => name.includes(w))) return;
  try { const note = await fn(); passed++; console.log(`好  ${name}${note ? `  → ${typeof note === 'string' ? note : JSON.stringify(note)}` : ''}`); }
  catch (e) { bad++; console.log(`坏  ${name}：${String(e.message).split('\n')[0]}`); }
}

try {
  app = spawn(APP, [], { stdio: 'ignore', env: { ...process.env, YUNXIN_QUIET_START: 'hidden', YUNXIN_FAKE_MIC: '1', HOME: home, YUNXIN_DATA_DIR: join(home, 'data'), YUNXIN_DEV_PORT: String(UI_PORT), YUNXIN_DEBUG_JS: BOOT } });
  app.on('exit', (code) => { if (!hook.ready) console.error(`软件自己退出了（${code}），页面钩子还没连上`); });
  for (let i = 0; !hook.ready; i++) { if (i > 300) throw new Error('软件开了 60 秒，页面钩子没连上'); await sleep(200); }

  ctx.id = await run(`
    const p = await inv('project_create', { name: '时间线验收' });
    const [m] = await inv('media_import', { id: p.id, paths: [${JSON.stringify(SAMPLE)}] });
    const main = (await inv('project_open', { id: p.id })).project.tracks.find((t) => t.main);
    const v = (id, from, to) => ({ id, name: '样片', start: 0, src_in: from, src_out: to, source: { type: 'video', path: m.path, duration: m.duration } });
    await inv('edit_apply', { id: p.id, ops: [
      { op: 'insert_clip', track: main.id, at: 0, clip: v('v1', 0, 4000000) },
      { op: 'insert_clip', track: main.id, at: 4000000, clip: v('v2', 1000000, 5000000) },
      { op: 'add_transition', clip: 'v2', kind: 'dissolve', duration: 600000 },
      { op: 'add_track', kind: 'text', id: 'tT' },
      { op: 'add_clip', track: 'tT', clip: { id: 'x1', name: '标题', start: 500000, src_in: 0, src_out: 2500000, source: { type: 'text', text: '租车先看这里' } } },
    ] });
    location.hash = '#/edit/' + p.id + '?chat=0';
    return p.id`, 60);
  await until(`return !!clipEl('v1') && !!clipEl('x1')`, 30000, '剪辑页画出来');
  await sleep(800);

  if (process.env.EVAL) {
    for (const part of readFileSync(process.env.EVAL, 'utf8').split('\n---\n')) {
      const nap = /^SLEEP (\d+)$/.exec(part.trim());
      if (nap) { await sleep(Number(nap[1])); continue; }
      try { console.log(JSON.stringify(await run(part))); } catch (e) { console.log('错：' + e.message); }
    }
  } else {
    await runSteps();
    if (!passed && !bad) throw new Error('没有匹配到任何时间线用例');
  }
} catch (e) {
  bad++;
  console.log(`坏  ${e.message}`);
} finally {
  cleanup();
  rmSync(home, { recursive: true, force: true });
}
console.log(`通过 ${passed} 步，坏了 ${bad} 步`);
process.exit(bad ? 1 : 0);

async function runSteps() {
  const p = () => run(`return await proj()`);
  const clips = async () => run(`return all(await proj())`);

  await step('点片段选中、⌘A 全选、Esc 取消', async () => {
    await run(`pick('v1')`);
    await until(`return picked().join() === 'v1'`, 3000, '选中 v1');
    await run(`pick('x1', { shiftKey: true })`);
    await until(`return picked().sort().join() === 'v1,x1'`, 3000, '⇧点加选 x1');
    await run(`key('KeyA', { metaKey: true })`);
    await until(`return picked().length === $$('.ed-row [data-clip-id]').length`, 3000, '⌘A 全选');
    await run(`key('Escape')`);
    await until(`return picked().length === 0`, 3000, 'Esc 取消');
  });

  await step('工具条「分割」：在播放头切开主轨那段', async () => {
    await run(`seek(2000000)`);
    const t = await until(`const t = playhead(); return t > 1900000 && t < 2100000 && t`, 3000, '播放头到 2 秒');
    await run(`pick('v1'); tbBtn('分割').click()`);
    const got = await until(`const c = all(await proj()).filter((c) => c.main); return c.length === 3 && c.map((x) => [x.id, x.start, x.src_in, x.src_out])`, 8000, '主轨变成 3 段');
    ok(got[1][1] === t && got[0][3] === t, `切点不在播放头：${JSON.stringify(got)} 播放头 ${t}`);
    ctx.split = got[1][0];
    return `切在 ${(t / S).toFixed(3)} 秒，新段 ${ctx.split}`;
  });

  await step('菜单事件：「剪辑 → 分割」切一刀，「放大 / 缩小 / 整条放进来」改缩放', async () => {
    const ids0 = (await clips()).map((c) => c.id), n0 = ids0.length;
    await run(`seek(5000000); pick('v2')`);
    await until(`return picked().join() === 'v2'`, 3000, '选中 v2');
    await run(`window.__TAURI__.event.emit('menu', { action: 'split' })`);
    await until(`return all(await proj()).length === ${n0 + 1}`, 8000, '菜单分割多出一段');
    ctx.right = (await clips()).find((c) => !ids0.includes(c.id)).id;
    const z0 = await run(`return zoom()`);
    await run(`window.__TAURI__.event.emit('menu', { action: 'zoom_in' })`);
    const z1 = await until(`const z = zoom(); return Math.abs(z - ${z0} * 1.4) < 0.5 && z`, 3000, '放大 1.4 倍');
    await run(`window.__TAURI__.event.emit('menu', { action: 'zoom_out' })`);
    await until(`return Math.abs(zoom() - ${z0}) < 0.5`, 3000, '缩回去');
    await run(`window.__TAURI__.event.emit('menu', { action: 'zoom_fit' })`);
    const fit = await until(`const z = zoom(), w = $('[data-testid=lanes]').clientWidth, end = Math.max(...all(await proj()).map((c) => c.start + (c.len ?? c.src_out - c.src_in))); return Math.abs(z - (w - 24) / (end / 1e6)) < 0.5 && [z, w, end]`, 3000, '整条放进时间线');
    const n1 = (await clips()).length;
    const prevented = await run(`return key('KeyB', { metaKey: true })`);
    await sleep(600);
    ok(!prevented && (await clips()).length === n1, '网页里的 ⌘B 也切了（菜单再切一刀就是两刀）');
    return `缩放 ${z0.toFixed(1)} → ${z1.toFixed(1)} → 回去 → 整条 ${fit[0].toFixed(1)}`;
  });

  await step('⇧Delete 波纹删除：删掉中间一段，后面的补上', async () => {
    const before = (await clips()).filter((c) => c.main).sort((a, b) => a.start - b.start);
    const victim = before[1];
    await run(`pick(${JSON.stringify(victim.id)})`);
    await until(`return picked().join() === ${JSON.stringify(victim.id)}`, 3000, '选中');
    await run(`key('Delete', { shiftKey: true })`);
    const after = await until(`const c = all(await proj()).filter((c) => c.main).sort((a, b) => a.start - b.start); return c.length === ${before.length - 1} && c`, 8000, '少一段');
    const next = after.find((c) => c.id === before[2].id);
    ok(next && next.start === victim.start, `后面那段没补上来：${JSON.stringify(after.map((c) => [c.id, c.start]))}`);
    return `${victim.id} 没了，${next.id} 挪到 ${(next.start / S).toFixed(3)} 秒`;
  });

  await step('⌘C ⌘V 贴到播放头、⌘D 副本（多出片段、选中新的）', async () => {
    await run(`pick('x1')`);
    await until(`return picked().join() === 'x1'`, 3000, '选中标题');
    await run(`key('KeyC', { metaKey: true })`);
    await until(`return /拷了 1 段/.test(toast())`, 3000, '拷了 1 段');
    await run(`seek(4000000)`);
    const t = await until(`const t = playhead(); return t > 3900000 && t < 4100000 && t`, 3000, '播放头到 4 秒');
    const n0 = (await clips()).filter((c) => c.kind === 'text').length;
    await run(`key('KeyV', { metaKey: true })`);
    const pasted = await until(`const c = all(await proj()).filter((c) => c.kind === 'text'); return c.length === ${n0 + 1} && c.find((x) => x.start === ${t})`, 8000, '贴出一段');
    ok(pasted.source.text === '租车先看这里', `贴出来的字不对：${pasted.source.text}`);
    await until(`return picked().join() === ${JSON.stringify(pasted.id)}`, 3000, '选中贴出来的');
    await run(`key('KeyD', { metaKey: true })`);
    const dup = await until(`const c = all(await proj()).filter((c) => c.kind === 'text'); return c.length === ${n0 + 2} && c.find((x) => x.start === ${pasted.start + (pasted.src_out - pasted.src_in)})`, 8000, '副本接在后面');
    return `贴在 ${(t / S).toFixed(3)} 秒（${pasted.id}），副本 ${dup.id}`;
  });

  await step('右键「分离音频」：原片静音，声音落到音频轨、两段编组', async () => {
    await menu('v1', '分离音频');
    const r = await until(`const c = all(await proj()), v = c.find((x) => x.id === 'v1'), a = c.find((x) => x.kind === 'audio'); return a && v.audio?.volume === 0 && [a.id, a.start, v.start, a.link, v.link]`, 8000, '音频轨上出来一段');
    ok(r[1] === r[2] && r[3] && r[3] === r[4], `位置或编组不对：${JSON.stringify(r)}`);
    return `音频 ${r[0]}，编组 ${r[3]}`;
  });

  await step('右键「做成复合片段」、再「解开复合片段」；只有文字时不给打包（core 要最下面是视频轨）', async () => {
    const v = (await clips()).find((c) => c.id === ctx.right);
    await menu(ctx.right, '做成复合片段');
    const c = await until(`const c = all(await proj()).find((x) => x.source.type === 'compound'); return c && !all(await proj()).some((x) => x.id === ${JSON.stringify(ctx.right)}) && c.id`, 8000, '变成复合片段');
    await until(`return !!clipEl(${JSON.stringify(c)})`, 3000, '时间线上画出复合片段');
    await menu(c, '解开复合片段');
    await until(`const c = all(await proj()); return !c.some((x) => x.source.type === 'compound') && c.some((x) => x.source.type === 'video' && x.start === ${v.start} && x.src_in === ${v.src_in} && x.src_out === ${v.src_out})`, 8000, '解开后画面回到原处');
    await run(`key('Escape'); rightClick('x1')`);
    const items = await until(`return !!$('[data-testid=clip-menu]') && $$('[data-testid=clip-menu] [role=menuitem]').map((m) => m.textContent)`, 3000, '标题的右键菜单');
    await run(`$('[data-testid=clip-menu]').dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))`);
    ok(!items.some((t) => t.includes('复合片段')), `只选了文字也给「做成复合片段」（真 core 会拒）：${items.join('、')}`);
    return `${ctx.right} → 复合 ${c} → 解开`;
  });

  await step('点转场记号：选中后一段，属性面板跳到转场页', async () => {
    const owner = await run(`return all(await proj()).find((c) => c.transition)?.id`);
    ok(owner, '草稿里没有转场了');
    await run(`const m = clipEl(${JSON.stringify(owner)}).querySelector('.ed-trans'); ok(m, '没画转场记号'); tap(m)`);
    await until(`return picked().join() === ${JSON.stringify(owner)}`, 3000, '选中挂转场的那段');
    const tab = await until(`const t = $('[data-testid=props] [role=tab][aria-selected=true]')?.textContent ?? ''; return t.includes('转场') && t`, 3000, '属性面板到转场页');
    return `${owner} → ${tab}`;
  });

  const tapTitle = (quad) => run(`
    const q = ${JSON.stringify(quad)}, width = (await proj()).stage.width;
    const b = $('[data-testid=stage]').getBoundingClientRect(), k = b.width / width;
    const x = b.left + q.reduce((s, p) => s + p[0], 0) * k / 4, y = b.top + q.reduce((s, p) => s + p[1], 0) * k / 4;
    const target = document.elementFromPoint(x, y);
    ok(target?.closest('[data-testid=stage]'), '标题中心被遮住');
    tap(target, x, y, { detail: 1 });
    return [x, y]`);
  await step('点画面选层、白框跟外壳 layers_at 的框对得上', async () => {
    await run(`key('Escape'); seek(1000000)`);
    const t = await until(`const t = playhead(); return t > 900000 && t < 1100000 && t`, 3000, '播放头到 1 秒');
    const quads = await until(`try { return await inv('layers_at', { id: ID, t_us: ${t} }) } catch { return null }`, 15000, 'layers_at');
    const q = quads.find((x) => x.id === ctx.title);
    ok(q, `layers_at 里没有标题：${JSON.stringify(quads.map((x) => x.id))}`);
    await tapTitle(q.quad);
    await until(`return picked().join() === ${JSON.stringify(ctx.title)}`, 3000, '点字选中标题');
    await until(`return !!$('.ed-workspace-media [data-testid=text-panel-edit]')?.getClientRects().length &&
      !getComputedStyle($('.ed-workspace')).gridTemplateAreas.includes('props')`, 5000, '标题属性移到左侧');
    const { f, want, k } = await until(`
      const q = (await inv('layers_at', { id: ID, t_us: ${t} })).find(x => x.id === ${JSON.stringify(ctx.title)})?.quad;
      const width = (await proj()).stage.width, b = $('[data-testid=stage]').getBoundingClientRect(), wrap = $('[data-testid=stage-wrap]').getBoundingClientRect();
      const r = $('[data-testid=sel-frame]')?.getBoundingClientRect();
      if (!q || !r?.width || Math.abs(b.left + b.width / 2 - wrap.left - wrap.width / 2) > 1) return false;
      const k = b.width / width, xs = q.map(p => b.left + p[0] * k), ys = q.map(p => b.top + p[1] * k);
      return { f: [r.left, r.top, r.right, r.bottom], want: [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)], k }`, 5000, '舞台重新居中并显示白框');
    ok(f.every((v, i) => near(v, want[i], 2)), `白框 ${f.map((v) => v.toFixed(1))} 跟 layers_at ${want.map((v) => v.toFixed(1))} 差太多`);
    await run(`const st = $('[data-testid=stage]'), b = st.getBoundingClientRect(); tap(st, b.left + b.width / 2, b.bottom - 8)`);
    await until(`return picked().length === 1 && all(await proj()).find((c) => c.id === picked()[0])?.main`, 3000, '点下面选中主轨画面');
    await until(`const stage = $('[data-testid=stage]'), wrap = $('[data-testid=stage-wrap]');
      return !!$('.ed-workspace-props')?.getClientRects().length && Math.abs(mid(stage)[0] - mid(wrap)[0]) <= 1`, 5000, '主轨属性恢复并且舞台居中');
    return `白框和 layers_at 差不到 2 像素（缩放 ${k.toFixed(3)}）`;
  });

  await step('双击画面上的字就地改字，回车存进草稿', async () => {
    const q = (await run(`return await inv('layers_at', { id: ID, t_us: playhead() })`)).find((x) => x.id === ctx.title);
    ok(q, 'layers_at 里没有标题');
    const point = await tapTitle(q.quad);
    await sleep(80);
    await run(`
      const [x, y] = ${JSON.stringify(point)}, frame = $('[data-testid=sel-frame]');
      ok(picked().join() === ${JSON.stringify(ctx.title)} && frame, '第一击没有选中标题');
      const [cx, cy] = mid(frame);
      ok(Math.abs(cx - x) <= 2 && Math.abs(cy - y) <= 2, '两击之间标题移动了：' + [x, y] + ' → ' + [cx, cy]);
      const target = document.elementFromPoint(x, y);
      ok(target?.closest('[data-testid=stage]'), '第二击落在舞台外');
      tap(target, x, y, { detail: 2 });
      target.dispatchEvent(new MouseEvent('dblclick', { bubbles: true, cancelable: true, detail: 2, clientX: x, clientY: y }))`);
    await until(`return !!$('[data-testid=text-edit]')`, 3000, '改字框');
    await run(`const t = $('[data-testid=text-edit]'); setVal(t, '取车先拍照'); t.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }))`);
    await until(`return all(await proj()).find((c) => c.id === ${JSON.stringify(ctx.title)})?.source.text === '取车先拍照'`, 8000, '草稿里字改了');
    await until(`return !$('[data-testid=text-edit]')`, 3000, '改字框收起');
  });

  await step('I / O 设入出点、「/」从入点播到出点停（真预览）', async () => {
    await run(`key('Escape'); seek(1000000)`);
    await until(`const t = playhead(); return t > 900000 && t < 1100000`, 3000, '播放头到 1 秒');
    await run(`key('KeyI')`);
    await run(`seek(2500000)`);
    await until(`const t = playhead(); return t > 2400000 && t < 2600000`, 3000, '播放头到 2.5 秒');
    await run(`key('KeyO')`);
    const range = await until(`const r = $('[data-testid=range]'); return r && r.style.width`, 3000, '时间线上画出范围');
    const from = await run(`return ev('preview:state').length`);
    await run(`key('Slash')`);
    await until(`return ev('preview:state').slice(${from}).some((s) => s.playing)`, 5000, '开始播');
    const seen = await until(`const s = ev('preview:state').slice(${from}); const i = s.findIndex((x) => x.playing); return i >= 0 && s.slice(i).some((x) => !x.playing) && s.slice(i).map((x) => [Math.round(x.at), x.playing])`, 8000, '播到出点停下');
    const ats = seen.map((x) => x[0]);
    const stop = seen.find((x) => !x[1])[0];
    ok(Math.min(...ats) >= 900000 && near(stop, 2500000, 150000), `没在入出点之间：${JSON.stringify(seen.slice(0, 3))}… 停在 ${stop}`);
    return `范围宽 ${range}，从 ${(Math.min(...ats) / S).toFixed(2)} 秒放到 ${(stop / S).toFixed(2)} 秒停`;
  });

  await step('⌘L 循环：在入出点里转（真预览 preview_loop），再按关掉', async () => {
    await run(`key('KeyL', { metaKey: true })`);
    await until(`return $('[data-testid=loop]').getAttribute('aria-pressed') === 'true'`, 3000, '循环按钮亮');
    await run(`seek(1500000)`);
    await sleep(400);
    const from = await run(`return ev('preview:state').length`);
    await run(`key('Space')`);
    await sleep(4200);
    await run(`key('Space')`);
    const ats = await run(`return ev('preview:state').slice(${from}).filter((s) => s.playing).map((s) => Math.round(s.at))`);
    let wraps = 0;
    for (let i = 1; i < ats.length; i++) if (ats[i] < ats[i - 1] - 500000) wraps++;
    ok(wraps >= 2, `4 秒里只绕回 ${wraps} 次（${ats.length} 个状态）`);
    ok(Math.max(...ats) <= 2560000 && Math.min(...ats) >= 940000, `跑出入出点了：${Math.min(...ats)}–${Math.max(...ats)}`);
    await run(`key('KeyL', { metaKey: true }); key('KeyX', { altKey: true })`);
    await until(`return $('[data-testid=loop]').getAttribute('aria-pressed') === 'false' && !$('[data-testid=range]')`, 3000, '循环关掉、范围清掉');
    return `4 秒绕回 ${wraps} 次，一直在 ${(Math.min(...ats) / S).toFixed(2)}–${(Math.max(...ats) / S).toFixed(2)} 秒`;
  });

  await step('复制属性 ⌥⌘C、粘贴属性 ⌥⌘V（挑着贴、一步撤销）：真 core 里那几样跟拷的一样', async () => {
    const vids = (await clips()).filter((c) => c.main && c.source.type === 'video').map((c) => c.id);
    ok(vids.length >= 2, `主轨上视频不够两段：${vids}`);
    const [a, b] = vids;
    await run(`await inv('edit_apply', { id: ID, ops: [{ op: 'set', clip: ${JSON.stringify(a)}, path: '/visual/adjust/brightness', value: 0.3 }, { op: 'set', clip: ${JSON.stringify(a)}, path: '/visual/filter', value: { name: 'cream', intensity: 0.6 } }, { op: 'set', clip: ${JSON.stringify(a)}, path: '/visual/transform/rotation', value: 15 }] })`);
    await run(`key('Escape'); pick(${JSON.stringify(a)})`);
    await until(`return picked().join() === ${JSON.stringify(a)}`, 3000, '选中拷的那段');
    await run(`key('KeyC', { metaKey: true, altKey: true })`);
    await until(`return /拷了这段的样子/.test(toast())`, 3000, '拷了');
    await run(`pick(${JSON.stringify(b)})`);
    await until(`return picked().join() === ${JSON.stringify(b)}`, 3000, '选中要贴的');
    await run(`key('KeyV', { metaKey: true, altKey: true })`);
    const groups = await until(`return !!$('[data-testid=look-panel]') && $$('[data-look]').map((x) => x.dataset.look)`, 3000, '粘贴属性的框');
    ok(groups.join() === 'transform,blend,look,volume,fade,crop,adjust,filter,effects,anim', `可挑的不对：${groups}`);
    await run(`const t = $('[data-look=transform]'); if (t.checked) t.click()`);
    await until(`return !$('[data-look=transform]').checked`, 3000, '去掉「位置」的勾');
    await run(`$('[data-testid=look-go]').click()`);
    const got = await until(`const c = all(await proj()).find((x) => x.id === ${JSON.stringify(b)}); return c.visual.adjust.brightness === 0.3 && [c.visual.filter, c.visual.transform.rotation]`, 8000, '真 core 里贴上了');
    ok(got[0]?.name === 'cream' && got[1] === 0, `滤镜没贴上或位置也贴了：${JSON.stringify(got)}`);
    await run(`key('KeyZ', { metaKey: true })`);
    await until(`const c = all(await proj()).find((x) => x.id === ${JSON.stringify(b)}); return !c.visual.adjust.brightness && !c.visual.filter`, 8000, '⌘Z 一步撤回');
    return `${a} → ${b}：调节、滤镜贴上，位置没动；⌘Z 一步撤回`;
  });

  await step('按住 ⇧D 对比原片：真外壳 preview_compare 先开（选中那段 / 没选是全部）后关；松开、失焦都关', async () => {
    await run(`if (!window.__cmp) { const f = window.fetch.bind(window); window.__cmp = []; window.fetch = (u, o) => { const p = f(u, o); if (String(u).endsWith('/preview_compare')) { const rec = { a: JSON.parse(o.body), r: '…' }; window.__cmp.push(rec); p.then((x) => { rec.r = x.ok ? 'ok' : 'HTTP ' + x.status; }, (e) => { rec.r = String(e); }); } return p; }; }`);
    const got = () => run(`return window.__cmp.map(({ a, r }) => [a.on, a.clip ?? null, a.id === ID, r])`);
    const v = (await clips()).find((c) => c.main && c.visual.filter);
    ok(v, '主轨上没有带滤镜的片段');
    await run(`key('Escape'); pick(${JSON.stringify(v.id)})`);
    await until(`return picked().join() === ${JSON.stringify(v.id)}`, 3000, '选中带滤镜的那段');
    await run(`key('KeyD', { shiftKey: true, key: 'D' }); key('KeyD', { shiftKey: true, key: 'D', repeat: true })`);
    await until(`return !!$('[data-testid=compare-tag]')`, 3000, '播放器上挂出「原片」');
    await run(`window.dispatchEvent(new KeyboardEvent('keyup', { code: 'KeyD', key: 'D', shiftKey: true, bubbles: true }))`);
    await until(`return !$('[data-testid=compare-tag]') && window.__cmp.length === 2`, 5000, '松开就关');
    await run(`key('Escape')`);
    await until(`return picked().length === 0`, 3000, '取消选中');
    await run(`key('KeyD', { shiftKey: true, key: 'D' })`);
    await until(`return window.__cmp.length === 3`, 5000, '没选：全部');
    await run(`window.dispatchEvent(new Event('blur'))`);
    await until(`return !$('[data-testid=compare-tag]') && window.__cmp.length === 4`, 5000, '失焦就关');
    await until(`return window.__cmp.every((x) => x.r !== '…')`, 5000, '外壳都回了');
    const calls = await got();
    ok(JSON.stringify(calls) === JSON.stringify([[true, v.id, true, 'ok'], [false, null, true, 'ok'], [true, null, true, 'ok'], [false, null, true, 'ok']]), `发给外壳的不对：${JSON.stringify(calls)}`);
    return `${JSON.stringify(calls)}（只量了命令，没截画面比）`;
  });

  await step('标记：M 加两个，\' 和 ; 跳下一个上一个，双击改名、右键删掉（真 core）', async () => {
    await run(`key('Escape'); seek(1000000)`);
    const t1 = await until(`const t = playhead(); return t > 900000 && t < 1100000 && t`, 3000, '播放头到 1 秒');
    await run(`key('KeyM')`);
    await until(`return (await proj()).markers?.length === 1`, 8000, '加上第一个');
    await run(`seek(3000000)`);
    const t2 = await until(`const t = playhead(); return t > 2900000 && t < 3100000 && t`, 3000, '播放头到 3 秒');
    await run(`key('KeyM')`);
    const ms = await until(`const m = (await proj()).markers ?? []; return m.length === 2 && m.sort((a, b) => a.at - b.at).map((x) => [x.id, x.at])`, 8000, '加上第二个');
    ok(ms[0][1] === t1 && ms[1][1] === t2, `标记的位置不对：${JSON.stringify(ms)}`);
    await run(`seek(0)`);
    await until(`return playhead() < 100000`, 3000, '回到开头');
    for (const [k, want] of [['Quote', t1], ['Quote', t2], ['Semicolon', t1]]) {
      await run(`key(${JSON.stringify(k)})`);
      await until(`return playhead() === ${want}`, 3000, `${k} 跳到 ${want}`);
    }
    await until(`return $$('[data-marker]').length === 2`, 3000, '尺子上画出两个小旗');
    await run(`$('[data-marker="${ms[0][0]}"]').dispatchEvent(new MouseEvent('dblclick', { bubbles: true, cancelable: true }))`);
    await until(`return !!$('[data-testid=marker-name]')`, 3000, '标记的框');
    await run(`setVal($('[data-testid=marker-name]'), '换音乐'); setVal($('[data-testid=marker-color]'), '#e24567')`);
    await sleep(100);
    await run(`$('[data-testid=marker-name]').dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }))`);
    await until(`const m = (await proj()).markers.find((m) => m.id === ${JSON.stringify(ms[0][0])}); return m?.label === '换音乐' && m.color?.toUpperCase() === '#E24567' && m.at === ${ms[0][1]}`, 8000, '真 core 里改了名、id 和位置没变');
    const n = await run(`return (await proj()).markers.length`);
    await run(`key('KeyZ', { metaKey: true })`);
    await until(`return ((await proj()).markers.find((m) => m.id === ${JSON.stringify(ms[0][0])})?.label ?? '') === '' && (await proj()).markers.length === ${n}`, 8000, '⌘Z 一步撤回改名');
    await run(`key('KeyZ', { metaKey: true, shiftKey: true })`);
    await until(`return (await proj()).markers.find((m) => m.id === ${JSON.stringify(ms[0][0])})?.label === '换音乐'`, 8000, '⇧⌘Z 再改回来');
    await run(`const m = $('[data-marker="${ms[1][0]}"]'), b = m.getBoundingClientRect(); m.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: b.left + 4, clientY: b.top + 4 }))`);
    await until(`return !!$('[data-testid=marker-delete]')`, 3000, '右键出框');
    await run(`$('[data-testid=marker-delete]').click()`);
    const left = await until(`const m = (await proj()).markers ?? []; return m.length === 1 && m`, 8000, '删掉一个');
    return `剩下 ${JSON.stringify(left.map((m) => [m.at, m.label]))}`;
  });

  await step('[ ] 选中播放头左边 / 右边的所有片段', async () => {
    await run(`key('Escape'); seek(2500000)`);
    const t = await until(`const t = playhead(); return t > 2400000 && t < 2600000 && t`, 3000, '播放头到 2.5 秒');
    for (const [k, right] of [['BracketLeft', false], ['BracketRight', true]]) {
      await run(`key(${JSON.stringify(k)})`);
      const want = (await run(`const p = await proj(); return p.tracks.filter((x) => !x.locked).flatMap((x) => x.clips.filter((c) => ${right} ? c.start + (c.len ?? c.src_out - c.src_in) > ${t} : c.start < ${t}).map((c) => c.id)).sort().join()`));
      await until(`return picked().sort().join() === ${JSON.stringify(want)}`, 3000, `${k} 选中 ${want}`);
    }
    await run(`key('Escape')`);
    return `播放头 ${(t / S).toFixed(2)} 秒`;
  });

  const coverClick = async (sel) => {
    await until(`const b = $(${JSON.stringify(sel)}); if (!b || b.disabled || b.closest('[inert]')) return false; b.click(); return true`, 30000, sel);
  };
  const coverSave = async () => {
    await coverClick('[data-testid=cover-save]');
    const file = await until(`const e = $('.ed-cover-foot [role=alert]'); if (e) throw new Error(e.textContent); return $('.ed-cover-saved')?.dataset.file`, 60000, '封面存好了');
    ok(realpathSync(file).startsWith(realpathSync(home) + '/') && statSync(file).size > 1000, `隔离目录里没出图：${file}`);
    return file;
  };
  const coverClose = async () => {
    await coverClick('.ed-cover-x');
    await until(`return !$('[data-testid=cover-designer]')`, 3000, '设计台关闭，回到时间线');
  };
  await step('封面设计台：挑帧、手动裁剪、拖字、拉角缩放、撤销换比例、样机预览、设主封面、保存重开', async () => {
    await coverClick('[data-testid=cover]');
    await coverClick('.ed-cover-left [data-tab=picture]');
    await until(`return !!$('[data-testid=cover-at]')`, 5000, '封面选帧');
    await run(`setVal($('[data-testid=cover-at]'), '3000000')`);
    await coverClick('[data-testid=cover-use-moment]');
    await coverClick('[data-testid=cover-shape-add]');
    await coverClick('.ed-cover-addmenu [data-shape="16:9"]');
    await coverClick('[data-testid=cover-undo]');
    await until(`return !!$('[data-testid=cover-stage]') && !!$('[data-shape="9:16"][aria-selected=true]') && !$('[data-shape="16:9"]')`, 5000, '撤销加比例后画布还在');
    await coverClick('[data-testid=cover-shape-add]');
    await coverClick('.ed-cover-addmenu [data-shape="16:9"]');
    await coverClick('[data-testid=cover-set-main]');
    await until(`return $('[data-testid=cover-image]')?.naturalWidth > 0 && !$('.ed-cover-busy')`, 30000, '横封面画好');
    await coverClick('[data-testid=cover-crop-go]');
    await run(`setVal($('[data-testid=cover-crop-zoom]'), '150')`);
    await coverClick('[data-testid=cover-crop-done]');
    await coverClick('.ed-cover-left [data-tab=text]');
    await coverClick('.ed-cover-words [data-words=title]');
    await run(`setVal($('[data-testid=cover-text]'), '租车省钱')`);
    await until(`return !!$('[data-testid=cover-scale]') && !$('.ed-cover-busy')`, 30000, '文字框和缩放角');
    await run(`
      const stage = $('[data-testid=cover-stage]'), box = $('.ed-cover-box[data-on]'), rect = stage.getBoundingClientRect();
      ok(rect.width > 200 && Math.abs(rect.width / rect.height - 16/9) < .02, '设计台画布大小不对');
      const [x,y] = mid(box), dx = rect.width * .1, dy = rect.height * .15;
      ptr(stage, 'pointerdown', x, y); ptr(stage, 'pointermove', x+dx, y+dy); ptr(stage, 'pointerup', x+dx, y+dy);`);
    await run(`
      const corner = $('[data-testid=cover-scale]'), [x,y] = mid(corner), [cx,cy] = mid($('.ed-cover-box[data-on]'));
      const x1 = x + (x-cx)*.3, y1 = y + (y-cy)*.3;
      ptr(corner, 'pointerdown', x, y); ptr(corner, 'pointermove', x1, y1); ptr(corner, 'pointerup', x1, y1);`);
    await coverClick('[data-testid=cover-platform-mode]');
    await until(`return $('.ed-mock-room')?.dataset.view === 'wide' && !!$('.ed-mock-card[data-ours] img')`, 5000, '横屏平台样机');
    const found = await coverSave();
    const cover = (await p()).cover, wide = cover?.designs?.[cover.main], word = wide?.layers?.[0];
    ok(cover?.designs?.length === 2 && wide?.width === 1920 && wide.height === 1080 && near(wide.background.at, 3000000, 40000) && near(wide.crop[2], 2880, 2), `主封面、裁剪或时刻不对：${JSON.stringify(wide)}`);
    ok(word?.source?.text === '租车省钱' && near(word.x, .6, .01) && near(word.y, .55, .01) && near(word.scale, 1.3, .03), `拖字和缩放没存上：${JSON.stringify(word)}`);
    const dims = execFileSync('sips', ['-g', 'pixelWidth', '-g', 'pixelHeight', found], { encoding: 'utf8' });
    ok(/pixelWidth: 1920/.test(dims) && /pixelHeight: 1080/.test(dims), `横封面尺寸不对：${dims}`);
    const copy = await run(`return await inv('export_cover', { id: ID, path: ${JSON.stringify(join(home, '主封面.png'))} })`, 60);
    const savedDims = execFileSync('sips', ['-g', 'pixelWidth', '-g', 'pixelHeight', copy], { encoding: 'utf8' });
    ok(/pixelWidth: 1920/.test(savedDims) && /pixelHeight: 1080/.test(savedDims), '不指定参数时没有另存横版主封面');
    await coverClose();
    await coverClick('[data-testid=cover]');
    await until(`return !!$('[data-shape="16:9"][aria-selected=true]') && !!$('.ed-cover-box[data-layer="0"]')`, 30000, '重开主封面和文字框');
    await coverClick('[data-shape="9:16"]');
    await until(`return $$('.ed-cover-layers li').length === 1 && !!$('[data-testid=cover-stage]')`, 5000, '没有图层的底图也能重开');
    await coverClose();
    return `2 种比例，1920×1080 主封面，字的位置 ${word.x}, ${word.y}，缩放 ${word.scale}`;
  });

  await step('录音（假麦克风）：开始 → 计时在走 → 停 → 落在「录音」轨、选中、文件有声音', async () => {
    await run(`seek(6000000)`);
    const t = await until(`const t = playhead(); return t > 5900000 && t < 6100000 && t`, 3000, '播放头到 6 秒');
    await run(`$('[data-testid=record]').click()`);
    await until(`return /停 0:0[1-9]/.test($('[data-testid=record-stop]')?.textContent ?? '')`, 6000, '按钮变成「停 0:01」');
    await run(`$('[data-testid=record-stop]').click()`);
    const r = await until(`const c = all(await proj()).find((x) => x.kind === 'audio' && x.tname === '录音'); return c && [c.id, c.start, c.src_out - c.src_in, c.source.path]`, 10000, '录音轨上有一段');
    ok(near(r[1], t, 40000) && r[2] > 800000, `位置或长度不对：${JSON.stringify(r)}（开始录时播放头 ${t}）`);
    await until(`return picked().join() === ${JSON.stringify(r[0])}`, 3000, '选中录好的');
    const f = r[3].startsWith('/') ? r[3] : findFile(home, r[3].split('/').pop());
    ok(f && existsSync(f) && statSync(f).size > 20000, `录音文件没有或太小：${r[3]}`);
    return `${r[0]} 在 ${(r[1] / S).toFixed(2)} 秒，长 ${(r[2] / S).toFixed(1)} 秒，${statSync(f).size} 字节`;
  });

  await step('⌘Z 撤掉录音、⇧⌘Z 再做回来', async () => {
    const n = (await clips()).length;
    await run(`key('KeyZ', { metaKey: true })`);
    await until(`return all(await proj()).length === ${n - 1}`, 8000, '撤掉一段');
    await run(`key('KeyZ', { metaKey: true, shiftKey: true })`);
    await until(`return all(await proj()).length === ${n}`, 8000, '再做回来');
  });

  const mainSpans = async () => run(`return JSON.stringify(all(await proj()).filter((c) => c.main).sort((a, b) => a.start - b.start).map((c) => [c.id, c.start, c.src_in, c.src_out, c.keyframes ?? null, c.visual.transform, c.visual.crop]))`);
  const tracksNow = async () => run(`return JSON.stringify((await proj()).tracks.map((t) => [t.id, t.clips.map((c) => [c.id, c.start, c.src_in, c.src_out, c.keyframes ?? null, c.visual?.transform ?? null, c.visual?.crop ?? null])]))`);
  const finished = async (name) => until(`const n = $('[data-testid="note-${name}"]'); return !$('[data-testid=runchip]') && n && n.textContent`, 90000, `${name} 做完`);
  const undoTo = async (before, what) => { await run(`key('KeyZ', { metaKey: true })`); await until(`return JSON.stringify((await proj()).tracks.map((t) => [t.id, t.clips.map((c) => [c.id, c.start, c.src_in, c.src_out, c.keyframes ?? null, c.visual?.transform ?? null, c.visual?.crop ?? null])])) === ${JSON.stringify(before)}`, 8000, `${what}：⌘Z 一步撤回`); };
  const panelPick = async (value) => {
    await until(`return !!$('[data-testid=feature-panel]')`, 3000, '功能的框');
    if (value !== undefined) {
      await run(`const b = $('[data-testid=feature-panel] [data-value="${value}"]'); ok(b, '框里没有「${value}」这一项：' + $$('[data-testid=feature-panel] [role=radio]').map((x) => x.dataset.value).join('、')); b.click()`);
      await until(`return $('[data-testid=feature-panel] [data-value="${value}"]').getAttribute('aria-checked') === 'true'`, 3000, `选上 ${value}`);
    }
    await run(`$('[data-testid=feature-go]').click()`);
  };

  await step('右键「按镜头切开」：真 engine 在样片第 3 秒的硬切处切开，⌘Z 一步撤回', async () => {
    const c = (await clips()).find((x) => x.main && x.source.type === 'video' && x.src_in < 2.9 * S && x.src_out > 3.1 * S);
    ok(c, '主轨上没有跨过样片第 3 秒的那段');
    const before = await tracksNow();
    await run(`key('Escape'); pick(${JSON.stringify(c.id)})`);
    await until(`return picked().join() === ${JSON.stringify(c.id)}`, 3000, '选中');
    await menu(c.id, '按镜头切开');
    const said = await finished('yunxin.pic-shots');
    const cut = await until(`return all(await proj()).find((x) => x.main && x.source.type === 'video' && Math.abs(x.src_in - 3000000) < 100000 && x.start > ${c.start})`, 3000, '在第 3 秒切开');
    await undoTo(before, '按镜头切开');
    return `${c.id} 在素材 ${(cut.src_in / S).toFixed(2)} 秒切开；engine：${said.replace(/×$/, '')}`;
  });

  await step('右键「分屏…」两段上下分：真 engine 挪到一起、各占一格，⌘Z 一步撤回', async () => {
    const vs = (await clips()).filter((x) => x.main && x.source.type === 'video').sort((a, b) => a.start - b.start).slice(0, 2);
    const before = await tracksNow();
    await run(`key('Escape'); pick(${JSON.stringify(vs[0].id)}); pick(${JSON.stringify(vs[1].id)}, { shiftKey: true })`);
    await until(`return picked().sort().join() === ${JSON.stringify(vs.map((v) => v.id).sort().join())}`, 3000, '选中两段');
    await menu(vs[0].id, '分屏…');
    const kinds = await until(`return !!$('[data-testid=feature-panel]') && $$('[data-testid=feature-panel] [role=radio]').map((b) => b.dataset.value + ' ' + b.textContent)`, 3000, '分屏的框');
    await panelPick('tb');
    const said = await finished('yunxin.pic-split');
    const got = await until(`const c = all(await proj()).filter((x) => ${JSON.stringify(vs.map((v) => v.id))}.includes(x.id)); return c.length === 2 && c[0].start === c[1].start && c[0].track !== c[1].track && c.map((x) => [x.track, x.visual.transform.y, x.visual.crop.top + x.visual.crop.bottom])`, 5000, '两段挪到一起、上下各一格');
    ok(got[0][1] !== got[1][1], `上下没分开：${JSON.stringify(got)}`);
    const splitState = await tracksNow();
    await menu(vs[0].id, '去掉分屏');
    await until(`const p = await proj(), saved = JSON.parse(p.meta?.picture_split ?? '{}'); return !saved[${JSON.stringify(vs[0].id)}] && !saved[${JSON.stringify(vs[1].id)}] && all(p).filter((c) => ${JSON.stringify(vs.map((x) => x.id))}.includes(c.id)).every((c) => c.main)`, 5000, '分屏移除，原轨道恢复');
    await undoTo(splitState, '去掉分屏');
    await undoTo(before, '分屏');
    return `能挑：${kinds.join('、')}；上下分好：${JSON.stringify(got)}；engine：${said.replace(/×$/, '')}`;
  });

  await run(`const [m] = await inv('media_import', { id: ID, paths: [${JSON.stringify(MUSIC)}] }); await inv('edit_apply', { id: ID, ops: [{ op: 'add_track', kind: 'audio', id: 'tBGM', name: '配乐' }, { op: 'add_clip', track: 'tBGM', clip: { id: 'bgm', name: '配乐', start: 0, src_in: 0, src_out: m.duration, source: { type: 'audio', path: m.path, duration: m.duration } } }] })`, 60);

  await step('工具条「卡点特效」（没选片段 = 主轨）：效果、拍数照功能表出；真 engine 在拍子上打关键帧，⌘Z 一步撤回', async () => {
    const before = await tracksNow(), spans = await mainSpans();
    await run(`key('Escape'); $('[data-testid=tb-beat-fx]').click()`);
    const fx = await until(`return !!$('[data-testid=feature-panel]') && $$('[data-testid=feature-panel] [role=radio]').map((b) => b.dataset.value + ' ' + b.textContent)`, 3000, '卡点特效的框');
    ok(fx.some((x) => x.startsWith('zoom ')), `效果里没有 zoom（功能表的说明拆不出来？）：${fx}`);
    await panelPick('zoom');
    const said = await finished('yunxin.beat-fx');
    ok(await mainSpans() !== spans, `主轨画面上没打上关键帧（${said}）`);
    const n = await run(`return all(await proj()).filter((c) => c.main).reduce((s, c) => s + Object.values(c.keyframes ?? {}).reduce((a, k) => a + k.length, 0), 0)`);
    await undoTo(before, '卡点特效');
    return `能挑：${fx.join('、')}；主轨上关键帧 ${n} 个；engine：${said.replace(/×$/, '')}`;
  });

  await step('工具条「按拍子排」（没选片段 = 主轨、拍数自动）：真 engine 把画面裁成整拍排好，engine 的话挂在时间线上，⌘Z 一步撤回', async () => {
    const before = await tracksNow(), spans = await mainSpans();
    await run(`key('Escape'); $('[data-testid=tb-beat-arrange]').click()`);
    await panelPick();
    const said = await finished('yunxin.beat-arrange');
    const after = await run(`return all(await proj()).filter((c) => c.main).sort((a, b) => a.start - b.start).map((c) => [c.start, c.start + (c.len ?? c.src_out - c.src_in)])`);
    ok(await mainSpans() !== spans, `主轨没变（${said}）`);
    const offBeat = after.flat().filter((t) => t > 0 && Math.abs(t / 500000 - Math.round(t / 500000)) * 500000 > 40000);
    const warn = await run(`return $('[data-testid="note-yunxin.beat-arrange"] strong')?.textContent ?? ''`);
    await undoTo(before, '按拍子排');
    return `刀口 ${after.map(([a, b]) => `${(a / S).toFixed(2)}–${(b / S).toFixed(2)}`).join(' ')}（不在 0.5 秒拍子上的 ${offBeat.length} 处${warn ? `；显眼那句：${warn}` : ''}）；engine：${said.replace(/×$/, '')}`;
  });

  await step('右键「整片变速…」挑 2 倍、开始：真 engine 做完片子短了一半，⌘Z 一步撤回', async () => {
    const len = async () => run(`return Math.max(...all(await proj()).filter((c) => c.kind !== 'audio' || c.track !== 'tBGM').map((c) => c.start + (c.len ?? c.src_out - c.src_in)))`);
    const before = await tracksNow(), l0 = await len();
    const v = (await clips()).find((x) => x.main);
    await run(`key('Escape')`);
    await menu(v.id, '整片变速…');
    await panelPick('2');
    const said = await finished('yunxin.speed-all');
    const l1 = await len();
    ok(near(l1, l0 / 2, 70000), `片长 ${l0} → ${l1}，不是一半（${said}）`);
    await undoTo(before, '整片变速');
    return `${(l0 / S).toFixed(2)} 秒 → ${(l1 / S).toFixed(2)} 秒；engine：${said.replace(/×$/, '')}`;
  });

  const keysPanel = async () => {
    await run(`key('Escape'); tbBtn('更多').click()`);
    await until(`return !!$('[data-testid=keys-open]')`, 3000, '「更多」菜单');
    await run(`$('[data-testid=keys-open]').click()`);
    await until(`return !!$('[data-testid=keys-panel]')`, 3000, '快捷键框');
  };
  const capOf = (id) => `$('[data-testid=keys-panel] [data-action=${id}] .ed-keycap')`;
  const closeKeys = () => run(`$$('[data-testid=keys-panel] button').find((b) => b.textContent === '好').click()`);

  await step('快捷键方案：换成 Premiere（存进设置、菜单挂的键跟着换），网页里 C 是分割刀、⌘K 交给菜单不拦、⌘B 不切；改键：撞「设入点」不改，改成 U 加标记；换回默认', async () => {
    await keysPanel();
    await run(`$('[data-testid=keys-panel] [data-scheme=premiere]').click()`);
    await until(`return ${capOf('split')}.textContent === '⌘K'`, 3000, '分割显示 ⌘K');
    await until(`const s = await inv('settings_get'); return s.ui?.keys?.scheme === 'premiere'`, 5000, '方案存进设置');
    await sleep(300);
    ok(!/菜单上的快捷键没改过来/.test(await run(`return toast()`)), `外壳没改成菜单的键：${await run(`return toast()`)}`);
    const bad = await run(`try { await inv('menu_set_keys', { keys: { split: 'KeyB' } }); return '没报错'; } catch (e) { return String(e.message ?? e); }`);
    ok(/写法不对/.test(bad), `menu_set_keys 写错了没挡：${bad}`);
    const back = await run(`return await inv('menu_set_keys', { keys: { split: 'CmdOrCtrl+KeyK', zoom_in: null } })`);
    ok(back.split === 'CmdOrCtrl+KeyK' && back.zoom_in === null, `menu_set_keys 回的不对：${JSON.stringify(back)}`);
    await closeKeys();
    await run(`key('KeyC')`);
    await until(`return $('[data-testid=tool-mode]').getAttribute('aria-label') === '分割刀'`, 3000, 'C 换成分割刀');
    await run(`key('KeyV')`);
    await until(`return $('[data-testid=tool-mode]').getAttribute('aria-label') === '选择'`, 3000, 'V 换回选择');
    const n0 = (await clips()).length;
    await run(`pick(${JSON.stringify((await clips()).find((c) => c.main).id)})`);
    const pv = await run(`return [key('KeyK', { metaKey: true }), key('KeyB', { metaKey: true })]`);
    ok(pv[0] === false && pv[1] === false, `网页拦了 ⌘K / ⌘B（${pv}）：⌘K 该交给菜单，⌘B 这个方案里谁也不管`);
    await sleep(600);
    ok((await clips()).length === n0, '网页里的 ⌘K / ⌘B 切了一刀（菜单再切就是两刀）');
    await keysPanel();
    await run(`${capOf('marker')}.click()`);
    await until(`return ${capOf('marker')}.textContent === '按新键…'`, 3000, '等按新键');
    await run(`key('KeyI')`);
    await until(`return /已经是「设入点」了/.test($('[data-testid=keys-said]').textContent) && ${capOf('marker')}.textContent === 'M'`, 3000, '撞了「设入点」不改');
    await run(`${capOf('marker')}.click()`);
    await run(`key('KeyU')`);
    await until(`return ${capOf('marker')}.textContent === 'U'`, 3000, '标记改成 U');
    const own = await until(`const s = await inv('settings_get'); return s.ui?.keys?.own?.length === 1 && s.ui.keys.own[0]`, 5000, '改的键存进设置');
    ok(own.id === 'marker' && own.hit.code === 'KeyU', `存的不对：${JSON.stringify(own)}`);
    await closeKeys();
    const m0 = (await p()).markers?.length ?? 0;
    await run(`key('Escape'); seek(1200000)`);
    await sleep(300);
    await run(`key('KeyU')`);
    await until(`return ((await proj()).markers?.length ?? 0) === ${m0 + 1}`, 5000, 'U 加了标记（真 core）');
    await run(`key('KeyM')`);
    await sleep(600);
    ok(((await p()).markers?.length ?? 0) === m0 + 1, 'M 改走了还在加标记');
    await keysPanel();
    await run(`$('[data-testid=keys-reset]').click()`);
    await run(`$('[data-testid=keys-panel] [data-scheme=default]').click()`);
    await until(`const s = await inv('settings_get'); return s.ui?.keys?.scheme === 'default' && !s.ui.keys.own.length`, 5000, '换回默认、存进设置');
    await until(`return ${capOf('split')}.textContent === '⌘B' && ${capOf('marker')}.textContent === 'M'`, 3000, '框里回到默认键');
    await closeKeys();
    return `设置里 ui.keys = premiere → 改 U → 回 default；菜单 menu_set_keys 认对的、挡错的`;
  });

  await step('我的预设：存这段的样子（存进设置，不带位置、LUT），用到另一段（真 core，位置不动），⌘Z 一步撤回；改名、删掉', async () => {
    const [a, b] = (await clips()).filter((c) => c.main && c.source.type === 'video').map((c) => c.id);
    ok(a && b, '主轨上视频不够两段');
    await run(`await inv('edit_apply', { id: ID, ops: [{ op: 'set', clip: ${JSON.stringify(a)}, path: '/visual/adjust/brightness', value: 0.4 }, { op: 'set', clip: ${JSON.stringify(a)}, path: '/visual/filter', value: { name: 'cream', intensity: 0.5 } }, { op: 'set', clip: ${JSON.stringify(a)}, path: '/visual/transform/rotation', value: 20 }] })`);
    const mine = async () => {
      await until(`const t = $$('[data-testid=props] [role=tab]').find((x) => x.textContent === '画面'); if (t && t.getAttribute('aria-selected') !== 'true') t.click(); return !!$('[data-section=presets]')`, 5000, '画面 › 基础里的「我的预设」');
      await run(`const s = $('[data-section=presets] .ed-sec-title'); if (s.getAttribute('aria-expanded') === 'false') s.click()`);
      await until(`return !!$('[data-testid=presets]')`, 3000, '「我的预设」展开');
    };
    await run(`key('Escape'); pick(${JSON.stringify(a)})`);
    await mine();
    await run(`$('[data-testid=preset-new]').click()`);
    await until(`return !!$('[data-testid=preset-name]')`, 3000, '存预设的框');
    await run(`setVal($('[data-testid=preset-name]'), '奶油暖色')`);
    await until(`return $('[data-testid=preset-name]').value === '奶油暖色'`, 3000, '填名字');
    await run(`$('[data-testid=preset-save]').click()`);
    const kept = await until(`const s = await inv('settings_get'); return s.ui?.presets?.length === 1 && s.ui.presets[0]`, 5000, '预设存进设置');
    ok(kept.name === '奶油暖色' && kept.values['/visual/filter']?.name === 'cream' && kept.values['/visual/adjust']?.brightness === 0.4, `存的值不对：${JSON.stringify(kept).slice(0, 200)}`);
    ok(!('/visual/transform' in kept.values) && !('/visual/lut' in kept.values), `位置或 LUT 也存了：${Object.keys(kept.values)}`);
    await run(`pick(${JSON.stringify(b)})`);
    await until(`return picked().join() === ${JSON.stringify(b)}`, 3000, '选中另一段');
    await mine();
    await run(`$('[data-testid=preset-apply]').click()`);
    const got = await until(`const c = all(await proj()).find((x) => x.id === ${JSON.stringify(b)}); return c.visual.adjust.brightness === 0.4 && [c.visual.filter?.name, c.visual.transform.rotation]`, 8000, '真 core 里用上了');
    ok(got[0] === 'cream' && got[1] === 0, `滤镜没用上或位置也动了：${JSON.stringify(got)}`);
    await run(`key('KeyZ', { metaKey: true })`);
    await until(`const c = all(await proj()).find((x) => x.id === ${JSON.stringify(b)}); return !c.visual.adjust.brightness && !c.visual.filter`, 8000, '⌘Z 一步撤回');
    await run(`$$('[data-testid=presets] button').find((x) => x.getAttribute('aria-label') === '改名「奶油暖色」').click()`);
    await until(`return !!$('[data-testid=preset-rename]')`, 3000, '改名的框');
    await run(`const i = $('[data-testid=preset-rename]'); setVal(i, '奶油'); i.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))`);
    await until(`const s = await inv('settings_get'); return s.ui.presets[0]?.name === '奶油'`, 5000, '改名存进设置');
    await run(`$('[data-testid=preset-delete]').click()`);
    await until(`const s = await inv('settings_get'); return s.ui.presets.length === 0`, 5000, '删掉存进设置');
    return `${a} 的样子存成预设、用到 ${b}（亮度、滤镜到了，位置没动），⌘Z 一步撤回；改名、删掉都存进设置`;
  });

  await step('片段「添加到对话」：选中标题点工具条，对话框里出小块；发话后本机假模型收到这段（id、轨道、起止），照它叫工具，转的正是这段；历史里拆回小块', async () => {
    await run(`await inv('settings_set', { patch: { ai: { provider: 'custom', baseUrl: 'http://127.0.0.1:${FP}/v1', model: 'fake', keys: { custom: 'sk-test-not-real' } } } })`);
    const x = (await clips()).find((c) => c.source.type === 'text');
    ok(x, '没有文字片段');
    await run(`key('Escape'); pick(${JSON.stringify(x.id)})`);
    await until(`return picked().join() === ${JSON.stringify(x.id)}`, 3000, '选中文字');
    await run(`$('[data-testid=refer]').click()`);
    const chip = await until(`return $('[data-testid=chat-refs]')?.textContent`, 5000, '对话框里的片段小块');
    ok(chip.startsWith('文字「'), `小块的字不对：${chip}`);
    const n0 = seen.length;
    await run(`ev('ai:event').length = 0; const t = $('textarea[aria-label="跟 AI 说"]'); setVal(t, '把这段转一下')`);
    await until(`return $('textarea[aria-label="跟 AI 说"]').value === '把这段转一下'`, 3000, '打字');
    await run(`$('textarea[aria-label="跟 AI 说"]').closest('form').requestSubmit()`);
    await until(`return ev('ai:event').some((e) => e.event.type === 'done' || e.event.type === 'error')`, 60000, 'AI 说完');
    const evs = await run(`return ev('ai:event').map((e) => e.event.type + (e.event.message ? ':' + e.event.message : '') + (e.event.type === 'tool_result' ? ':' + e.event.ok + ':' + String(e.event.text).slice(0, 160) : ''))`);
    ok(!evs.some((e) => e.startsWith('error')), `对话出错：${evs}`);
    const asked = String(seen[n0]?.messages?.filter((m) => m.role === 'user').at(-1)?.content ?? '');
    ok(asked.startsWith('把这段转一下') && asked.includes(`"clip":"${x.id}","track":"${x.track}","start":${x.start}`), `假模型收到的话里没有这段：${asked.slice(0, 300)}`);
    const op = await until(`const c = all(await proj()).find((y) => y.id === ${JSON.stringify(x.id)}); return c.visual?.transform?.rotation === 90 && all(await proj()).filter((y) => y.visual?.transform?.rotation === 90).map((y) => y.id)`, 8000, '工具把这段转了 90°（真 core）').catch((e) => { throw new Error(`${e.message}；AI 的事件：${evs.join(' | ')}`); });
    ok(op.length === 1, `转了的不止这段：${op}`);
    const hist = await run(`return (await inv('ai_chat_history', { id: ID })).filter((l) => l.role === 'user').at(-1)`);
    ok(hist.text === '把这段转一下' && hist.refs?.[0] === chip.trim(), `历史没拆好：${JSON.stringify(hist)}（小块 ${chip}）`);
    ok(await run(`return !$('[data-testid=chat-refs]') && $$('[aria-label="带着的片段"] [data-ref]').length === 1`), '发完输入框里的小块没清、或者那句话上没挂小块');
    await run(`key('KeyZ', { metaKey: true })`);
    return `假模型收到：…${asked.slice(asked.indexOf('- '), asked.indexOf('- ') + 90)}；${x.id} 转了 90°（别的没动）`;
  });

  await step('AI 剪辑动画放着时在属性面板改字（#32 属性面板）：本机假模型把一段字改成「AI 改过的标题」，动画放着时点属性面板的文字框 → 马上换成 AI 改过的字，加个「！」→ 草稿里两边的都在；⌘Z 先撤用户加的', async () => {
    await run(`await inv('settings_set', { patch: { ai: { provider: 'custom', baseUrl: 'http://127.0.0.1:${FP}/v1', model: 'fake', keys: { custom: 'sk-test-not-real' } } } })`);
    const x = (await clips()).find((c) => c.source.type === 'text');
    ok(x, '没有文字片段');
    const was = x.source.text;
    const wasLive = await run(`const b = $('[data-testid=live-skip]'); b?.click(); return !!b`);
    await until(`return !$('[data-testid=live-skip]') && !$('[data-testid=live-flights]')`, 5000, '上一段 AI 演播放完');
    if (wasLive) await sleep(3100);
    for (let i = 0; i < 3 && (await run(`return picked().join()`)) !== x.id; i++) { await run(`key('Escape')`); await sleep(400); await run(`pick(${JSON.stringify(x.id)})`); await sleep(400); }
    await until(`return picked().join() === ${JSON.stringify(x.id)}`, 3000, '选中文字').catch(async (e) => { throw new Error(e.message + '：选中的 ' + JSON.stringify(await run(`const el = clipEl(${JSON.stringify(x.id)}), r = el?.getBoundingClientRect(), [mx, my] = el ? mid(el) : [0, 0], top = document.elementFromPoint(mx, my); return { picked: picked(), rect: r && [r.left, r.top, r.width, r.height].map(Math.round), top: top?.className?.toString().slice(0, 60), live: !!$('[data-testid=live-skip]'), dlg: !!document.querySelector('[role=dialog]') }`))); });
    await run(`$('[data-testid=text-panel-edit]').click()`);
    await until(`return !!$('[data-testid=props] [data-section="text"] textarea')`, 3000, '属性面板有文字框');
    nextOps = { ops: [{ op: 'set', clip: x.id, path: '/source/text', value: 'AI 改过的标题' }], notes: ['改标题'] };
    await run(`ev('ai:event').length = 0; ev('project:changed').length = 0; await inv('ai_chat_send', { id: ID, text: '把标题改一下' })`);
    await until(`return all(await proj()).find((c) => c.id === ${JSON.stringify(x.id)}).source.text === 'AI 改过的标题'`, 30000, 'AI 改了草稿');
    const playing = await until(`return !!$('[data-testid=live-flights]') && $('[data-testid=props] [data-section="text"] textarea').value`, 8000, 'AI 剪辑动画放着').catch(() => null);
    ok(playing !== null, '没看到 AI 剪辑动画（窗口藏着时动画可能直接放完，测不到这一步）');
    ok(playing === was, `动画放着时面板上已经是新字了：${playing}`);
    await run(`const t = $('[data-testid=props] [data-section="text"] textarea'); t.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })); t.focus()`);
    await until(`return $('[data-testid=props] [data-section="text"] textarea').value === 'AI 改过的标题'`, 3000, '一按面板就换成 AI 改过的字');
    await run(`const t = $('[data-testid=props] [data-section="text"] textarea'); setVal(t, 'AI 改过的标题！'); t.blur()`);
    await until(`return all(await proj()).find((c) => c.id === ${JSON.stringify(x.id)}).source.text === 'AI 改过的标题！'`, 5000, '用户加的「！」进了草稿、AI 改的还在');
    await until(`return ev('ai:event').some((e) => e.event.type === 'done' || e.event.type === 'error')`, 30000, 'AI 说完');
    await run(`$('[data-testid=props] [data-section="text"] textarea').blur(); key('Escape'); key('KeyZ', { metaKey: true })`);
    await until(`return all(await proj()).find((c) => c.id === ${JSON.stringify(x.id)}).source.text === 'AI 改过的标题'`, 5000, '⌘Z 先撤用户加的（AI 改的还在）');
    await run(`key('KeyZ', { metaKey: true })`);
    await until(`return all(await proj()).find((c) => c.id === ${JSON.stringify(x.id)}).source.text === ${JSON.stringify(was)}`, 5000, '再 ⌘Z 撤 AI 的');
    return `动画放着时面板「${playing}」→ 一按换成 AI 的 → 加「！」两边都在；撤销先撤用户的`;
  });

  await step('封面自动挑：先看候选，不改草稿，选花字、加副标题、正文、贴纸、渐变底再存', async () => {
    const before = (await p()).cover;
    await run(`key('Escape'); $('[data-testid=cover]').click()`);
    await coverClick('.ed-cover-left [data-tab=auto]');
    await coverClick('[data-testid=cover-auto]');
    const frames = await until(`return !!$('[data-testid=cover-designs] button') && $$('[data-testid=cover-frames] button').length`, 120000, '自动挑帧和标题');
    ok(JSON.stringify((await p()).cover) === JSON.stringify(before), '尚未按保存时自动挑改了草稿');
    await coverClick('.ed-cover-left [data-tab=text]');
    await coverClick('.ed-cover-layers li:first-child button');
    await coverClick('[data-testid=cover-styles] [data-value=pop]');
    await coverClick('[data-words=subtitle]');
    await run(`setVal($('[data-testid=cover-text]'), '提前三天订')`);
    await coverClick('[data-words=body]');
    await run(`setVal($('[data-testid=cover-text]'), '看清取还车时间')`);
    await coverClick('.ed-cover-left [data-tab=sticker]');
    await coverClick('[data-testid=cover-stickers] button');
    await coverClick('.ed-cover-left [data-tab=picture]');
    await coverClick('[data-testid=cover-gradients] button:nth-child(2)');
    const file = await coverSave();
    const c = (await p()).cover, d = c.designs[c.main], src = d.layers.map((l) => l.source);
    ok(d.background.type === 'gradient' && d.background.preset === 1 && src.some((l) => l?.word_art === 'pop' && l.text) && src.some((l) => l?.text === '提前三天订') && src.some((l) => l?.text === '看清取还车时间') && src.some((l) => l?.type === 'sticker'), `封面的字、贴纸或底色没存好：${JSON.stringify(d)}`);
    await coverClose();
    return `${frames} 帧可换，花字、副标题、正文、贴纸和渐变底 → ${file.replace(home, '~')}`;
  });

  const dropFiles = (paths, sel, dx) => run(`const el = $(${JSON.stringify(sel)}), r = el.getBoundingClientRect(), k = devicePixelRatio || 1, x = ${dx === undefined ? 'r.left + r.width / 2' : `r.left + ${dx}`}, y = r.top + r.height / 2;
    await window.__TAURI__.event.emit('tauri://drag-drop', { paths: ${JSON.stringify(paths)}, position: { x: x * k, y: y * k } }); return x`);
  await step('PDF 拖到时间线上（真外壳 docs_import）：两页按顺序插在落点、每页 3 秒、进了素材栏，一步撤销；拖到播放器上插在播放头', async () => {
    await run(`key('Escape')`);
    const before = await clips();
    const t = 2 * S, sc = await run(`const s = $('[data-testid=lanes]'); return [s.getBoundingClientRect().left, s.scrollLeft, zoom()]`);
    await dropFiles([PDF], '.ed-row[data-main]', ((t / S) * sc[2] - sc[1]) - (await run(`return $('.ed-row[data-main]').getBoundingClientRect().left`)) + sc[0]);
    const pages = await until(`const c = all(await proj()).filter((c) => c.main && c.source.type === 'image').sort((a, b) => a.start - b.start); return !$('[data-testid=runchip]') && c.length === 2 && c.map((x) => [x.id, x.start, x.src_out - x.src_in, x.source.path, x.name])`, 60000, '两页上了主轨');
    ok(near(pages[0][1], t, 40000) && pages[1][1] === pages[0][1] + pages[0][2] && pages.every((x) => x[2] === 3 * S), `位置、长度不对：${JSON.stringify(pages)}（落点 ${t}）`);
    ok(/第1页/.test(pages[0][4]) && /第2页/.test(pages[1][4]), `页的顺序不对：${pages.map((x) => x[4])}`);
    const note = await until(`return $('[data-testid="note-yunxin.docs-import"]')?.textContent`, 5000, '时间线上挂的结果');
    ok(/2 页/.test(note), `结果的话不对：${note}`);
    const media = await run(`return (await inv('media_list', { id: ID })).filter((m) => /文档/.test(m.path)).length`).catch(() => -1);
    ok(media === -1 || media >= 2, `素材栏里没有这两页：${media}`);
    await run(`key('KeyZ', { metaKey: true })`);
    await until(`return all(await proj()).filter((c) => c.main && c.source.type === 'image').length === 0 && all(await proj()).length === ${before.length}`, 8000, '⌘Z 一步撤回两页');
    await run(`seek(1000000)`);
    const ph = await until(`const t = playhead(); return t > 900000 && t < 1100000 && t`, 3000, '播放头到 1 秒');
    await dropFiles([PDF], '[data-testid=stage]');
    const p2 = await until(`const c = all(await proj()).filter((c) => c.main && c.source.type === 'image').sort((a, b) => a.start - b.start); return !$('[data-testid=runchip]') && c.length === 2 && c.map((x) => x.start)`, 60000, '拖到播放器上的两页');
    ok(p2[0] === ph, `拖到播放器上没插在播放头：${p2} / ${ph}`);
    await run(`key('KeyZ', { metaKey: true })`);
    await until(`return all(await proj()).filter((c) => c.main && c.source.type === 'image').length === 0`, 8000, '再撤回');
    return `插在 ${(pages[0][1] / S).toFixed(3)} 秒，两页各 3 秒；播放器上插在 ${(ph / S).toFixed(3)} 秒；${note.trim().slice(0, 60)}`;
  });

  await step('文字找不到位置的 PPT 不导：拖到时间线上，时间线上面挂着原话（让先在 PowerPoint / WPS 导出 PDF），草稿不动', async () => {
    const before = JSON.stringify((await p()).tracks);
    await run(`$('[data-testid="note-yunxin.docs-import"] button')?.click()`);
    await dropFiles([PPT], '.ed-row[data-main]', 60);
    const note = await until(`const n = $('[data-testid="note-yunxin.docs-import"]'); return !$('[data-testid=runchip]') && n && n.dataset.tone === 'error' && n.textContent`, 30000, '挂出导不了的原因');
    ok(/有文字/.test(note) && /导出为 PDF/.test(note), `原因没说清：${note}`);
    ok(JSON.stringify((await p()).tracks) === before, '导不了还改了草稿');
    return note.replace(/×$/, '').trim().slice(0, 90);
  });

  await step('文字 PPT 拖到时间线上（这一轮：直接画字）：带母版、版式、图表的两页 → 每页一个片段、第一页不是空白、时间线上方挂出「没带过来…第 2 页的图表」；一步撤销', async () => {
    await run(`key('Escape'); $('[data-testid="note-yunxin.docs-import"] button')?.click()`);
    const before = await clips();
    await dropFiles([TEXT_PPT], '.ed-row[data-main]', 60);
    const pages = await until(`const c = all(await proj()).filter((c) => c.main && c.source.type === 'image' && /年度总结/.test(c.name + (c.source.path || ''))).sort((a, b) => a.start - b.start); return !$('[data-testid=runchip]') && c.length === 2 && c.map((x) => x.source.path)`, 60000, '两页上了主轨');
    const note = await until(`const n = $('[data-testid="note-yunxin.docs-import"]'); return n && n.textContent`, 8000, '时间线上挂的结果');
    ok(/没带过来/.test(note) && /第 2 页的图表/.test(note), `没说图表没带过来：${note}`);
    const dir = await run(`return (await inv('project_list', { covers: false })).find((x) => x.id === ID).dir`);
    const first = pages[0].startsWith('/') ? pages[0] : join(dir, pages[0]);
    const g = execFileSync(ffmpeg, ['-v', 'error', '-i', first, '-vf', 'scale=192:108', '-f', 'rawvideo', '-pix_fmt', 'gray', '-'], { maxBuffer: 1 << 24 });
    const mean = g.reduce((a, v) => a + v, 0) / g.length, spread = Math.sqrt(g.reduce((a, v) => a + (v - mean) ** 2, 0) / g.length);
    ok(spread > 8, `第一页像是空白：平均 ${mean.toFixed(0)}、起伏 ${spread.toFixed(1)}`);
    await run(`key('KeyZ', { metaKey: true })`);
    await until(`return all(await proj()).length === ${before.length}`, 8000, '⌘Z 一步撤回');
    return `${note.replace(/×$/, '').trim().slice(0, 80)}；第一页起伏 ${spread.toFixed(1)}`;
  });

  const setLayout = async (kind) => {
    await run(`$('[data-testid=viewer-layout]').click()`);
    await until(`return !!$('[data-testid=layout-options]')`, 3000, '版面菜单');
    await run(`$('[data-testid=layout-options] [data-layout="${kind}"]').click()`);
    await until(`return $('.ed-workspace').dataset.layout === '${kind}' && !$('[data-testid=layout-options]')`, 5000, '版面切换 ' + kind);
  };
  await step('多条时间线：「+」新建（切过去、空的）→ 点页签切回（选中、播放头、缩放照旧）→ ⌘Z 撤掉切换回到新的那条 → 双击改名 → 复制 → 拖页签换顺序 → 放进当前这条（菜单；拖页签到轨道上；套圈的灰掉）→ 双击放进来的切过去 → 删之前问、删掉（真 core）', async () => {
    const tl = async () => (await p()).timelines ?? [];
    const tab = (name) => `$$('[data-tl-tab]').find((t) => t.querySelector('[role=tab]')?.firstChild?.textContent === ${JSON.stringify(name)})`;
    const active = async () => (await tl()).find((t) => !t.body)?.name;
    await run(`key('Escape'); seek(3000000); pick('x1')`);
    const keep = await until(`const t = playhead(); return picked().join() === 'x1' && t > 2900000 && [t, zoom()]`, 3000, '选中标题、播放头 3 秒');
    await run(`$('[data-testid=tl-new]').click()`);
    await until(`return !!$('[data-testid=tl-new-menu]')`, 3000, '「+」的菜单');
    await run(`$$('[data-testid=tl-new-menu] [role=menuitem]').find((b) => b.textContent === '新建空白时间线').click()`);
    await until(`const p = await proj(); return (p.timelines ?? []).length === 2 && p.tracks.every((t) => !t.clips.length) && $$('[data-tl-tab]').length === 2`, 8000, '两条、新的是空的、出了页签');
    ok(await active() === '时间线02' && await run(`return /AI 和导出：时间线02/.test($('.ed-tl-aim').textContent)`), `眼前的不是新的那条：${await active()}`);
    await run(`${tab('时间线01')}.querySelector('[role=tab]').click()`);
    await until(`return (await proj()).timelines.find((t) => !t.body).name === '时间线01' && picked().join() === 'x1' && Math.abs(playhead() - ${keep[0]}) < 2 && Math.abs(zoom() - ${keep[1]}) < 0.01`, 8000, '切回第一条：选中、播放头、缩放照旧');
    await run(`key('KeyZ', { metaKey: true })`);
    await until(`return (await proj()).timelines.find((t) => !t.body).name === '时间线02' && $(${JSON.stringify("[data-tl-tab][data-on]")})?.textContent.includes('时间线02')`, 8000, '⌘Z 撤掉切换：回到时间线02');
    await run(`key('KeyZ', { metaKey: true, shiftKey: true })`);
    await until(`return (await proj()).timelines.find((t) => !t.body).name === '时间线01' && picked().join() === 'x1'`, 8000, '⇧⌘Z 再切回来');
    await run(`${tab('时间线02')}.querySelector('[role=tab]').dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))`);
    await until(`return !!$('[data-testid=tl-rename]')`, 3000, '改名的框');
    await run(`const i = $('[data-testid=tl-rename]'); setVal(i, '竖版 15 秒'); i.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })); i.blur()`);
    await until(`return (await proj()).timelines.some((t) => t.name === '竖版 15 秒')`, 8000, '改名存进草稿');
    await run(`${tab('时间线01')}.querySelector('[data-testid=tl-tab-menu]').click()`);
    await until(`return !!$('[data-testid=tl-menu]')`, 3000, '页签菜单');
    await run(`$$('[data-testid=tl-menu] [role=menuitem]').find((b) => b.textContent === '复制').click()`);
    await until(`const p = await proj(); return p.timelines.length === 3 && p.timelines.find((t) => !t.body).name === '时间线01 副本' && p.tracks.some((t) => t.clips.length)`, 8000, '复制出「时间线01 副本」');
    const over = (type) => `const b = ${tab('时间线01')}, r = b.getBoundingClientRect(); window.__dt ??= new DataTransfer(); b.dispatchEvent(new DragEvent('${type}', { bubbles: true, cancelable: true, dataTransfer: window.__dt, clientX: r.left + 3, clientY: r.top + 5 }))`;
    await run(`window.__dt = new DataTransfer(); ${tab('时间线01 副本')}.dispatchEvent(new DragEvent('dragstart', { bubbles: true, cancelable: true, dataTransfer: window.__dt }))`);
    await sleep(150);
    await run(over('dragover'));
    await sleep(150);
    await run(`${over('drop')}; ${tab('时间线01 副本')}.dispatchEvent(new DragEvent('dragend', { bubbles: true }))`);
    await until(`return (await proj()).timelines.map((t) => t.name).join() === '时间线01 副本,时间线01,竖版 15 秒'`, 8000, '副本排到最前面');
    await run(`${tab('竖版 15 秒')}.querySelector('[role=tab]').click()`);
    await until(`return (await proj()).timelines.find((t) => !t.body).name === '竖版 15 秒'`, 8000, '切到竖版');
    const one = (await tl()).find((t) => t.name === '时间线01').id;
    await run(`${tab('时间线01')}.querySelector('[data-testid=tl-tab-menu]').click()`);
    await until(`return !!$('[data-testid=tl-menu]')`, 3000, '页签菜单');
    await run(`$$('[data-testid=tl-menu] [role=menuitem]').find((b) => b.textContent === '把这条放进当前这条').click()`);
    const nested = await until(`const c = all(await proj()).find((x) => x.timeline === ${JSON.stringify(one)}); return c && c.source.type === 'compound' && [c.id, c.start, c.src_out - c.src_in]`, 8000, '放进来一个复合片段（记着时间线）');
    const n1 = (await clips()).length;
    await run(`const a = ${tab('时间线01 副本')}, row = $('.ed-row[data-main]'), r = row.getBoundingClientRect(), dt = new DataTransfer(), o = { bubbles: true, cancelable: true, dataTransfer: dt, clientX: r.right - 20, clientY: r.top + r.height / 2 };
      a.dispatchEvent(new DragEvent('dragstart', o)); dt.setData('application/x-yunxin-timeline', a.dataset.tlTab); row.dispatchEvent(new DragEvent('dragover', o)); row.dispatchEvent(new DragEvent('drop', o)); a.dispatchEvent(new DragEvent('dragend', { bubbles: true }))`);
    await until(`return all(await proj()).length === ${n1 + 1} && all(await proj()).filter((x) => x.timeline).length === 2`, 8000, '拖页签放进来第二段');
    await run(`${tab('时间线01')}.querySelector('[role=tab]').click()`);
    await until(`return (await proj()).timelines.find((t) => !t.body).name === '时间线01'`, 8000, '切回第一条');
    await run(`${tab('竖版 15 秒')}.querySelector('[data-testid=tl-tab-menu]').click()`);
    const grey = await until(`const b = $$('[data-testid=tl-menu] [role=menuitem]').find((b) => b.textContent === '把这条放进当前这条'); return b && [b.disabled, b.title]`, 3000, '菜单');
    ok(grey[0] && /套成圈/.test(grey[1]), `套圈的没灰掉：${grey}`);
    await run(`$('[data-testid=tl-menu]').dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))`);
    await run(`${tab('竖版 15 秒')}.querySelector('[role=tab]').click()`);
    await until(`return (await proj()).timelines.find((t) => !t.body).name === '竖版 15 秒' && !!clipEl(${JSON.stringify(nested[0])})`, 8000, '切到竖版、画出放进来的那段');
    const previousLayout = await run(`key('Escape'); return $('.ed-workspace').dataset.layout`);
    const doubleClick = async (id) => {
      const target = JSON.stringify(id);
      const measure = `const el = clipEl(${target}), r = el.getBoundingClientRect(), lanes = $('[data-testid=lanes]');
        const geometry = { layout: $('.ed-workspace').dataset.layout, clip: [r.left, r.top, r.width, r.height],
          viewport: [lanes.clientWidth, lanes.clientHeight], scroll: [lanes.scrollLeft, lanes.scrollTop], row: el.parentElement.offsetTop };`;
      let stable = await run(measure + 'return JSON.stringify(geometry)');
      let point;
      const deadline = Date.now() + 5000;
      for (;;) {
        await sleep(150);
        const next = await run(`${measure}
          const signature = JSON.stringify(geometry);
          if (signature !== ${JSON.stringify(stable)}) return { signature };
          ok(!picked().length, '首击前已有选中片段：' + picked().length);
          const x = r.left + r.width / 2, y = r.top + r.height / 4;
          const hit = document.elementFromPoint(x, y);
          ok(el.contains(hit) && el.dataset.kind === 'compound', '首击没有命中复合片段');
          tap(hit, x, y, { detail: 1 });
          return { point: [x, y, r.left, r.top] }`);
        if (next.point) {
          point = next.point;
          break;
        }
        ok(Date.now() < deadline, '缩放后时间线没有稳定：' + stable + ' → ' + next.signature);
        stable = next.signature;
      }
      await sleep(80);
      await run(`${measure}
        const [x, y, left, top] = ${JSON.stringify(point)};
        ok(picked().join() === ${target}, '首击未选中复合片段');
        ok(Math.abs(r.left - left) <= 1 && Math.abs(r.top - top) <= 1, '两击之间复合片段移动了：' + JSON.stringify([${stable}, geometry]));
        const hit = document.elementFromPoint(x, y);
        ok(el.contains(hit), '第二击落到其他位置');
        tap(hit, x, y, { detail: 2 });
        $('[data-testid=lanes]').dispatchEvent(new MouseEvent('dblclick', { bubbles: true, cancelable: true, detail: 2, clientX: x, clientY: y }))`);
    };
    try {
      await setLayout('portraitRight');
      const copy = (await tl()).find(t => t.name === '时间线01 副本');
      const right = await run(`const clips = all(await proj()), c = clips.find(c => c.timeline === ${JSON.stringify(copy.id)});
        const end = Math.max(...clips.map(c => c.start + (c.len ?? c.src_out - c.src_in)));
        const center = c.start + (c.src_out - c.src_in) / 2;
        const scale = $('[data-testid=lanes]').clientWidth / (30 + (end - center / 2) / 1e6);
        setVal($('[data-testid=zoom]'), String(Math.log(scale / 2) / Math.log(300)));
        return c.id`);
      await run(`const lanes = $('[data-testid=lanes]'); lanes.scrollLeft = lanes.scrollWidth`);
      await until(`const lanes = $('[data-testid=lanes]');
        return !picked().length && !$('.ed-workspace-props') && !!clipEl(${JSON.stringify(right)}) &&
          lanes.scrollLeft > 1 && Math.abs(lanes.scrollWidth - lanes.clientWidth - lanes.scrollLeft) <= 1 &&
          $('[data-testid=player]').getBoundingClientRect().left >= $('.ed-workspace-time').getBoundingClientRect().right - 1`, 5000, '空选、播放器在右、时间线滚到最右');
      await doubleClick(right);
      await until(`const active = (await proj()).timelines.find(t => !t.body);
        return active.id === ${JSON.stringify(copy.id)} && active.name === '时间线01 副本' && !!$('[data-testid=compound-path] [data-return-to]')`, 8000, '双击进入右侧复合片段');
      await run(`$('[data-testid=compound-path] [data-return-to]').click()`);
      await until(`return (await proj()).timelines.find(t => !t.body).name === '竖版 15 秒' && !$('[data-testid=compound-path]')`, 8000, '从副本返回竖版');
      await run(`key('Escape'); $('[data-testid=lanes]').scrollLeft = 0`);
      await setLayout('portraitLeft');
      await run(`setVal($('[data-testid=zoom]'), String(Math.log(80 / (${nested[2]} / 1e6) / 2) / Math.log(300)))`);
      await until(`const r = clipEl(${JSON.stringify(nested[0])})?.getBoundingClientRect();
        return !picked().length && !$('.ed-workspace-props') && r?.width > 20 && r.width <= 100 &&
          $('[data-testid=player]').getBoundingClientRect().right <= $('.ed-workspace-time').getBoundingClientRect().left + 1`, 5000, '空选、播放器在左、复合片段缩短显示');
      await doubleClick(nested[0]);
      await until(`const active = (await proj()).timelines.find(t => !t.body);
        return active.id === ${JSON.stringify(one)} && active.name === '时间线01' && !!clipEl('x1')`, 8000, '双击切到时间线01');
    } finally {
      await setLayout(previousLayout);
    }
    await run(`${tab('时间线01 副本')}.querySelector('[data-testid=tl-tab-menu]').click()`);
    await until(`return !!$('[data-testid=tl-menu]')`, 3000, '页签菜单');
    await run(`$$('[data-testid=tl-menu] [role=menuitem]').find((b) => b.textContent === '删除').click()`);
    const ask = await until(`return $('[data-testid=tl-delete]')?.textContent`, 3000, '删之前问');
    ok(/其他时间线不受影响/.test(ask), `问的话不对：${ask}`);
    await run(`$$('[data-testid=tl-delete] button').find((b) => b.textContent === '取消').click()`);
    await sleep(300);
    ok((await tl()).length === 3, '点了取消还是删了');
    await run(`${tab('时间线01 副本')}.querySelector('[data-testid=tl-tab-menu]').click()`);
    await until(`return !!$('[data-testid=tl-menu]')`, 3000, '页签菜单');
    await run(`$$('[data-testid=tl-menu] [role=menuitem]').find((b) => b.textContent === '删除').click()`);
    await until(`return !!$('[data-testid=tl-delete-go]')`, 3000, '删之前问');
    await run(`$('[data-testid=tl-delete-go]').click()`);
    await until(`const p = await proj(); return p.timelines.length === 2 && !p.timelines.some((t) => t.name === '时间线01 副本') && $$('[data-tl-tab]').length === 2`, 8000, '删掉了');
    return `新建、切换（${(keep[0] / S).toFixed(2)} 秒、缩放 ${keep[1].toFixed(1)} 照旧）、撤销跨切换、改名、复制、换顺序、放进来 ${nested[0]}（${(nested[2] / S).toFixed(1)} 秒）、拖进来、套圈灰掉、双击切、删`;
  });

  await step('英文界面（I4）：设置改成 English → 工具条分割切开主轨 → 拖一段字到时间线、属性面板里改字（真 core）→ 换回中文', async () => {
    try {
      await run(`await inv('settings_set', { patch: { ui: { lang: 'en' } } })`);
      await until(`return document.documentElement.lang === 'en-US' && $('[data-testid=split]')?.getAttribute('aria-label') === 'Split'`, 8000, '界面换成英文');
      const main = await run(`return all(await proj()).filter((c) => c.main).map((c) => [c.id, c.start, c.start + (c.src_out - c.src_in)])`);
      const [id, a, b] = main.find((c) => c[2] - c[1] > 1000000);
      await run(`seek(${Math.round((a + b) / 2)})`);
      await sleep(300);
      await run(`pick(${JSON.stringify(id)}); $('[data-testid=split]').click()`);
      await until(`return all(await proj()).filter((c) => c.main).length === ${main.length + 1}`, 8000, '主轨多切出一段');
      const texts = await run(`return all(await proj()).filter((c) => c.source.type === 'text').map((c) => c.id)`);
      await run(`const el = $('[data-testid=lanes]'), r = el.getBoundingClientRect(), dt = new DataTransfer();
        dt.setData('application/x-yunxin-material', JSON.stringify({ from: 'library', item: { id: 'outline', group: '', name: 'Outline', kind: 'text', ref: 'outline' } }));
        for (const type of ['dragover', 'drop']) el.dispatchEvent(new DragEvent(type, { bubbles: true, cancelable: true, dataTransfer: dt, clientX: r.left + 60, clientY: r.top + 8 }))`);
      const added = await until(`const t = all(await proj()).filter((c) => c.source.type === 'text' && !${JSON.stringify(texts)}.includes(c.id)); return t.length === 1 && t[0].id`, 8000, '时间线上多一段字');
      await run(`pick(${JSON.stringify(added)})`);
      await until(`const tab = $$('[data-testid=props][data-kind=text] [role=tab]').find((b) => b.textContent === 'Text editor'); if (!tab) return false; if (tab.getAttribute('aria-selected') !== 'true') tab.click(); return true`, 4000, '选中文字并打开 Text editor 页签');
      await until(`return !!$('[data-testid=props] [data-section="text"] textarea')`, 4000, '属性面板的「内容」');
      await run(`const box = $('[data-testid=props] [data-section="text"] textarea'); box.focus(); setVal(box, 'Book 3 days ahead'); box.blur()`);
      await until(`return all(await proj()).find((c) => c.id === ${JSON.stringify(added)})?.source.text === 'Book 3 days ahead'`, 8000, '改的字进了草稿');
      return `切开 ${id}、加了一段字 ${added} 改成英文，换回中文`;
    } finally {
      await run(`await inv('settings_set', { patch: { ui: { lang: 'zh' } } })`);
      await until(`return document.documentElement.lang === 'zh-CN' && $('[data-testid=split]')?.getAttribute('aria-label') === '分割'`, 8000, '换回中文');
    }
  });

  const attach = () => run(`const r = $('[data-testid=stage]')?.getBoundingClientRect(); if (r && r.width) await inv('preview_attach', { id: ID, rect: { x: r.x, y: r.y, w: r.width, h: r.height } })`);
  const k2 = async (id) => (await clips()).find((c) => c.id === id);
  await step('K2 准备：新开一个草稿（主轨一段样片、音频轨一段样片的静音声轨、一段字）', async () => {
    ctx.id = await run(`
      const p = await inv('project_create', { name: 'K2 验收' });
      const [m] = await inv('media_import', { id: p.id, paths: [${JSON.stringify(SAMPLE)}] });
      const main = (await inv('project_open', { id: p.id })).project.tracks.find((t) => t.main);
      await inv('edit_apply', { id: p.id, ops: [
        { op: 'insert_clip', track: main.id, at: 0, clip: { id: 'k1', name: '样片', start: 0, src_in: 1000000, src_out: 4000000, source: { type: 'video', path: m.path, duration: m.duration } } },
        { op: 'add_track', kind: 'audio', id: 'kA' },
        { op: 'add_clip', track: 'kA', clip: { id: 'ka', name: '样片声音', start: 0, src_in: 0, src_out: 3000000, source: { type: 'audio', path: m.path, duration: m.duration } } },
        { op: 'add_track', kind: 'text', id: 'kT' },
        { op: 'add_clip', track: 'kT', clip: { id: 'kx', name: '标题', start: 0, src_in: 0, src_out: 3000000, source: { type: 'text', text: '租车先看这里' } } },
      ] });
      location.hash = '#/edit/' + p.id + '?chat=0';
      return p.id`, 60);
    await until(`return !!clipEl('k1') && !!clipEl('ka') && !!clipEl('kx')`, 30000, '剪辑页画出来');
    await sleep(500);
    await attach();
    return ctx.id;
  });

  await step('K2 操作记录（真外壳 edit_steps / edit_steps_go）：每步叫什么，点一步回到那里，点划掉的再回来', async () => {
    await run(`pick('kx')`);
    await until(`return picked().join() === 'kx'`, 3000, '选中标题');
    await run(`tbBtn('旋转').click()`);
    await until(`return all(await proj()).find((c) => c.id === 'kx').visual.transform.rotation === 90`, 8000, '标题转 90°');
    await run(`seek(1500000)`);
    await sleep(300);
    await run(`key('KeyM', { key: 'm' })`);
    await until(`return (await proj()).markers?.length === 1`, 8000, 'M 加了标记');
    const st = await run(`return await inv('edit_steps', { id: ID })`);
    ok(st.at === st.steps.length && st.steps.slice(-2).map((x) => x.op).join() === 'rotate,add_marker', `外壳的操作记录不对：${JSON.stringify(st)}`);
    await run(`$('[data-testid=steps-open]').click()`);
    const rows = await until(`const r = $$('[data-testid=steps] li button'); return r.length === ${st.steps.length + 1} && r.map((b) => b.textContent)`, 5000, '操作记录列出来');
    ok(rows[0].startsWith('打标记') && rows[1] === '旋转' && rows.at(-1) === '打开时的样子', `名字不对：${rows.join(' | ')}`);
    await run(`$$('[data-testid=steps] li button')[1].click()`);
    await until(`const p = await proj(); return !p.markers?.length && all(p).find((c) => c.id === 'kx').visual.transform.rotation === 90`, 8000, '回到旋转刚做完（标记撤了）');
    await run(`$('[data-testid=steps-open]').click()`);
    await until(`const r = $$('[data-testid=steps] li button'); return r.length && r[0].hasAttribute('data-undone') && r[1].getAttribute('aria-current') === 'step'`, 5000, '撤掉的划掉');
    await run(`$$('[data-testid=steps] li button')[0].click()`);
    await until(`return (await proj()).markers?.length === 1`, 8000, '点划掉的那步重做回来');
    return `${st.steps.length} 步：${rows.slice(0, 3).join(' / ')}…`;
  });

  await step('K2 音量线（真 core）：⌥ 点线加点（第八波起照现版，光点线是上下拖整段音量，见 M1 那步）、拖点改时间和音量（一批，操作记录叫「挪音量点」）、双击删点；真 engine「配乐自动变小」写的也画在这条线上', async () => {
    await run(`pick('ka')`);
    await until(`return !!$('.ed-row [data-clip-id="ka"] svg.ed-vol[data-live]')`, 5000, '选中的音频上画出能改的音量线');
    await run(`const sv = $('.ed-row [data-clip-id="ka"] svg.ed-vol'), b = sv.getBoundingClientRect(), y = b.top + b.height * (1 - Math.cbrt(1 / 10)); const g = sv.querySelector('[data-volume-line]'); ptr(g, 'pointerdown', b.left + 60, y, { altKey: true }); ptr(g, 'pointerup', b.left + 60, y, { altKey: true })`);
    const k1 = await until(`const k = all(await proj()).find((c) => c.id === 'ka').keyframes?.volume; return k?.length === 1 && k[0]`, 8000, '加了一个音量点');
    ok(k1.value === 1, `加的点不是原来的音量：${JSON.stringify(k1)}`);
    await until(`return !!$('.ed-row [data-clip-id="ka"] [data-volume-hit]')`, 3000, '点画出来');
    await run(`const c = $('.ed-row [data-clip-id="ka"] [data-volume-hit]'), r = c.getBoundingClientRect(), x = r.left + r.width / 2, y = r.top + r.height / 2; window.__k2 = [x, y]; ptr(c, 'pointerdown', x, y)`);
    await run(`const [x, y] = window.__k2; ptr(window, 'pointermove', x + 25, y + 4); ptr(window, 'pointermove', x + 40, y + 6)`);
    await sleep(100);
    await run(`const [x, y] = window.__k2; ptr(window, 'pointerup', x + 40, y + 6, { buttons: 0 })`);
    const k2v = await until(`const k = all(await proj()).find((c) => c.id === 'ka').keyframes?.volume; return k?.length === 1 && k[0].at !== ${k1.at} && k[0]`, 8000, '点挪了');
    ok(k2v.at > k1.at && k2v.value < 1, `拖了没往右下走：${JSON.stringify([k1, k2v])}`);
    const st = await run(`return await inv('edit_steps', { id: ID })`);
    ok(st.steps.at(-1).op === 'move_volume_point' && st.steps.at(-1).count === 1, `拖一下不是一步「挪音量点」：${JSON.stringify(st.steps.slice(-2))}`);
    await run(`$('[data-testid=steps-open]').click()`);
    const name = await until(`return $$('[data-testid=steps] li button')[0]?.textContent`, 5000, '操作记录列出来');
    await run(`$('[data-testid=steps-open]').click()`);
    ok(name.startsWith('挪音量点'), `操作记录里这一步叫「${name}」`);
    await until(`return !!$('.ed-row [data-clip-id="ka"] [data-volume-hit]')`, 3000, '点画出来');
    await run(`$('.ed-row [data-clip-id="ka"] [data-volume-hit]').dispatchEvent(new MouseEvent('dblclick', { bubbles: true, cancelable: true }))`);
    await until(`return !all(await proj()).find((c) => c.id === 'ka').keyframes?.volume?.length`, 8000, '双击删掉');
    await run(`await inv('feature_run', { id: ID, name: 'yunxin.duck', input: { clips: ['ka'] } })`, 60);
    const drawn = await until(`const sv = $('.ed-row [data-clip-id="ka"] svg.ed-vol'), c = all(await proj()).find((c) => c.id === 'ka'); const n = Number(sv?.dataset.volumeKeys); const d = sv?.querySelector('.ed-vol-line')?.getAttribute('d') ?? ''; return n > 0 && n === c.keyframes.volume.length && c.audio.fade_in > 0 && [n, c.audio.fade_in, d.slice(0, 40), sv.getBoundingClientRect().height]`, 15000, '配乐自动变小写的点画在线上');
    ok(Math.abs(Number(/^M0\.0 ([\d.]+)/.exec(drawn[2])?.[1]) - drawn[3]) < 0.6, `淡入的开头不在最底下：${drawn[2]}（高 ${drawn[3]}）`);
    return `加点 ${(k1.at / S).toFixed(2)}s → 拖到 ${(k2v.at / S).toFixed(2)}s、${(20 * Math.log10(k2v.value)).toFixed(1)} dB → 删掉；配乐自动变小 ${drawn[0]} 个点、淡入 ${(drawn[1] / S).toFixed(2)}s`;
  });

  await step('K2 重选片段（真 core 的 slip）：右键「重选片段」、⇧→ 挪一秒、回车：位置长度不动、换成素材里往后一秒那段', async () => {
    const before = await k2('k1');
    await menu('k1', '重选片段');
    await until(`return $('[data-testid=reselect-strip]')?.getAttribute('aria-valuenow') === '${before.src_in}'`, 5000, '框打开、白框在现在那段');
    await run(`key('ArrowRight', { key: 'ArrowRight', shiftKey: true })`);
    await until(`return Number($('[data-testid=reselect-strip]').getAttribute('aria-valuenow')) > ${before.src_in}`, 3000, '白框挪了');
    await run(`key('Enter', { key: 'Enter' })`);
    const after = await until(`const c = all(await proj()).find((c) => c.id === 'k1'); return c.src_in !== ${before.src_in} && c`, 8000, '片段换了一段');
    ok(after.start === before.start && after.src_out - after.src_in === before.src_out - before.src_in && near(after.src_in - before.src_in, S, 34000), `位置、长度变了或挪得不对：${JSON.stringify([before, after].map((c) => [c.start, c.src_in, c.src_out]))}`);
    ok(!(await run(`return !!$('[data-testid=reselect]')`)), '框没关');
    return `素材 ${(before.src_in / S).toFixed(3)}–${(before.src_out / S).toFixed(3)}s → ${(after.src_in / S).toFixed(3)}–${(after.src_out / S).toFixed(3)}s，位置 ${after.start}`;
  });

  await step('K2 轨道：双击名字改名（真 core set_track）；拖下边改高度，存进草稿，出去再进来还是那么高', async () => {
    await run(`$('[data-track-head="kT"] [data-testid=track-name]').dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))`);
    await until(`return !!$('[data-testid=track-name-input]')`, 3000, '改名的框');
    await run(`const i = $('[data-testid=track-name-input]'); setVal(i, '标题字'); i.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }))`);
    await until(`return (await proj()).tracks.find((t) => t.id === 'kT')?.name === '标题字' && $('[data-track-head="kT"] [data-testid=track-name]')?.textContent === '标题字'`, 8000, '轨道名进了草稿');
    const h0 = await run(`return $('.ed-row[data-track="kA"]').getBoundingClientRect().height`);
    await run(`const h = $('[data-track-head="kA"] [data-testid=track-resize]'), r = h.getBoundingClientRect(), x = r.left + 30, y = r.top + r.height / 2; window.__k2 = [x, y]; ptr(h, 'pointerdown', x, y)`);
    await run(`const [x, y] = window.__k2; ptr(window, 'pointermove', x, y + 20); ptr(window, 'pointermove', x, y + 40)`);
    await run(`const [x, y] = window.__k2; ptr(window, 'pointerup', x, y + 40, { buttons: 0 })`);
    const want = Math.round(h0 + 40);
    await until(`return Math.round($('.ed-row[data-track="kA"]').getBoundingClientRect().height) === ${want}`, 3000, '轨道变高');
    const saved = await until(`return (await proj()).tracks.find((t) => t.id === 'kA')?.height`, 5000, '轨道高度存进草稿');
    ok(saved === want, `存的高度不对：${saved} ≠ ${want}`);
    await run(`location.hash = '#/home'`);
    await sleep(800);
    await run(`location.hash = '#/edit/' + ID + '?chat=0'`);
    await until(`return !!clipEl('ka') && Math.round($('.ed-row[data-track="kA"]').getBoundingClientRect().height) === ${want}`, 15000, '再进来还是那么高');
    await sleep(300);
    await attach();
    return `改名「标题字」；音频轨 ${Math.round(h0)} → ${want}px，重进还在`;
  });

  await step('K2 画面放大：200%、白框跟 layers_at 的框对得上、点放大后的画面选中、底色只挖露出来那块；回到适应', async () => {
    await run(`key('Escape'); seek(1000000)`);
    await sleep(300);
    const quads = await until(`try { const q = await inv('layers_at', { id: ID, t_us: playhead() }); return q.some((x) => x.id === 'kx') && q } catch { return null }`, 15000, 'layers_at');
    const q = quads.find((x) => x.id === 'kx').quad;
    await run(`$('[data-testid=viewer-zoom]').click()`);
    await until(`return !!$('[data-testid=viewer-zoom-menu]')`, 3000, '放大的菜单');
    await run(`$$('[data-testid=viewer-zoom-menu] button').find((b) => b.textContent === '200%').click()`);
    const r = await until(`const st = $('[data-testid=stage]').getBoundingClientRect(), w = $('[data-testid=stage-wrap]').getBoundingClientRect(), p = await proj(); return $('[data-testid=stage-wrap]').hasAttribute('data-zoomed') && [st.x, st.y, st.width, st.height, w.x, w.y, w.width, w.height, p.stage.width]`, 5000, '放大了');
    const k = r[2] / r[8];
    ok(near(k, 2, 0.01), `不是 200%：${k}`);
    const cx = (q[0][0] + q[2][0]) / 2, cy = (q[0][1] + q[2][1]) / 2, sx = r[0] + cx * k, sy = r[1] + cy * k;
    ok(sx > r[4] && sx < r[4] + r[6] && sy > r[5] && sy < r[5] + r[7], '标题不在露出来的那块里');
    await run(`ptr($('[data-testid=stage]'), 'pointerdown', ${sx}, ${sy}); ptr($('[data-testid=stage]'), 'pointerup', ${sx}, ${sy})`);
    await until(`return picked().join() === 'kx'`, 3000, '点放大后的画面选中标题');
    const f = await until(`const f = $('[data-testid=sel-frame]')?.getBoundingClientRect(); return f && [f.x + f.width / 2, f.y + f.height / 2]`, 3000, '白框');
    ok(near(f[0], sx, 3) && near(f[1], sy, 3), `白框中心 ${f} 跟外壳的框 ${[sx, sy]} 差得多`);
    const x1 = Math.max(r[0], r[4]), y1 = Math.max(r[1], r[5]), x2 = Math.min(r[0] + r[2], r[4] + r[6]), y2 = Math.min(r[1] + r[3], r[5] + r[7]);
    const bd = await until(`const b = $('.ed-backdrop'); if (!b) return null;
      const actual = ['left','top','width','height'].map(k => parseFloat(b.style[k]));
      return ${JSON.stringify([x1,y1,x2-x1,y2-y1])}.every((v,i) => Math.abs(v - actual[i]) <= 1) && actual`, 3000, '放大后底色对齐可视范围');
    ok(bd && near(bd[0], x1, 1) && near(bd[1], y1, 1) && near(bd[2], x2 - x1, 1) && near(bd[3], y2 - y1, 1), `底色挖的洞不是露出来那块：${bd} vs ${[x1, y1, x2 - x1, y2 - y1]}`);
    await run(`$('[data-testid=viewer-zoom]').click()`);
    await until(`return !!$('[data-testid=viewer-zoom-menu]')`, 3000, '放大的菜单');
    await run(`$$('[data-testid=viewer-zoom-menu] button')[0].click()`);
    await until(`return !$('[data-testid=stage-wrap]').hasAttribute('data-zoomed')`, 3000, '回到适应');
    return `舞台 ${Math.round(r[2])}×${Math.round(r[3])}，露出 ${Math.round(x2 - x1)}×${Math.round(y2 - y1)}`;
  });

  await step('K2 音量表：放这个草稿（声音全是静音的），preview:state 带着真混出来的 levels，表在底；停下', async () => {
    await run(`key('Escape'); seek(0)`);
    await sleep(300);
    const from = await run(`return ev('preview:state').length`);
    await run(`$('[data-testid=play]').click()`);
    const lv = await until(`const s = ev('preview:state').slice(${from}).filter((x) => x.playing && x.levels); return s.length >= 5 && s.map((x) => x.levels)`, 10000, '放的时候带 levels');
    await run(`$('[data-testid=play]').click()`);
    await until(`return ev('preview:state').slice(-1)[0]?.playing === false`, 5000, '停下');
    const peak = Math.max(...lv.flatMap((l) => l.peak));
    ok(peak < 1e-3, `静音的片子量出来有声音：${peak}`);
    const shown = await run(`return $$('[data-testid=meters] .ed-meter').map((m) => m.dataset.peakDb)`);
    ok(shown.length === 2 && shown.every((d) => d === '-60.0'), `表不在底：${shown}`);
    const after = await until(`const s = ev('preview:state').slice(-3); return s.length && s.every((x) => !x.playing) && s.map((x) => x.levels)`, 5000, '停了');
    return `放的时候 ${lv.length} 次 levels，最响 ${peak.toExponential(1)}；停了 ${JSON.stringify(after.at(-1))}`;
  });

  const openProjectSettings = async () => {
    await run(`key('Escape')`);
    await until(`return !picked().length && !$('.ed-workspace-props') && !!$('[data-testid=project-settings]')?.getClientRects().length`, 5000, '空选并显示项目设置入口');
    await run(`$('[data-testid=project-settings]').click()`);
    await until(`return !!$('[role=dialog][aria-label="项目设置"] [data-testid=project-properties]')?.getClientRects().length`, 5000, '项目设置弹窗');
  };
  const closeProjectSettings = async () => {
    await run(`$('[role=dialog][aria-label="项目设置"] button[aria-label="关闭"]').click()`);
    await until(`return !$('[role=dialog]') && !$('[data-testid=draft-fps]')`, 5000, '项目设置关闭');
  };
  await step('K2 草稿帧率 10 档：挑 23.976，真 core 存成 24000/1001', async () => {
    await openProjectSettings();
    const n = await until(`const s = $('[data-testid=project-properties] [data-testid=draft-fps]'); return s && s.options.length`, 5000, '项目设置里的帧率');
    ok(n === 10, `帧率不是 10 档：${n}`);
    await run(`setVal($('[data-testid=draft-fps]'), '24000/1001')`);
    const fps = await until(`const f = (await proj()).stage.fps; return f.num === 24000 && f`, 8000, '帧率进了草稿');
    ok(fps.den === 1001, `不是 24000/1001：${JSON.stringify(fps)}`);
    await closeProjectSettings();
    return `${n} 档，存成 ${fps.num}/${fps.den}`;
  });

  await step('K2 草稿设置的运动模糊：勾上（真 core 写默认 8 个时刻、快门 0.5）、快门填 270° 存成 0.75、关掉写 null', async () => {
    await openProjectSettings();
    const motion = `$('[data-testid=project-properties] [data-section="motion-blur"] [role=checkbox]')`;
    await until(`return !!${motion}?.getClientRects().length`, 5000, '项目设置里的运动模糊');
    await run(`${motion}.click()`);
    const mb = await until(`return (await proj()).stage.motion_blur`, 8000, '运动模糊开上');
    ok(mb.samples === 8 && mb.shutter === 0.5, `默认值不对：${JSON.stringify(mb)}`);
    await until(`return !!$('[data-testid=mb-shutter] input:not([type=range])')`, 3000, '快门的数字框');
    await run(`const i = $('[data-testid=mb-shutter] input:not([type=range])'); i.focus(); setVal(i, '270'); i.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })); i.blur()`);
    await until(`return (await proj()).stage.motion_blur?.shutter === 0.75`, 8000, '快门存成 0.75');
    await run(`${motion}.click()`);
    await until(`return (await proj()).stage.motion_blur == null`, 8000, '关掉');
    await closeProjectSettings();
    return '8 个时刻 / 0.5 → 快门 0.75 → 关';
  });

  await step('M3 准备：纯色底、一段字，单独草稿', async () => {
    ctx.id = await run(`
      const p = await inv('project_create', { name: '播放器验收' });
      const main = (await inv('project_open', { id: p.id })).project.tracks.find((t) => t.main);
      await inv('edit_apply', { id: p.id, ops: [
        { op: 'add_clip', track: main.id, clip: { id: 'm3base', start: 0, src_in: 0, src_out: 4000000, source: { type: 'solid', color: '#35567A' } } },
        { op: 'add_track', kind: 'text', id: 'm3track' },
        { op: 'add_clip', track: 'm3track', clip: { id: 'm3title', start: 0, src_in: 0, src_out: 4000000, source: { type: 'text', text: '测试换行宽度' } } },
        { op: 'set', clip: 'm3title', path: '/visual/transform/x', value: 180 }
      ] });
      location.hash = '#/edit/' + p.id + '?chat=0';
      return p.id`);
    await until(`return !!clipEl('m3title') && !!$('[data-testid=viewer-layout]')`, 20000, '新草稿剪辑页');
    await attach();
    await until(`try { const q = await inv('layers_at', { id: ID, t_us: 0 }); return q.some((x) => x.id === 'm3title'); } catch { return false; }`, 15000, '标题进入图层');
    return ctx.id;
  });

  await step('M3 标题拖近画面中线会吸住、画参考线，松手进草稿，拉字框改换行宽', async () => {
    await run(`pick('m3title')`);
    await until(`return picked().join() === 'm3title' && !!$('[data-testid=sel-frame]')`, 5000, '画面白框');
    await run(`
      const st = $('[data-testid=stage]'), [x, y] = mid($('[data-testid=sel-frame]')), [cx] = mid(st);
      ptr(st, 'pointerdown', x, y); ptr(st, 'pointermove', cx + 3, y);`);
    await until(`return !!$('[data-testid=snap-guide][data-axis=x]')`, 3000, '竖参考线');
    await run(`const st = $('[data-testid=stage]'), [x,y] = mid(st); ptr(st, 'pointerup', x + 3, y);`);
    await until(`const c = all(await proj()).find((x) => x.id === 'm3title'); return Math.abs(c.visual.transform.x) < 4 && !$('[data-testid=snap-guide]');`, 8000, '松手图层回中线');
    await run(`const h = $('[data-testid=sel-frame] [data-handle=e]'), [x, y] = mid(h), w = $('[data-testid=sel-frame]').getBoundingClientRect().width;
      ptr(h, 'pointerdown', x, y); ptr(h, 'pointermove', x - w / 4, y); ptr(h, 'pointerup', x - w / 4, y);`);
    const width = await until(`const c = all(await proj()).find((x) => x.id === 'm3title'); return c.visual.transform.scale_x === 1 && c.source.max_width;`, 8000, '字号不变、写进文字宽度');
    ok(width > 0 && width < 1, '换行宽度不对');
    return '标题居中，换行宽 ' + width;
  });

  await step('M3 版面左右切换、属性面板收放、图层隐藏再恢复，切回标准', async () => {
    const layouts = [];
    for (const kind of ['portraitLeft', 'portraitRight', 'standard']) {
      await setLayout(kind);
      const geom = await run(`const work = $('.ed-workspace');
        const rect = (sel) => { const r = $(sel).getBoundingClientRect(); return { x: r.x, y: r.y, w: r.width, h: r.height }; };
        return { viewport: [innerWidth, innerHeight], columns: getComputedStyle(work).gridTemplateColumns, areas: getComputedStyle(work).gridTemplateAreas,
          player: rect('[data-testid=player]'), timeline: rect('.ed-workspace-time'), media: rect('.ed-workspace-media') };`);
      const { player: v, timeline: tl } = geom;
      const apart = kind === 'standard' ? v.y + v.h <= tl.y + 1 : kind === 'portraitLeft' ? v.x + v.w <= tl.x + 1 : v.x >= tl.x + tl.w - 1;
      ok(v.w > 100 && v.h > 100 && tl.w > 100 && tl.h > 100 && apart, '播放器位置 ' + kind + ' ' + JSON.stringify(geom));
      layouts.push(kind + ' ' + Math.round(v.w) + '×' + Math.round(v.h));
    }
    await run(`$('[data-testid=viewer-props]').click()`);
    await until(`return $('[data-testid=viewer-props]').getAttribute('aria-pressed') === 'false' &&
      !$$('[data-testid=props]').some(el => el.getClientRects().length)`, 3000, '属性收起');
    await run(`$('[data-testid=viewer-props]').click()`);
    await until(`const r = $('.ed-workspace-media [data-testid=props][data-kind=text]')?.getBoundingClientRect();
      return $('[data-testid=viewer-props]').getAttribute('aria-pressed') === 'true' && r?.width > 0 && r.height > 0 &&
        r.right <= $('[data-testid=player]').getBoundingClientRect().left`, 3000, '左侧文字属性恢复');
    await run(`$('[data-testid=viewer-layers]').click()`);
    await until(`return !!$('[data-layer-id=m3title]')`, 3000, '标题在图层里');
    for (const hide of [true, false]) {
      await run(`$$('[data-layer-id=m3title] button')[1].click()`);
      await until(`return !!all(await proj()).find((x) => x.id === 'm3title').disabled === ${hide}`, 8000, '图层眼睛改到草稿');
    }
    await run(`$('[data-testid=viewer-layers]').click()`);
    return layouts.join('，') + '，属性面板和标题都恢复显示';
  });

  await step('M3 复合片段：进入内部编辑，改完从路径返回，再进不重复创建', async () => {
    await run(`await inv('edit_apply', { id: ID, ops: [{ op: 'make_compound', clips: ['m3base', 'm3title'], id: 'm3outer' }] })`);
    await until(`return !!clipEl('m3outer') && !clipEl('m3title')`, 8000, '普通复合片段出现');
    await menu('m3outer', '进入复合片段编辑');
    await until(`return !!clipEl('m3title') && !!$('[data-testid=compound-path] [data-return-to]')`, 8000, '进入复合片段');
    await run(`pick('m3title')`);
    await until(`return picked().join() === 'm3title'`, 3000, '内部标题选中');
    await run(`tbBtn('旋转').click()`);
    await until(`return all(await proj()).find((c) => c.id === 'm3title')?.visual.transform.rotation === 90`, 8000, '内部标题转 90 度');
    await run(`$('[data-testid=compound-path] [data-return-to]').click()`);
    await until(`const p = await proj(), c = all(p).find((x) => x.id === 'm3outer');
      return !!clipEl('m3outer') && !!c?.timeline && p.timelines.length === 2 && all(c.source).find((x) => x.id === 'm3title')?.visual.transform.rotation === 90`, 8000, '回到外面，修改已同步');
    await menu('m3outer', '打开引用的时间线');
    await until(`return !!clipEl('m3title') && !!$('[data-testid=compound-path] [data-return-to]') && (await proj()).timelines.length === 2`, 8000, '再次打开复用已有子时间线');
    await run(`$('[data-testid=compound-path] [data-return-to]').click()`);
    await until(`return !!clipEl('m3outer') && !$('[data-testid=compound-path]')`, 8000, '路径收起');
    return '普通复合转子时间线，编辑后回写，重进仍是两条时间线';
  });

  await step('M3 左置播放器：未选标题轻移 1 像素不改时间，正常拖动一秒只移动一秒', async () => {
    const saved = await run(`const prefs = { 'yx.viewerLayout': 'portraitLeft', 'yx.materialW': '432', 'yx.propsW': '366', 'yx.media': '1', 'yx.props': '1' };
      const old = Object.keys(prefs).map(key => [key, localStorage.getItem(key)]);
      for (const [key, value] of Object.entries(prefs)) localStorage.setItem(key, value);
      return old`);
    try {
      ctx.id = await run(`const p = await inv('project_create', { name: '标题拖动' });
        const main = (await inv('project_open', { id: p.id })).project.tracks.find(t => t.main);
        await inv('edit_apply', { id: p.id, ops: [
          { op: 'add_clip', track: main.id, clip: { id: 'base', start: 0, src_in: 0, src_out: 6e6, source: { type: 'solid', color: '#35567A' } } },
          { op: 'add_track', kind: 'text', id: 'titles' },
          { op: 'add_clip', track: 'titles', clip: { id: 'moving', start: 1e6, src_in: 0, src_out: 2e6, source: { type: 'text', text: '周末自驾' } } },
        ] });
        location.hash = '#/edit/' + p.id + '?chat=0';
        return p.id`);
      const timing = `const snap = await inv('project_snapshot', { id: ID }), c = all(snap.project).find(c => c.id === 'moving');
        const range = [c.start, c.start + c.src_out - c.src_in];`;
      const drag = async (seconds) => {
        await until(`return !!clipEl('base') && !!clipEl('moving')`, 10000, '底片和标题出现在时间线');
        await run(`pick('base')`);
        await until(`return picked().join() === 'base' && $('.ed-workspace').dataset.layout === 'portraitLeft' &&
          $('.ed-workspace-media')?.offsetWidth === 432 && $('.ed-workspace-props')?.offsetWidth === 366 && !!$('aside[data-live-source=rail]')`, 10000, '左置播放器、素材 432、属性 366、助手收起');
        const point = await run(`const el = clipEl('moving'), [x, y] = mid(el);
          ok(el.contains(document.elementFromPoint(x, y)), '时间线标题被遮住');
          ptr(el, 'pointerdown', x, y);
          return [x, y, ${seconds} ? zoom() : 1, $('[data-testid=lanes]').getBoundingClientRect().left]`);
        await sleep(100);
        const shift = await run(`const [x, y, dx, left] = ${JSON.stringify(point)}, lanes = $('[data-testid=lanes]');
          const shift = lanes.getBoundingClientRect().left - left;
          ptr(lanes, 'pointermove', x + dx, y);
          ptr(lanes, 'pointerup', x + dx, y);
          return shift`);
        await until(`return picked().join() === 'moving' && !!$('.ed-workspace-media [data-testid=text-panel-edit]')?.getClientRects().length`, 3000, '松手后打开文字编辑');
        ok(Math.abs(shift) <= 1, '按住标题时时间线横移了 ' + shift + ' 像素');
      };
      const before = await run(timing + 'return { range, revision: snap.revision }');
      await drag(false);
      const after = await run(timing + 'return { range, revision: snap.revision }');
      ok(after.revision === before.revision && after.range.join() === before.range.join(), '轻触误改标题时间：' + before.range + ' → ' + after.range);
      await drag(true);
      const moved = await until(timing + 'return snap.revision > ' + after.revision + ' && range', 5000, '拖动标题写入草稿');
      ok(moved.every((t, i) => near(t, before.range[i] + S, 25000)), '拖动一秒后起止时间错误：' + moved);
      return before.range + ' → ' + after.range + ' → ' + moved;
    } finally {
      await run(`for (const [key, value] of ${JSON.stringify(saved)}) value === null ? localStorage.removeItem(key) : localStorage.setItem(key, value)`);
    }
  });

  const TONE = join(home, '只有左声道.wav');
  await step('M8 准备：新开一个草稿（主轨样片；左声道正弦；静音声轨；一段字）', async () => {
    execFileSync(ffmpeg, ['-v', 'error', '-y', '-f', 'lavfi', '-i', 'aevalsrc=0.5*sin(2*PI*440*t)|0:s=48000:d=4', '-c:a', 'pcm_f32le', TONE]);
    ctx.id = await run(`
      const p = await inv('project_create', { name: 'M8 关卡' });
      const [m, w] = await inv('media_import', { id: p.id, paths: [${JSON.stringify(SAMPLE)}, ${JSON.stringify(TONE)}] });
      const main = (await inv('project_open', { id: p.id })).project.tracks.find((t) => t.main);
      await inv('edit_apply', { id: p.id, ops: [
        { op: 'insert_clip', track: main.id, at: 0, clip: { id: 'm8k', name: '样片', start: 0, src_in: 0, src_out: 3000000, source: { type: 'video', path: m.path, duration: m.duration } } },
        { op: 'add_track', kind: 'audio', id: 'm8A' },
        { op: 'add_clip', track: 'm8A', clip: { id: 'm8L', name: '左声道', start: 0, src_in: 0, src_out: 4000000, source: { type: 'audio', path: w.path, duration: w.duration } } },
        { op: 'add_track', kind: 'audio', id: 'm8B' },
        { op: 'add_clip', track: 'm8B', clip: { id: 'm8v', name: '样片声音', start: 0, src_in: 0, src_out: 4000000, source: { type: 'audio', path: m.path, duration: m.duration } } },
        { op: 'add_track', kind: 'text', id: 'm8T' },
        { op: 'add_clip', track: 'm8T', clip: { id: 'm8t', name: '标题', start: 0, src_in: 0, src_out: 2000000, source: { type: 'text', text: '租车先看这里' } } },
      ] });
      location.hash = '#/edit/' + p.id + '?chat=0';
      return p.id`, 60);
    await until(`return !!clipEl('m8k') && !!clipEl('m8L') && !!clipEl('m8v') && !!clipEl('m8t')`, 30000, '剪辑页画出来');
    await sleep(500);
    await attach();
    return ctx.id;
  });

  await step('M8 音量表左右（H3）：只有左声道有声，preview:state 报的 levels 左有右无（左右接反、混成一样都挂）', async () => {
    await run(`await inv('preview_volume', { volume: 0, muted: true }); key('Escape'); seek(0)`);
    await sleep(300);
    const from = await run(`return ev('preview:state').length`);
    await run(`$('[data-testid=play]').click()`);
    const lv = await until(`const s = ev('preview:state').slice(${from}).filter((x) => x.playing && x.levels); return s.length >= 5 && s.map((x) => x.levels)`, 10000, '放的时候带 levels');
    await until(`const [l, r] = $$('[data-testid=meters] .ed-meter').map((el) => Number(el.dataset.peakDb)); return l >= -10 && l <= -4 && r <= -59`, 3000, '左音量表亮，右音量表在底部');
    await run(`$('[data-testid=play]').click()`);
    await until(`return ev('preview:state').slice(-1)[0]?.playing === false`, 5000, '停下');
    const L = Math.max(...lv.map((l) => l.peak[0])), R = Math.max(...lv.map((l) => l.peak[1]));
    ok(Math.abs(L - 0.5) < 0.03, `左声道的峰值不在 −6 dB 上下：${L}`);
    ok(R < L / 100, `右声道该没声音（左右接反、混在一起了？）：左 ${L}、右 ${R}`);
    return `左 ${(20 * Math.log10(L)).toFixed(1)} dB、右 ${R > 0 ? (20 * Math.log10(R)).toFixed(1) + ' dB' : '没有'}（${lv.length} 次 levels）`;
  });

  await step('M8 分割后的音量线（H6）：样片声轨从 2 秒切开、两半都选上，在后一半上下拖线、⌘ 点线：改的都是后一半（点落在它自己那截素材里），前一半不动', async () => {
    await run(`key('Escape')`);
    await run(`await inv('edit_apply', { id: ID, ops: [{ op: 'split', clip: 'm8v', at: 2000000 }] })`);
    const [a, b] = await until(`const c = all(await proj()).filter((c) => c.track === 'm8B').sort((x, y) => x.start - y.start); return c.length === 2 && c`, 8000, '切成两段');
    const half = (id) => run(`const c = all(await proj()).find((x) => x.id === ${JSON.stringify(id)}); return JSON.stringify([c.audio ?? null, c.keyframes ?? null])`);
    const a0 = await half(a.id), b0 = await half(b.id);
    await until(`return !!clipEl(${JSON.stringify(b.id)})`, 5000, '后一半画出来');
    await run(`pick(${JSON.stringify(a.id)})`);
    await run(`pick(${JSON.stringify(b.id)}, { shiftKey: true })`);
    await until(`return picked().sort().join() === ${JSON.stringify([a.id, b.id].sort().join())}`, 3000, '两半都选上（选中的第一段是前一半）');
    await until(`return !!$('.ed-row [data-clip-id="${b.id}"] svg.ed-vol[data-live]')`, 3000, '后一半的音量线能改');
    await run(`const sv = $('.ed-row [data-clip-id="${b.id}"] svg.ed-vol'), r = sv.getBoundingClientRect(), y = Number(/^M[\\d.]+ ([\\d.]+)/.exec(sv.querySelector('.ed-vol-line').getAttribute('d'))[1]);
      window.__m8 = [r.left + r.width * 0.25, r.top + y, (r.height - y) / 2]; ptr(sv.querySelector('[data-volume-line]'), 'pointerdown', window.__m8[0], window.__m8[1])`);
    await run(`const [x, y, dy] = window.__m8; ptr(window, 'pointermove', x, y + dy / 2); ptr(window, 'pointermove', x, y + dy)`);
    await sleep(100);
    await run(`const [x, y, dy] = window.__m8; ptr(window, 'pointerup', x, y + dy, { buttons: 0 })`);
    const b1 = await until(`const s = await (async () => { const c = all(await proj()).find((x) => x.id === ${JSON.stringify(b.id)}); return JSON.stringify([c.audio ?? null, c.keyframes ?? null]); })(); return s !== ${JSON.stringify(b0)} && s`, 8000, '后一半的音量改了');
    const volume = JSON.parse(b1)[0].volume;
    ok(volume > 0 && volume < 1, '下拖后音量应该变小但仍可加点，实测 ' + volume);
    ok(await half(a.id) === a0, `拖的是后一半，前一半却变了：${await half(a.id)}`);
    await until(`return !!$('.ed-row [data-clip-id="${b.id}"] svg.ed-vol[data-live] [data-volume-line]')`, 3000, '线还能点');
    const want = await run(`const sv = $('.ed-row [data-clip-id="${b.id}"] svg.ed-vol'), r = sv.getBoundingClientRect(), c = all(await proj()).find((x) => x.id === ${JSON.stringify(b.id)});
      const y = Number(/^M[\\d.]+ ([\\d.]+)/.exec(sv.querySelector('.ed-vol-line').getAttribute('d'))[1]), x = r.left + r.width * 0.75;
      ptr(sv.querySelector('[data-volume-line]'), 'pointerdown', x, r.top + y, { metaKey: true }); ptr(sv.querySelector('[data-volume-line]'), 'pointerup', x, r.top + y, { metaKey: true, buttons: 0 });
      return c.src_in + Math.round((c.src_out - c.src_in) * 0.75)`);
    const keys = await until(`const k = all(await proj()).find((x) => x.id === ${JSON.stringify(b.id)}).keyframes?.volume ?? []; return k.length > ${JSON.parse(b1)[1]?.volume?.length ?? 0} && k`, 8000, '后一半加了一个点');
    const c = (await clips()).find((x) => x.id === b.id);
    const got = keys.map((k) => k.at).sort((x, y) => Math.abs(x - want) - Math.abs(y - want))[0];
    ok(got >= c.src_in && got <= c.src_out && near(got, want, 60000), `点没落在后一半自己那截素材里（该在素材 ${want / S}s，在 ${got / S}s；这段是 ${c.src_in / S}–${c.src_out / S}s）`);
    ok(await half(a.id) === a0, `点的是后一半，前一半却变了：${await half(a.id)}`);
    return `后一半 ${b.id}（素材 ${c.src_in / S}–${c.src_out / S}s）：拖线改了、⌘ 点在素材 ${(got / S).toFixed(3)}s；前一半 ${a.id} 没动`;
  });

  await step('M8 操作记录的名字按表对（H5）：一批批界面真发的操作 + 一个 engine 功能 → 真外壳记下、真界面显示的名字，中英都对', async () => {
    await run(`key('Escape')`);
    const rows = [
      ['工具条分割', [{ op: 'split', clip: 'm8k', at: 1500000 }], '分割', 'Split'],
      ['拖片段挪位置', [{ op: 'move', clip: 'm8t', start: 500000 }], '挪位置', 'Move'],
      ['拖边裁一头', [{ op: 'trim', clip: 'm8t', edge: 'end', to: 2000000 }], '裁一头', 'Trim'],
      ['拉不透明度', [{ op: 'set', clip: 'm8t', path: '/visual/opacity', value: 0.5 }], '改属性', 'Edit properties'],
      ['两段一起改不透明度', [{ op: 'set', clip: 'm8k', path: '/visual/opacity', value: 0.8 }, { op: 'set', clip: 'm8t', path: '/visual/opacity', value: 0.8 }], '改属性 ×2', 'Edit properties ×2'],
      ['工具条旋转', [{ op: 'rotate', clip: 'm8t', degrees: 90 }], '旋转', 'Rotate'],
      ['按 M 打标记', [{ op: 'add_marker', at: 1000000 }], '打标记', 'Add marker'],
      ['重选片段', [{ op: 'slip', clip: 'm8v', by: 500000 }], '重选片段', 'Reselect part'],
      ['⌘ 点音量线加一个点', [{ op: 'set_keyframe', clip: 'm8L', prop: 'volume', at: 1000000, value: 1 }], /^加/, /^Add/],
      ['拖一个音量点（先删再加，一步）', [{ op: 'remove_keyframe', clip: 'm8L', prop: 'volume', at: 1000000 }, { op: 'set_keyframe', clip: 'm8L', prop: 'volume', at: 1500000, value: 0.5 }], /^(?!去|删).*音量/, /^(?!Remove|Delete).*volume/i],
      ['只改音量点的高低', [{ op: 'set_keyframe', clip: 'm8L', prop: 'volume', at: 1500000, value: 0.3 }], /^(?!加).*音量/, /^(?!Add).*volume/i],
      ['没有点时上下拖线（整段音量）', [{ op: 'set', clip: 'm8v', path: '/audio/volume', value: 0.5 }], '改音量', 'Change volume'],
      ['双击轨道名改名', [{ op: 'set_track', track: 'm8T', path: '/name', value: '标题字' }], '改轨道', 'Edit track'],
      ['复制一份', [{ op: 'duplicate', clips: ['m8k'] }], '复制一份', 'Duplicate'],
      ['删片段', [{ op: 'delete', clips: ['m8t'], ripple: false }], '删片段', 'Delete clip'],
    ];
    const n0 = (await run(`return (await inv('edit_steps', { id: ID })).steps.length`));
    for (const [what, ops] of rows) {
      try { await run(`await inv('edit_apply', { id: ID, ops: ${JSON.stringify(ops)} })`); } catch (e) { throw new Error(`「${what}」那批 core 不收：${e.message}`); }
    }
    await run(`await inv('feature_run', { id: ID, name: 'yunxin.duck', input: { clips: ['m8v'] } })`, 60);
    rows.push(['engine 功能：配乐自动变小', null, '配乐自动变小', 'Auto-duck music']);
    const n = (await run(`return (await inv('edit_steps', { id: ID })).steps.length`)) - n0;
    ok(n === rows.length, `做了 ${rows.length} 批，操作记录多了 ${n} 步`);
    const read = async () => {
      await run(`$('[data-testid=steps-open]').click()`);
      const got = await until(`const r = $$('[data-testid=steps] li button span'); return r.length > ${rows.length} && r.slice(0, ${rows.length}).map((s) => s.textContent).reverse()`, 5000, '操作记录列出来');
      await run(`$('[data-testid=steps-open]').click()`);
      return got;
    };
    const zh = await read();
    await run(`await inv('settings_set', { patch: { ui: { lang: 'en' } } })`);
    await until(`return document.documentElement.lang === 'en-US'`, 8000, '界面换成英文');
    const en = await read();
    await run(`await inv('settings_set', { patch: { ui: { lang: 'zh' } } })`);
    await until(`return document.documentElement.lang === 'zh-CN'`, 8000, '换回中文');
    const fits = (got, want) => (typeof want === 'string' ? got === want : want.test(got));
    const wrong = rows.flatMap(([what, , wz, we], i) => (fits(zh[i], wz) && fits(en[i], we) && en[i] !== zh[i] ? [] : [`${what}：「${zh[i]}」/「${en[i]}」`]));
    ok(!wrong.length, `名字不对 ${wrong.length} 处：${wrong.join('；')}`);
    return `${rows.length} 批都对：${zh.join(' / ')}`;
  });

  const m1 = async (id) => (await clips()).find((c) => c.id === id);
  const mainY = `(() => { const r = $('.ed-row[data-main]').getBoundingClientRect(); return r.top + r.height / 2; })()`;
  const lastStep = async () => (await run(`return await inv('edit_steps', { id: ID })`)).steps.at(-1);
  await step('M1 准备：新开一个草稿（主轨两段、画中画一段、字一段、音频一段，两个关键帧）', async () => {
    ctx.id = await run(`
      const p = await inv('project_create', { name: 'M1 验收' });
      const [m] = await inv('media_import', { id: p.id, paths: [${JSON.stringify(SAMPLE)}] });
      const main = (await inv('project_open', { id: p.id })).project.tracks.find((t) => t.main);
      const v = (id, start, from, to) => ({ id, name: '样片', start, src_in: from, src_out: to, source: { type: 'video', path: m.path, duration: m.duration } });
      await inv('edit_apply', { id: p.id, ops: [
        { op: 'insert_clip', track: main.id, at: 0, clip: v('m1', 0, 0, 3000000) },
        { op: 'insert_clip', track: main.id, at: 3000000, clip: v('m2', 3000000, 3000000, 5000000) },
        { op: 'set_keyframe', clip: 'm1', prop: 'x', at: 1000000, value: 80 },
        { op: 'add_track', kind: 'video', id: 'mV' },
        { op: 'add_clip', track: 'mV', clip: v('mp', 1000000, 1000000, 3000000) },
        { op: 'add_clip', track: 'mV', clip: v('mq', 5000000, 0, 1000000) },
        { op: 'set_keyframe', clip: 'mp', prop: 'x', at: 1500000, value: 120 },
        { op: 'add_track', kind: 'text', id: 'mT' },
        { op: 'add_clip', track: 'mT', clip: { id: 'mx', name: '标题', start: 0, src_in: 0, src_out: 2000000, source: { type: 'text', text: '租车先看这里' } } },
        { op: 'add_track', kind: 'audio', id: 'mA' },
        // 留出 9 秒处的粘贴和字幕落点，剪掉 mq 后播放头仍能走到那里。
        { op: 'add_clip', track: 'mA', clip: { id: 'mTail', name: '尾音', start: 11000000, src_in: 0, src_out: 1000000, source: { type: 'audio', path: m.path, duration: m.duration } } },
        { op: 'add_clip', track: 'mA', clip: { id: 'ma', name: '样片声音', start: 0, src_in: 0, src_out: 3000000, source: { type: 'audio', path: m.path, duration: m.duration } } },
      ] });
      location.hash = '#/edit/' + p.id + '?chat=0';
      return p.id`, 60);
    await until(`return !!clipEl('m1') && !!clipEl('mp') && !!clipEl('ma') && !!clipEl('mx')`, 30000, '剪辑页画出来');
    await sleep(500);
    ctx.media = await run(`return (await inv('media_import', { id: ID, paths: [${JSON.stringify(SAMPLE2)}] }))[0]`);
    ok(ctx.media?.path, '第二个样片没导进来');
    return ctx.id;
  });

  await step('M1 ⌥↓ 覆盖相邻轨，拖动中按 ⌥ 改为插入，分别一步撤销', async () => {
    const before = await tracksNow();
    await run(`pick('mp'); key('ArrowDown', { altKey: true })`);
    await until(`const cs = all(await proj()); return cs.some((c) => c.id === 'mp' && c.main && c.start === 1000000) && cs.find((c) => c.id === 'm1')?.src_out === 1000000 && cs.find((c) => c.id === 'm2')?.start === 3000000`, 8000, '覆盖主轨第 1 到 3 秒');
    await undoTo(before, '跨轨覆盖');
    await run(`const el = clipEl('mq'), [x, y] = mid(el); window.__m1 = [x, y]; ptr(el, 'pointerdown', x, y)`);
    await run(`const [x, y] = window.__m1, sc = $('[data-testid=lanes]'); ptr(sc, 'pointermove', x - 6, y); ptr(sc, 'pointermove', x - 3 * zoom(), y, { altKey: true })`);
    await until(`return $('[data-testid=readout]')?.textContent.includes('插入')`, 3000, '插入读数');
    await run(`const [x, y] = window.__m1; ptr($('[data-testid=lanes]'), 'pointerup', x - 3 * zoom(), y, { altKey: true })`);
    await until(`const cs = all(await proj()).filter((c) => c.track === 'mV'); return cs.length === 3 && cs.some((c) => c.id === 'mq' && Math.abs(c.start - 2000000) < 50000)`, 8000, '原段两侧都保留');
    await undoTo(before, '临时插入');
    return '覆盖与插入都保留区间外片段';
  });

  await step('M1 素材栏拖到画中画轨的空处：就放在那条轨、落点（不再一律插主轨）；⌘Z 撤回', async () => {
    const mains = (await clips()).filter((c) => c.main).length;
    await run(`dropItem({ from: 'media', item: ${JSON.stringify(ctx.media)} }, xAt(7000000), rowY('mV'))`);
    const c = await until(`return all(await proj()).find((c) => c.track === 'mV' && !['mp', 'mq'].includes(c.id))`, 8000, '画中画轨上多了一段');
    ok(near(c.start, 7 * S, 40000), `没放在落点：${c.start}`);
    ok((await clips()).filter((c) => c.main).length === mains, '主轨也变了');
    await run(`key('KeyZ', { metaKey: true })`);
    await until(`return all(await proj()).filter((c) => c.track === 'mV').length === 2`, 8000, '⌘Z 撤回');
    return `画中画轨 ${(c.start / S).toFixed(3)} 秒`;
  });

  await step('M1 拖到主轨一段的中间：先问一句，点「换」才换素材（位置、长度不变）；⌘Z', async () => {
    const was = await m1('m2');
    await run(`dropItem({ from: 'media', item: ${JSON.stringify(ctx.media)} }, xAt(4000000), ${mainY})`);
    await until(`return !!$('[data-testid=replace-panel]')`, 3000, '问换不换');
    ok((await m1('m2')).source.path === was.source.path, '没点就换了');
    await run(`$('[data-testid=replace-go]').click()`);
    const now = await until(`const c = all(await proj()).find((c) => c.id === 'm2'); return c.source.path === ${JSON.stringify(ctx.media.path)} && c`, 8000, '换了素材');
    ok(now.start === was.start && now.len === was.len, `位置长度变了：${JSON.stringify([was.start, was.len, now.start, now.len])}`);
    await run(`key('KeyZ', { metaKey: true })`);
    await until(`return all(await proj()).find((c) => c.id === 'm2').source.path === ${JSON.stringify(was.source.path)}`, 8000, '⌘Z 换回来');
    return '换了又撤回';
  });

  await step('M1 滤镜拖到画中画那段上、转场拖到主轨接缝上（都不看播放头）', async () => {
    const [f, tr] = await run(`return [(await inv('library_list', { tab: 'filter' }))[0], (await inv('library_list', { tab: 'transition' }))[0]]`);
    ok(f && tr, '素材库里没有滤镜或转场');
    await run(`seek(9000000)`);
    await sleep(200);
    await run(`dropItem({ from: 'library', item: ${JSON.stringify(f)} }, xAt(2000000), rowY('mV'))`);
    await until(`return all(await proj()).find((c) => c.id === 'mp').visual.filter?.name === ${JSON.stringify(f.ref)}`, 8000, '画中画那段加上滤镜');
    ok(!(await m1('m1')).visual.filter, '滤镜加到主轨上去了');
    await run(`dropItem({ from: 'library', item: ${JSON.stringify(tr)} }, xAt(3000000) + 4, ${mainY})`);
    const t = await until(`return all(await proj()).find((c) => c.id === 'm2').transition`, 8000, '接缝上加了转场');
    ok(t.kind === tr.ref, `转场不对：${JSON.stringify(t)}`);
    return `滤镜 ${f.name} → 画中画；转场 ${tr.name} ${(t.duration / S).toFixed(2)} 秒`;
  });

  await step('M1 访达拖进来的视频（真 tauri://drag-drop）：导进素材栏，再放在时间线的落点（画中画轨 8 秒）', async () => {
    await run(`const k = devicePixelRatio || 1, x = xAt(8000000), y = rowY('mV'); await window.__TAURI__.event.emit('tauri://drag-drop', { paths: [${JSON.stringify(SAMPLE3)}], position: { x: x * k, y: y * k } })`);
    const c = await until(`return all(await proj()).find((c) => c.source.path?.endsWith('样片3.mp4'))`, 20000, '拖进来的放上时间线');
    ok(c.track === 'mV' && near(c.start, 8 * S, 40000), `没放在落点：${c.track} ${c.start}`);
    await run(`key('KeyZ', { metaKey: true })`);
    await until(`return !all(await proj()).some((c) => c.source.path?.endsWith('样片3.mp4'))`, 8000, '⌘Z 撤回');
    return `${c.track} ${(c.start / S).toFixed(3)} 秒`;
  });

  await step('M1 单段静音：右键「静音」写进 core（音量留着）、片段上画出来、操作记录叫「静音」；再右键取消', async () => {
    await menu('ma', '静音');
    await until(`const c = all(await proj()).find((c) => c.id === 'ma'); return c.audio.muted === true && c.audio.volume === 1 && $('.ed-row [data-clip-id="ma"]').hasAttribute('data-muted') && !!$('.ed-row [data-clip-id="ma"] [data-testid=clip-muted]')`, 8000, '静音了、画出来');
    const st = await lastStep();
    ok(st.op === 'mute_clip', `操作记录：${JSON.stringify(st)}`);
    await menu('ma', '取消静音');
    await until(`return !all(await proj()).find((c) => c.id === 'ma').audio.muted && !$('.ed-row [data-clip-id="ma"]').hasAttribute('data-muted')`, 8000, '取消静音');
    return '静音 → 取消';
  });

  await step('M1 音量线：没音量点时上下拖整条线改整段音量（一步，「改音量」）、拖着有 dB 读数；淡入把手往里拖 1 秒', async () => {
    await run(`pick('ma')`);
    await until(`return !!$('.ed-row [data-clip-id="ma"] svg.ed-vol[data-live]')`, 5000, '能改的音量线');
    await run(`const sv = $('.ed-row [data-clip-id="ma"] svg.ed-vol'), b = sv.getBoundingClientRect(), y = b.top + b.height * (1 - Math.cbrt(1 / 10)); window.__m1 = [b.left + 50, y]; ptr(sv.querySelector('[data-volume-line]'), 'pointerdown', b.left + 50, y)`);
    await run(`const [x, y] = window.__m1; ptr(window, 'pointermove', x, y - 8); ptr(window, 'pointermove', x, y - 16)`);
    const tip = await until(`return $('.ed-row [data-clip-id="ma"] [data-testid=vol-tip]')?.textContent`, 3000, '拖着的读数');
    await run(`const [x, y] = window.__m1; ptr(window, 'pointerup', x, y - 16, { buttons: 0 })`);
    const c = await until(`const c = all(await proj()).find((c) => c.id === 'ma'); return c.audio.volume > 1.05 && c`, 8000, '整段音量变大');
    ok(!c.keyframes?.volume?.length, '拖线加了点');
    ok((await lastStep()).op === 'set_volume', '操作记录不是「改音量」');
    await until(`return !!$('.ed-row [data-clip-id="ma"] [data-fade=in]')`, 3000, '淡入把手');
    await run(`const h = $('.ed-row [data-clip-id="ma"] [data-fade=in]'), r = h.getBoundingClientRect(), b = h.closest('svg').getBoundingClientRect(); window.__m1 = [r.left + r.width / 2, r.top + r.height / 2, b.left]; ptr(h, 'pointerdown', window.__m1[0], window.__m1[1])`);
    await run(`const [x, y, l] = window.__m1; ptr(window, 'pointermove', x + 10, y); ptr(window, 'pointermove', l + zoom(), y)`);
    const ft = await until(`return $('.ed-row [data-clip-id="ma"] [data-testid=fade-tip]')?.textContent`, 3000, '淡入读数');
    await run(`const [x, y, l] = window.__m1; ptr(window, 'pointerup', l + zoom(), y, { buttons: 0 })`);
    const fi = await until(`const c = all(await proj()).find((c) => c.id === 'ma'); return c.audio.fade_in > 0 && c.audio.fade_in`, 8000, '写了淡入');
    ok(near(fi, S, 70000), `淡入 ${fi}`);
    return `音量 ${(20 * Math.log10(c.audio.volume)).toFixed(1)} dB（读数 ${tip}）；淡入 ${(fi / S).toFixed(2)} 秒（${ft}）`;
  });

  await step('M1 音频属性直接贴到视频上，时间区域选中整段、可清除', async () => {
    const source = await m1('ma');
    await run(`pick('ma'); key('KeyC', { metaKey: true, altKey: true })`);
    await run(`pick('m1'); key('KeyV', { metaKey: true, altKey: true })`);
    const groups = await until(`return !!$('[data-testid=look-panel]') && $$('[data-look]').map((e) => e.dataset.look).sort()`, 4000, '音频可复制属性');
    ok(groups.join() === 'fade,volume', '声音只能贴音量和淡入淡出，实际 ' + groups.join());
    await run(`$('[data-testid=look-go]').click()`);
    await until(`const c = all(await proj()).find((x) => x.id === 'm1'); return c.audio.volume === ${source.audio.volume} && c.audio.fade_in === ${source.audio.fade_in}`, 8000, '贴上音量、淡入');
    await run(`key('KeyZ', { metaKey: true })`);
    await until(`const c = all(await proj()).find((x) => x.id === 'm1'); return c.audio.volume === 1 && !c.audio.fade_in`, 8000, '撤销还原');
    await run(`pick('m1'); key('KeyX', { shiftKey: true })`);
    await until(`const r = $('[data-testid=range]'); return r && Math.abs(parseFloat(r.style.width) - 3 * zoom()) < 1`, 4000, '片段时间区域');
    await run(`$('.ed-range-tools button:last-child').click()`);
    await until(`return !$('[data-testid=range]')`, 3000, '清除区域');
    return '音量、淡入和时间区域都对';
  });

  await step('M1 ⌘X 剪切（⌘V 贴回来）、⇧⌘B 在播放头把所有轨一起切开', async () => {
    await run(`pick('mq')`);
    await until(`return picked().join() === 'mq'`, 3000, '选中 mq');
    await run(`key('KeyX', { metaKey: true })`);
    await until(`return !all(await proj()).some((c) => c.id === 'mq')`, 8000, '⌘X 剪掉');
    await run(`seek(9000000)`);
    await sleep(300);
    await run(`key('KeyV', { metaKey: true })`);
    const back = await until(`const c = all(await proj()).find((c) => c.track === 'mV' && c.start > 8500000); return c && c.id`, 8000, '⌘V 贴回来');
    await run(`key('Escape'); seek(1500000)`);
    await until(`const t = playhead(); return t > 1400000 && t < 1600000`, 3000, '播放头到 1.5 秒');
    const t = await run(`return playhead()`);
    const crossing = (await clips()).filter((c) => c.start < t && c.start + c.len > t).length;
    await run(`key('KeyB', { metaKey: true, shiftKey: true })`);
    await until(`return all(await proj()).filter((c) => c.start === ${t}).length >= ${crossing}`, 8000, '每条轨在播放头切开');
    const n = (await clips()).filter((c) => c.start === t).length;
    await run(`key('KeyZ', { metaKey: true })`);
    await until(`return all(await proj()).filter((c) => c.start === ${t}).length === 0 && !$$('.ed-row [data-clip-id]').some((el) => Math.abs(parseFloat(el.style.left) - ${(t / 1e6)} * zoom()) < 1)`, 8000, '⌘Z 撤回切开');
    return `剪切 → 贴成 ${back}；⇧⌘B 切开 ${n} 段`;
  });

  await step('M1 空隙：点在空隙里选中、⌫ 合拢；空白处右键「在这里加一条字幕」、字幕右键「在播放头拆成两条」', async () => {
    const pasted = (await clips()).find((c) => c.track === 'mV' && c.start > 8.5 * S);
    await run(`const x = xAt(6000000), y = rowY('mV'), s = $('[data-testid=lanes]'); ptr(s, 'pointerdown', x, y); ptr(s, 'pointerup', x, y)`);
    await until(`return !!$('[data-testid=gap]')`, 3000, '空隙选中');
    await run(`key('Backspace', { key: 'Backspace' })`);
    const moved = await until(`const c = all(await proj()).find((c) => c.id === ${JSON.stringify(pasted.id)}); return c.start < ${pasted.start} && c.start`, 8000, '合拢了');
    ok(moved === 3 * S, `合拢后应该接在 3 秒：${moved}`);
    await run(`const x = xAt(9000000), y = rowY('mT'), el = document.elementFromPoint(x, y); el.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: x, clientY: y, button: 2 }))`);
    const items = await until(`return $$('[data-testid=space-menu] [role=menuitem]').map((b) => b.textContent)`, 3000, '空白处的右键菜单');
    await run(`$$('[data-testid=space-menu] [role=menuitem]').find((b) => b.textContent.startsWith('在这里加一条字幕')).click()`);
    const cue = await until(`return all(await proj()).find((c) => c.kind === 'caption')`, 8000, '加了一条字幕');
    ok(near(cue.start, 9 * S, 40000) && cue.source.text === '新字幕', `字幕不对：${JSON.stringify([cue.start, cue.source.text])}`);
    await run(`await inv('edit_apply', { id: ID, ops: [{ op: 'edit_cue', clip: ${JSON.stringify(cue.id)}, text: '新字幕', second: 'new caption' }] })`);
    await run(`seek(${cue.start + 1000000})`);
    await sleep(300);
    await menu(cue.id, '在播放头拆成两条');
    const two = await until(`const c = all(await proj()).filter((c) => c.kind === 'caption').sort((a, b) => a.start - b.start); return c.length === 2 && c.map((x) => x.source.text)`, 8000, '拆成两条');
    ok(two.join('') === '新字幕', `拆开的字对不上：${two}`);
    const translated = await run(`return all(await proj()).filter((c) => c.kind === 'caption').sort((a, b) => a.start - b.start).map((c) => c.source.second).join('')`);
    ok(translated === 'new caption', '两条字幕拼回去译文不一致');
    return `空隙合拢到 3 秒；菜单 ${items.join('、')}；字幕拆成「${two.join('」「')}」`;
  });

  await step('M1 关键帧点：点一下跳过去，拖着挪时间（core 里那个点跟着挪，「挪关键帧」）；转场记号拖长、⌫ 删掉', async () => {
    await run(`pick('mp')`);
    await until(`return !!$('.ed-row [data-clip-id="mp"] [data-kf]')`, 3000, '关键帧点');
    await run(`const d = $('.ed-row [data-clip-id="mp"] [data-kf]'), r = d.getBoundingClientRect(), x = r.left + r.width / 2, y = r.top + r.height / 2; ptr(d, 'pointerdown', x, y); ptr(d, 'pointerup', x, y)`);
    await until(`const t = playhead(); return t > 1450000 && t < 1550000`, 3000, '跳到关键帧');
    await run(`const d = $('.ed-row [data-clip-id="mp"] [data-kf]'), r = d.getBoundingClientRect(); window.__m1 = [r.left + r.width / 2, r.top + r.height / 2]; ptr(d, 'pointerdown', window.__m1[0], window.__m1[1])`);
    await run(`const [x, y] = window.__m1; ptr($('[data-testid=lanes]'), 'pointermove', x + 6, y); ptr($('[data-testid=lanes]'), 'pointermove', x + zoom() / 2, y)`);
    await run(`const [x, y] = window.__m1; ptr($('[data-testid=lanes]'), 'pointerup', x + zoom() / 2, y, { buttons: 0 })`);
    const kf = await until(`const k = all(await proj()).find((c) => c.id === 'mp').keyframes.x; return k.length === 1 && k[0].at !== 1500000 && k[0]`, 8000, '关键帧挪了');
    ok(near(kf.at, 2 * S, 40000) && kf.value === 120, `挪得不对：${JSON.stringify(kf)}`);
    ok((await lastStep()).op === 'move_keyframe', '操作记录不是「挪关键帧」');
    const t0 = (await m1('m2')).transition.duration;
    await run(`const d = $('.ed-row [data-clip-id="m2"] [data-trans]'), r = d.getBoundingClientRect(); window.__m1 = [r.left + r.width / 2, r.top + r.height / 2]; ptr(d, 'pointerdown', window.__m1[0], window.__m1[1])`);
    await run(`const [x, y] = window.__m1, s = $('[data-testid=lanes]'); ptr(s, 'pointermove', x + 5, y); ptr(s, 'pointermove', x + zoom() / 4, y)`);
    const ro = await until(`return $('[data-testid=readout]')?.textContent`, 3000, '转场读数');
    await run(`const [x, y] = window.__m1; ptr($('[data-testid=lanes]'), 'pointerup', x + zoom() / 4, y, { buttons: 0 })`);
    const t1 = await until(`const t = all(await proj()).find((c) => c.id === 'm2').transition; return t && t.duration !== ${t0} && t.duration`, 8000, '转场变长');
    ok(t1 > t0, `转场没变长：${t0} → ${t1}`);
    await run(`const d = $('.ed-row [data-clip-id="m2"] [data-trans]'); d.focus(); d.dispatchEvent(new KeyboardEvent('keydown', { key: 'Backspace', code: 'Backspace', bubbles: true, cancelable: true }))`);
    await until(`const c = all(await proj()).find((c) => c.id === 'm2'); return c && !c.transition`, 8000, '⌫ 删掉转场、片段还在');
    return `关键帧 1.5 → ${(kf.at / S).toFixed(2)} 秒；转场 ${(t0 / S).toFixed(2)} → ${(t1 / S).toFixed(2)} 秒（${ro}）→ 删掉`;
  });

  await step('M1 ⌥ 拖复制（原来的不动、读数写「副本」）；拖到右边上自动滚', async () => {
    const was = await m1('mp');
    await run(`const el = clipEl('mp'), [x, y] = mid(el); window.__m1 = [x, y]; ptr(el, 'pointerdown', x, y, { altKey: true })`);
    await run(`const [x, y] = window.__m1, s = $('[data-testid=lanes]'); ptr(s, 'pointermove', x + 6, y, { altKey: true }); ptr(s, 'pointermove', x + 4 * zoom(), y, { altKey: true })`);
    const ro = await until(`return $('[data-testid=readout]')?.textContent`, 3000, '拖着的读数');
    await run(`const [x, y] = window.__m1; ptr($('[data-testid=lanes]'), 'pointerup', x + 4 * zoom(), y, { altKey: true, buttons: 0 })`);
    const copy = await until(`const c = all(await proj()).filter((c) => c.source.path === ${JSON.stringify(was.source.path)} && c.id !== 'mp' && Math.abs(c.start - ${was.start + 4 * S}) < 80000); return c[0]`, 8000, '松手处多了一份');
    const now = await m1('mp');
    ok(now.start === was.start && now.track === was.track, '原来那段动了');
    ok(/副本/.test(ro), `读数没写副本：${ro}`);
    await run(`key('KeyZ', { metaKey: true })`);
    await until(`return !all(await proj()).some((c) => c.id === ${JSON.stringify(copy.id)})`, 8000, '⌘Z 撤回副本');
    const sc0 = await run(`return $('[data-testid=lanes]').scrollLeft`);
    await run(`const el = clipEl('mp'), [x, y] = mid(el); window.__m1 = [x, y]; ptr(el, 'pointerdown', x, y)`);
    await run(`const [x, y] = window.__m1, s = $('[data-testid=lanes]'), b = s.getBoundingClientRect(); ptr(s, 'pointermove', x + 6, y); ptr(s, 'pointermove', b.right - 6, y)`);
    await sleep(2500);
    const sc1 = await run(`return $('[data-testid=lanes]').scrollLeft`);
    await run(`ptr($('[data-testid=lanes]'), 'pointercancel', 0, 0)`);
    ok(sc1 > sc0, `停在右边没自己滚：${sc0} → ${sc1}`);
    await run(`$('[data-testid=lanes]').scrollLeft = 0`);
    return `副本到 ${(copy.start / S).toFixed(2)} 秒（读数 ${ro}）；自动滚 ${sc0} → ${sc1}`;
  });

  await step('M1 轨道头：按住拖到别的轨道头上换顺序（core move_track）、右键「删掉这条轨」，⌘Z', async () => {
    const order = async () => (await p()).tracks.map((t) => t.id);
    const before = await order();
    await run(`const h = $('[data-track-head="mV"] .ed-head-name'), r = h.getBoundingClientRect(); ptr(h, 'pointerdown', r.left + 4, r.top + 4)`);
    await run(`const to = $('[data-track-head="mT"]').getBoundingClientRect(), x = to.left + 20, y = to.top + to.height / 2; ptr(window, 'pointermove', x, y); ptr(window, 'pointerup', x, y, { buttons: 0 })`);
    const after = await until(`const o = (await proj()).tracks.map((t) => t.id); return o.indexOf('mV') !== ${before.indexOf('mV')} && o`, 8000, '换了顺序');
    ok(after.indexOf('mV') === before.indexOf('mT'), `没挪到那一层：${before} → ${after}`);
    await run(`const h = $('[data-track-head="mT"]'), r = h.getBoundingClientRect(); h.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: r.left + 10, clientY: r.top + 5 }))`);
    await until(`return $$('[data-testid=track-menu] button').some((b) => b.textContent === '删掉这条轨')`, 3000, '轨道头菜单');
    await run(`$$('[data-testid=track-menu] button').find((b) => b.textContent === '删掉这条轨').click()`);
    await until(`return !(await proj()).tracks.some((t) => t.id === 'mT')`, 8000, '删掉了');
    await run(`key('KeyZ', { metaKey: true })`);
    await until(`return (await proj()).tracks.some((t) => t.id === 'mT') && !!clipEl('mx')`, 8000, '⌘Z 回来');
    return `${before.join(',')} → ${after.join(',')}；删轨、撤回`;
  });

  await step('M1 重选片段：挪动白框，从新入点播放静音样片，暂停后取消', async () => {
    const before = await m1('m1');
    await menu('m1', '重选片段');
    try {
      await until(`return !!$('[data-testid=reselect-strip]')`, 5000, '重选框');
      await run(`key('ArrowRight', { key: 'ArrowRight', shiftKey: true })`);
      const start = await until(`const at = Number($('[data-testid=reselect-strip]').getAttribute('aria-valuenow')); return at > ${before.src_in} && at`, 3000, '白框挪了');
      await run(`const el = $('[data-testid=reselect] video'); el.muted = true;
        const state = window.__reselect = { events: [], error: '' };
        const play = el.play.bind(el);
        el.play = () => play().catch((e) => { state.error = e.name; throw e; });
        for (const event of ['playing', 'timeupdate', 'pause', 'error']) el.addEventListener(event, () => state.events.push([event, el.currentTime, el.paused]));
        $('[data-testid=reselect-play]').click()`);
      const query = `const el = $('[data-testid=reselect] video'); const s = window.__reselect;
        const played = s.events.some(([ev, at, paused]) => ev === 'timeupdate' && !paused && at > ${start / S} + 0.02 && at < ${(start + before.src_out - before.src_in) / S} + 0.1);
        const info = { played, paused: el.paused, ready: el.readyState, code: el.error?.code, error: s.error, time: el.currentTime, events: s.events.slice(-6) };`;
      const info = await until(query + 'return (played || el.error || s.error) && info', 10000, '重选播放')
        .catch(async () => run(query + 'return info'));
      ok(info.played, '重选预览没有从新入点播放：' + JSON.stringify(info));
      if (!info.paused) await run(`$('[data-testid=reselect-play]').click()`);
      await until(`return $('[data-testid=reselect] video').paused`, 3000, '重选暂停');
    } finally {
      await run(`if ($('[data-testid=reselect]')) key('Escape', { key: 'Escape' })`);
      await until(`return !$('[data-testid=reselect]')`, 3000, '关闭重选框');
    }
    ok((await m1('m1')).src_in === before.src_in, '预览取消改变了原片段');
  });

  await step('M1 重选片段（清单 H2）：画面关键帧留在片段里原处（时间线 1 秒），素材往后挪了 1 秒', async () => {
    const was = await m1('m1');
    await menu('m1', '重选片段');
    await until(`return !!$('[data-testid=reselect-strip]')`, 5000, '重选框');
    await run(`key('ArrowRight', { key: 'ArrowRight', shiftKey: true })`);
    await until(`return Number($('[data-testid=reselect-strip]').getAttribute('aria-valuenow')) > ${was.src_in}`, 3000, '白框挪了');
    await run(`key('Enter', { key: 'Enter' })`);
    const c = await until(`const c = all(await proj()).find((c) => c.id === 'm1'); return c.src_in !== ${was.src_in} && c`, 8000, '换了一段');
    const k = c.keyframes.x[0];
    ok(c.start + (k.at - c.src_in) === was.start + (was.keyframes.x[0].at - was.src_in), `关键帧在片段里挪了：${JSON.stringify([was.src_in, was.keyframes.x, c.src_in, c.keyframes.x])}`);
    return `素材 ${(was.src_in / S).toFixed(2)} → ${(c.src_in / S).toFixed(2)} 秒，关键帧还在时间线 ${((c.start + k.at - c.src_in) / S).toFixed(2)} 秒`;
  });

  await step('M1 切开四秒音频，清掉后一段全部音量点，保留切点处插值，前半段不动', async () => {
    const m = ctx.media;
    const right = await run(`const c = ${JSON.stringify(m)};
      const ops = [{ op: 'add_track', kind: 'audio', id: 'mt-clear' },
        { op: 'add_clip', track: 'mt-clear', clip: { id: 'c-clear', start: 0, src_out: 4000000, source: { type: 'audio', path: c.path, duration: c.duration } } },
        { op: 'set_keyframe', clip: 'c-clear', prop: 'volume', at: 1000000, value: 1 },
        { op: 'set_keyframe', clip: 'c-clear', prop: 'volume', at: 3000000, value: 0.125 },
        { op: 'split', clip: 'c-clear', at: 2000000 }];
      await inv('edit_apply', { id: ID, ops });
      return all(await proj()).find((x) => x.track === 'mt-clear' && x.start === 2000000).id`);
    await until(`return !!clipEl(${JSON.stringify(right)})`, 4000, '切开的后一段');
    await run(`seek(1000000); pick(${JSON.stringify(right)})`);
    await menu(right, '清掉全部音量点');
    await until(`const clips = all(await proj()), b = clips.find((x) => x.id === ${JSON.stringify(right)});
      return !b.keyframes?.volume?.length && Math.abs(b.audio.volume - 0.421875) < 0.00001 && clips.find((x) => x.id === 'c-clear').keyframes.volume.length === 2`, 8000, '后一段保留切点处插值，前面两点还在');
    await run(`key('KeyZ', { metaKey: true })`);
    await until(`return all(await proj()).find((x) => x.id === ${JSON.stringify(right)}).keyframes?.volume?.length === 2`, 8000, '一步找回窗口内外的音量点');
    return '清点、保留插值、撤销通过';
  });

  await step('M1 收藏带关键帧的片段，从收藏插到播放头，原片段保留', async () => {
    const before = (await clips()).map((c) => c.id);
    await run(`key('Escape'); pick('m1')`);
    await menu('m1', '收藏这个片段');
    await until(`return Object.keys((await inv('settings_get')).ui.savedClips ?? {}).length === 1`, 5000, '片段进收藏');
    await run(`$('[data-tab=fav]').click(); seek(0)`);
    await until(`return !!$('[data-testid=saved-insert]')`, 5000, '收藏里能插入');
    await run(`$('[data-testid=saved-insert]').click()`);
    await until(`const list = all(await proj()); return list.some((c) => c.id === 'm1') && list.some((c) => !${JSON.stringify(before)}.includes(c.id) && c.keyframes?.x?.[0]?.value === 80)`, 8000, '插入的片段带关键帧');
    await run(`key('KeyZ', { metaKey: true })`);
    await until(`return all(await proj()).length === ${before.length}`, 8000, '撤销插入');
    return '已收藏并插入，关键帧保留';
  });

  await step('M1 快捷键（照现版补的）：⇧E 停用 / 启用、P 磁吸开关', async () => {
    await run(`pick('mx')`);
    await until(`return picked().join() === 'mx'`, 3000, '选中字');
    await run(`key('KeyE', { key: 'E', shiftKey: true })`);
    await until(`return all(await proj()).find((c) => c.id === 'mx').disabled === true`, 8000, '⇧E 停用');
    await run(`key('KeyE', { key: 'E', shiftKey: true })`);
    await until(`return !all(await proj()).find((c) => c.id === 'mx').disabled`, 8000, '再按启用');
    const mag = (await p()).settings.magnet;
    await run(`key('KeyP', { key: 'p' })`);
    await until(`return (await proj()).settings.magnet === ${!mag}`, 8000, 'P 换磁吸');
    await run(`key('KeyP', { key: 'p' })`);
    await until(`return (await proj()).settings.magnet === ${mag}`, 8000, '再按换回来');
    return '⇧E 停用又启用；P 磁吸关了又开';
  });

  const closingDraft = async () => {
    ctx.id = await run(`
      const p = await inv('project_create', { name: '收口面板' });
      const [m] = await inv('media_import', { id: p.id, paths: [${JSON.stringify(SAMPLE)}] });
      const main = (await inv('project_open', { id: p.id })).project.tracks.find((t) => t.main);
      await inv('edit_apply', { id: p.id, ops: [
        { op: 'insert_clip', track: main.id, at: 0, clip: { id: 'k1', name: '样片', start: 0, src_in: 0, src_out: 4000000, source: { type: 'video', path: m.path, duration: m.duration } } },
        { op: 'add_track', kind: 'text', id: 'kT' },
        { op: 'add_clip', track: 'kT', clip: { id: 'kx', name: '收口标题', start: 0, src_in: 0, src_out: 2500000, source: { type: 'text', text: '收口标题' } } },
        { op: 'add_track', kind: 'caption', id: 'kC' },
        { op: 'add_cue', track: 'kC', cue: { start: 0, end: 2000000, text: '收口字幕' } },
      ] });
      location.hash = '#/home';
      return p.id`, 60);
    await sleep(600);
    await run(`location.hash = '#/edit/' + ID + '?chat=0'`);
    await until(`return !!clipEl('k1') && !!clipEl('kx')`, 30000, '收口草稿画出来');
    await sleep(800);
  };
  const shownMedia = `!!$('.ed-workspace-media')?.getClientRects().length`;
  const mediaTab = `$('.ed-workspace-media [data-tab=media]')`;

  await step('收口 左侧回原页：在素材页选中字幕变成文本编辑，取消选中回到素材页', async () => {
    await closingDraft();
    await run(`${mediaTab}.click()`);
    await until(`return ${mediaTab}.getAttribute('aria-selected') === 'true'`, 3000, '左侧在素材页');
    const cue = await run(`return (await proj()).tracks.find((t) => t.id === 'kC').clips[0].id`);
    await run(`pick(${JSON.stringify(cue)})`);
    await until(`return !!$('.ed-workspace-media [data-testid=props][data-kind=caption]')?.getClientRects().length && ${mediaTab}.getAttribute('aria-selected') === 'false'`, 5000, '左侧变成文本编辑');
    await run(`key('Escape')`);
    await until(`return picked().length === 0 && ${mediaTab}.getAttribute('aria-selected') === 'true'`, 5000, '回到素材页');
  });

  await step('收口 素材栏关着：从图层列表点文字只是临时打开，取消选中还是关的', async () => {
    await closingDraft();
    await run(`$('[data-testid=workspace-menu]').click()`);
    await until(`return !!$('[data-panel=media]')`, 3000, '工作区菜单');
    await run(`$('[data-panel=media]').click()`);
    await until(`return !(${shownMedia}) && localStorage.getItem('yx.media') === '0'`, 5000, '素材栏关掉');
    await run(`$('[data-testid=viewer-layers]').click()`);
    await until(`return !!$('[data-layer-id=kx]')`, 3000, '图层列表里有文字');
    await run(`$('[data-layer-id=kx] button').click()`);
    await until(`return picked().join() === 'kx' && ${shownMedia}`, 5000, '素材栏临时打开');
    await run(`if ($('[data-testid=layer-list]')) $('[data-testid=viewer-layers]').click()`);
    await run(`key('Escape')`);
    await until(`return picked().length === 0 && !(${shownMedia})`, 5000, '取消选中后素材栏关着');
    ok(await run(`return localStorage.getItem('yx.media') === '0'`), '素材栏偏好被改成开了');
    await run(`$('[data-testid=workspace-menu]').click()`);
    await until(`return !!$('[data-panel=media]')`, 3000, '工作区菜单');
    await run(`$('[data-panel=media]').click()`);
    await until(`return ${shownMedia}`, 5000, '素材栏开回来');
  });
  await step('帮助页在首页（还没开草稿）就照存着的快捷键方案（Premiere 的分割是 ⌘K）', async () => {
    await run(`await inv('settings_set', { patch: { ui: { keys: { scheme: 'premiere', own: [] } } } }); location.hash = '#/home'; setTimeout(() => location.reload(), 50)`);
    await sleep(3000);
    await until(`return !!$('main, body') && !location.hash.includes('edit')`, 20000, '回到首页、重新加载');
    await sleep(500);
    await run(`await window.__TAURI__.event.emit('menu', { action: 'help' })`);
    const rows = await until(`const d = [...document.querySelectorAll('[role=dialog]')].find((x) => /使用帮助/.test(x.textContent)); return d && [...d.querySelectorAll('dt')].map((t) => t.textContent + '=' + t.nextElementSibling?.textContent)`, 10000, '帮助页');
    const split = rows.filter((r) => r.endsWith('=在播放头分割'));
    ok(split.some((r) => r.startsWith('⌘K')) && !split.some((r) => r.startsWith('⌘B')), `帮助页的分割键不是 Premiere 的：${split}`);
    await run(`await inv('settings_set', { patch: { ui: { keys: { scheme: 'yunxin', own: [] } } } })`);
    return `帮助页：${split.join('、')}`;
  });

}

function newest(dir, name, best = null) {
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const f = join(dir, e.name);
    if (e.isDirectory() && e.name !== 'dist') best = newest(f, name, best);
    else if (e.name === name && (!best || statSync(f).mtimeMs > statSync(best).mtimeMs)) best = f;
  }
  return best;
}
function findFile(dir, name) {
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const f = join(dir, e.name);
    if (e.isDirectory() && e.name !== 'dist') { const got = findFile(f, name); if (got) return got; }
    else if (e.name === name) return f;
  }
  return null;
}
