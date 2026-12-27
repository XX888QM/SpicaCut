import { expect, test, type Page } from '@playwright/test';
import { writeFileSync } from 'node:fs';
import { recording, sources } from '../sources';

const OUT = recording('features.json');
type Call = { name: string; input: Record<string, unknown> };
type Ed = { store: { apply: (ops: unknown[]) => Promise<void>; set: (s: unknown) => void; state: { project: { tracks: { clips: { id: string; start: number; source: { type: string } }[] }[] } } }; backend: { featureCalls: Call[]; featureRejected: { name: string; message: string }[] } };
const ed = <T,>(page: Page, f: string) => page.evaluate(`(${f})(window.__ed)`) as Promise<T>;
const idle = (page: Page) => expect.poll(() => ed<boolean>(page, '(e) => !!e.store.state.running'), { timeout: 20_000 }).toBe(false);

async function select(page: Page, id: string) {
  await ed(page, `(e) => { const c = e.store.state.project.tracks.flatMap((t) => t.clips).find((c) => c.id === '${id}'); e.store.set({ selection: [c.id], playhead: c.start + 100000 }); }`);
  await page.waitForTimeout(80);
}

async function clickAll(page: Page) {
  const props = page.getByTestId('props');
  for (let i = 0; i < 20; i++) {
    const c = props.locator('.ed-props-body [role=checkbox][aria-checked=false]').first();
    if (!(await c.count()) || !(await c.isEnabled())) break;
    const h = (await c.elementHandle())!;
    await h.click();
    await page.waitForFunction((e) => !e.isConnected || e.getAttribute('aria-checked') === 'true' || !!document.querySelector('[data-testid=runbar]'), h, { timeout: 5_000 }).catch(() => {});
    await idle(page);
    await expect(page.getByTestId('runbar')).toHaveCount(0, { timeout: 20_000 });
  }
  for (let i = 0; i < 40; i++) { const t = props.locator('.ed-sec-title[aria-expanded=false]').first(); if (!(await t.count())) break; await t.click(); }
  const done = new Set<string>();
  for (;;) {
    await idle(page);
    const keys = await props.locator('[data-testid^="feat-"]:not([data-testid=feat-note]) button:not([data-try])').evaluateAll((bs) => bs.map((b) => {
      const e = b as HTMLButtonElement;
      return { key: `${e.closest('[data-testid]')?.getAttribute('data-testid')}|${e.innerText.trim()}`, ok: !e.disabled && e.offsetParent !== null };
    }));
    const next = keys.find((k) => k.ok && !done.has(k.key));
    if (!next) return;
    done.add(next.key);
    const [group, label] = next.key.split('|');
    await props.locator(`[data-testid="${group}"] button`, { hasText: label! }).filter({ hasText: new RegExp(`^${label!.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}$`) }).first().click();
    await idle(page);
    await expect(page.getByTestId('runbar')).toHaveCount(0, { timeout: 20_000 });
  }
}

