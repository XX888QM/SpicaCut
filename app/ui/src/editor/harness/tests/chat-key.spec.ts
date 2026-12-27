import { expect, test } from '@playwright/test';

type ChatWindow = Window & { __yxSettings?: string[]; __chat: { call(cmd: string, args?: unknown): Promise<unknown> } };
const opened = (page: import('@playwright/test').Page) => page.evaluate(() => (window as unknown as ChatWindow).__yxSettings ?? []);

test('没填 Key：快捷句、回车发话都直接去填 Key 的设置，一句也不发、输入的字留着；输入区上方有去填 Key；填好后照常发', async ({ page }) => {
  await page.goto('/chat.html');
  const banner = page.getByTestId('chat-no-key');
  await expect(banner).toBeVisible();
  await expect(banner).toContainText('自定义接口');

  await page.getByRole('button', { name: '一键成片' }).first().click();
  expect(await opened(page)).toEqual(['ai']);
  await expect(page.locator('[data-msg]'), '没填 Key 时快捷句不该白发一句').toHaveCount(0);

  const box = page.getByRole('textbox', { name: '跟 AI 说' });
  await box.fill('把口误剪掉');
  await box.press('Enter');
  expect(await opened(page)).toEqual(['ai', 'ai']);
  await expect(box).toHaveValue('把口误剪掉');
  await expect(page.locator('[data-msg]')).toHaveCount(0);

  await banner.getByRole('button', { name: '去填 Key' }).click();
  expect(await opened(page)).toEqual(['ai', 'ai', 'ai']);

  await page.evaluate(() => (window as unknown as ChatWindow).__chat.call('settings_set', { patch: { ai: { keys: { custom: 'test-only' } } } }));
  await expect(banner).toHaveCount(0);
  await box.press('Enter');
  await expect(page.locator('[data-msg]').first()).toContainText('把口误剪掉');
  expect(await opened(page)).toHaveLength(3);
});
