import { expect, test, type Locator, type Page } from '@playwright/test';
import { writeFileSync } from 'node:fs';
import { recording, sources } from '../sources';
import { rangeOf } from '../contract';

const OUT = recording('payloads.json');
const CONTROLS = recording('controls.json');
type Win = { __ed: { store: { apply: (ops: unknown[]) => Promise<void>; set: (s: unknown) => void; state: { project: { tracks: { clips: { id: string; start: number }[] }[] } } }; backend: { steps: unknown[][]; rejected: { ops: unknown[]; message: string }[]; first: unknown } } };
const ed = <T,>(page: Page, f: (w: Win['__ed']) => T) => page.evaluate(`(${f.toString()})(window.__ed)`) as Promise<T>;
const settle = async (page: Page) => {
  await page.waitForFunction(() => {
    const { backend, store } = (window as unknown as {
      __ed: { backend: { pendingEdits(): number }; store: { state: { running: unknown } } };
    }).__ed;
    return !store.state.running && backend.pendingEdits() === 0;
  }, undefined, { timeout: 15000 });
  await page.evaluate(() => new Promise<void>(done => requestAnimationFrame(() => done())));
};

const SKIP = '[data-testid^="feat-"], [data-testid=voice], [data-testid=mask-box], .ed-voice-try';

async function each(page: Page, sel: string, act: (l: Locator) => Promise<void>) {
  const all = page.locator(`[data-testid=props] .ed-props-body ${sel}`);
  for (let i = 0; i < (await all.count()); i++) {
    const l = all.nth(i);
    if (!(await l.isVisible()) || (await l.isDisabled().catch(() => true)) || (await l.evaluate((e, s) => !!e.closest(s), SKIP))) continue;
    await act(l);
    await settle(page);
  }
}

async function untilNone(page: Page, sel: string) {
  for (let i = 0; i < 20; i++) {
    const l = page.locator(`[data-testid=props] .ed-props-body ${sel}`).first();
    if (!(await l.count()) || !(await l.isEnabled())) return;
    await l.click();
    await settle(page);
  }
}


type Owner = { scope: 'clip' | 'track' | 'project'; id: string; obj: unknown };
function leaves(p: unknown): Map<string, unknown> {
  const out = new Map<string, unknown>();
  const walk = (o: unknown, pre: string) => {
    if (o && typeof o === 'object') { for (const [k, v] of Object.entries(o as Record<string, unknown>)) walk(v, `${pre}/${k}`); if (!Object.keys(o as object).length) out.set(pre, o); }
    else out.set(pre, o);
  };
  const proj = p as { tracks: ({ id: string; clips: { id: string }[] } & Record<string, unknown>)[] } & Record<string, unknown>;
  for (const t of proj.tracks) {
    for (const c of t.clips) walk(c, `clip|${c.id}|`);
    const { clips: _c, ...rest } = t; walk(rest, `track|${t.id}|`);
  }
  const { tracks: _t, ...top } = proj; walk(top, 'project||');
  return out;
}
function owner(p: unknown, key: string): Owner & { path: string } {
  const [scope, id, path] = key.split('|') as ['clip' | 'track' | 'project', string, string];
  const proj = p as { tracks: { id: string; kind: string; clips: { id: string }[] }[] };
  const obj = scope === 'clip' ? proj.tracks.flatMap((t) => t.clips).find((c) => c.id === id) : scope === 'track' ? proj.tracks.find((t) => t.id === id) : { ...proj, tracks: [] };
  return { scope, id, obj, path };
}
type Ctl = { label: string; narrow?: string; scope: string; kind: string; path: string; effect?: string; base: unknown; vMin: number; vMax: number; range: { min?: number; max?: number } };
const controls: Ctl[] = [];
const unbound = new Set<string>();
const project = (page: Page) => ed(page, (e) => JSON.parse(JSON.stringify(e.store.state.project)));

