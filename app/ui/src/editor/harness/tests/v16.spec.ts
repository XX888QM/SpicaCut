import { expect, test, type Page } from '@playwright/test';

type W = { __ed: { store: { state: { live: { revision: number } | null; selection: string[]; range: [number, number] | null; playhead: number; project: { tracks: { id: string; main?: boolean; clips: { id: string; start: number }[] }[] } }; set: (p: object) => void; seek: (t: number) => void }; backend: { pv: string[]; get: () => { tracks: { main?: boolean; clips: { id: string; start: number }[] }[] }; ai: (ops: unknown[], notes?: unknown[]) => { revision: number } } } };
const js = <T,>(page: Page, f: (w: W) => T) => page.evaluate(`(${f.toString()})(window)`) as Promise<T>;
const open = async (page: Page, q = '') => { await page.setViewportSize({ width: 1440, height: 900 }); await page.goto('/' + q); await page.locator('[data-clip-id="v1"]').waitFor(); };

const threeSteps = (page: Page) => js(page, (w) => {
  const b = w.__ed.backend, revs: number[] = [];
  const main = () => b.get().tracks.find((t) => t.main)!.clips;
  revs.push(b.ai([{ op: 'delete', clips: [main()[6]!.id], ripple: true }], ['不要的话']).revision);
  revs.push(b.ai([{ op: 'delete', clips: [main()[4]!.id], ripple: true }], ['停顿']).revision);
  revs.push(b.ai([{ op: 'delete', clips: [main()[2]!.id], ripple: true }], ['重说']).revision);
  const seen: number[] = [];
  (window as unknown as { __seen: number[] }).__seen = seen;
  const tick = () => { const l = w.__ed.store.state.live; if (l && seen.at(-1) !== l.revision) seen.push(l.revision); if (seen.length < 3 || l) requestAnimationFrame(tick); };
  tick();
  return revs;
});

test('一步一个 project:changed：按顺序演完，不重来、不漏', async ({ page }) => {
  await open(page);
  const revs = await threeSteps(page);
  await expect.poll(() => page.evaluate(() => (window as unknown as { __seen: number[] }).__seen), { timeout: 20_000 }).toEqual(revs);
  await expect(page.getByTestId('live-skip')).toBeHidden({ timeout: 10_000 });
  expect(await js(page, (w) => w.__ed.store.state.project.tracks.find((t) => t.main)!.clips.length)).toBe(4);
});

test('跳过动画：直接到最后的样子，这一轮后面来的也不演', async ({ page }) => {
  await open(page);
  await threeSteps(page);
  await page.getByTestId('live-skip').click();
  await expect(page.getByTestId('live-skip')).toBeHidden();
  expect(await js(page, (w) => w.__ed.store.state.project.tracks.find((t) => t.main)!.clips.length)).toBe(4);
  await js(page, (w) => w.__ed.backend.ai([{ op: 'delete', clips: ['v1'], ripple: true }], ['口误']));
  await expect.poll(() => js(page, (w) => w.__ed.store.state.project.tracks.find((t) => t.main)!.clips.length)).toBe(3);
  await expect(page.getByTestId('live-skip')).toBeHidden();
});

test('框选：空白处拖一个框，框到的都选上；点空白跳播放头、取消选择', async ({ page }) => {
  await open(page);
  const a = (await page.locator('[data-clip-id="s1"]').boundingBox())!, b = (await page.locator('[data-clip-id="x2"]').boundingBox())!;
  await page.mouse.move(a.x + 5, a.y - 12); await page.mouse.down();
  await page.mouse.move(b.x + 10, b.y + 6, { steps: 6 });
  await expect(page.getByTestId('box')).toBeVisible();
  await page.mouse.up();
  const sel = await js(page, (w) => w.__ed.store.state.selection);
  expect(sel).toEqual(expect.arrayContaining(['s1', 's2', 's3', 's4', 'x1', 'x2']));
  expect(sel).not.toContain('v1');
  const lanes = (await page.getByTestId('lanes').boundingBox())!;
  await page.mouse.click(lanes.x + 300, lanes.y + 15);
  expect(await js(page, (w) => w.__ed.store.state.selection)).toEqual([]);
});

test('片段上不显示文件后缀', async ({ page }) => {
  await open(page);
  await expect(page.locator('.ed-clip-name', { hasText: '验收口播' }).first()).toBeVisible();
  await expect(page.locator('.ed-clip-name', { hasText: '.mp4' })).toHaveCount(0);
});

test('入点出点：I/O 设、⌥X 清，导出框读 store.state.range', async ({ page }) => {
  await open(page);
  await js(page, (w) => w.__ed.store.seek(1_000_000)); await page.keyboard.press('i');
  await js(page, (w) => w.__ed.store.seek(3_000_000)); await page.keyboard.press('o');
  expect(await js(page, (w) => w.__ed.store.state.range)).toEqual([1_000_000, 3_000_000]);
  await expect(page.getByTestId('range')).toBeVisible();
  await page.keyboard.press('Alt+x');
  expect(await js(page, (w) => w.__ed.store.state.range)).toBeNull();
});

test('L 走 preview_rate（夹在 2 倍）；预览轴走 preview_peek，播放头不动', async ({ page }) => {
  await open(page, '?native=1');
  await page.keyboard.press('j');
  await page.keyboard.press('l'); await page.waitForTimeout(100);
  await page.keyboard.press('l'); await page.waitForTimeout(100);
  await page.keyboard.press('l'); await page.waitForTimeout(100);
  await page.keyboard.press('k');
  const log = await js(page, (w) => w.__ed.backend.pv.slice());
  expect(log.filter((x) => x.startsWith('rate'))).toEqual(['rate -1', 'rate 1', 'rate 2']);
  expect(log).toEqual(expect.arrayContaining(['play', 'pause']));
  await page.getByRole('button', { name: '预览轴' }).click();
  const t0 = await js(page, (w) => w.__ed.store.state.playhead);
  const lanes = (await page.getByTestId('lanes').boundingBox())!;
  await page.mouse.move(lanes.x + 600, lanes.y + 40, { steps: 4 });
  await page.mouse.move(lanes.x + 700, lanes.y + 40, { steps: 4 });
  await page.waitForTimeout(200);
  expect(await js(page, (w) => w.__ed.store.state.playhead)).toBe(t0);
  await page.mouse.move(lanes.x + 300, lanes.y - 80);
  await expect.poll(() => js(page, (w) => w.__ed.backend.pv.slice(-1)[0])).toBe('peek_end');
  expect(await js(page, (w) => w.__ed.backend.pv.includes('peek'))).toBe(true);
});

test('朗读：选音色、念、看进度，配音轨从 project:changed 回来', async ({ page }) => {
  await open(page);
  await page.locator('[data-clip-id="x1"]').click();
  await page.getByRole('tab', { name: '朗读' }).click();
  await page.getByRole('radio', { name: '沉稳男声' }).click();
  await page.getByRole('button', { name: '开始朗读' }).click();
  await expect(page.getByRole('progressbar', { name: '配音进度' })).toBeVisible();
  await expect(page.getByText('念好了')).toBeVisible();
  expect(await js(page, (w) => w.__ed.backend.pv.at(-1))).toBe('speak yun:xiaogang 200000 false');
  await expect(page.locator('[data-track="tVoice"] .ed-clip')).toHaveCount(1);
});
