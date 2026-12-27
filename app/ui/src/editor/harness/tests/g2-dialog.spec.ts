import { expect, test, type Page } from '@playwright/test';
import { tplById, withStart } from '../../props/templateFill';

type Fill = { media: { path: string; video: boolean; secs?: number }[]; starts?: Record<string, number> };
const used = (page: Page) => page.evaluate(() => (window as unknown as { __tpl: { used?: Fill } }).__tpl.used);
const VIDEO = 'media/走一圈.mp4', PHOTO = 'media/照片1.png';

async function open(page: Page, id: string) {
  await page.goto(`/template.html?tpl=${encodeURIComponent(id)}`);
  await page.getByRole('button', { name: '放到播放头' }).waitFor();
  return page.locator('select[aria-label^="第 "]');
}

test('视频那一格设起点：夹到剩下刚好放完；照片那格没有；发出去的 fill 带 starts，跟属性面板算的一样', async ({ page }) => {
  const slots = await open(page, 'burn');
  await slots.nth(0).selectOption(VIDEO);
  await slots.nth(1).selectOption(PHOTO);
  await expect(page.getByTestId('tpl-start-1')).toHaveCount(0);
  const box = page.getByTestId('tpl-start-0').getByRole('textbox', { name: '从第几秒开始放数值', exact: true });
  await box.fill('9'); await box.press('Enter');
  await expect(box).toHaveValue('3.5');
  await page.getByRole('button', { name: '放到播放头' }).click();
  const fill = (await used(page))!;
  expect(fill.starts).toEqual({ 0: 3.5 });
  expect(withStart({ fill: { media: fill.media } }, tplById('burn')!, 0, 9).fill!.starts).toEqual(fill.starts);
});

test('设了起点以后换素材、换成照片：发出去不带 starts（回到从头放）；没设的不多出 starts', async ({ page }) => {
  let slots = await open(page, 'burn');
  await slots.nth(0).selectOption(VIDEO);
  const box = page.getByTestId('tpl-start-0').getByRole('textbox', { name: '从第几秒开始放数值', exact: true });
  await box.fill('2'); await box.press('Enter');
  await slots.nth(0).selectOption(PHOTO);
  await expect(page.getByTestId('tpl-start-0')).toHaveCount(0);
  await slots.nth(0).selectOption(VIDEO);
  await expect(box).toHaveValue('0.0');
  await page.getByRole('button', { name: '放到播放头' }).click();
  expect((await used(page))!.starts).toBeUndefined();
  slots = await open(page, 'road');
  await slots.nth(0).selectOption(VIDEO);
  await page.getByRole('button', { name: '放到播放头' }).click();
  expect(Object.keys((await used(page))!)).toEqual(['media', 'texts', 'theme']);
});

test('口播包装：整套跟着视频伸缩，不出「从第几秒开始放」', async ({ page }) => {
  const slots = await open(page, 'talk');
  await slots.nth(0).selectOption(VIDEO);
  await expect(page.locator('[data-testid^="tpl-start-"], [data-start-none]')).toHaveCount(0);
});
