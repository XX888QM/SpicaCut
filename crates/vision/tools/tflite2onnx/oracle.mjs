import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { basename, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const HERE = fileURLToPath(new URL('.', import.meta.url));
const { chromium } = await import(process.env.YX_PLAYWRIGHT_CORE ? pathToFileURL(resolve(process.env.YX_PLAYWRIGHT_CORE)).href : 'playwright-core');
const VISION = process.env.YX_VISION_JS ? resolve(process.env.YX_VISION_JS) : fileURLToPath(new URL('.', import.meta.resolve('@mediapipe/tasks-vision')));
const TASK = join(process.env.YX_E2E_VISION ?? resolve(HERE, '../../../../tests-e2e/.models-cache/vision'), 'face.task');
const [out, ...images] = process.argv.slice(2).map((p) => resolve(p));

const files = new Map([['/vision_bundle.mjs', join(VISION, 'vision_bundle.mjs')], ['/face.task', TASK], ['/page.html', null]]);
for (const f of readdirSync(join(VISION, 'wasm'))) files.set(`/wasm/${f}`, join(VISION, 'wasm', f));
images.forEach((p, i) => files.set(`/img/${i}.png`, p));
const type = (p) => (p.endsWith('.mjs') || p.endsWith('.js') ? 'text/javascript' : p.endsWith('.wasm') ? 'application/wasm' : p.endsWith('.png') ? 'image/png' : p.endsWith('.html') ? 'text/html' : 'application/octet-stream');

const browser = await chromium.launch();
try {
  const ctx = await browser.newContext();
  await ctx.route('**/*', (r) => {
    const u = new URL(r.request().url());
    if (u.host !== 'oracle.local' || !files.has(u.pathname)) return (process.env.ORACLE_DEBUG && console.error('掐掉', u.href), r.abort());
    if (u.pathname === '/page.html') return r.fulfill({ contentType: 'text/html', body: '<!doctype html><meta charset="utf-8">' });
    r.fulfill({ contentType: type(u.pathname), body: readFileSync(files.get(u.pathname)) });
  });
  const page = await ctx.newPage();
  page.on('console', (m) => m.type() === 'error' && console.error('页面：', m.text()));
  await page.goto('http://oracle.local/page.html');
  const result = await page.evaluate(async (n) => {
    const { FilesetResolver, FaceLandmarker } = await import('/vision_bundle.mjs');
    const fs = await FilesetResolver.forVisionTasks('/wasm');
    const out = [];
    for (let i = 0; i < n; i++) {
      const lm = await FaceLandmarker.createFromOptions(fs, { baseOptions: { modelAssetPath: '/face.task', delegate: 'CPU' }, runningMode: 'VIDEO', numFaces: 1 });
      const img = new Image();
      img.src = `/img/${i}.png`;
      await img.decode();
      const runs = [];
      for (let k = 0; k < 2; k++) {
        const r = lm.detectForVideo(img, 1000 + k * 1e7);
        runs.push((r.faceLandmarks[0] ?? []).map((p) => [p.x, p.y, p.z]));
      }
      out.push({ w: img.naturalWidth, h: img.naturalHeight, runs });
      lm.close();
    }
    return out;
  }, images.length);
  writeFileSync(out, JSON.stringify(result.map((r, i) => ({ image: images[i], ...r }))));
  console.log(`${out}：${result.map((r, i) => `${basename(images[i])} ${r.runs.map((x) => x.length).join('/')} 点`).join('，')}`);
} finally {
  await browser.close();
}
