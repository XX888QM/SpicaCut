import { steps } from './steps.js';
import { spawn, execFileSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, readdirSync, symlinkSync, writeFileSync, readFileSync, rmSync, existsSync } from 'node:fs';
import { createServer } from 'node:http';
import { pageHook } from '../../../scripts/page-hook.mjs';
import { tmpdir } from 'node:os';
import { dirname, join, extname, resolve } from 'node:path';
import assert from 'node:assert/strict';

const UI = resolve(import.meta.dirname, '../../..');
const RS = resolve(UI, '../..');
const APP = process.env.YX_APP ?? join(RS, 'target/UI/debug/yunxin-jianji-rs');
const PACKS = process.env.YX_PACKS ?? join(process.env.YX_E2E_MODELS ?? join(RS, 'tests-e2e/.models-cache'), 'packs');
const UI_PORT = 5192, HOOK_PORT = 5893;
for (const [what, p] of [['软件', APP], ['模型包', PACKS]]) if (!existsSync(p)) { console.error(`没有${what}：${p}`); process.exit(2); }

const home = mkdtempSync(join(tmpdir(), 'yx-b2-'));
const external = process.env.YX_SAMPLE || process.env.YX_E2E_SAMPLE;
const SAMPLE = external || join(home, '口播样片.mp4');
if (!external) {
  const ffmpeg = existsSync(join(dirname(APP), 'ffmpeg')) ? join(dirname(APP), 'ffmpeg') : 'ffmpeg';
  execFileSync('say', ['-v', 'Tingting', '-o', join(home, 's.aiff'), '大家好，我是星河花园的小叶。[[slnc 600]] 这次带各位看看，[[slnc 1400]] 这次带各位看看阳台怎么种好向日葵。[[slnc 500]] 呃，[[slnc 500]] 第一步，先挑一个透气花盆。[[slnc 500]] 我们的我们的花盆都是陶制的，底部留着两个小孔。[[slnc 2400]] 等到夏天，就能看到一大片金色花朵。']);
  execFileSync(ffmpeg, ['-v', 'error', '-y', '-f', 'lavfi', '-i', 'color=c=black:s=540x960:r=30', '-i', join(home, 's.aiff'), '-shortest', '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-c:a', 'aac', SAMPLE]);
}
const dist = join(home, 'dist');
mkdirSync(join(home, 'data/models/packs'), { recursive: true });
for (const p of readdirSync(PACKS)) symlinkSync(join(PACKS, p), join(home, 'data/models/packs', p));
writeFileSync(join(home, 'data/settings.json'), JSON.stringify({ preview: { scrubAudio: false } }));
execFileSync('npx', ['--no-install', 'vite', 'build', '--mode', 'development', '--outDir', dist], { cwd: UI, stdio: 'ignore' });

const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.svg': 'image/svg+xml', '.png': 'image/png', '.woff2': 'font/woff2' };
const ui = createServer((q, r) => {
  const f = join(dist, decodeURIComponent(q.url.split('?')[0]) === '/' ? 'index.html' : decodeURIComponent(q.url.split('?')[0]));
  if (!f.startsWith(dist) || !existsSync(f)) { r.writeHead(404).end(); return; }
  r.writeHead(200, { 'content-type': TYPES[extname(f)] ?? 'application/octet-stream', 'cache-control': 'no-store' }).end(readFileSync(f));
}).listen(UI_PORT, '127.0.0.1');

const hook = await pageHook(UI_PORT, HOOK_PORT);
const BOOT = readFileSync(join(import.meta.dirname, 'boot.js'), 'utf8').replace('__PORT__', String(HOOK_PORT));
const LIB = readFileSync(join(import.meta.dirname, 'lib.js'), 'utf8');

const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));
let app = null;
async function launch(page) {
  await hook.restart(app);
  app = spawn(APP, [], { stdio: 'ignore', env: { ...process.env, YUNXIN_QUIET_START: 'hidden', HOME: home, YUNXIN_DATA_DIR: join(home, 'data'), YUNXIN_DEV_PORT: String(UI_PORT), YUNXIN_START_PAGE: page, YUNXIN_DEBUG_JS: BOOT } });
  for (let i = 0; !hook.ready; i++) { if (i > 300) throw new Error('软件开了 60 秒，页面钩子没连上'); await sleep(200); }
}
function js(code, ctx, secs = 40) {
  return hook.run(`${LIB}\nconst ID = ${JSON.stringify(ctx.id ?? '')}, S = ${JSON.stringify(SAMPLE)};\n${code}`, secs);
}

const STEPS = steps.map(([name, run]) => ({ name, code: "return (" + run + ")()" }));
assert.equal(STEPS.length, 17);
const ctx = {};
let bad = 0;
try {
  await launch('#/home');
  const first = await js(STEPS[0].code, ctx);
  ctx.id = first.id;
  if (process.env.YX_SAVE_FIXTURES) writeFileSync(join(import.meta.dirname, '../fixtures/feature-list.json'), `${JSON.stringify(first.features, null, 1)}\n`);
  console.log(`好  ${STEPS[0].name}`);
  for (const s of STEPS.slice(1)) {
    await launch(`#/edit/${ctx.id}`);
    try {
      await js(`await until(() => location.hash.split('?')[0] === '#/edit/' + ID && !!$('[data-testid=stage]') && !!$('[data-testid=lanes]'));`, ctx);
      const got = await js(s.code, ctx, 60);
      console.log(`好  ${s.name}`, JSON.stringify(got));
    } catch (e) { bad += 1; console.log(`坏  ${s.name}：${e.message}`); }
  }
} finally {
  app?.kill(); ui.close(); hook.close();
  rmSync(home, { recursive: true, force: true });
}
console.log(`坏了 ${bad} 步`);
assert.equal(bad, 0);
process.exit(0);