async function slideEnds(page: Page, l: Locator) {
  const row = l.locator('xpath=ancestor::div[contains(@class,"ed-row-ctl")][1]');
  const label = ((await l.getAttribute('aria-label')) ?? '').replace(/数值$/, '');
  const narrow = (await row.getAttribute('data-narrow')) ?? undefined;
  const p0 = await project(page);
  const h = (await l.elementHandle())!;
  const put = async (v: string) => { await h.fill(v); await h.press('Enter'); await settle(page); return project(page); };
  await put('99999');
  const p1 = await put('-99999');
  const p2 = await put('99999');
  const [a, b, c] = [leaves(p0), leaves(p1), leaves(p2)];
  const keys = new Set([...b.keys(), ...c.keys(), ...a.keys()].filter((k) => a.get(k) !== b.get(k) || b.get(k) !== c.get(k)));
  let hit = false;
  for (const k of keys) {
    const o = owner(p2, k);
    const r = o.obj ? rangeOf(o.scope, o.obj, o.path) : undefined;
    if (!r || (r.t !== 'num' && r.t !== 'int')) continue;
    const [x, y] = [b.get(k), c.get(k)];
    if (typeof x !== 'number' || typeof y !== 'number') continue;
    hit = true;
    const kind = o.scope === 'clip' ? String((o.obj as { source: { type: string } }).source.type) : o.scope === 'track' ? String((o.obj as { kind: string }).kind) : 'project';
    const fx = /^\/visual\/effects\/(\d+)\//.exec(o.path), obj = o.obj as { visual?: { effects?: { name: string }[] }; source?: { type: string; name?: string } };
    const effect = fx ? obj.visual?.effects?.[Number(fx[1])]?.name : o.path.startsWith('/source/params/') && obj.source?.type === 'effect' ? obj.source.name : undefined;
    controls.push({ label, narrow, scope: o.scope, kind, path: o.path, effect, base: a.get(k), vMin: Math.min(x, y), vMax: Math.max(x, y), range: { min: r.min, max: r.max } });
  }
  if (!hit) await unboundEnds(page, h, row, label);
}

type Proj = { tracks: { clips: { id: string; src_in: number; src_out: number }[] }[] };
type Sent = { ops: { op: string; duration?: number; speed?: { constant?: number }; clip?: string }[]; before: Proj };
type Unb = { label: string; end: 'min' | 'max'; shown: number; sent: number | null; want: number; tol: number; how: string; ops?: unknown[]; before?: unknown };
const srcLen = (s: Sent) => { const id = s.ops.find((o) => o.clip)?.clip; const c = s.before.tracks.flatMap((t) => t.clips).find((x) => x.id === id); return c ? (c.src_out - c.src_in) / 1e6 : NaN; };
const constant = (s: Sent) => s.ops.find((o) => o.op === 'set_speed')?.speed?.constant;
const UNBOUND: Record<string, { how: string; feature?: [string, string, number]; get?: (s: Sent) => number | undefined; want: (shown: number) => number; tol: number; effect?: 'transition' | 'speed' }> = {
  转场时长: { how: '秒 → add_transition 的 duration（微秒）', get: (s) => s.ops.find((o) => o.op === 'add_transition')?.duration, want: (v) => v * 1e6, tol: 1, effect: 'transition' },
  倍数: { how: '倍 → set_speed 的 constant', get: constant, want: (v) => v, tol: 0.006, effect: 'speed' },
  时长: { how: '秒 → set_speed 的 constant（素材长 ÷ 秒），换回秒比', get: (s) => { const k = constant(s); return k ? srcLen(s) / k : undefined; }, want: (v) => v, tol: 0.01, effect: 'speed' },
  力度: { how: '% → voice-enhance 的 amount（0–1，100% 不发）', feature: ['yunxin.voice-enhance', 'amount', 1], want: (v) => v / 100, tol: 0.0001 },
  速度提示: { how: '拍/分 → beats 的 bpm（0 不发）', feature: ['yunxin.beats', 'bpm', 0], want: (v) => v, tol: 0 },
  说话时: { how: 'dB → duck 的 speak（−17 不发）', feature: ['yunxin.duck', 'speak', -17], want: (v) => v, tol: 0 },
  句子之间: { how: 'dB → duck 的 between（−10 不发）', feature: ['yunxin.duck', 'between', -10], want: (v) => v, tol: 0 },
};
const unboundEnds_: Unb[] = [];

