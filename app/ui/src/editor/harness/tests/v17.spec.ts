import { expect, test, type Page } from '@playwright/test';

const shotsDir = () => process.env.SHOTS ?? test.info().outputDir;
type W = { __ed: { store: { state: { rate: number; playing: boolean; selection: string[] }; seek: (t: number) => void; select: (id: string) => void }; backend: { pv: string[]; pvError: string | null } }; __modelsAsked?: { message: string } };
const js = <T,>(page: Page, f: (w: W) => T) => page.evaluate(`(${f.toString()})(window)`) as Promise<T>;
const open = async (page: Page, q = '') => { await page.setViewportSize({ width: 1440, height: 900 }); await page.goto('/' + q); await page.locator('[data-clip-id="v1"]').waitFor(); };
const pv = (page: Page) => js(page, (w) => w.__ed.backend.pv.slice());

test('J/K/L：J 倒放（再按 −2），L 正放，K 停', async ({ page }) => {
  await open(page, '?native=1');
  await js(page, (w) => w.__ed.store.seek(5_000_000));
  await page.keyboard.press('j'); await page.waitForTimeout(150);
  await page.keyboard.press('j'); await page.waitForTimeout(150);
  expect(await js(page, (w) => w.__ed.store.state.rate)).toBe(-2);
  await page.keyboard.press('k'); await page.waitForTimeout(100);
  await page.keyboard.press('l'); await page.waitForTimeout(150);
  await page.keyboard.press('k');
  const log = (await pv(page)).filter((x) => /^(rate|play|pause)/.test(x));
  expect(log).toEqual(['rate -1', 'play', 'rate -2', 'play', 'pause', 'rate 1', 'play', 'pause']);
});

test('预览报某一层画不出来：角上说，点 × 收起', async ({ page }) => {
  await open(page, '?native=1');
  await js(page, (w) => { w.__ed.backend.pvError = '贴纸「小红花」找不到，这一层先不画'; });
  await expect(page.getByTestId('preview-error')).toContainText('小红花');
  await page.getByTestId('player').screenshot({ path: `${shotsDir()}/v17-preview-error.png` });
  await page.getByRole('button', { name: '知道了' }).click();
  await expect(page.getByTestId('preview-error')).toBeHidden();
});

test('打码：还露脸时显眼地说哪段哪几秒，不说“打好了”', async ({ page }) => {
  await open(page);
  await page.locator('[data-clip-id="v2"]').click();
  await page.getByRole('tab', { name: '打码' }).click();
  await page.getByRole('button', { name: '自动挡人脸' }).click();
  await expect(page.getByTestId('runchip')).toBeVisible();
  await expect(page.getByRole('progressbar', { name: /正在打码/ })).toBeVisible();
  const note = page.getByTestId('feat-note');
  await expect(note).toContainText('还没挡干净');
  await expect(note).toContainText('1.2–2.0 秒');
  await expect(note).not.toContainText('打好了');
  await expect(note).toHaveAttribute('data-tone', 'warn');
  await page.getByTestId('props').screenshot({ path: `${shotsDir()}/v17-mask-warn.png` });
});

test('打码“框一块”：在画面上拖框，发 kind:box（框的比例、素材秒数），说明没查脸', async ({ page }) => {
  await open(page);
  await page.locator('[data-clip-id="v1"]').click();
  await page.getByRole('tab', { name: '打码' }).click();
  await page.getByTestId('mask-box').click();
  const b = (await page.getByTestId('box-draw').boundingBox())!;
  await page.mouse.move(b.x + b.width * 0.25, b.y + b.height * 0.2); await page.mouse.down();
  await page.mouse.move(b.x + b.width * 0.75, b.y + b.height * 0.5, { steps: 5 });
  await page.getByTestId('player').screenshot({ path: `${shotsDir()}/v17-mask-box-draw.png` });
  await page.mouse.up();
  await expect(page.getByTestId('feat-note')).toContainText('没有逐帧查脸');
  const call = (await pv(page)).find((x) => x.startsWith('feature yunxin.pic-mask'))!;
  const input = JSON.parse(call.replace('feature yunxin.pic-mask ', ''));
  expect(input).toMatchObject({ kind: 'box', clips: ['v1'] });
  expect(input.box.x).toBeCloseTo(0.25, 1); expect(input.box.y).toBeCloseTo(0.2, 1);
  expect(input.box.w).toBeCloseTo(0.5, 1); expect(input.box.h).toBeCloseTo(0.3, 1);
  expect(typeof input.at).toBe('number');
});

test('防抖：进度、停；跑的时候别的按钮用不了，改动提示排队', async ({ page }) => {
  await open(page);
  await page.locator('[data-clip-id="v1"]').click();
  await page.getByRole('button', { name: '标准' }).click();
  await expect(page.getByTestId('runchip')).toContainText('正在防抖');
  await page.getByRole('tab', { name: '音频' }).click();
  await expect(page.getByRole('button', { name: '去掉杂音' })).toBeDisabled();
  await page.getByRole('textbox', { name: '音量数值' }).fill('-6');
  await page.getByRole('textbox', { name: '音量数值' }).press('Enter');
  await expect(page.getByRole('status').filter({ hasText: '排着队' })).toBeVisible();
  await page.locator('.ed-tl').screenshot({ path: `${shotsDir()}/v17-running-toolbar.png` });
  await page.getByTestId('runchip').getByRole('button').click();
  await expect(page.getByTestId('runchip')).toBeHidden();
  expect(await pv(page)).toContain('feature_cancel');
  await page.getByRole('tab', { name: '画面' }).click();
  await expect(page.getByTestId('feat-note')).toContainText('已停下');
});

test('人声分离缺模型：打开下载，不甩原始错误', async ({ page }) => {
  await open(page);
  await page.locator('[data-clip-id="v1"]').click();
  await page.getByRole('tab', { name: '音频' }).click();
  await page.getByRole('button', { name: '只留人声' }).click();
  await expect.poll(() => js(page, (w) => w.__modelsAsked?.message ?? '')).toContain('人声分离的模型');
});