test('每个功能按钮发的输入都合 engine 的写法（录下来给真 Session::run 重放）', async ({ page }) => {
  test.setTimeout(600_000);
  await page.setViewportSize({ width: 1440, height: 1400 });
  await page.goto('/');
  await page.locator('[data-clip-id="v1"]').waitFor();
  await ed(page, `(e) => e.store.apply([{ op: 'add_track', kind: 'video', id: 'tw' }, { op: 'add_clip', track: 'tw', clip: { id: 'wimg', source: { type: 'image', path: 'media/门头.png' }, start: 0, src_in: 0, src_out: 3000000 } }])`);
  for (const id of ['v1', 'a1', 'wimg']) {
    await select(page, id);
    const tabs = page.locator('[data-testid=props] .ed-tabs [role=tab]');
    for (let i = 0; i < (await tabs.count()); i++) {
      await tabs.nth(i).click();
      const subs = page.locator('[data-testid=props] .ed-props-body > .ed-seg [role=tab]');
      const n = Math.max(1, await subs.count());
      for (let j = 0; j < n; j++) {
        if (await subs.count()) await subs.nth(j).click();
        await clickAll(page);
      }
    }
  }
  await select(page, 'a1');
  await page.getByTestId('props').getByRole('tab', { name: '音频', exact: true }).click();
  const audio = [
    ['feat-beats', '每一拍', 'yunxin.beats', { clip: 'a1', every: 1 }],
    ['feat-beats', '每两拍', 'yunxin.beats', { clip: 'a1', every: 2 }],
    ['feat-beats', '每四拍（重拍）', 'yunxin.beats', { clip: 'a1', every: 4 }],
    ['feat-duck', '有人说话时变小', 'yunxin.duck', { clips: ['a1'] }],
    ['feat-duck', '去掉并还原', 'yunxin.duck', { clips: ['a1'], off: true }],
  ] as const;
  for (const [group, label, name, input] of audio) {
    const count = await ed<number>(page, '(e) => e.backend.featureCalls.length');
    await page.getByTestId(group).getByRole('button', { name: label, exact: true }).click();
    await expect.poll(() => ed<number>(page, '(e) => e.backend.featureCalls.length')).toBe(count + 1);
    expect(await ed<Call>(page, '(e) => e.backend.featureCalls.at(-1)')).toEqual({ name, input });
    await idle(page);
  }
  await select(page, 'v1');
  await page.getByRole('tab', { name: '画面' }).click();
  await page.getByRole('tab', { name: '打码' }).click();
  await page.getByTestId('mask-box').click();
  const b = (await page.getByTestId('box-draw').boundingBox())!;
  await page.mouse.move(b.x + b.width * 0.25, b.y + b.height * 0.2); await page.mouse.down();
  await page.mouse.move(b.x + b.width * 0.75, b.y + b.height * 0.5, { steps: 5 }); await page.mouse.up();
  await expect(page.getByTestId('runbar')).toHaveCount(0, { timeout: 20_000 });

  const panel = page.getByTestId('feature-panel'), menu = page.getByTestId('clip-menu');
  const finish = () => expect(page.getByTestId('runchip')).toHaveCount(0, { timeout: 20_000 });
  const pick = (ids: string[]) => ed(page, `(e) => e.store.set({ selection: ${JSON.stringify(ids)} })`);
  const right = () => page.locator('.ed-row [data-clip-id="v1"]').click({ button: 'right' });
  async function everyOption(open: () => Promise<unknown>) {
    await open();
    const groups = await panel.locator('[role=radiogroup]').evaluateAll((gs) => gs.map((g) => g.querySelectorAll('[role=radio]').length));
    await panel.getByRole('button', { name: '取消' }).click();
    for (let g = 0; g < Math.max(1, groups.length); g++) {
      for (let r = 0; r < (groups[g] ?? 1); r++) {
        await open();
        if (groups.length) await panel.locator('[role=radiogroup]').nth(g).locator('[role=radio]').nth(r).click();
        await page.getByTestId('feature-go').click();
        await finish();
      }
    }
  }
  await page.keyboard.press('Escape');
  for (const ids of [['v1', 'v2'], ['v1', 'v2', 'v3'], ['v1', 'v2', 'v3', 'v4']]) {
    await pick(ids);
    await everyOption(async () => { await right(); await menu.getByRole('menuitem', { name: '分屏…' }).click(); });
  }
  await pick(['v1', 'v2']);
  await right(); await menu.getByRole('menuitem', { name: '按镜头切开' }).click(); await finish();
  await everyOption(async () => { await right(); await menu.getByRole('menuitem', { name: '整片变速…' }).click(); });
  await page.keyboard.press('Escape');
  await everyOption(() => page.getByTestId('tb-beat-arrange').click());
  await pick([]);
  await everyOption(() => page.getByTestId('tb-beat-fx').click());

  const { calls, rejected, kinds } = await ed<{ calls: Call[]; rejected: { name: string; message: string }[]; kinds: Record<string, string> }>(page, `(e) => {
    const all = e.store.state.project.tracks.flatMap((t) => t.clips);
    const used = new Set(e.backend.featureCalls.flatMap((c) => [c.input.clip, ...(Array.isArray(c.input.clips) ? c.input.clips : [])]).filter(Boolean));
    return { calls: e.backend.featureCalls, rejected: e.backend.featureRejected, kinds: Object.fromEntries(all.filter((c) => used.has(c.id)).map((c) => [c.id, c.source.type])) };
  }`);
  writeFileSync(OUT, JSON.stringify({ note: '属性面板、播放器、时间线的功能按钮点遍后发的每个 feature_run（tests/features.spec.ts 生成）；crates/engine 的 tests/inputs.rs 照 engine 的写法查、拿真 Session::run 重放', sources: sources(), kinds, calls }, null, 1));
  console.log(`功能调用 ${calls.length} 次：${[...new Set(calls.map((c) => c.name))].join('、')}`);
  expect(rejected.map((r) => r.message)).toEqual([]);
  const names = new Set(calls.map((c) => c.name));
  for (const n of ['yunxin.pic-mask', 'yunxin.pic-cutout', 'yunxin.pic-reshape', 'yunxin.motion-edit', 'yunxin.voice', 'yunxin.beats', 'yunxin.duck', 'yunxin.even',
    'yunxin.pic-split', 'yunxin.pic-shots', 'yunxin.speed-all', 'yunxin.beat-arrange', 'yunxin.beat-fx']) expect(names, n).toContain(n);
  expect(calls.filter((c) => c.name === 'yunxin.voice').length).toBeGreaterThanOrEqual(24);
});