async function pushTo(page: Page, row: Locator, h: import('@playwright/test').ElementHandle, end: 'min' | 'max'): Promise<number> {
  const r = row.locator('input[type=range]');
  await r.evaluate((el, e) => { const x = el as HTMLInputElement; Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(x, x.getAttribute(e)!); x.dispatchEvent(new Event('input', { bubbles: true })); }, end);
  await settle(page);
  const shown = Number(await h.inputValue());
  await r.evaluate((el) => el.dispatchEvent(new PointerEvent('pointerup', { bubbles: true })));
  await settle(page);
  return shown;
}

async function unboundEnds(page: Page, h: import('@playwright/test').ElementHandle, row: Locator, label: string) {
  const u = UNBOUND[label];
  if (!u) { unbound.add(label); return; }
  for (const end of ['min', 'max'] as const) {
    const before = (await project(page)) as Proj;
    const from = await ed(page, (e) => e.backend.steps.length);
    const shown = await pushTo(page, row, h, end);
    const ops = (await ed(page, `(e) => e.backend.steps.slice(${from}).flat()` as unknown as (e: Win['__ed']) => unknown[])) as Sent['ops'];
    let sent: number | null;
    if (u.feature) {
      const [name, key, dflt] = u.feature;
      await row.locator('xpath=ancestor::*[@data-section][1]').locator('[data-testid^="feat-"] button:not([data-try])').first().click();
      await expect(page.getByTestId('runbar')).toHaveCount(0, { timeout: 10_000 });
      const call = await page.evaluate((n) => (window as unknown as { __ed: { backend: { featureCalls: { name: string; input: Record<string, unknown> }[] } } }).__ed.backend.featureCalls.filter((c) => c.name === n).at(-1), name);
      const x = call?.input[key];
      sent = !call ? null : typeof x === 'number' ? x : x === undefined ? dflt : NaN;
    } else sent = u.get!({ ops, before }) ?? null;
    unboundEnds_.push({ label, end, shown, sent, want: u.want(shown), tol: u.tol, how: u.how, ...(u.effect ? { ops, ...(u.effect === 'speed' ? { before } : {}) } : {}) });
  }
}

const KNOWN_UNBOUND: [string, 'min' | 'max', string][] = [];
const isKnown = (x: Unb) => KNOWN_UNBOUND.some(([l, e]) => l === x.label && e === x.end);

function unboundBad(list: Unb[] = unboundEnds_, known = false): string[] {
  const wrong = (x: Unb) => x.sent === null || !(Math.abs(x.sent - x.want) <= x.tol);
  const say = (x: Unb) => `「${x.label}」拉到${x.end === 'min' ? '最小' : '最大'}显示 ${x.shown}，写的是 ${x.sent}，应该是 ${+x.want.toFixed(4)}（${x.how}）`;
  if (!known) return list.filter((x) => wrong(x)).map(say);
  for (const x of list.filter((x) => wrong(x) && isKnown(x))) console.log(`已知没过 ${say(x)}：${KNOWN_UNBOUND.find(([l, e]) => l === x.label && e === x.end)![2]}`);
  const fixed = KNOWN_UNBOUND.filter(([l, e]) => list.some((x) => x.label === l && x.end === e) && !list.some((x) => x.label === l && x.end === e && wrong(x)));
  return [...list.filter((x) => wrong(x) && !isKnown(x)).map(say), ...fixed.map(([l, e]) => `「${l}」${e === 'min' ? '最小' : '最大'}那头对上了：从 KNOWN_UNBOUND 拿掉`)];
}

