import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const HERE = fileURLToPath(new URL('.', import.meta.url));
const SRC = resolve(HERE, '../../../../../../源码');
const PNPM = join(SRC, 'node_modules/.pnpm');
const core = readdirSync(PNPM).find((d) => d.startsWith('playwright-core@'));
const { chromium } = await import(pathToFileURL(join(PNPM, core, 'node_modules/playwright-core/index.mjs')).href);
const OUT = resolve(process.argv[2]);
const job = JSON.parse(readFileSync(join(OUT, 'new.json'), 'utf8'));
const TEXT = join(SRC, 'packages/openfilm/library/text/text/files/text.html');
const looks = Object.fromEntries(JSON.parse(readFileSync(join(SRC, 'plugins/yunxin/assets/library/packs/own.json'), 'utf8')).items
  .filter((i) => i.kind === 'textstyle').map((i) => [i.id.replace('text/look-', ''), i.vars]));
const WORDS = { title: { fit: 0.26, weight: '900', y: 0.4 }, sub: { fit: 0.14, weight: '700', y: 0.6 } };

const browser = await chromium.launch();
try {
  const ctx = await browser.newContext();
  await ctx.route(/^(?!file:)/, (r) => r.abort());
  const rows = [];
  for (const s of job.styles) {
    const vars = looks[s.style];
    let old = null;
    if (vars) {
      const layers = [];
      for (const [kind, words] of [['title', job.title], ['sub', job.sub]]) {
        const w = WORDS[kind], h = Math.round(w.fit * Math.min(s.w, s.h));
        const page = await ctx.newPage();
        await page.setViewportSize({ width: s.w, height: h });
        const q = new URLSearchParams({ vars: JSON.stringify({ ...vars, '--weight': w.weight }), words });
        await page.goto(`${pathToFileURL(TEXT).href}?${q}`);
        await page.evaluate(async () => { await document.fonts.ready; await new Promise((r) => setTimeout(r, 150)); });
        const file = join(OUT, `old-${s.style}-${kind}.png`);
        await page.screenshot({ path: file, omitBackground: true });
        await page.close();
        layers.push(`<img src="${pathToFileURL(file).href}" style="position:absolute;left:0;top:${Math.round(w.y * s.h - h / 2)}px;width:${s.w}px;height:${h}px">`);
      }
      const page = await ctx.newPage();
      await page.setViewportSize({ width: s.w, height: s.h });
      const html = join(OUT, `old-${s.style}.html`);
      writeFileSync(html, `<!doctype html><body style="margin:0;position:relative;width:${s.w}px;height:${s.h}px;overflow:hidden"><img src="${pathToFileURL(job.frame).href}" style="position:absolute;inset:0;width:100%;height:100%;object-fit:cover">${layers.join('')}</body>`);
      await page.goto(pathToFileURL(html).href);
      old = join(OUT, `old-${s.style}.png`);
      await page.screenshot({ path: old });
      await page.close();
    }
    rows.push({ ...s, old });
  }
  const k = 0.25;
  const cell = (s, src, cap) => `<figure><div class="f" style="width:${s.w * k}px;height:${s.h * k}px">${src ? `<img src="${pathToFileURL(src).href}">` : '<span>现版没有这一种</span>'}</div><figcaption>${cap}</figcaption></figure>`;
  const body = rows.map((s) => `<section><h2>${s.style} · ${s.name}</h2>${cell(s, s.old, '现版')}${cell(s, s.file, '新版')}</section>`).join('');
  const sheet = join(OUT, 'contact.html');
  writeFileSync(sheet, `<!doctype html><meta charset="utf-8"><style>body{margin:0;padding:12px;background:#ddd;font:13px "PingFang SC";display:flex;flex-wrap:wrap;gap:10px;width:2200px}section{background:#fff;padding:6px;border-radius:6px}h2{font-size:13px;margin:0 0 4px}figure{display:inline-block;margin:0 4px 0 0;vertical-align:top}.f{position:relative;background:#000;color:#aaa;display:flex;align-items:center;justify-content:center}.f img{position:absolute;inset:0;width:100%;height:100%}figcaption{font-size:12px}</style>${body}`);
  const page = await ctx.newPage();
  await page.setViewportSize({ width: 2224, height: 600 });
  await page.goto(pathToFileURL(sheet).href);
  await page.screenshot({ path: join(OUT, '对照.png'), fullPage: true });
  console.log(join(OUT, '对照.png'));
} finally {
  await browser.close();
}
