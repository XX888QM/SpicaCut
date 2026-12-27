import { expect, test, type Page } from '@playwright/test';
import { recording, sources } from '../sources';
import { FEATURES } from '../contract.gen.ts';
import { writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const OUT = recording('timeline-ops.json');
type Clip = { id: string; start: number; src_in: number; src_out: number; source: { type: string; text?: string }; visual?: { transform: { rotation: number } } };
type Track = { id: string; main?: boolean; kind: string; clips: Clip[] };
type Ed = {
  store: { state: { project: { tracks: Track[]; markers?: { at: number; label: string }[]; cover?: { at: number; text?: string } }; playhead: number; playing: boolean; zoom: number; selection: string[]; loop: boolean }; apply: (ops: unknown[]) => Promise<void>; seek: (t: number) => void; set: (s: unknown) => void };
  backend: { log: unknown[][]; pv: string[]; exportCover?: unknown; reveal?: unknown; pickMedia?: unknown };
};
type Rec = { name: string; before: unknown; ops: { op: string }[] };
const ed = <T,>(page: Page, f: (e: Ed) => T) => page.evaluate(`(${f.toString()})(window.__ed)`) as Promise<T>;
const run = (page: Page, code: string) => page.evaluate(code);
const S = 1_000_000;

type Opts = { menu?: boolean; record?: 'ok' | 'denied'; loop?: boolean; quads?: boolean };
async function open(page: Page, opts: Opts = {}, query = '') {
  await page.addInitScript(({ menu, record, loop, quads }: Opts) => {
    const w = window as unknown as Record<string, unknown>;
    let cur: { store: { state: { project: unknown } }; backend: Record<string, unknown> } | undefined;
    w.__rec = [];
    Object.defineProperty(window, '__ed', {
      configurable: true, get: () => cur,
      set(v: typeof cur) {
        cur = v;
        const apply = (v!.backend.apply as (ops: unknown[]) => Promise<unknown>).bind(v!.backend);
        v!.backend.apply = (ops: unknown[]) => { (w.__rec as unknown[]).push({ name: w.__step ?? '?', before: structuredClone(v!.store.state.project), ops: structuredClone(ops) }); return apply(ops); };
        if (menu) v!.backend.onMenu = (cb: (a: string) => void) => { w.__menu = cb; return () => {}; };
        const calls: unknown[] = (w.__calls = []) as unknown[];
        if (record) v!.backend.record = {
          start: async () => { calls.push('start'); if (record === 'denied') throw { code: 'denied', message: '麦克风没给权限：去「系统设置 → 隐私与安全性 → 麦克风」打开SpicaCut' }; return '/x/assets/录音/录音 1.wav'; },
          stop: async () => { calls.push('stop'); return { path: '/x/assets/录音/录音 1.wav', clip: 'v2' }; },
        };
        const pv = v!.backend.preview as Record<string, unknown> | undefined;
        if (loop && pv) pv.loop = async (on: boolean, range?: [number, number]) => { calls.push(['loop', on, range ?? null]); };
        if (quads && pv) pv.layersAt = async (t: number) => { calls.push(['layers', t]); return (w.__quads ?? []) as unknown; };
      },
    });
  }, opts);
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto(`/${query}`);
  await page.locator('[data-clip-id="v1"]').waitFor();
}
const step = (page: Page, name: string) => run(page, `window.__step = ${JSON.stringify(name)}`);
const recs = (page: Page) => page.evaluate(() => (window as unknown as { __rec: Rec[] }).__rec);
async function nth(page: Page, n: number) {
  await expect.poll(async () => (await recs(page)).length).toBeGreaterThanOrEqual(n);
  return (await recs(page))[n - 1]!.ops as Record<string, unknown>[];
}
const select = (page: Page, ids: string[], t?: number) => run(page, `window.__ed.store.set({ selection: ${JSON.stringify(ids)}${t !== undefined ? `, playhead: ${t}` : ''} })`);
const toast = async (page: Page) => (await page.locator('.ed-toast').allTextContents()).join(' ');

const keep: Rec[] = [];
const REPLAY: Record<string, boolean> = { 波纹删除: false, 挪一帧: false, 换轨新开: false, 声音换新轨: false, 粘贴: true, 副本: true, 菜单分割: false, 分离音频: true, 复合: false, 解开复合: false, 替换素材: false, 改标题: false, 改字幕: false, 拖字幕: false, 点了拖: false };
Object.assign(REPLAY, {
  Q裁剪: false, W裁剪: false, 拖边: false, 拖边主轨: false, 定格: true, 倒放: false, 旋转: false, 再旋转: false,
  锁轨: false, 隐藏轨: false, 关声音: false, 独奏: false, 停用: false, 编组: false, 解除编组: false,
  加标记: false, 关磁吸: false, 没磁吸删: false, 开磁吸补齐: false, 联动: false,
});
Object.assign(REPLAY, { 新建时间线: false, 切时间线: false, 改时间线名: false, 复制时间线: false, 换时间线顺序: false, 放进时间线: true, 拖页签放进来: true, 双击切过去: false, 删时间线: false });
const VIEW = (p: { tracks: { id: string; clips: { id: string; start: number; src_in: number; src_out: number; len?: number; speed?: { constant?: number }; source: { type: string } }[] }[]; markers?: { id: string; at: number; label?: string }[] }, at: string): unknown => {
  if (at === '#markers') return (p.markers ?? []).map((m) => [m.at, m.label ?? '', m.id]).sort((a, b) => (a[0] as number) - (b[0] as number));
  const m = /^(clip|track):([^/#]+)(.*)$/.exec(at);
  let o: unknown = p, rest = at;
  if (m) { o = m[1] === 'clip' ? p.tracks.flatMap((t) => t.clips).find((c) => c.id === m[2]) : p.tracks.find((t) => t.id === m[2]); rest = m[3]!; }
  if (rest === '#spans') return (o as (typeof p.tracks)[number]).clips.map((c) => [c.start, c.start + (c.len ?? Math.round((c.src_out - c.src_in) / (c.speed?.constant ?? 1))), c.source.type]).sort((a, b) => (a[0] as number) - (b[0] as number));
  const v = rest.split('/').slice(1).reduce<unknown>((x, k) => (x == null ? undefined : (x as Record<string, unknown>)[k]), o);
  return v === undefined ? null : v;
};
type Look = { at: string; want?: unknown; same?: string };
const LOOKS: Record<string, Look[]> = {};
async function shows(page: Page, name: string, ats: string[], same: [string, string][] = []) {
  await expect.poll(async () => (await recs(page)).some((r) => r.name === name)).toBe(true);
  await page.waitForTimeout(100);
  const got = await page.evaluate(`${JSON.stringify([...ats, ...same.flat()])}.map((at) => (${VIEW.toString()})(window.__ed.store.state.project, at))`) as unknown[];
  for (const [i, [a]] of same.entries()) expect(got[ats.length + i * 2], `${name}：${a}`).not.toBeNull();
  for (const [i, [, b]] of same.entries()) expect(got[ats.length + i * 2 + 1]).toEqual(got[ats.length + i * 2]);
  LOOKS[name] = [...ats.map((at, i) => ({ at, want: got[i] })), ...same.map(([at, other]) => ({ at, same: other }))];
  return got.slice(0, ats.length);
}
async function save(page: Page) {
  for (const r of await recs(page)) if (r.name in REPLAY) keep.push({ ...r, ...(REPLAY[r.name] ? { more: true } : {}), ...(LOOKS[r.name] ? { look: LOOKS[r.name] } : {}) });
}
test.afterAll(() => {
  const missing = Object.keys(REPLAY).filter((n) => !keep.some((r) => r.name === n));
  if (missing.length) return console.log(`只跑了一部分，ops.json 不更新（缺 ${missing.join('、')}）`);
  writeFileSync(OUT, JSON.stringify({ sources: sources(), note: 'harness tests/timeline-b3.spec.ts 录的：时间线、播放器发的每一批和发之前的草稿；harness/contract 拿去真 core 上重放（跟属性面板的 payloads.json 同一道关）', records: keep }, null, 1));
});

test('封面：用播放头这一帧、写字、存进草稿再打开', async ({ page }) => {
  await open(page);
  await ed(page, (e) => { e.store.seek(5_000_000); e.backend.reveal = async (p: string) => { (window as unknown as Record<string, unknown>).__revealed = p; }; });
  await page.getByTestId('cover').click();
  const panel = page.getByTestId('cover-designer');
  await expect(panel).toBeVisible();
  await panel.locator('[data-words=title]').click();
  await page.getByTestId('cover-text').fill('租车省钱的 3 个办法');
  await page.getByTestId('cover-save').click();
  await expect(panel.getByRole('status')).toContainText('封面存好了');
  const sent = await run(page, 'window.__ed.backend.featureCalls.at(-1)') as { name: string; input: { cover: { designs: { background: { at: number } }[] } } };
  expect(sent).toMatchObject({ name: 'yunxin.cover-save', input: { cover: { main: 0, designs: [{ layers: [{ source: { type: 'text', text: '租车省钱的 3 个办法' } }] }] } } });
  expect(Math.abs(sent.input.cover.designs[0]!.background.at - 5 * S)).toBeLessThan(40_000);
  await panel.getByRole('button', { name: '在访达里显示' }).click();
  expect(await run(page, 'window.__revealed')).toContain('封面-');
  await panel.getByRole('button', { name: '关掉' }).click();
  await page.getByTestId('cover').click();
  await expect(page.getByTestId('cover-layers')).toContainText('租车省钱的 3 个办法');
});

test('音乐上的节拍点读踩点打的“节拍”标记；没有录音命令时不显示录音按钮；裁剪不再弹“还在做”', async ({ page }) => {
  await open(page);
  await ed(page, (e) => e.store.apply([{ op: 'add_marker', at: 1_500_000, label: '节拍' }, { op: 'add_marker', at: 2_000_000, label: '节拍' }, { op: 'add_marker', at: 2_500_000, label: '我的标记' }]));
  await expect(page.locator('.ed-row[data-track="tA"] .ed-beat')).toHaveCount(2);
  await expect(page.locator('.ed-row[data-track="tM"] .ed-beat')).toHaveCount(0);
  await expect(page.getByRole('button', { name: '录音' })).toHaveCount(0);
  await page.locator('[data-clip-id="v2"]').click();
  await page.getByRole('toolbar', { name: '时间线工具' }).getByRole('button', { name: '裁剪', exact: true }).click();
  await expect(page.locator('[data-section="crop"]')).toBeVisible();
  await page.waitForTimeout(200);
  expect(await toast(page)).not.toMatch(/crop|还在做/);
});

test('小键位：⇧Delete 波纹删除、⌥←→ 挪一帧、⌥↑↓ 换轨、Home/End、⇧Z 与 ⌘0 整片、⌘± 缩放', async ({ page }) => {
  await open(page);
  await select(page, ['x2']);
  await step(page, '挪一帧');
  await page.keyboard.press('Alt+ArrowRight');
  expect(await nth(page, 1)).toEqual([{ op: 'move', clip: 'x2', start: 9 * S + 33_333 }]);
  await select(page, ['v3']);
  await page.keyboard.press('Alt+ArrowLeft');
  await expect(page.locator('.ed-toast')).toContainText('磁吸');
  await select(page, ['x3']);
  await step(page, '换轨新开');
  await page.keyboard.press('Alt+ArrowUp');
  const up = await nth(page, 2);
  expect(up[0]).toMatchObject({ op: 'add_track', kind: 'text' });
  expect(up[1]).toMatchObject({ op: 'move', clip: 'x3', start: 12.6 * S, track: up[0]!.id });
  await select(page, ['a1']);
  await step(page, '声音换新轨');
  await page.keyboard.press('Alt+ArrowDown');
  const down = await nth(page, 3);
  expect(down[0]).toMatchObject({ op: 'add_track', kind: 'audio' });
  expect(down[0]).not.toHaveProperty('at');
  await select(page, ['x4']);
  await step(page, '波纹删除');
  await page.keyboard.press('Shift+Delete');
  expect(await nth(page, 4)).toEqual([{ op: 'delete', clips: ['x4'], ripple: true }]);
  await page.keyboard.press('End');
  const end = await ed(page, (e) => Math.max(...e.store.state.project.tracks.flatMap((t) => t.clips.map((c) => c.start + (c.src_out - c.src_in)))));
  await expect.poll(() => ed(page, (e) => e.store.state.playhead)).toBe(end);
  await page.keyboard.press('Home');
  await expect.poll(() => ed(page, (e) => e.store.state.playhead)).toBe(0);
  const z0 = await ed(page, (e) => e.store.state.zoom);
  await page.keyboard.press('Meta+Equal');
  await expect.poll(() => ed(page, (e) => e.store.state.zoom)).toBeCloseTo(z0 * 1.4, 3);
  await page.keyboard.press('Meta+Minus');
  await expect.poll(() => ed(page, (e) => e.store.state.zoom)).toBeCloseTo(z0, 3);
  const w = await page.getByTestId('lanes').evaluate((el) => el.clientWidth);
  const fit = (w - 24) / (end / S);
  await page.keyboard.press('Meta+Equal');
  await page.keyboard.press('Shift+KeyZ');
  await expect.poll(() => ed(page, (e) => e.store.state.zoom)).toBeCloseTo(fit, 3);
  await page.keyboard.press('Meta+Equal');
  await page.keyboard.press('Meta+Digit0');
  await expect.poll(() => ed(page, (e) => e.store.state.zoom)).toBeCloseTo(fit, 3);
  await save(page);
});

test('缩小时间线的第一帧就显示片段，标尺和播放头跟上滚动位置', async ({ page }) => {
  await open(page);
  await ed(page, e => e.store.set({ zoom: 300, playhead: 0 }));
  const lanes = page.getByTestId('lanes');
  await expect.poll(() => lanes.evaluate(el => el.scrollWidth)).toBeGreaterThan(8000);
  await lanes.evaluate(el => { el.scrollLeft = el.scrollWidth; });
  await expect.poll(() => page.locator('.ed-playhead-knob').evaluate(el => -new DOMMatrix(getComputedStyle(el).transform).m41)).toBeGreaterThan(5000);
  const first = await ed(page, e => new Promise<{ visible: boolean; offset: number; tick: number }>(resolve => {
    const lanes = document.querySelector<HTMLElement>('[data-testid=lanes]')!;
    const observer = new MutationObserver(() => {
      observer.disconnect();
      const knob = document.querySelector('.ed-playhead-knob')!;
      resolve({
        visible: !!lanes.querySelector('[data-clip-id="v1"]'),
        tick: parseFloat(document.querySelector<HTMLElement>('.ed-tick-major')!.style.left),
        offset: lanes.scrollLeft + new DOMMatrix(getComputedStyle(knob).transform).m41,
      });
    });
    observer.observe(lanes.querySelector('.ed-tl-content')!, { attributes: true, attributeFilter: ['style'] });
    e.store.set({ zoom: 4 });
  }));
  expect(first.visible).toBe(true);
  expect(first.tick).toBe(0);
  expect(Math.abs(first.offset)).toBeLessThanOrEqual(1);
});

test('拖过时间线右边界，标尺和播放头随轨道滚动', async ({ page }) => {
  await open(page);
  await ed(page, e => e.store.set({ zoom: 10, playhead: 0 }));
  const lanes = page.getByTestId('lanes');
  await expect.poll(() => lanes.evaluate(el => el.scrollWidth - el.clientWidth)).toBe(0);
  const clip = (await lanes.locator('[data-clip-id="v1"]').boundingBox())!;
  const box = (await lanes.boundingBox())!;
  const x = clip.x + clip.width / 2, y = clip.y + clip.height / 4;
  await page.mouse.move(x, y);
  await page.mouse.down();
  try {
    await page.mouse.move(x + 6, y);
    await page.mouse.move(box.x + box.width - 2, y);
    await expect.poll(() => lanes.evaluate(el => el.scrollLeft)).toBeGreaterThan(20);
    await page.mouse.move(box.x + box.width - 55, y);
    await expect.poll(() => lanes.evaluate(el => {
      const knob = document.querySelector('.ed-playhead-knob')!;
      const tick = document.querySelector<HTMLElement>('.ed-tick-major')!;
      const [m, s] = tick.textContent!.split(':').map(Number);
      const ruler = (m! * 60 + s!) * 10 - parseFloat(tick.style.left);
      return Math.max(Math.abs(el.scrollLeft - ruler), Math.abs(el.scrollLeft + new DOMMatrix(getComputedStyle(knob).transform).m41));
    })).toBeLessThanOrEqual(1);
  } finally {
    await page.keyboard.press('Escape');
    await page.mouse.up();
  }
});

test('⌘C ⌘V 贴到播放头（原样的片段 JSON）、⌘D 副本', async ({ page }) => {
  await open(page);
  await select(page, ['x5'], 3 * S);
  await page.keyboard.press('Meta+KeyC');
  await expect(page.locator('.ed-toast')).toContainText('拷了 1 段');
  await step(page, '粘贴');
  await page.keyboard.press('Meta+KeyV');
  const paste = await nth(page, 1);
  expect(paste).toHaveLength(1);
  expect(paste[0]).toMatchObject({ op: 'paste', track: 'tT', at: 3 * S, clips: [{ id: 'x5', source: { type: 'text', text: '取车先拍照' } }] });
  await select(page, ['x6', 'x1']);
  await step(page, '副本');
  await page.keyboard.press('Meta+KeyD');
  expect(await nth(page, 2)).toEqual([{ op: 'duplicate', clips: ['x6', 'x1'] }]);
  await save(page);
});

test('软件里（有原生菜单）：⌘B ⌘= ⌘− ⌘0 只由菜单做一次，keydown 不管；点菜单也一样', async ({ page }) => {
  await open(page, { menu: true });
  await select(page, ['v2'], 5 * S);
  const z0 = await ed(page, (e) => e.store.state.zoom);
  for (const k of ['Meta+KeyB', 'Meta+Equal', 'Meta+Minus', 'Meta+Digit0']) await page.keyboard.press(k);
  await page.waitForTimeout(300);
  expect(await recs(page)).toHaveLength(0);
  expect(await ed(page, (e) => e.store.state.zoom)).toBe(z0);
  await step(page, '菜单分割');
  await run(page, "window.__menu('split')");
  expect(await nth(page, 1)).toEqual([{ op: 'split', clip: 'v2', at: 5 * S }]);
  await page.waitForTimeout(200);
  expect(await recs(page)).toHaveLength(1);
  await run(page, "window.__menu('zoom_in')");
  await expect.poll(() => ed(page, (e) => e.store.state.zoom)).toBeCloseTo(z0 * 1.4, 3);
  await run(page, "window.__menu('zoom_out')");
  await expect.poll(() => ed(page, (e) => e.store.state.zoom)).toBeCloseTo(z0, 3);
  await run(page, "window.__menu('zoom_fit')");
  await expect.poll(() => ed(page, (e) => e.store.state.zoom)).not.toBeCloseTo(z0, 3);
  await page.keyboard.press('KeyB');
  await expect(page.locator('.ed-tl')).toHaveAttribute('data-tool', 'split');
  await save(page);
});

test('右键：分离音频、做成复合片段、解开、替换素材', async ({ page }) => {
  await open(page);
  await ed(page, (e) => {
    (e.backend as Record<string, unknown>).pickMedia = async () => ({ path: '/Users/x/Movies/新拍的.mp4', kind: 'video', duration: 60_000_000 });
    return e.store.apply([{ op: 'add_track', kind: 'video', id: 'tK' }, { op: 'add_clip', track: 'tK', clip: { id: 'k1', name: '复合', start: 0, src_in: 0, src_out: 2_000_000, source: { type: 'compound', tracks: [{ id: 'ki', kind: 'video', clips: [{ id: 'kc', source: { type: 'solid', color: '#ff0000' }, start: 0, src_in: 0, src_out: 2_000_000 }] }] } } }]);
  });
  const menu = async (id: string, item: string) => {
    await page.locator(`[data-clip-id="${id}"]`).first().click({ button: 'right' });
    await page.getByTestId('clip-menu').getByRole('menuitem', { name: item }).click();
  };
  const n0 = (await recs(page)).length;
  await step(page, '分离音频');
  await menu('v2', '分离音频');
  expect(await nth(page, n0 + 1)).toEqual([{ op: 'detach_audio', clip: 'v2' }]);
  await step(page, '复合');
  await menu('v4', '做成复合片段');
  expect(await nth(page, n0 + 2)).toEqual([{ op: 'make_compound', clips: ['v4'] }]);
  await step(page, '解开复合');
  await menu('k1', '解开复合片段');
  expect(await nth(page, n0 + 3)).toEqual([{ op: 'break_compound', clip: 'k1' }]);
  await step(page, '替换素材');
  await menu('v5', '替换素材…');
  expect(await nth(page, n0 + 4)).toEqual([{ op: 'replace_source', clip: 'v5', source: { type: 'video', path: '/Users/x/Movies/新拍的.mp4', duration: 60_000_000 } }]);
  await page.locator('[data-clip-id="x2"]').click({ button: 'right' });
  await expect(page.getByTestId('clip-menu').getByRole('menuitem', { name: '分离音频' })).toHaveCount(0);
  await save(page);
});

test('循环、入点播到出点（样机用本地时钟走）', async ({ page }) => {
  await open(page);
  await ed(page, (e) => e.store.seek(2_000_000));
  await page.keyboard.press('KeyI');
  await ed(page, (e) => e.store.seek(2_600_000));
  await page.keyboard.press('KeyO');
  await page.keyboard.press('Slash');
  await expect.poll(() => ed(page, (e) => e.store.state.playing), { timeout: 3000 }).toBe(true);
  await expect.poll(() => ed(page, (e) => e.store.state.playing), { timeout: 3000 }).toBe(false);
  const stop = await ed(page, (e) => e.store.state.playhead);
  expect(stop).toBeGreaterThanOrEqual(2.58 * S);
  expect(stop).toBeLessThan(2.7 * S);
  await page.keyboard.press('Meta+KeyL');
  await expect(page.getByTestId('loop')).toHaveAttribute('aria-pressed', 'true');
  await ed(page, (e) => e.store.seek(2_300_000));
  await page.keyboard.press('Space');
  const seen: number[] = [];
  for (let i = 0; i < 30; i++) { seen.push(await ed(page, (e) => e.store.state.playhead)); await page.waitForTimeout(50); }
  expect(await ed(page, (e) => e.store.state.playing)).toBe(true);
  expect(Math.max(...seen)).toBeLessThan(2.7 * S);
  expect(seen.some((t, i) => i > 0 && t < seen[i - 1]! - 0.2 * S)).toBe(true);
  await page.keyboard.press('Space');
});

test('播放器：点画面选层、白框按真实大小和角度、双击改字、拖字幕改整轨位置', async ({ page }) => {
  await open(page);
  await step(page, '准备');
  await ed(page, (e) => e.store.apply([{ op: 'set', clip: 'x1', path: '/visual/transform/y', value: -600 }]));
  await ed(page, (e) => { e.store.seek(1_000_000); e.store.set({ selection: [] }); });
  const st = (await page.getByTestId('stage').boundingBox())!;
  const k = Math.max(st.width / 1080, st.height / 1920);
  await page.mouse.click(st.x + st.width / 2, st.y + (960 - 600) * k);
  await expect.poll(() => ed(page, (e) => e.store.state.selection)).toEqual(['x1']);
  await page.mouse.click(st.x + st.width / 2, st.y + 40 * k);
  await expect.poll(() => ed(page, (e) => e.store.state.selection)).toEqual(['v1']);
  await page.mouse.click(st.x + st.width / 2, st.y + st.height / 2);
  await expect.poll(() => ed(page, (e) => e.store.state.selection)).toEqual(['s1']);
  const f = (await page.getByTestId('sel-frame').boundingBox())!;
  expect(f.width / k).toBeGreaterThan(560);
  expect(f.width / k).toBeLessThan(800);
  expect(f.height / k).toBeLessThan(120);
  await step(page, '拖字幕');
  await page.mouse.move(f.x + f.width / 2, f.y + f.height / 2);
  await page.mouse.down();
  await page.mouse.move(f.x + f.width / 2, f.y + f.height / 2 + 50, { steps: 5 });
  await page.mouse.up();
  const drag = (await recs(page)).filter((r) => r.name === '拖字幕').at(-1)!.ops;
  expect(drag).toEqual([{ op: 'set_track', track: 'tC', path: '/caption_style/transform/y', value: Math.round(50 / k) }]);
  await step(page, '改标题');
  await page.mouse.dblclick(st.x + st.width / 2, st.y + (960 - 600) * k);
  await page.getByTestId('text-edit').fill('租车省钱看这里');
  await page.getByTestId('text-edit').press('Enter');
  await expect.poll(async () => (await recs(page)).filter((r) => r.name === '改标题').map((r) => r.ops).at(-1)).toEqual([{ op: 'set', clip: 'x1', path: '/source/text', value: '租车省钱看这里' }]);
  await step(page, '改字幕');
  const cy = await ed(page, (e) => 960 + Number((e.store.state.project.tracks.find((t) => t.id === 'tC') as unknown as { caption_style: { transform: { y: number } } }).caption_style.transform.y));
  await page.mouse.dblclick(st.x + st.width / 2, st.y + cy * k);
  await page.getByTestId('text-edit').fill('大家好');
  await page.getByTestId('text-edit').blur();
  await expect.poll(async () => (await recs(page)).filter((r) => r.name === '改字幕').map((r) => r.ops).at(-1)).toEqual([{ op: 'edit_cue', clip: 's1', text: '大家好' }]);
  await step(page, '准备');
  await ed(page, (e) => e.store.apply([{ op: 'set', clip: 'v4', path: '/visual/transform/rotation', value: 90 }, { op: 'set', clip: 'v4', path: '/visual/transform/scale_x', value: 0.5 }, { op: 'set', clip: 'v4', path: '/visual/transform/scale_y', value: 0.5 }]));
  await ed(page, (e) => { e.store.seek(12_000_000); e.store.set({ selection: [] }); });
  await step(page, '点了拖');
  await page.mouse.move(st.x + 200 * k, st.y + 760 * k);
  await page.mouse.down();
  await page.mouse.move(st.x + 200 * k + 30, st.y + 760 * k, { steps: 4 });
  await page.mouse.up();
  await expect.poll(async () => (await recs(page)).filter((x) => x.name === '点了拖').length).toBe(1);
  const moved = (await recs(page)).find((x) => x.name === '点了拖')!.ops as { op: string; clip: string; path: string; value: number }[];
  expect(moved).toMatchObject([{ op: 'set', clip: 'v4', path: '/visual/transform/x' }]);
  expect(Math.abs(moved[0]!.value - 30 / k)).toBeLessThan(2.5);
  expect(await ed(page, (e) => e.store.state.selection)).toEqual(['v4']);
  const r = (await page.getByTestId('sel-frame').boundingBox())!;
  expect(Math.abs(r.width - st.height / 2)).toBeLessThan(2);
  expect(Math.abs(r.height - st.width / 2)).toBeLessThan(2);
  await save(page);
});

test('打码“框一块”：片段转过 90°，框换到片段自己的画面上算', async ({ page }) => {
  await open(page);
  await ed(page, (e) => e.store.apply([{ op: 'set', clip: 'v4', path: '/visual/transform/rotation', value: 90 }, { op: 'set', clip: 'v4', path: '/visual/transform/scale_x', value: 0.5 }, { op: 'set', clip: 'v4', path: '/visual/transform/scale_y', value: 0.5 }]));
  await ed(page, (e) => { e.store.seek(12_000_000); e.store.set({ boxFor: 'v4' }); });
  const st = (await page.getByTestId('stage').boundingBox())!;
  const k = st.width / 1080, cx = st.x + st.width / 2, cy = st.y + st.height / 2;
  await page.mouse.move(cx - 470 * k, cy - 260 * k);
  await page.mouse.down();
  await page.mouse.move(cx - 200 * k, cy, { steps: 3 });
  await page.mouse.move(cx - 10 * k, cy + 260 * k, { steps: 3 });
  await page.mouse.up();
  await expect.poll(() => ed(page, (e) => e.backend.pv.find((x) => x.startsWith('feature yunxin.pic-mask')) ?? '')).toContain('"kind":"box"');
  const input = JSON.parse((await ed(page, (e) => e.backend.pv.find((x) => x.startsWith('feature yunxin.pic-mask'))!)).replace('feature yunxin.pic-mask ', '')) as { box: { x: number; y: number; w: number; h: number } };
  expect(input.box.x).toBeLessThan(0.05);
  expect(input.box.w).toBeGreaterThan(0.9);
  expect(Math.abs(input.box.y - 0.51)).toBeLessThan(0.03);
  expect(Math.abs(input.box.h - 0.48)).toBeLessThan(0.03);
});

test('铺满窗口看：播放器盖满窗口、别的面板不画，Esc 退出', async ({ page }) => {
  await open(page, {}, '?native=1');
  await page.getByTestId('big').click();
  const b = (await page.getByTestId('player').boundingBox())!;
  expect([b.x, b.y, b.width, b.height]).toEqual([0, 0, 1440, 900]);
  expect(await page.evaluate(() => 'yxBig' in document.documentElement.dataset)).toBe(true);
  expect(await page.locator('.hx-timeline').evaluate((el) => getComputedStyle(el).visibility)).toBe('hidden');
  await expect.poll(() => page.evaluate(() => (window as unknown as { __stageRect: DOMRect }).__stageRect.height)).toBeGreaterThan(780);
  await page.keyboard.press('Escape');
  await expect.poll(async () => (await page.getByTestId('player').boundingBox())!.width).toBeLessThan(1000);
  expect(await page.evaluate(() => 'yxBig' in document.documentElement.dataset)).toBe(false);
});

test('录音：点了开始、按钮变成“停 0:01”在走、再点停下放好选中；麦克风不让用说外壳的原话', async ({ page }) => {
  await open(page, { record: 'ok' });
  await page.getByTestId('record').click();
  const stop = page.getByTestId('record-stop');
  await expect(stop).toHaveText(/停 0:00/);
  await expect(stop).toHaveText(/停 0:01/, { timeout: 3000 });
  await stop.click();
  await expect(page.getByTestId('record')).toBeVisible();
  expect(await run(page, 'window.__calls')).toEqual(['start', 'stop']);
  expect(await ed(page, (e) => e.store.state.selection)).toEqual(['v2']);
  await expect(page.locator('.ed-toast')).toContainText('录好了');
});

test('录音：麦克风不让用', async ({ page }) => {
  await open(page, { record: 'denied' });
  await page.getByTestId('record').click();
  await expect(page.locator('.ed-toast')).toContainText('系统设置 → 隐私与安全性 → 麦克风');
  await expect(page.getByTestId('record')).toBeVisible();
  await expect(page.getByTestId('record-stop')).toHaveCount(0);
});

test('循环交给播放器（preview_loop）：界面不再自己跳回去；入出点变了跟着改；“/” 照样到出点停', async ({ page }) => {
  await open(page, { loop: true }, '?native=1');
  await page.keyboard.press('Meta+KeyL');
  await ed(page, (e) => e.store.seek(2_000_000));
  await page.keyboard.press('KeyI');
  await ed(page, (e) => e.store.seek(2_400_000));
  await page.keyboard.press('KeyO');
  await expect.poll(() => run(page, 'window.__calls')).toEqual([['loop', true, null], ['loop', true, [2_000_000, 24_900_000]], ['loop', true, [2_000_000, 2_400_000]]]);
  await ed(page, (e) => e.store.seek(2_200_000));
  await page.waitForTimeout(400);
  const before = await ed(page, (e) => e.backend.pv.length);
  await page.getByTestId('play').click();
  await expect.poll(() => ed(page, (e) => e.store.state.playhead), { timeout: 4000 }).toBeGreaterThan(2_700_000);
  await page.getByTestId('play').click();
  expect((await ed(page, (e) => e.backend.pv.slice(0))).slice(before).filter((x) => x.startsWith('seek'))).toEqual([]);
  await page.keyboard.press('Meta+KeyL');
  await expect.poll(async () => ((await run(page, 'window.__calls')) as unknown[]).at(-1)).toEqual(['loop', false, null]);
  await page.keyboard.press('Slash');
  await expect.poll(() => ed(page, (e) => e.store.state.playing), { timeout: 3000 }).toBe(true);
  await expect.poll(() => ed(page, (e) => e.store.state.playing), { timeout: 4000 }).toBe(false);
  expect(Math.abs((await ed(page, (e) => e.store.state.playhead)) - 2_400_000)).toBeLessThan(120_000);
});

test('点转场记号：选中后一段，属性面板跳到转场页', async ({ page }) => {
  await open(page);
  await page.locator('.ed-row [data-clip-id="v3"] .ed-trans').click();
  expect(await ed(page, (e) => e.store.state.selection)).toEqual(['v3']);
  await expect(page.locator('[data-testid=props] .ed-tabs [role=tab][aria-selected=true]')).toHaveText(/转场/);
});

test('发给外壳的命令和参数名照合同（v2.1）：preview_loop、record_start/stop、export_cover', async ({ page }) => {
  await open(page);
  const file = fileURLToPath(new URL('../../backend-tauri.ts', import.meta.url));
  const got = await page.evaluate(async (url) => {
    const calls: unknown[] = [];
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = { invoke: async (cmd: string, args: unknown) => { calls.push([cmd, args]); return cmd === 'record_stop' ? { path: '/a.wav', clip: 'c9' } : cmd === 'export_cover' || cmd === 'record_start' ? '/a' : null; }, transformCallback: () => 0 };
    const m = await import( url) as { tauriBackend: (id: string, dir: string) => { preview: { loop: (on: boolean, r?: [number, number]) => Promise<void>; compare: (on: boolean, clip?: string) => Promise<void> }; record: { start(): Promise<string>; stop(): Promise<unknown> }; exportCover: (r: { at: number; title?: string; platform?: string }) => Promise<string>; coverWarnings: () => Promise<string[]> } };
    const b = m.tauriBackend('d1', '/x');
    await b.preview.loop(true, [1000.4, 2000.6]); await b.preview.loop(true); await b.preview.loop(false);
    await b.preview.compare(true, 'c1'); await b.preview.compare(true); await b.preview.compare(false, 'c1');
    await b.record.start(); await b.record.stop();
    await b.exportCover({ at: 3000000.2, title: '标题' }); await b.exportCover({ at: 0 }); await b.exportCover({ at: 0, platform: 'bilibili' }); await b.coverWarnings();
    return calls;
  }, `/@fs${encodeURI(file)}`);
  expect(got).toEqual([
    ['preview_loop', { id: 'd1', on: true, from_us: 1000, to_us: 2001 }],
    ['preview_loop', { id: 'd1', on: true }],
    ['preview_loop', { id: 'd1', on: false }],
    ['preview_compare', { id: 'd1', on: true, clip: 'c1' }],
    ['preview_compare', { id: 'd1', on: true }],
    ['preview_compare', { id: 'd1', on: false }],
    ['record_start', { id: 'd1' }],
    ['record_stop', { id: 'd1' }],
    ['export_cover', { id: 'd1', t_us: 3000000, title: '标题' }],
    ['export_cover', { id: 'd1', t_us: 0, title: '' }],
    ['export_cover', { id: 'd1', t_us: 0, title: '', platform: 'bilibili' }],
    ['export_cover_warnings', { id: 'd1' }],
  ]);
});

test('有 layers_at 时：白框、点画面选层都按外壳给的四个角（转 30° 的字，点它转出去的那个角也选得中）；拖的时候不一直要', async ({ page }) => {
  await open(page, { quads: true }, '?native=1');
  const rot = (cx: number, cy: number, w: number, h: number, deg: number) => {
    const a = (deg * Math.PI) / 180;
    return [[-w / 2, -h / 2], [w / 2, -h / 2], [w / 2, h / 2], [-w / 2, h / 2]].map(([x, y]) => [cx + x! * Math.cos(a) - y! * Math.sin(a), cy + x! * Math.sin(a) + y! * Math.cos(a)]);
  };
  await page.evaluate((q) => { (window as unknown as Record<string, unknown>).__quads = q; }, [{ id: 'v1', quad: [[0, 0], [1080, 0], [1080, 1920], [0, 1920]] }, { id: 'x1', quad: rot(540, 500, 400, 120, 30) }]);
  await ed(page, (e) => { e.store.seek(1_000_000); e.store.set({ selection: [] }); });
  await expect.poll(async () => ((await run(page, 'window.__calls')) as unknown[]).length).toBeGreaterThan(0);
  const st = (await page.getByTestId('stage').boundingBox())!, k = st.width / 1080;
  await page.mouse.click(st.x + 677 * k, st.y + 643 * k);
  await expect.poll(() => ed(page, (e) => e.store.state.selection)).toEqual(['x1']);
  const f = (await page.getByTestId('sel-frame').boundingBox())!;
  const q = rot(540, 500, 400, 120, 30), xs = q.map((p) => p[0]!), ys = q.map((p) => p[1]!);
  expect(Math.abs(f.width - (Math.max(...xs) - Math.min(...xs)) * k)).toBeLessThan(2);
  expect(Math.abs(f.height - (Math.max(...ys) - Math.min(...ys)) * k)).toBeLessThan(2);
  await page.mouse.click(st.x + 100 * k, st.y + 1500 * k);
  await expect.poll(() => ed(page, (e) => e.store.state.selection)).toEqual(['v1']);
  await page.mouse.click(st.x + 540 * k, st.y + 500 * k);
  await expect.poll(() => ed(page, (e) => e.store.state.selection)).toEqual(['x1']);
  await page.waitForTimeout(200);
  const n0 = ((await run(page, 'window.__calls')) as unknown[]).length;
  await page.mouse.move(st.x + 540 * k, st.y + 500 * k);
  await page.mouse.down();
  for (let i = 1; i <= 20; i++) await page.mouse.move(st.x + 540 * k + i * 3, st.y + 500 * k);
  const mid = (await page.getByTestId('sel-frame').boundingBox())!;
  expect(mid.x).toBeGreaterThan(f.x + 50);
  expect(((await run(page, 'window.__calls')) as unknown[]).length - n0).toBeLessThanOrEqual(1);
  await page.mouse.up();
  await expect.poll(async () => ((await run(page, 'window.__calls')) as unknown[]).length - n0).toBeGreaterThanOrEqual(1);
});

test('快捷键表 SHORTCUTS：按键照它分派、帮助页照它列；每个按法只归一行，⌘Z 有说明', async ({ page }) => {
  await open(page);
  const file = fileURLToPath(new URL('../../timeline/keys.ts', import.meta.url));
  const got = await page.evaluate(async (url) => {
    const m = await import( url) as { SHORTCUTS: { keys: string; does: string; group: string }[]; checkShortcuts: () => string[] };
    return { rows: m.SHORTCUTS, bad: m.checkShortcuts() };
  }, `/@fs${encodeURI(file)}`);
  expect(got.bad).toEqual([]);
  expect(got.rows.length).toBeGreaterThan(30);
  expect(got.rows).toContainEqual({ keys: '⌘Z / ⇧⌘Z', does: '撤销 / 重做', group: '剪辑' });
  expect(new Set(got.rows.map((r) => r.keys)).size).toBe(got.rows.length);
  for (const r of got.rows) expect(r.keys && r.does && r.group).toBeTruthy();
  const prevented = await page.evaluate(() => ['KeyS', 'KeyK'].map((code) => { const e = new KeyboardEvent('keydown', { code, metaKey: code === 'KeyS', bubbles: true, cancelable: true }); window.dispatchEvent(e); return e.defaultPrevented; }));
  expect(prevented).toEqual([false, true]);
});

const tb = (page: Page, name: string) => page.getByRole('toolbar', { name: '时间线工具' }).getByRole('button', { name, exact: true });
const clipOf = async (page: Page, id: string) => (await page.evaluate(`window.__ed.store.state.project.tracks.flatMap((t) => t.clips).find((c) => c.id === ${JSON.stringify(id)})`)) as Clip & { len?: number };
const endOf = (c: Clip & { len?: number }) => c.start + (c.len ?? c.src_out - c.src_in);
async function dragEdge(page: Page, id: string, edge: 'start' | 'end', dx: number) {
  const b = (await page.locator(`.ed-row [data-clip-id="${id}"] .ed-edge[data-edge="${edge}"]`).boundingBox())!;
  await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2);
  await page.mouse.down();
  await page.mouse.move(b.x + b.width / 2 + dx, b.y + b.height / 2, { steps: 6 });
  await page.mouse.up();
}
const rightMenu = async (page: Page, id: string, item: string) => {
  await page.locator(`.ed-row [data-clip-id="${id}"]`).click({ button: 'right' });
  await page.getByTestId('clip-menu').getByRole('menuitem', { name: item }).click();
};

test('老操作进重放：Q / W、拖边（文字轨、主轨）、定格、倒放、旋转 90° 两次', async ({ page }) => {
  await open(page);
  await select(page, ['v2'], 5 * S);
  await step(page, 'Q裁剪');
  await page.keyboard.press('KeyQ');
  expect(await nth(page, 1)).toEqual([{ op: 'trim', clip: 'v2', edge: 'start', to: 5 * S, ripple: true }]);
  await shows(page, 'Q裁剪', ['track:tM#spans', 'clip:v2/src_in']);
  const v4 = await clipOf(page, 'v4');
  await select(page, ['v4'], v4.start + S);
  await step(page, 'W裁剪');
  await page.keyboard.press('KeyW');
  expect(await nth(page, 2)).toEqual([{ op: 'trim', clip: 'v4', edge: 'end', to: v4.start + S, ripple: true }]);
  await shows(page, 'W裁剪', ['track:tM#spans', 'clip:v4/src_out']);
  await page.keyboard.press('KeyN');
  const x2 = await clipOf(page, 'x2');
  await step(page, '拖边');
  await dragEdge(page, 'x2', 'end', -30);
  const e1 = await nth(page, 3);
  expect(e1).toMatchObject([{ op: 'trim', clip: 'x2', edge: 'end' }]);
  expect(e1[0]).not.toHaveProperty('ripple');
  expect((e1[0]!.to as number)).toBeLessThan(endOf(x2));
  await shows(page, '拖边', ['track:tT#spans']);
  await step(page, '拖边主轨');
  await dragEdge(page, 'v5', 'start', 25);
  expect(await nth(page, 4)).toMatchObject([{ op: 'trim', clip: 'v5', edge: 'start' }]);
  await shows(page, '拖边主轨', ['track:tM#spans', 'clip:v5/src_in']);
  const v3 = await clipOf(page, 'v3');
  await select(page, ['v3'], v3.start + S);
  await step(page, '定格');
  await tb(page, '定格').click();
  expect(await nth(page, 5)).toEqual([{ op: 'freeze', clip: 'v3', at: v3.start + S }]);
  const [spans] = await shows(page, '定格', ['track:tM#spans']) as [unknown[][]];
  expect(spans.some((s) => s[2] === 'freeze')).toBe(true);
  await select(page, ['v6']);
  await step(page, '倒放');
  await tb(page, '倒放').click();
  expect(await nth(page, 6)).toEqual([{ op: 'reverse', clip: 'v6' }]);
  await shows(page, '倒放', ['clip:v6/reverse']);
  await select(page, ['v1']);
  await step(page, '旋转');
  await tb(page, '旋转').click();
  expect(await nth(page, 7)).toEqual([{ op: 'rotate', clip: 'v1', degrees: 90 }]);
  expect(await shows(page, '旋转', ['clip:v1/visual/transform/rotation'])).toEqual([90]);
  await step(page, '再旋转');
  await tb(page, '旋转').click();
  await nth(page, 8);
  await shows(page, '再旋转', ['clip:v1/visual/transform/rotation']);
  await save(page);
});

test('老操作进重放：轨道头锁轨 / 隐藏 / 关声音、右键独奏 / 停用、编组 / 解除编组', async ({ page }) => {
  await open(page);
  const head = (t: string, label: string) => page.locator(`[data-track-head="${t}"] button[aria-label="${label}"]`).click();
  await step(page, '锁轨');
  await head('tP', '锁定轨道');
  expect(await nth(page, 1)).toEqual([{ op: 'set_track', track: 'tP', path: '/locked', value: true }]);
  await shows(page, '锁轨', ['track:tP/locked']);
  await step(page, '隐藏轨');
  await head('tT', '隐藏轨道');
  expect(await nth(page, 2)).toEqual([{ op: 'set_track', track: 'tT', path: '/hidden', value: true }]);
  await shows(page, '隐藏轨', ['track:tT/hidden']);
  await step(page, '关声音');
  await head('tA', '关闭声音');
  expect(await nth(page, 3)).toEqual([{ op: 'set_track', track: 'tA', path: '/muted', value: true }]);
  await shows(page, '关声音', ['track:tA/muted']);
  await step(page, '独奏');
  await rightMenu(page, 'a1', '只听这条轨（独奏）');
  expect(await nth(page, 4)).toEqual([{ op: 'set_track', track: 'tA', path: '/solo', value: true }]);
  await shows(page, '独奏', ['track:tA/solo']);
  await step(page, '停用');
  await rightMenu(page, 'v5', '停用片段');
  expect(await nth(page, 5)).toEqual([{ op: 'set', clip: 'v5', path: '/disabled', value: true }]);
  await shows(page, '停用', ['clip:v5/disabled']);
  await select(page, ['x3', 'x4']);
  await step(page, '编组');
  await tb(page, '更多').click();
  await page.getByRole('menuitem', { name: '编组', exact: true }).click();
  expect(await nth(page, 6)).toEqual([{ op: 'link', clips: ['x3', 'x4'] }]);
  await shows(page, '编组', [], [['clip:x3/link', 'clip:x4/link']]);
  await select(page, ['x3']);
  await step(page, '解除编组');
  await tb(page, '更多').click();
  await page.getByRole('menuitem', { name: '解除编组' }).click();
  expect(await nth(page, 7)).toEqual([{ op: 'unlink', clips: ['x3'] }]);
  await shows(page, '解除编组', ['clip:x3/link']);
  await save(page);
});

test('老操作进重放：M 加标记、关掉主轨磁吸删了留空、再打开补齐、联动开关', async ({ page }) => {
  await open(page);
  await ed(page, (e) => e.store.seek(2_000_000));
  await step(page, '加标记');
  await page.keyboard.press('KeyM');
  expect(await nth(page, 1)).toEqual([{ op: 'add_marker', at: 2_000_000 }]);
  await shows(page, '加标记', ['/markers/0/at', '/markers/0/label']);
  await step(page, '关磁吸');
  await page.getByTestId('magnet').click();
  expect(await nth(page, 2)).toEqual([{ op: 'set_project', path: '/settings/magnet', value: false }]);
  await shows(page, '关磁吸', ['/settings/magnet']);
  await select(page, ['v4']);
  await step(page, '没磁吸删');
  await page.keyboard.press('Delete');
  expect(await nth(page, 3)).toEqual([{ op: 'delete', clips: ['v4'], ripple: false }]);
  const [gap] = await shows(page, '没磁吸删', ['track:tM#spans']) as [number[][]];
  expect(gap.some((s, i) => i > 0 && s[0]! > gap[i - 1]![1]!)).toBe(true);
  await step(page, '开磁吸补齐');
  await page.getByTestId('magnet').click();
  expect(await nth(page, 4)).toEqual([{ op: 'set_project', path: '/settings/magnet', value: true }]);
  const [packed] = await shows(page, '开磁吸补齐', ['track:tM#spans']) as [number[][]];
  expect(packed.every((s, i) => i === 0 ? s[0] === 0 : s[0] === packed[i - 1]![1])).toBe(true);
  await step(page, '联动');
  await tb(page, '联动').click();
  expect(await nth(page, 5)).toEqual([{ op: 'set_project', path: '/settings/linkage', value: false }]);
  await shows(page, '联动', ['/settings/linkage']);
  await save(page);
});

Object.assign(REPLAY, { 粘贴属性: false, 粘贴文字样式: false, 粘贴声音属性: false, 拖轨高: false, 选轨高: false, 恢复轨高: false, 标记改名: false, 删标记: false });

test('复制属性 ⌥⌘C、挑着粘贴 ⌥⌘V（一批、一步撤销）；文字样式只贴到文字上；读回来跟界面一样', async ({ page }) => {
  await open(page);
  await step(page, '准备');
  await ed(page, (e) => e.store.apply([
    { op: 'set', clip: 'v2', path: '/visual/adjust/brightness', value: 0.3 },
    { op: 'set', clip: 'v2', path: '/visual/filter', value: { name: 'cream', intensity: 0.6 } },
    { op: 'set', clip: 'v2', path: '/visual/transform/rotation', value: 15 },
    { op: 'set', clip: 'v2', path: '/visual/anim/in', value: { name: 'in-fade', duration: 500_000 } },
    { op: 'set', clip: 'x1', path: '/source/style/size', value: 96 },
  ]));
  await select(page, ['v2']);
  await page.keyboard.press('Alt+Meta+KeyC');
  await expect(page.locator('.ed-toast')).toContainText('拷了这段的样子');
  await select(page, ['v3', 'v5']);
  await page.keyboard.press('Alt+Meta+KeyV');
  const panel = page.getByTestId('look-panel');
  await expect(panel).toBeVisible();
  const groups = () => panel.locator('[data-look]').evaluateAll((boxes) => boxes.map((b) => b.getAttribute('data-look')));
  const visual = ['transform', 'blend', 'look', 'crop', 'adjust', 'filter', 'effects', 'anim'];
  expect(await groups()).toEqual(['transform', 'blend', 'look', 'volume', 'fade', 'crop', 'adjust', 'filter', 'effects', 'anim']);
  await panel.locator('[data-look="transform"]').uncheck();
  const n0 = (await recs(page)).length;
  await step(page, '粘贴属性');
  await page.getByTestId('look-go').click();
  const ops = await nth(page, n0 + 1) as { op: string; clip: string; path: string }[];
  expect(ops.every((o) => o.op === 'set' && ['v3', 'v5'].includes(o.clip))).toBe(true);
  expect(ops.map((o) => o.path)).not.toContain('/visual/transform');
  for (const p of ['/visual/adjust', '/visual/filter', '/visual/anim']) expect(ops.filter((o) => o.path === p).map((o) => o.clip)).toEqual(['v3', 'v5']);
  expect(await shows(page, '粘贴属性', ['clip:v3/visual/adjust/brightness', 'clip:v5/visual/filter/name', 'clip:v5/visual/anim/in/name', 'clip:v3/visual/transform/rotation'])).toEqual([0.3, 'cream', 'in-fade', 0]);
  await page.keyboard.press('Meta+KeyZ');
  await expect.poll(() => page.evaluate(() => (window as unknown as { __ed: { store: { state: { project: { tracks: { clips: { id: string; visual: { adjust: Record<string, number>; filter?: unknown } }[] }[] } } } } }).__ed.store.state.project.tracks.flatMap((t) => t.clips).filter((c) => c.id === 'v3' || c.id === 'v5').map((c) => [c.visual.adjust.brightness ?? 0, c.visual.filter ?? null]))).toEqual([[0, null], [0, null]]);
  await select(page, ['x1']);
  await page.keyboard.press('Alt+Meta+KeyC');
  await select(page, ['x2', 'v4']);
  await page.locator('.ed-row [data-clip-id="x2"]').click({ button: 'right' });
  await page.getByTestId('clip-menu').getByRole('menuitem', { name: /粘贴属性/ }).click();
  await expect(panel.locator('[data-look="text"]')).toBeVisible();
  expect(await groups()).toEqual([...visual, 'text']);
  for (const id of visual) await panel.locator(`[data-look="${id}"]`).uncheck();
  const n1 = (await recs(page)).length;
  await step(page, '粘贴文字样式');
  await page.getByTestId('look-go').click();
  const t = await nth(page, n1 + 1) as { op: string; clip: string; path: string }[];
  expect(t.map((o) => [o.clip, o.path])).toEqual([['x2', '/source/style']]);
  expect(await shows(page, '粘贴文字样式', ['clip:x2/source/style/size', 'clip:x2/source/style/weight'])).toEqual([96, 700]);
  await select(page, ['a1']);
  await page.keyboard.press('Alt+Meta+KeyC');
  await expect(page.locator('.ed-toast')).toContainText('拷了这段的样子');
  await select(page, ['v4']);
  await page.keyboard.press('Alt+Meta+KeyV');
  await expect(panel).toBeVisible();
  expect(await groups()).toEqual(['volume', 'fade']);
  const n2 = await recCount(page);
  await step(page, '粘贴声音属性');
  await page.getByTestId('look-go').click();
  expect(await nth(page, n2 + 1)).toEqual([{ op: 'set', clip: 'v4', path: '/audio/volume', value: 0.3 }]);
  expect(await shows(page, '粘贴声音属性', ['clip:v4/audio/volume', 'clip:v4/audio/fade_in', 'clip:v4/audio/fade_out'])).toEqual([0.3, 0, 0]);
  await save(page);
});

test('标记：点了跳过去；; 和 \' 跳上一个下一个；双击改名（一步，id 不变）、删掉；读回来跟界面一样', async ({ page }) => {
  await open(page);
  await step(page, '准备');
  await ed(page, (e) => e.store.apply([{ op: 'add_marker', at: 2_000_000 }, { op: 'add_marker', at: 6_000_000, label: '高潮' }]));
  const ids = await page.evaluate(() => (window as unknown as { __ed: { store: { state: { project: { markers: { id: string; at: number }[] } } } } }).__ed.store.state.project.markers.sort((a, b) => a.at - b.at).map((m) => m.id));
  await ed(page, (e) => e.store.seek(0));
  await page.keyboard.press('Quote');
  await expect.poll(() => ed(page, (e) => e.store.state.playhead)).toBe(2_000_000);
  await page.keyboard.press('Quote');
  await expect.poll(() => ed(page, (e) => e.store.state.playhead)).toBe(6_000_000);
  await page.keyboard.press('Quote');
  await expect(page.locator('.ed-toast')).toContainText('后面没有标记了');
  await page.keyboard.press('Semicolon');
  await expect.poll(() => ed(page, (e) => e.store.state.playhead)).toBe(2_000_000);
  await page.locator(`[data-marker="${ids[1]}"]`).click();
  await expect.poll(() => ed(page, (e) => e.store.state.playhead)).toBe(6_000_000);
  await page.locator(`[data-marker="${ids[0]}"]`).dblclick();
  await expect(page.getByTestId('marker-panel')).toBeVisible();
  await page.getByTestId('marker-name').fill('换音乐');
  const n0 = (await recs(page)).length;
  await step(page, '标记改名');
  await page.getByTestId('marker-name').press('Enter');
  expect(await nth(page, n0 + 1)).toEqual([{ op: 'rename_marker', marker: ids[0], label: '换音乐' }]);
  expect(await shows(page, '标记改名', ['#markers'])).toEqual([[[2_000_000, '换音乐', ids[0]], [6_000_000, '高潮', ids[1]]]]);
  await expect(page.locator(`[data-marker="${ids[0]}"]`)).toHaveAttribute('title', /换音乐/);
  await page.locator(`[data-marker="${ids[1]}"]`).click({ button: 'right' });
  await step(page, '删标记');
  await page.getByTestId('marker-delete').click();
  expect(await nth(page, n0 + 2)).toEqual([{ op: 'remove_marker', marker: ids[1] }]);
  await shows(page, '删标记', ['#markers']);
  await expect(page.locator('[data-marker]')).toHaveCount(1);
  await save(page);
});

test('[ ] 选中播放头左边 / 右边的所有片段（锁着的轨不算）', async ({ page }) => {
  await open(page);
  await ed(page, (e) => e.store.apply([{ op: 'set_track', track: 'tP', path: '/locked', value: true }]));
  await ed(page, (e) => e.store.seek(10_000_000));
  const want = (right: boolean) => page.evaluate((right) => {
    const s = (window as unknown as { __ed: { store: { state: { project: { tracks: { locked?: boolean; clips: { id: string; start: number; src_in: number; src_out: number; len?: number }[] }[] } } } } }).__ed.store.state;
    return s.project.tracks.filter((t) => !t.locked).flatMap((t) => t.clips.filter((c) => (right ? c.start + (c.len ?? c.src_out - c.src_in) > 10_000_000 : c.start < 10_000_000)).map((c) => c.id)).sort();
  }, right);
  await page.keyboard.press('BracketLeft');
  const left = await want(false);
  await expect.poll(async () => (await ed(page, (e) => e.store.state.selection)).slice().sort()).toEqual(left);
  expect(left).toContain('v1');
  expect(left).not.toContain('v7');
  expect(left).not.toContain('p1');
  await page.keyboard.press('BracketRight');
  const right = await want(true);
  await expect.poll(async () => (await ed(page, (e) => e.store.state.selection)).slice().sort()).toEqual(right);
  expect(right).toContain('v7');
  expect(right).not.toContain('v1');
});

test('封面：加横版、平台样机、设为主封面并保存两种比例', async ({ page }) => {
  await open(page);
  await page.getByTestId('cover').click();
  const panel = page.getByTestId('cover-designer');
  await expect(page.getByTestId('cover-shapes').getByRole('tab', { name: '9:16' })).toBeVisible();
  await page.getByTestId('cover-shape-add').click();
  await panel.getByRole('menuitem', { name: /16:9/ }).click();
  await expect(page.getByTestId('cover-shapes').getByRole('tab', { name: '16:9' })).toHaveAttribute('aria-selected', 'true');
  await page.getByTestId('cover-platform-mode').click();
  await expect(page.getByTestId('cover-mockups')).toBeVisible();
  await page.getByTestId('cover-set-main').click();
  await page.getByTestId('cover-save').click();
  await expect(panel.getByRole('status')).toContainText('封面存好了');
  const sent = await run(page, 'window.__ed.backend.featureCalls.at(-1)');
  expect(sent).toMatchObject({ name: 'yunxin.cover-save', input: { cover: { main: 1, designs: [{ width: 1080, height: 1920 }, { width: 1920, height: 1080 }] } } });
  await panel.getByRole('button', { name: '关掉' }).click();
  await expect(panel).toBeHidden();
});

test('engine 功能：工具条「卡点」两个、右键分屏 / 按镜头切开 / 整片变速；选项照功能表的写法出；进度、停、做完的话挂着（没做全的那句显眼）', async ({ page }) => {
  await open(page);
  await page.evaluate(() => {
    const f = (window as unknown as { __ed: { backend: { feature: { run: (n: string, i: unknown) => Promise<{ lines: string[]; data: unknown }> } } } }).__ed.backend.feature;
    const run = f.run.bind(f);
    f.run = async (n, i) => { const r = await run(n, i); return n === 'yunxin.beat-arrange' ? { lines: ['排好了 2 段，刀口都在拍子上', '不够长的（没改倍速）：「验收口播.mp4」只有 1.2 秒，少占了几拍'], data: {} } : r; };
  });
  const pv = () => ed(page, (e) => e.backend.pv.filter((x) => x.startsWith('feature ')));
  const done = async (name: string, text: string | RegExp) => { await expect(page.getByTestId(`note-${name}`)).toContainText(text, { timeout: 5000 }); await expect(page.getByTestId('runchip')).toHaveCount(0); };
  const menu = page.getByTestId('clip-menu'), panel = page.getByTestId('feature-panel');
  await select(page, ['v1', 'v2']);
  await page.locator('.ed-row [data-clip-id="v1"]').click({ button: 'right' });
  for (const item of ['分屏…', '按镜头切开', '整片变速…']) await expect(menu.getByRole('menuitem', { name: item })).toBeVisible();
  await expect(menu.getByRole('menuitem', { name: /拍子|卡点/ })).toHaveCount(0);
  await menu.getByRole('menuitem', { name: '分屏…' }).click();
  await expect(panel.getByRole('radio')).toHaveText(['左右', '上下', '画中画']);
  await panel.getByRole('radio', { name: '上下' }).click();
  await page.getByTestId('feature-go').click();
  await expect(page.getByTestId('runchip')).toContainText('正在分屏');
  await done('yunxin.pic-split', '做好了');
  await page.locator('.ed-row [data-clip-id="v1"]').click({ button: 'right' });
  await menu.getByRole('menuitem', { name: '按镜头切开' }).click();
  await done('yunxin.pic-shots', '做好了');
  await select(page, ['v1', 'v2', 'v3']);
  await page.locator('.ed-row [data-clip-id="v1"]').click({ button: 'right' });
  await menu.getByRole('menuitem', { name: '分屏…' }).click();
  await expect(panel.getByRole('radio')).toHaveText(['三分']);
  await panel.getByRole('button', { name: '取消' }).click();
  await page.locator('.ed-row [data-clip-id="v1"]').click({ button: 'right' });
  await menu.getByRole('menuitem', { name: '整片变速…' }).click();
  await panel.locator('[data-value="2"]').click();
  await page.getByTestId('feature-go').click();
  await page.getByRole('button', { name: '停下整片变速' }).click();
  await done('yunxin.speed-all', '已停下');
  await page.keyboard.press('Escape');
  await page.getByTestId('tb-beat-fx').click();
  const fx = FEATURES['yunxin.beat-fx']!.properties!.fx!;
  await expect(panel.locator('[role=radiogroup]').first().getByRole('radio')).toHaveText([...(fx.enum as string[]).map((v) => fx.labels?.[v] ?? v), '去掉卡点特效']);
  await panel.locator('[data-value="white"]').click();
  await panel.locator('[data-value="2"]').click();
  await page.getByTestId('feature-go').click();
  await done('yunxin.beat-fx', '做好了');
  await page.getByTestId('tb-beat-fx').click();
  await panel.getByRole('radio', { name: '去掉卡点特效' }).click();
  await page.getByTestId('feature-go').click();
  await done('yunxin.beat-fx', '做好了');
  await select(page, ['v1', 'v2']);
  await page.getByTestId('tb-beat-arrange').click();
  const every = FEATURES['yunxin.beat-arrange']!.properties!.every!;
  await expect(panel.getByRole('radio')).toHaveText(['自动', ...(every.enum as number[]).map((v) => every.labels?.[String(v)] ?? String(v))]);
  await page.getByTestId('feature-go').click();
  await done('yunxin.beat-arrange', '排好了 2 段');
  await expect(page.getByTestId('note-yunxin.beat-arrange').locator('strong')).toHaveText(/^不够长的（没改倍速）：/);
  await page.getByTestId('note-yunxin.beat-arrange').getByRole('button', { name: '收起这条' }).click();
  await expect(page.getByTestId('note-yunxin.beat-arrange')).toHaveCount(0);
  expect(await pv()).toEqual([
    'feature yunxin.pic-split {"clips":["v1","v2"],"kind":"tb"}',
    'feature yunxin.pic-shots {"clips":["v1","v2"]}',
    'feature yunxin.speed-all {"rate":2}',
    'feature yunxin.beat-fx {"fx":"white","every":2}',
    'feature yunxin.beat-fx {"off":true}',
    'feature yunxin.beat-arrange {"clips":["v1","v2"]}',
  ]);
  expect(await ed(page, (e) => (e.backend as unknown as { featureRejected: unknown[] }).featureRejected)).toEqual([]);
});

test('按住 ⇧D 对比原片（preview_compare）：选中一段只对它、没选是全部；松开、随便哪个键松开、窗口失焦都关，按住不重复发', async ({ page }) => {
  await open(page, {}, '?native=1');
  await page.evaluate(() => {
    const w = window as unknown as { __cmp: unknown[]; __ed: { backend: { preview: Record<string, unknown> } } };
    w.__cmp = [];
    w.__ed.backend.preview.compare = async (on: boolean, clip?: string) => { w.__cmp.push([on, clip ?? null]); };
  });
  const calls = () => page.evaluate(() => (window as unknown as { __cmp: unknown[] }).__cmp);
  await select(page, ['v2']);
  await page.keyboard.down('Shift');
  await page.keyboard.down('KeyD');
  await page.keyboard.down('KeyD');
  await expect(page.getByTestId('compare-tag')).toBeVisible();
  await page.keyboard.up('KeyD');
  await page.keyboard.up('Shift');
  await expect(page.getByTestId('compare-tag')).toHaveCount(0);
  expect(await calls()).toEqual([[true, 'v2'], [false, null]]);
  await select(page, []);
  await page.keyboard.down('Shift');
  await page.keyboard.down('KeyD');
  await page.evaluate(() => window.dispatchEvent(new Event('blur')));
  await expect(page.getByTestId('compare-tag')).toHaveCount(0);
  await page.keyboard.up('KeyD');
  await page.keyboard.up('Shift');
  expect(await calls()).toEqual([[true, 'v2'], [false, null], [true, null], [false, null]]);
  const file = fileURLToPath(new URL('../../timeline/keys.ts', import.meta.url));
  const rows = await page.evaluate(async (url) => (await import( url) as { SHORTCUTS: { keys: string }[] }).SHORTCUTS.map((r) => r.keys), `/@fs${encodeURI(file)}`);
  expect(rows).toContain('⇧D（按住）');
});

Object.assign(REPLAY, { 方案分割: false, 改键标记: false, 用预设: false, 用文字预设: false });
const recCount = async (page: Page) => (await recs(page)).length;

test('快捷键方案：换成 Premiere 后 ⌘K 分割、⌘B 不切、C 是分割刀；改一个键（撞了不改）；菜单挂的键、工具条提示跟着换', async ({ page }) => {
  await open(page);
  await page.evaluate(() => { const w = window as unknown as { __mk: unknown[]; __ed: { backend: Record<string, unknown> } }; w.__mk = []; w.__ed.backend.menuKeys = async (k: unknown) => { w.__mk.push(k); }; });
  const openKeys = async () => {
    await page.getByRole('toolbar', { name: '时间线工具' }).getByRole('button', { name: '更多' }).click();
    await page.getByTestId('keys-open').click();
    return page.getByTestId('keys-panel');
  };
  let panel = await openKeys();
  await expect(panel.locator('[data-action="split"] .ed-keycap')).toHaveText('⌘B');
  await panel.locator('[data-scheme="premiere"]').click();
  await expect(panel.locator('[data-action="split"] .ed-keycap')).toHaveText('⌘K');
  expect(await run(page, 'window.__mk.at(-1)')).toEqual({ split: 'CmdOrCtrl+KeyK', zoom_in: null, zoom_out: null, zoom_fit: 'CmdOrCtrl+Digit0' });
  await panel.getByRole('button', { name: '好' }).click();
  await expect(page.getByTestId('split')).toHaveAttribute('title', '分割（⌘K）');
  await select(page, ['v2'], 0);
  const v2 = await clipOf(page, 'v2');
  await select(page, ['v2'], v2.start + 600_000);
  const n0 = await recCount(page);
  await page.keyboard.press('Meta+KeyB');
  await page.waitForTimeout(300);
  expect(await recCount(page)).toBe(n0);
  await step(page, '方案分割');
  await page.keyboard.press('Meta+KeyK');
  expect((await nth(page, n0 + 1))[0]).toMatchObject({ op: 'split', clip: 'v2' });
  await page.keyboard.press('KeyC');
  await expect.poll(() => ed(page, (e) => (e.store.state as unknown as { tool: string }).tool)).toBe('split');
  await page.keyboard.press('KeyV');
  await expect.poll(() => ed(page, (e) => (e.store.state as unknown as { tool: string }).tool)).toBe('select');
  panel = await openKeys();
  const cap = panel.locator('[data-action="marker"] .ed-keycap');
  await cap.click();
  await expect(cap).toHaveText('按新键…');
  await page.keyboard.press('KeyI');
  await expect(panel.getByTestId('keys-said')).toContainText('已经是「设入点」了');
  await expect(cap).toHaveText('M');
  await cap.click();
  await page.keyboard.press('KeyU');
  await expect(panel.getByTestId('keys-said')).toContainText('改好了：U');
  await expect(cap).toHaveText('U');
  await panel.getByRole('button', { name: '好' }).click();
  const n1 = await recCount(page);
  await page.keyboard.press('KeyM');
  await page.waitForTimeout(300);
  expect(await recCount(page)).toBe(n1);
  await step(page, '改键标记');
  await page.keyboard.press('KeyU');
  expect((await nth(page, n1 + 1))[0]).toMatchObject({ op: 'add_marker' });
  panel = await openKeys();
  await panel.getByTestId('keys-reset').click();
  await expect(cap).toHaveText('M');
  await panel.locator('[data-scheme="default"]').click();
  await expect(panel.locator('[data-action="split"] .ed-keycap')).toHaveText('⌘B');
  expect(await run(page, 'window.__mk.at(-1)')).toEqual({ split: 'CmdOrCtrl+KeyB', zoom_in: 'CmdOrCtrl+Equal', zoom_out: 'CmdOrCtrl+Minus', zoom_fit: 'CmdOrCtrl+Digit0' });
  await save(page);
});

test('快捷键方案在软件里（有菜单）：方案的 ⌘K 交给菜单（keydown 不拦、不切），⌘B 不再归谁', async ({ page }) => {
  await open(page, { menu: true });
  await page.getByRole('toolbar', { name: '时间线工具' }).getByRole('button', { name: '更多' }).click();
  await page.getByTestId('keys-open').click();
  await page.getByTestId('keys-panel').locator('[data-scheme="premiere"]').click();
  await page.getByTestId('keys-panel').getByRole('button', { name: '好' }).click();
  const prevented = await page.evaluate(() => [['KeyK', true], ['KeyB', true], ['KeyC', false]].map(([code, metaKey]) => { const e = new KeyboardEvent('keydown', { code: code as string, metaKey: metaKey as boolean, bubbles: true, cancelable: true }); window.dispatchEvent(e); return e.defaultPrevented; }));
  expect(prevented).toEqual([false, false, true]);
  await page.waitForTimeout(200);
  expect((await recs(page)).length).toBe(0);
});

test('我的预设：存这段的样子（挑几样）、用到选中的几段（一批、一步撤销）、文字样式只用到文字上；改名、删掉；读回来跟界面一样', async ({ page }) => {
  await open(page);
  await step(page, '准备');
  await ed(page, (e) => e.store.apply([
    { op: 'set', clip: 'v2', path: '/visual/adjust/brightness', value: 0.3 },
    { op: 'set', clip: 'v2', path: '/visual/filter', value: { name: 'cream', intensity: 0.6 } },
    { op: 'set', clip: 'v2', path: '/visual/transform/rotation', value: 15 },
    { op: 'set', clip: 'v2', path: '/visual/anim/in', value: { name: 'in-fade', duration: 500_000 } },
    { op: 'set', clip: 'x1', path: '/source/style/size', value: 96 },
  ]));
  const props = page.getByTestId('props');
  const mine = async () => {
    const sec = props.locator('[data-section="presets"]');
    if (await sec.locator('.ed-sec-title[aria-expanded=false]').count()) await sec.locator('.ed-sec-title').click();
    return sec;
  };
  await select(page, ['v2']);
  await props.getByRole('tab', { name: '画面' }).click();
  let sec = await mine();
  await sec.getByTestId('preset-new').click();
  await expect(sec.locator('[data-preset-group="transform"]')).not.toBeChecked();
  await expect(sec.locator('[data-preset-group="text"]')).toHaveCount(0);
  await sec.getByTestId('preset-name').fill('奶油暖色');
  await sec.getByTestId('preset-save').click();
  await expect(sec.locator('[data-preset]')).toHaveCount(1);
  await select(page, ['v3', 'v5']);
  sec = await mine();
  const n0 = await recCount(page);
  await step(page, '用预设');
  await sec.getByTestId('preset-apply').click();
  const ops = await nth(page, n0 + 1) as { op: string; clip: string; path: string }[];
  expect(ops.every((o) => o.op === 'set' && ['v3', 'v5'].includes(o.clip))).toBe(true);
  expect(ops.map((o) => o.path)).not.toContain('/visual/transform');
  expect(ops.map((o) => o.path)).not.toContain('/visual/lut');
  for (const p of ['/visual/adjust', '/visual/filter', '/visual/anim']) expect(ops.filter((o) => o.path === p).map((o) => o.clip)).toEqual(['v3', 'v5']);
  expect(await shows(page, '用预设', ['clip:v3/visual/adjust/brightness', 'clip:v5/visual/filter/name', 'clip:v5/visual/anim/in/name', 'clip:v3/visual/transform/rotation'])).toEqual([0.3, 'cream', 'in-fade', 0]);
  await page.keyboard.press('Meta+KeyZ');
  await expect.poll(async () => [(await clipOf(page, 'v3')) as unknown as { visual: { adjust: Record<string, number> } }].map((c) => c.visual.adjust.brightness ?? 0)).toEqual([0]);
  await select(page, ['x1']);
  await props.getByRole('tab', { name: '文本', exact: true }).click();
  sec = await mine();
  await sec.getByTestId('preset-new').click();
  await expect(sec.locator('[data-preset-group="text"]')).toBeChecked();
  await expect(sec.locator('[data-preset-group="adjust"]')).not.toBeChecked();
  await sec.getByTestId('preset-save').click();
  await expect(sec.locator('[data-preset]')).toHaveCount(2);
  await select(page, ['x2', 'v4']);
  sec = await mine();
  const n1 = await recCount(page);
  await step(page, '用文字预设');
  await sec.locator('[data-preset]').nth(1).getByTestId('preset-apply').click();
  const t = await nth(page, n1 + 1) as { op: string; clip: string; path: string }[];
  expect(t.map((o) => [o.clip, o.path])).toEqual([['x2', '/source/style']]);
  expect(await shows(page, '用文字预设', ['clip:x2/source/style/size', 'clip:x2/source/style/weight'])).toEqual([96, 700]);
  await select(page, ['x2']);
  sec = await mine();
  await expect(sec.locator('[data-preset]').nth(0).getByTestId('preset-apply')).toBeEnabled();
  await sec.getByRole('button', { name: '改名「奶油暖色」' }).click();
  await sec.getByTestId('preset-rename').fill('奶油');
  await sec.getByTestId('preset-rename').press('Enter');
  await expect(sec.locator('[data-preset]').nth(0)).toContainText('奶油');
  await sec.locator('[data-preset]').nth(0).getByTestId('preset-delete').click();
  await expect(sec.locator('[data-preset]')).toHaveCount(1);
  await save(page);
});

test('添加到对话：工具条、右键把选中的片段（id、名字、种类、起止）交给外面；没选不给点', async ({ page }) => {
  await open(page);
  await page.evaluate(() => {
    const w = window as unknown as { __refer: unknown[]; __ed: { store: { onAction: (a: { kind: string; clips?: unknown }) => void } } };
    w.__refer = [];
    w.__ed.store.onAction = (a) => { if (a.kind === 'refer') w.__refer.push(a.clips); };
  });
  const btn = page.getByTestId('refer');
  await expect(btn).toBeDisabled();
  await select(page, ['v2', 'x1']);
  await btn.click();
  const [v2, x1] = [await clipOf(page, 'v2'), await clipOf(page, 'x1')];
  expect(await run(page, 'window.__refer[0]')).toEqual([
    { id: 'v2', name: expect.any(String), kind: '视频', start: v2.start, end: endOf(v2) },
    { id: 'x1', name: `${[...x1.source.text!].slice(0, 16).join('')}…`, kind: '文字', start: x1.start, end: endOf(x1) },
  ]);
  await page.locator('.ed-row [data-clip-id="x1"]').click({ button: 'right' });
  await page.getByTestId('clip-menu').getByRole('menuitem', { name: '添加到对话' }).click();
  expect(((await run(page, 'window.__refer')) as unknown[]).length).toBe(2);
});

test('多条时间线：「+」新建、点页签切（每条记着自己的选中、播放头、缩放，撤销跨过切换回到对的那条）、双击改名、复制、拖着换顺序、放进当前这条（菜单、拖到轨道上；放不了的灰掉）、双击放进来的切过去、删之前问', async ({ page }) => {
  await open(page);
  const tabs = page.getByTestId('tl-tabs');
  const tab = (name: string) => tabs.locator('[data-tl-tab]').filter({ has: page.getByRole('tab', { name, exact: true }) });
  const st = () => ed(page, (e) => { const s = e.store.state as unknown as { project: { timelines?: { id: string; name: string; body?: unknown }[] }; selection: string[]; playhead: number; zoom: number }; return { tl: (s.project.timelines ?? []).map((t) => [t.name, !t.body]), sel: s.selection, t: s.playhead, zoom: s.zoom }; });
  const ids = () => ed(page, (e) => ((e.store.state.project as unknown as { timelines: { id: string; name: string }[] }).timelines).map((t) => [t.name, t.id]));
  await expect(tabs).toHaveCount(0);
  await ed(page, (e) => e.store.set({ selection: ['v2'], playhead: 4_200_000, zoom: 55 }));
  await step(page, '新建时间线');
  await page.getByTestId('tl-new').click();
  await page.getByTestId('tl-new-menu').getByRole('menuitem', { name: '新建空白时间线' }).click();
  expect((await nth(page, 1))[0]).toMatchObject({ op: 'add_timeline', id: expect.stringMatching(/^tl/) });
  await shows(page, '新建时间线', ['/timelines/0/name', '/timelines/1/name', '/tracks/0/main', '/tracks/0/clips']);
  await expect(tabs.locator('[data-tl-tab]')).toHaveCount(2);
  await expect(tab('时间线02')).toHaveAttribute('data-on', '');
  await expect(page.getByText('AI 和导出：时间线02')).toBeVisible();
  expect(await st()).toMatchObject({ tl: [['时间线01', false], ['时间线02', true]], sel: [], t: 0, zoom: 55 });
  await expect(page.locator('.ed-row [data-clip-id]')).toHaveCount(0);
  await ed(page, (e) => e.store.set({ zoom: 30 }));
  await step(page, '切时间线');
  await tab('时间线01').getByRole('tab').click();
  await expect.poll(st).toMatchObject({ tl: [['时间线01', true], ['时间线02', false]], sel: ['v2'], t: 4_200_000, zoom: 55 });
  await shows(page, '切时间线', ['/timelines/0/name', 'track:tM#spans']);
  await page.keyboard.press('Meta+z');
  await expect.poll(st).toMatchObject({ tl: [['时间线01', false], ['时间线02', true]], sel: [], t: 0, zoom: 30 });
  await expect(tab('时间线02')).toHaveAttribute('data-on', '');
  await page.keyboard.press('Meta+Shift+z');
  await expect.poll(st).toMatchObject({ tl: [['时间线01', true], ['时间线02', false]], sel: ['v2'], t: 4_200_000, zoom: 55 });
  await step(page, '-');
  await tab('时间线01').getByRole('tab').dblclick();
  await page.getByTestId('tl-rename').fill('不要');
  await page.getByTestId('tl-rename').press('Escape');
  await expect(tab('时间线01')).toHaveCount(1);
  await step(page, '改时间线名');
  await tab('时间线02').getByTestId('tl-tab-menu').click();
  await page.getByTestId('tl-menu').getByRole('menuitem', { name: '重命名' }).click();
  await page.getByTestId('tl-rename').fill('竖版');
  await page.getByTestId('tl-rename').press('Enter');
  await expect(tab('竖版')).toHaveCount(1);
  await shows(page, '改时间线名', ['/timelines/1/name']);
  await step(page, '复制时间线');
  await tab('时间线01').getByTestId('tl-tab-menu').click();
  await page.getByTestId('tl-menu').getByRole('menuitem', { name: '复制' }).click();
  await expect(tab('时间线01 副本')).toHaveAttribute('data-on', '');
  await shows(page, '复制时间线', ['/timelines/2/name']);
  expect(await page.locator('.ed-row [data-clip-id]').count()).toBeGreaterThan(5);
  await step(page, '换时间线顺序');
  await tab('时间线01 副本').dragTo(tab('时间线01'), { targetPosition: { x: 4, y: 10 } });
  await expect.poll(async () => (await ids()).map((x) => x[0])).toEqual(['时间线01 副本', '时间线01', '竖版']);
  expect((await recs(page)).filter((r) => r.name === '换时间线顺序').map((r) => r.ops[0])).toEqual([{ op: 'move_timeline', timeline: expect.any(String), to: 0 }]);
  await shows(page, '换时间线顺序', ['/timelines/0/name', '/timelines/1/name', '/timelines/2/name']);
  await tab('竖版').getByRole('tab').click();
  await expect(tab('竖版')).toHaveAttribute('data-on', '');
  await tab('竖版').getByTestId('tl-tab-menu').click();
  await expect(page.getByTestId('tl-menu').getByRole('menuitem', { name: '把这条放进当前这条' })).toBeDisabled();
  await page.keyboard.press('Escape');
  await step(page, '放进时间线');
  await tab('时间线01').getByTestId('tl-tab-menu').click();
  await page.getByTestId('tl-menu').getByRole('menuitem', { name: '把这条放进当前这条' }).click();
  const nest = (await recs(page)).filter((r) => r.name === '放进时间线').map((r) => r.ops[0]);
  const one = (await ids()).find((x) => x[0] === '时间线01')![1];
  expect(nest).toEqual([{ op: 'nest_timeline', timeline: one, at: expect.any(Number) }]);
  const main = await ed(page, (e) => e.store.state.project.tracks.find((t) => t.main)!.id);
  await shows(page, '放进时间线', [`track:${main}#spans`]);
  await expect(page.locator('.ed-row [data-clip-id]')).toHaveCount(1);
  await step(page, '拖页签放进来');
  await tab('时间线01 副本').dragTo(page.locator('.ed-row[data-main]'), { targetPosition: { x: 400, y: 20 } });
  await expect(page.locator('.ed-row [data-clip-id]')).toHaveCount(2);
  const dropped = (await recs(page)).filter((r) => r.name === '拖页签放进来').map((r) => r.ops[0]);
  expect(dropped).toEqual([{ op: 'nest_timeline', timeline: expect.any(String), at: expect.any(Number), track: main }]);
  await shows(page, '拖页签放进来', [`track:${main}#spans`]);
  await step(page, '-');
  const n0 = (await recs(page)).length;
  await tab('竖版').dragTo(page.locator('.ed-row[data-main]'), { targetPosition: { x: 400, y: 20 } });
  await page.waitForTimeout(200);
  expect((await recs(page)).length).toBe(n0);
  await tab('时间线01').getByRole('tab').click();
  await expect(tab('时间线01')).toHaveAttribute('data-on', '');
  await tab('竖版').getByTestId('tl-tab-menu').click();
  await expect(page.getByTestId('tl-menu').getByRole('menuitem', { name: '把这条放进当前这条' })).toBeDisabled();
  await page.keyboard.press('Escape');
  await tab('竖版').getByRole('tab').click();
  await expect(tab('竖版')).toHaveAttribute('data-on', '');
  await step(page, '双击切过去');
  const nested = await ed(page, (e) => e.store.state.project.tracks.flatMap((t) => t.clips).find((c) => (c as unknown as { timeline?: string }).timeline && c.start === 0)!.id);
  await page.locator(`.ed-row [data-clip-id="${nested}"]`).dblclick();
  await expect(tab('时间线01')).toHaveAttribute('data-on', '');
  await tab('时间线01 副本').getByTestId('tl-tab-menu').click();
  await page.getByTestId('tl-menu').getByRole('menuitem', { name: '删除' }).click();
  await expect(page.getByTestId('tl-delete')).toContainText('这条时间线和它里面的所有内容会被删除，素材留在素材库中，其他时间线不受影响。');
  await page.getByTestId('tl-delete').getByRole('button', { name: '取消' }).click();
  await expect(tabs.locator('[data-tl-tab]')).toHaveCount(3);
  await step(page, '删时间线');
  await tab('时间线01 副本').getByTestId('tl-tab-menu').click();
  await page.getByTestId('tl-menu').getByRole('menuitem', { name: '删除' }).click();
  await page.getByTestId('tl-delete-go').click();
  await expect(tabs.locator('[data-tl-tab]')).toHaveCount(2);
  await shows(page, '删时间线', ['/timelines/0/name', '/timelines/1/name']);
  await save(page);
});

test('封面：经典加 18 个花字、分层副标题，自动挑只预选，保存才写封面', async ({ page }) => {
  await open(page);
  await page.getByTestId('cover').click();
  const panel = page.getByTestId('cover-designer');
  const styles = page.getByTestId('cover-styles');
  await expect(styles.getByRole('button')).toHaveCount(19);
  await styles.locator('[data-value=pop]').click();
  await page.getByTestId('cover-text').fill('租车省钱');
  await panel.locator('[data-words=subtitle]').click();
  await page.getByTestId('cover-text').fill('提前三天订');
  await page.getByTestId('cover-save').click();
  await expect(panel.getByRole('status')).toContainText('封面存好了');
  expect(await run(page, 'window.__ed.backend.featureCalls.at(-1).input.cover.designs[0].layers.map(l => l.source)')).toMatchObject([
    { text: '租车省钱', word_art: 'pop' }, { text: '提前三天订' },
  ]);

  await panel.locator('[data-tab=auto]').click();
  await page.getByTestId('cover-auto').click();
  const frames = page.getByTestId('cover-frames').getByRole('button');
  const designs = page.getByTestId('cover-designs').getByRole('button');
  await expect(designs).toHaveCount(3);
  await expect(frames).toHaveCount(3);
  expect(await run(page, 'window.__ed.backend.featureCalls.at(-1)')).toEqual({ name: 'yunxin.cover-auto', input: { save: false } });
  expect(await run(page, 'window.__ed.store.state.project.cover.designs[0].layers[0].source.text')).toBe('租车省钱');
  await designs.nth(1).click();
  await frames.nth(1).click();
  await expect(frames.nth(1)).toHaveAttribute('aria-pressed', 'true');
  await expect(panel.getByRole('status')).toHaveCount(0);
  const picked = await ed(page, (e) => e.store.state.project.tracks.find((t) => t.main)!.clips[1]!.start + 500_000);
  await page.getByTestId('cover-save').click();
  await expect(panel.getByRole('status')).toContainText('封面存好了');
  expect(await run(page, 'window.__ed.backend.featureCalls.at(-1).input.cover.designs[0]')).toMatchObject({
    background: { type: 'frame', at: picked }, layers: [{ source: { text: '一天只要88块', word_art: 'tag-red' } }, { source: { text: '提前三天订更划算' } }],
  });
});

Object.assign(REPLAY, { 音量线加点: false, 音量线拖点: false, 音量线删点: false, 重选片段: false, 轨道改名: false, 帧率: false, 开运动模糊: false, 运动模糊快门: false, 关运动模糊: false });
const vol = (page: Page, id: string) => page.locator(`.ed-row [data-clip-id="${id}"] svg.ed-vol`);

test('K2 操作记录：每步叫什么（core 操作名的人话）、点一步回到那里，撤销掉的划掉、点了又回来', async ({ page }) => {
  await open(page);
  await select(page, ['v2'], 5 * S);
  await page.keyboard.press('KeyQ');
  await nth(page, 1);
  await select(page, ['x1']);
  await tb(page, '旋转').click();
  await nth(page, 2);
  await page.getByTestId('steps-open').click();
  const rows = page.getByTestId('steps').locator('li button');
  await expect(rows).toHaveText([/^旋转/, /^裁一头/, /^打开时的样子/]);
  await expect(rows.first()).toHaveAttribute('aria-current', 'step');
  await rows.nth(1).click();
  await expect.poll(() => ed(page, (e) => (e.store.state.project.tracks.flatMap((t) => t.clips).find((c) => c.id === 'x1') as Clip).visual!.transform.rotation)).toBe(0);
  await page.getByTestId('steps-open').click();
  await expect(rows.first()).toHaveAttribute('data-undone', '');
  await expect(rows.nth(1)).toHaveAttribute('aria-current', 'step');
  await rows.first().click();
  await expect.poll(() => ed(page, (e) => (e.store.state.project.tracks.flatMap((t) => t.clips).find((c) => c.id === 'x1') as Clip).visual!.transform.rotation)).toBe(90);
  await page.getByTestId('steps-open').click();
  await rows.last().click();
  await expect.poll(() => ed(page, (e) => (e.store.state.project.tracks.flatMap((t) => t.clips).find((c) => c.id === 'v2') as Clip).src_in)).toBe(await ed(page, (e) => (e.backend as unknown as { first: { tracks: Track[] } }).first.tracks.flatMap((t) => t.clips).find((c) => c.id === 'v2')!.src_in));
});

test('K2 音量线：配乐上画线（片段音量 × 关键帧 × 淡入淡出）；⌥ 点线加点、拖点改时间和音量、双击删点，每次一步', async ({ page }) => {
  await open(page);
  await select(page, ['a1']);
  const box = (await vol(page, 'a1').boundingBox())!;
  const H = box.height, y = (level: number) => H * (1 - Math.cbrt(level / 10));
  await expect(vol(page, 'a1')).toHaveAttribute('data-live', '');
  await page.mouse.click(box.x + 120, box.y + y(0.3));
  expect(await recCount(page)).toBe(0);
  await step(page, '音量线加点');
  await page.keyboard.down('Alt');
  await page.mouse.click(box.x + 120, box.y + y(0.3));
  await page.keyboard.up('Alt');
  const add = (await nth(page, 1))[0] as { op: string; at: number; value: number };
  expect(add).toMatchObject({ op: 'set_keyframe', clip: 'a1', prop: 'volume', value: 1 });
  expect(Math.abs(add.at - (120 / (await ed(page, (e) => e.store.state.zoom))) * S)).toBeLessThan(S / 10);
  await shows(page, '音量线加点', ['clip:a1/keyframes/volume']);
  await expect(vol(page, 'a1')).toHaveAttribute('data-volume-keys', '1');
  await step(page, '音量线拖点');
  const pt = (await vol(page, 'a1').locator('[data-volume-hit]').boundingBox())!;
  await page.mouse.move(pt.x + pt.width / 2, pt.y + pt.height / 2);
  await page.mouse.down();
  await page.mouse.move(pt.x + pt.width / 2 + 40, pt.y + pt.height / 2 + 5, { steps: 5 });
  await expect(vol(page, 'a1').locator('.ed-vol-tip')).toContainText('dB');
  await page.mouse.up();
  const moved = await nth(page, 2) as { op: string; at: number; value?: number }[];
  expect(moved.map((o) => o.op)).toEqual(['remove_keyframe', 'set_keyframe']);
  expect(moved[0]!.at).toBe(add.at);
  expect(moved[1]!.at).toBeGreaterThan(add.at);
  expect(moved[1]!.value).toBeLessThan(1);
  await shows(page, '音量线拖点', ['clip:a1/keyframes/volume']);
  await step(page, '音量线删点');
  const pt2 = (await vol(page, 'a1').locator('[data-volume-hit]').boundingBox())!;
  await page.mouse.dblclick(pt2.x + pt2.width / 2, pt2.y + pt2.height / 2);
  await expect.poll(async () => (await recs(page)).filter((r) => r.name === '音量线删点').map((r) => r.ops).at(-1)).toEqual([{ op: 'remove_keyframe', clip: 'a1', prop: 'volume', at: moved[1]!.at }]);
  await shows(page, '音量线删点', ['clip:a1/keyframes/volume']);
  await step(page, '准备');
  await ed(page, (e) => e.store.apply([{ op: 'set', clip: 'a1', path: '/audio/fade_in', value: 1_500_000 }, { op: 'set_keyframe', clip: 'a1', prop: 'volume', at: 3_000_000, value: 1 }, { op: 'set_keyframe', clip: 'a1', prop: 'volume', at: 4_000_000, value: 0.25 }]));
  await expect(vol(page, 'a1')).toHaveAttribute('data-volume-keys', '2');
  const d = await vol(page, 'a1').locator('.ed-vol-line').getAttribute('d');
  expect(Number(/^M0\.0 ([\d.]+)/.exec(d!)![1])).toBeCloseTo(H, 0);
  await select(page, ['v1']);
  await expect(vol(page, 'a1')).not.toHaveAttribute('data-live', '');
  await expect(vol(page, 'a1').locator('[data-volume-hit]')).toHaveCount(0);
  await save(page);
});

test('K2 重选片段：右键「重选片段」，位置长度不动、换素材里的另一段（core 的 slip，一步）；键盘挪、Esc 不改', async ({ page }) => {
  await open(page);
  const v2 = await clipOf(page, 'v2');
  await rightMenu(page, 'v2', '重选片段');
  await expect(page.getByTestId('reselect')).toBeVisible();
  await expect(page.getByTestId('reselect-strip')).toHaveAttribute('aria-valuenow', String(v2.src_in));
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('Escape');
  await expect(page.getByTestId('reselect')).toHaveCount(0);
  expect((await recs(page)).length).toBe(0);
  await rightMenu(page, 'v2', '重选片段');
  await step(page, '重选片段');
  await page.keyboard.press('Shift+ArrowRight');
  await page.keyboard.press('Enter');
  const [op] = await nth(page, 1) as { op: string; clip: string; by: number }[];
  expect(op).toMatchObject({ op: 'slip', clip: 'v2' });
  expect(Math.abs(op!.by - S)).toBeLessThan(34_000);
  const [start, src_in] = await shows(page, '重选片段', ['clip:v2/start', 'clip:v2/src_in', 'clip:v2/src_out', 'track:tM#spans']) as number[];
  expect(start).toBe(v2.start);
  expect(src_in).toBe(v2.src_in + op!.by);
  await rightMenu(page, 'v2', '重选片段');
  const s = (await page.getByTestId('reselect-strip').boundingBox())!;
  await page.mouse.click(s.x + s.width * 0.9, s.y + s.height / 2);
  const now = Number(await page.getByTestId('reselect-strip').getAttribute('aria-valuenow'));
  expect(now).toBeGreaterThan(v2.src_in + S * 5);
  await page.getByRole('button', { name: '取消' }).click();
  await page.locator('.ed-row [data-clip-id="x1"]').click({ button: 'right' });
  await expect(page.getByTestId('clip-menu').getByRole('menuitem', { name: '重选片段' })).toHaveCount(0);
  await save(page);
});

test('K2 轨道：拖下边改高度、右键挑高度（存进草稿且可恢复默认）、双击名字就地改名（set_track /name，一步）', async ({ page }) => {
  await open(page);
  const row = page.locator('.ed-row[data-track="tA"]');
  const h0 = (await row.boundingBox())!.height;
  const hd = (await page.locator('[data-track-head="tA"] [data-testid=track-resize]').boundingBox())!;
  await step(page, '拖轨高');
  await page.mouse.move(hd.x + 40, hd.y + hd.height / 2);
  await page.mouse.down();
  await page.mouse.move(hd.x + 40, hd.y + hd.height / 2 + 30, { steps: 5 });
  await page.mouse.up();
  await expect.poll(async () => Math.round((await row.boundingBox())!.height)).toBe(Math.round(h0 + 30));
  expect(await nth(page, 1)).toEqual([{ op: 'set_track', track: 'tA', path: '/height', value: Math.round(h0 + 30) }]);
  expect(await shows(page, '拖轨高', ['track:tA/height'])).toEqual([Math.round(h0 + 30)]);
  expect(await run(page, 'window.__ed.store.state.trackH')).toEqual({});
  await step(page, '选轨高');
  await page.locator('[data-track-head="tT"]').click({ button: 'right' });
  await page.getByTestId('track-menu').getByRole('menuitemradio', { name: '高', exact: true }).click();
  await expect.poll(async () => Math.round((await page.locator('.ed-row[data-track="tT"]').boundingBox())!.height)).toBe(42);
  expect(await nth(page, 2)).toEqual([{ op: 'set_track', track: 'tT', path: '/height', value: 42 }]);
  expect(await shows(page, '选轨高', ['track:tT/height'])).toEqual([42]);
  await step(page, '恢复轨高');
  await page.locator('[data-track-head="tT"]').click({ button: 'right' });
  await expect(page.getByTestId('track-menu').getByRole('menuitemradio', { name: '高', exact: true })).toHaveAttribute('aria-checked', 'true');
  await page.getByTestId('track-menu').getByRole('menuitemradio', { name: '默认高度' }).click();
  await expect.poll(async () => Math.round((await page.locator('.ed-row[data-track="tT"]').boundingBox())!.height)).toBe(24);
  expect(await nth(page, 3)).toEqual([{ op: 'set_track', track: 'tT', path: '/height', value: null }]);
  expect(await shows(page, '恢复轨高', ['track:tT/height', 'track:tA/height'])).toEqual([null, Math.round(h0 + 30)]);
  expect(await recCount(page)).toBe(3);
  await step(page, '轨道改名');
  await page.locator('[data-track-head="tT"] [data-testid=track-name]').dblclick();
  await page.getByTestId('track-name-input').fill('标题字');
  await page.getByTestId('track-name-input').press('Enter');
  expect(await nth(page, 4)).toEqual([{ op: 'set_track', track: 'tT', path: '/name', value: '标题字' }]);
  await expect(page.locator('[data-track-head="tT"] [data-testid=track-name]')).toHaveText('标题字');
  await shows(page, '轨道改名', ['track:tT/name']);
  await save(page);
});

test('K2 画面放大：200%、⌘滚轮以鼠标处为中心、滚轮挪；白框、点画面选层、框选打码都跟着放大后的画面走', async ({ page }) => {
  await open(page);
  await ed(page, (e) => { e.store.apply([{ op: 'set', clip: 'x1', path: '/visual/transform/y', value: -400 }]); e.store.seek(1_000_000); e.store.set({ selection: ['x1'] }); });
  await expect.poll(async () => (await clipOf(page, 'x1')).visual?.transform).toMatchObject({ y: -400 });
  await page.waitForTimeout(100);
  const st0 = (await page.getByTestId('stage').boundingBox())!;
  const f0 = (await page.getByTestId('sel-frame').boundingBox())!;
  const rel = (f: typeof f0, st: typeof st0) => [(f.x - st.x) / st.width, (f.y - st.y) / st.height, f.width / st.width, f.height / st.height];
  await page.getByTestId('viewer-zoom').click();
  await page.getByTestId('viewer-zoom-menu').getByRole('menuitemradio', { name: '200%' }).click();
  await expect(page.getByTestId('stage-wrap')).toHaveAttribute('data-zoomed', '');
  const st1 = (await page.getByTestId('stage').boundingBox())!;
  expect(Math.abs(st1.width - 2160)).toBeLessThan(2);
  await expect(page.getByTestId('viewer-zoom')).toHaveText(/200%/);
  const f1 = (await page.getByTestId('sel-frame').boundingBox())!;
  rel(f1, st1).forEach((v, i) => expect(Math.abs(v - rel(f0, st0)[i]!)).toBeLessThan(0.004));
  await page.getByTestId('viewer-zoom').click();
  await page.getByTestId('viewer-zoom-menu').getByRole('menuitemradio', { name: '适应' }).click();
  await expect(page.getByTestId('stage-wrap')).not.toHaveAttribute('data-zoomed', '');
  const fc = [f0.x + f0.width / 2, f0.y + f0.height / 2] as const;
  await page.mouse.move(fc[0], fc[1]);
  await page.keyboard.down('Control');
  await page.mouse.wheel(0, -120);
  await page.keyboard.up('Control');
  await expect(page.getByTestId('stage-wrap')).toHaveAttribute('data-zoomed', '');
  const f2 = (await page.getByTestId('sel-frame').boundingBox())!;
  expect(Math.abs(f2.x + f2.width / 2 - fc[0])).toBeLessThan(3);
  expect(Math.abs(f2.y + f2.height / 2 - fc[1])).toBeLessThan(3);
  await ed(page, (e) => e.store.set({ selection: [] }));
  await page.mouse.click(fc[0], fc[1]);
  await expect.poll(() => ed(page, (e) => e.store.state.selection)).toEqual(['x1']);
  const before = (await page.getByTestId('stage').boundingBox())!;
  await page.mouse.wheel(0, 60);
  await expect.poll(async () => Math.abs(before.y - (await page.getByTestId('stage').boundingBox())!.y - 60) <= 1).toBe(true);
  await ed(page, (e) => e.store.set({ boxFor: 'v1', selection: [] }));
  const st = (await page.getByTestId('stage').boundingBox())!, wrap = (await page.getByTestId('stage-wrap').boundingBox())!;
  const a = [wrap.x + wrap.width * 0.3, wrap.y + wrap.height * 0.3], b = [wrap.x + wrap.width * 0.6, wrap.y + wrap.height * 0.7];
  await page.mouse.move(a[0]!, a[1]!);
  await page.mouse.down();
  await page.mouse.move(b[0]!, b[1]!, { steps: 4 });
  await page.mouse.up();
  await expect.poll(() => ed(page, (e) => e.backend.pv.find((x) => x.startsWith('feature yunxin.pic-mask')) ?? '')).toContain('"kind":"box"');
  const input = JSON.parse((await ed(page, (e) => e.backend.pv.find((x) => x.startsWith('feature yunxin.pic-mask'))!)).replace('feature yunxin.pic-mask ', '')) as { box: { x: number; y: number; w: number; h: number } };
  expect(Math.abs(input.box.x - (a[0]! - st.x) / st.width)).toBeLessThan(0.02);
  expect(Math.abs(input.box.y - (a[1]! - st.y) / st.height)).toBeLessThan(0.02);
  expect(Math.abs(input.box.w - (b[0]! - a[0]!) / st.width)).toBeLessThan(0.02);
  expect(Math.abs(input.box.h - (b[1]! - a[1]!) / st.height)).toBeLessThan(0.02);
});

test('K2 音量表：只听预览真混出来的（preview:state.levels）；静音在底、−6 dB 的峰值和均方根、爆了亮灯点了灭、停了落回去', async ({ page }) => {
  await open(page, {}, '?native=1');
  const set = (lv: unknown) => run(page, `window.__ed.backend.levels = ${JSON.stringify(lv)}`);
  const lane = (i: number) => page.getByTestId('meters').locator('.ed-meter').nth(i);
  await expect(page.getByTestId('meters')).toBeVisible();
  await set({ peak: [0, 0], rms: [0, 0] });
  await expect(lane(0)).toHaveAttribute('data-peak-db', '-60.0');
  await expect(page.getByTestId('meters-peak')).toHaveText('−∞');
  await set({ peak: [0.5, 0.25], rms: [0.5 / Math.SQRT2, 0.25 / Math.SQRT2] });
  await expect(lane(0)).toHaveAttribute('data-peak-db', '-6.0');
  await expect(lane(0)).toHaveAttribute('data-rms-db', '-9.0');
  await expect(lane(1)).toHaveAttribute('data-peak-db', '-12.0');
  await expect(page.getByTestId('meters-peak')).toHaveText('−6.0');
  await expect(page.getByTestId('meter-clip-0')).not.toHaveAttribute('data-on', '');
  await set({ peak: [1.4, 0.5], rms: [0.9, 0.3] });
  await expect(page.getByTestId('meter-clip-0')).toHaveAttribute('data-on', '');
  await expect(page.getByTestId('meter-clip-1')).not.toHaveAttribute('data-on', '');
  await set(null);
  await page.getByTestId('meter-clip-0').click();
  await expect(page.getByTestId('meter-clip-0')).not.toHaveAttribute('data-on', '');
  await expect(lane(0)).toHaveAttribute('data-peak-db', '-60.0', { timeout: 5000 });
});

test('K2 草稿帧率 10 档：照分数存（29.97 = 30000/1001），草稿里存着别的照原样多一项', async ({ page }) => {
  await open(page);
  await select(page, []);
  const fps = page.getByTestId('draft-fps');
  await expect(fps.locator('option')).toHaveCount(10);
  await expect(fps).toHaveValue('30/1');
  await step(page, '帧率');
  await fps.selectOption('30000/1001');
  expect(await nth(page, 1)).toEqual([{ op: 'set_project', path: '/stage/fps', value: { num: 30000, den: 1001 } }]);
  await shows(page, '帧率', ['/stage/fps/num', '/stage/fps/den']);
  await expect(fps).toHaveValue('30000/1001');
  await expect(fps.locator('option:checked')).toHaveText('29.97 帧/秒');
  await save(page);
});

test('K2 草稿设置的运动模糊（K3 画的 stage.motion_blur）：勾上 = 默认 8 个时刻、快门 0.5；快门显示成角度，写进去是比例；关掉写 null', async ({ page }) => {
  await open(page);
  await select(page, []);
  const sec = page.locator('[data-testid=props] [data-section="motion-blur"]');
  await expect(sec.locator('input[type=range]')).toHaveCount(0);
  await step(page, '开运动模糊');
  await sec.getByRole('checkbox').click();
  expect(await nth(page, 1)).toEqual([{ op: 'set_project', path: '/stage/motion_blur', value: { samples: 8, shutter: 0.5 } }]);
  await shows(page, '开运动模糊', ['/stage/motion_blur/samples', '/stage/motion_blur/shutter']);
  await expect(page.getByTestId('mb-shutter').getByRole('textbox')).toHaveValue('180');
  await step(page, '运动模糊快门');
  await page.getByTestId('mb-shutter').getByRole('textbox').fill('270');
  await page.getByTestId('mb-shutter').getByRole('textbox').press('Enter');
  expect(await nth(page, 2)).toEqual([{ op: 'set_project', path: '/stage/motion_blur/shutter', value: 0.75 }]);
  await shows(page, '运动模糊快门', ['/stage/motion_blur/shutter']);
  await step(page, '关运动模糊');
  await sec.getByRole('checkbox').click();
  expect(await nth(page, 3)).toEqual([{ op: 'set_project', path: '/stage/motion_blur', value: null }]);
  await shows(page, '关运动模糊', ['/stage/motion_blur']);
  await save(page);
});