function coverage(list: Ctl[] = controls): string[] {
  const bad = new Set<string>();
  for (const c of list) {
    const { min, max } = c.range;
    const tol = 0.01 * Math.max(min !== undefined && max !== undefined ? max - min : 0, c.vMax - c.vMin);
    const shortLo = min !== undefined && c.vMin > min + tol, shortHi = max !== undefined && c.vMax < max - tol;
    const where = `「${c.label}」（${c.scope} ${c.path}，${c.kind}）拉到两头是 ${c.vMin}–${c.vMax}，字段是 ${min ?? '…'}–${max ?? '…'}`;
    if ((shortLo || shortHi) && !c.narrow) bad.add(`${where}：盖不满（单位、换算写小了？）。真要窄就在控件上写 narrow 原因`);
    if (!shortLo && !shortHi && c.narrow) bad.add(`${where}：写了 narrow「${c.narrow}」，其实盖满了，拿掉`);
  }
  return [...bad];
}

async function walkPage(page: Page) {
  await untilNone(page, '[role=checkbox][aria-checked=false]');
  await untilNone(page, '.ed-sec-title[aria-expanded=false]');
  await each(page, '.ed-tile, .ed-chip, .ed-row-body .ed-seg button', (l) => l.click());
  const opts = (l: Locator) => l.locator('option').evaluateAll((o) => o.map((x) => (x as HTMLOptionElement).value));
  await each(page, 'select', async (l) => { for (let k = 0; k < (await opts(l)).length; k++) { await l.selectOption((await opts(l))[k]!); await settle(page); } });
  await each(page, '[role=switch]', async (l) => { await l.click(); await settle(page); await l.click(); });
  await each(page, 'input[type=color]', (l) => l.fill('#3366cc'));
  await each(page, '.ed-hsl-dot', (l) => l.click());
  await each(page, '.ed-num:not(.ed-num-pair) input', (l) => slideEnds(page, l));
  await colourTools(page);
  await tries(page);
  await each(page, '.ed-num-pair input', async (l) => { await l.fill('37'); await l.press('Enter'); });
  await each(page, '.ed-kf-diamond', (l) => l.click());
  await each(page, '[role=checkbox][aria-checked=true]', async (l) => { const h = (await l.elementHandle())!; await h.click(); await settle(page); await h.click(); });
  for (const name of ['应用全部', '重置']) {
    const b = page.locator('[data-testid=props] .ed-foot-btn', { hasText: name });
    if ((await b.count()) && (await b.isEnabled())) { await b.click(); await settle(page); }
  }
}

async function dragIn(page: Page, l: Locator, a: [number, number], b: [number, number]) {
  await l.scrollIntoViewIfNeeded();
  const r = (await l.boundingBox())!;
  await page.mouse.move(r.x + a[0] * r.width, r.y + a[1] * r.height); await page.mouse.down();
  await page.mouse.move(r.x + b[0] * r.width, r.y + b[1] * r.height, { steps: 6 }); await page.mouse.up();
  await page.waitForTimeout(120);
}

async function colourTools(page: Page) {
  const body = page.locator('[data-testid=props] .ed-props-body');
  const tone = body.locator('[data-testid=tone-curve]');
  if (await tone.count()) {
    await dragIn(page, tone, [0.5, 0.5], [0.45, 0.3]);
    const r = (await tone.boundingBox())!, at = (x: number, y: number) => [r.x + x * r.width, r.y + (1 - y) * r.height] as const;
    await page.mouse.click(...at(0.2, 0.3)); await settle(page);
    await page.mouse.dblclick(...at(0.2, 0.3)); await settle(page);
    await page.mouse.click(...at(0.75, 0.8)); await settle(page);
    await dragIn(page, tone, [0.75, 0.2], [0.75, -0.4]);
  }
  const discs = body.locator('.ed-wheel-disc');
  for (let i = 0; i < (await discs.count()); i++) await dragIn(page, discs.nth(i), [0.5, 0.5], [0.8, 0.3]);
  if (await discs.count()) { await discs.first().dblclick(); await settle(page); }
  const reset = body.locator('button', { hasText: '重置这一页' });
  if ((await reset.count()) && (await reset.isEnabled())) { await reset.click(); await settle(page); }
}

async function tries(page: Page) {
  const all = page.locator('[data-testid=props] .ed-props-body [data-try]');
  for (let i = 0; i < (await all.count()); i++) {
    const l = all.nth(i);
    if (!(await l.isVisible()) || (await l.isDisabled())) continue;
    await l.click();
    await expect.poll(() => page.evaluate(() => (window as unknown as { __ed: { store: { state: { running: unknown } } } }).__ed.store.state.running), { timeout: 10_000 }).toBeNull();
  }
}

async function walkAll(page: Page) {
  const tabs = page.locator('[data-testid=props] .ed-tabs [role=tab]');
  for (let i = 0; i < (await tabs.count()); i++) {
    const name = await tabs.nth(i).innerText();
    if (name === '朗读') continue;
    await tabs.nth(i).click();
    const subs = page.locator('[data-testid=props] .ed-props-body > .ed-seg [role=tab]');
    const n = Math.max(1, await subs.count());
    for (let j = 0; j < n; j++) {
      if (await subs.count()) await subs.nth(j).click();
      await walkPage(page);
    }
  }
}

test('点遍属性面板：发的每个改动都合 core 的字段、单位、名字', async ({ page }) => {
  test.setTimeout(600_000);
  await page.setViewportSize({ width: 1440, height: 1400 });
  await page.goto('/');
  await page.locator('[data-clip-id="v1"]').waitFor();
  await ed(page, (e) => e.store.apply([
    { op: 'set_project', path: '/settings/linkage', value: false },
    { op: 'add_track', kind: 'video', id: 'tw' },
    { op: 'add_clip', track: 'tw', clip: { id: 'wimg', source: { type: 'image', path: 'media/门头.png' }, start: 0, src_in: 0, src_out: 3_000_000 } },
    { op: 'add_track', kind: 'sticker', id: 'ts' },
    { op: 'add_clip', track: 'ts', clip: { id: 'wst', source: { type: 'sticker', name: 'heart' }, start: 0, src_in: 0, src_out: 3_000_000 } },
    { op: 'add_track', kind: 'effect', id: 'tfx' },
    { op: 'add_clip', track: 'tfx', clip: { id: 'wfx', source: { type: 'effect', name: 'bokeh' }, start: 0, src_in: 0, src_out: 3_000_000 } },
    { op: 'add_clip', track: 'tP', clip: { id: 'wart', source: { type: 'text', text: '花字', word_art: 'gold' }, start: 30_000_000, src_in: 0, src_out: 3_000_000 } },
    { op: 'set', clip: 'v3', path: '/visual/legacy_filter', value: [['contrast', 1.5], ['saturate', 1.8]] },
  ]));
  for (const id of ['', 'v1', 'v3', 'wimg', 'wst', 'wart', 'x1', 's1', 'a1', 'wfx']) {
    await ed(page, `(e) => { const c = e.store.state.project.tracks.flatMap((t) => t.clips).find((c) => c.id === '${id}'); e.store.set({ selection: c ? [c.id] : [], playhead: c ? c.start + 100000 : 0 }); }` as unknown as (e: Win['__ed']) => void);
    await page.waitForTimeout(50);
    await walkAll(page);
  }
  const { steps, rejected, first } = await ed(page, (e) => ({ steps: e.backend.steps, rejected: e.backend.rejected, first: e.backend.first }));
  const tried = await page.evaluate(() => (window as unknown as { __ed: { backend: { featureCalls: { name: string }[]; featureRejected: { message: string }[] } } }).__ed.backend);
  expect(tried.featureRejected.map((r) => r.message)).toEqual([]);
  expect(tried.featureCalls.filter((c) => c.name === 'yunxin.voice-try').length).toBeGreaterThanOrEqual(22);
  writeFileSync(OUT, JSON.stringify({ note: '属性面板点遍后收下的每一批改动（tests/contract.spec.ts 生成），contract 测试拿去真 core 上重放', sources: sources(), project: first, steps: steps.map((ops) => ({ ops })) }, null, 1));
  const why = [...new Set(rejected.map((r) => r.message))];
  console.log(`收下 ${steps.length} 批，挡回 ${rejected.length} 批：\n${why.join('\n')}`);
  const effects = unboundEnds_.filter((x) => x.ops);
  writeFileSync(CONTROLS, JSON.stringify({ note: '属性面板每个滑块拉到两头写进字段的值（tests/contract.spec.ts 生成）；drawn.rs 拿去画，拉到头画面要变够。unbound：不绑字段的滑块拉到两头发的操作，drawn.rs 量转场真画了多长、倍速真把片段变了多长', sources: sources(), controls, unbound: effects }, null, 1));
  const short = coverage();
  console.log(`滑块 ${new Set(controls.map((c) => `${c.label}|${c.path}`)).size} 个（绑到字段表）；不绑字段、写明了换算的 ${new Set(unboundEnds_.map((x) => x.label)).size} 个（${[...new Set(unboundEnds_.map((x) => x.label))].join('、')}，两头共 ${unboundEnds_.length} 次）；不绑字段、也没写换算的：${[...unbound].join('、') || '无'}`);
  expect(why).toEqual([]);
  expect(short).toEqual([]);
  expect(unboundBad(unboundEnds_, true)).toEqual([]);
  expect([...unbound], '不绑字段的滑块要在 tests/contract.spec.ts 的 UNBOUND 里写明拉到两头该发什么').toEqual([]);
  expect([...new Set(unboundEnds_.map((x) => x.label))].sort()).toEqual(Object.keys(UNBOUND).sort());
});

test('关卡自检：新滑块单位写小了（色相写成 −1…1，字段要 ±180 度）抓得到，写了原因的放过', () => {
  const hue = { t: 'num', ...rangeOf('clip', { source: { type: 'video' } }, '/visual/adjust/hue') };
  expect([hue.min, hue.max]).toEqual([-180, 180]);
  const c: Ctl = { label: '色相', scope: 'clip', kind: 'video', path: '/visual/adjust/hue', base: 0, vMin: -1, vMax: 1, range: hue };
  expect(coverage([c]).join()).toMatch(/盖不满/);
  expect(coverage([{ ...c, narrow: '试的' }])).toEqual([]);
  expect(coverage([{ ...c, vMin: -180, vMax: 180, narrow: '试的' }]).join()).toMatch(/其实盖满了/);
});

test('关卡自检：不绑字段的滑块单位写错（转场时长秒换微秒写成 ×1000）抓得到', () => {
  const ok: Unb = { label: '转场时长', end: 'max', shown: 0.5, sent: 500_000, want: UNBOUND['转场时长']!.want(0.5), tol: UNBOUND['转场时长']!.tol, how: '' };
  expect(unboundBad([ok])).toEqual([]);
  expect(unboundBad([{ ...ok, sent: 500 }]).join()).toMatch(/写的是 500，应该是 500000/);
  expect(unboundBad([{ ...ok, label: '力度', sent: 50, want: UNBOUND['力度']!.want(50), tol: UNBOUND['力度']!.tol }]).join()).toMatch(/力度/);
});

test('engine 功能按钮发的输入照 engine 读的（踩点每几拍是数、配乐变小、还原原声、调成一样响）', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1400 });
  await page.goto('/?sel=a1&t=1');
  await page.locator('[data-clip-id="v1"]').waitFor();
  const props = page.getByTestId('props');
  const run = async (section: string, button: string) => {
    const s = props.locator(`[data-section="${section}"]`);
    if (await s.locator('.ed-sec-title[aria-expanded=false]').count()) await s.locator('.ed-sec-title').click();
    await s.getByRole('button', { name: button }).click();
    await expect(page.getByTestId('runbar')).toHaveCount(0, { timeout: 10_000 });
  };
  await run('beats', '每两拍');
  await run('duck', '有人说话时变小');
  await run('denoise', '还原原声');
  await run('even', '调到标准响度');
  const pv = await page.evaluate(() => (window as unknown as { __ed: { backend: { pv: string[] } } }).__ed.backend.pv.filter((x) => x.startsWith('feature ')));
  expect(pv).toEqual([
    'feature yunxin.beats {"clip":"a1","every":2}',
    'feature yunxin.duck {"clips":["a1"]}',
    'feature yunxin.voice {"clips":["a1"],"mode":"off"}',
    'feature yunxin.even {"clips":["a1"]}',
  ]);
});
