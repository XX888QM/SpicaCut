import { test, expect, type Page } from '@playwright/test';

type StudioWindow = Window & {
  __studio: { open(tool: string, options: object): void };
  finish: (outcome: 'success' | 'failed' | 'changed' | 'private') => void;
  requests: { cmd: string; args: { run?: string; revision?: number } }[];
};

async function open(page: Page, tool: string, instruction = '') {
  await page.goto('/studio.html');
  await page.waitForFunction(() => !!(window as unknown as StudioWindow).__studio);
  await page.evaluate(async ({ tool, instruction }) => {
    const w = window as unknown as StudioWindow;
    const { mock } = await import(performance.getEntriesByType('resource').find(r => r.name.includes('/api/mock.ts'))!.name);
    const call = mock.call.bind(mock);
    w.requests = [];
    let revision = 0;
    mock.call = async (cmd: string, args: { run?: string; revision?: number }) => {
      if (cmd === 'project_snapshot') return { ...await call(cmd, args), revision };
      if (cmd === 'preflight_scan' || cmd === 'preflight_cancel') w.requests.push({ cmd, args });
      if (cmd === 'preflight_cancel') {
        if (w.requests.filter(r => r.cmd === cmd).length === 1) throw new Error('offline');
        w.finish('failed');
      }
      if (cmd !== 'ai_find_typos' && cmd !== 'ai_publish_copy') return call(cmd, args);
      w.requests.push({ cmd, args });
      return new Promise((resolve, reject) => {
        w.finish = outcome => {
          if (outcome === 'failed') return reject(new Error('offline'));
          if (outcome === 'changed') revision++;
          if (cmd === 'ai_find_typos') return resolve({ errors: [{ at: 0, wrong: '押今', right: '押金' }], skipped: outcome === 'private' ? 2 : 0 });
          const copy = { caption: '新正文', tags: ['自驾'], coverTitle: '新封面' };
          resolve({ titles: ['甲', '乙', '丙', '丁', '戊'], platforms: { douyin: copy, xiaohongshu: copy, channels: copy }, skipped: 0 });
        };
      });
    };
    w.__studio.open(tool, { draftId: 'd1', instruction });
  }, { tool, instruction });
}

const requests = (page: Page) => page.evaluate(() => (window as unknown as StudioWindow).requests);
const title = (page: Page) => page.getByRole('textbox', { name: '标题 1', exact: true });

for (const outcome of ['success', 'failed'] as const) {
  test('发布文案等待中手改保留，跨入口再开不丢 · ' + outcome, async ({ page }) => {
    await open(page, 'publish', '周末自驾');
    await page.getByRole('button', { name: '生成文案' }).click();
    await title(page).fill('手改标题');
    await page.getByTestId('publish-caption').fill('手改正文');
    await page.evaluate(result => (window as unknown as StudioWindow).finish(result), outcome);
    await expect(page.getByRole('button', { name: '替换当前文案' })).toBeVisible();
    await expect(page.getByTestId('publish-source')).toContainText('手动修改');
    if (outcome === 'failed') await expect(page.getByText(/offline/)).toBeVisible();
    await expect(title(page)).toHaveValue('手改标题');
    await expect(page.getByTestId('publish-caption')).toHaveValue('手改正文');
    await page.getByRole('button', { name: '取消替换' }).click();
    await open(page, 'publish');
    await expect(title(page)).toHaveValue('手改标题');
    await expect(page.getByTestId('publish-caption')).toHaveValue('手改正文');
    await expect(page.getByTestId('publish-points')).toHaveValue('周末自驾');
    await expect(page.getByTestId('publish-source')).toContainText('手动修改');
    await page.getByRole('button', { name: '生成文案' }).click();
    await page.evaluate(() => (window as unknown as StudioWindow).finish('success'));
    await page.getByRole('button', { name: '替换当前文案' }).click();
    await expect(page.getByTestId('publish-caption')).toHaveValue('新正文');
    await expect(page.getByTestId('publish-source')).toContainText('AI 写成');
  });
}

test('手改的标题和要点发送前过滤，等待时又改了输入则旧结果失效', async ({ page }) => {
  await open(page, 'publish');
  await title(page).fill('微 信：hidden_contact');
  await page.getByTestId('publish-topic').fill('账号 hidden_account');
  await page.getByTestId('publish-points').fill('正常要点\n薇信：hidden_owner');
  await page.getByRole('button', { name: '生成文案' }).click();
  const sent = JSON.stringify(await requests(page));
  expect(sent).toContain('正常要点');
  expect(sent).not.toContain('hidden_');
  await page.getByTestId('publish-topic').fill('新的主题');
  await page.evaluate(() => (window as unknown as StudioWindow).finish('success'));
  await expect(page.getByRole('button', { name: '生成文案' })).toBeEnabled();
  await expect(page.getByRole('button', { name: '替换当前文案' })).toHaveCount(0);
  await expect(title(page)).toHaveValue('微 信：hidden_contact');
});

test('再次打开时换了当前品牌，不把新品牌带进旧文案请求', async ({ page }) => {
  await open(page, 'publish');
  const saveBrand = (company: string) => page.evaluate(async company => {
    const brands = await import(performance.getEntriesByType('resource').find(r => r.name.includes('/studio/brandKit.ts'))!.name);
    brands.saveBrand(brands.readBrands(), { ...brands.newBrand(), company });
  }, company);
  await saveBrand('旧品牌');
  await open(page, 'publish');
  await page.getByText('采用当前品牌、卖点和话术').click();
  await page.getByTestId('publish-topic').fill('手写主题');
  await open(page, 'publish');
  await expect(page.getByRole('checkbox')).toBeChecked();
  await saveBrand('新品牌');
  await open(page, 'publish');
  await expect(page.getByRole('checkbox')).not.toBeChecked();
  await expect(page.getByText(/上次选择的品牌/)).toBeVisible();
  await page.getByRole('button', { name: '生成文案' }).click();
  const sent = JSON.stringify(await requests(page));
  expect(sent).toContain('手写主题');
  expect(sent).not.toMatch(/新品牌|旧品牌/);
  await page.evaluate(() => (window as unknown as StudioWindow).finish('success'));
  await expect(page.getByTestId('publish-caption')).toHaveValue('新正文');
});

test('校字期间同一草稿发出更改事件，取消送达失败也不展示旧回包', async ({ page }) => {
  await open(page, 'preflight');
  await page.getByText('再用 AI 查错别字', { exact: false }).click();
  await page.locator('[data-preflight=scan]').click();
  await expect(page.getByText('正在用 AI 检查错别字…')).toBeVisible();
  await page.evaluate(async () => {
    const { mock } = await import(performance.getEntriesByType('resource').find(r => r.name.includes('/api/mock.ts'))!.name);
    mock.emit('project:changed', { id: 'd1', revision: 1 });
    (window as unknown as StudioWindow).finish('success');
  });
  await expect(page.getByRole('alert')).toContainText('草稿有变化');
  await expect(page.locator('[data-preflight=result]')).toHaveCount(0);
  const calls = await requests(page);
  expect(calls.map(c => c.cmd)).toEqual(['preflight_scan', 'ai_find_typos', 'preflight_cancel']);
  expect(calls[2]!.args.run).toBe(calls[0]!.args.run);
});

test('导出前未勾选不联网，校字后再次核对草稿，取消失败可重试且新检查可完成', async ({ page }) => {
  await open(page, 'preflight');
  const start = page.locator('[data-preflight=scan]');
  const stop = page.locator('[data-preflight=cancel]');
  const result = page.locator('[data-preflight=result]');
  await start.click();
  await expect(result).toBeVisible();
  expect((await requests(page)).map(r => r.cmd)).toEqual(['preflight_scan']);
  await page.getByText('再用 AI 查错别字', { exact: false }).click();
  await start.click();
  await expect(page.getByText('正在用 AI 检查错别字…')).toBeVisible();
  await page.evaluate(() => (window as unknown as StudioWindow).finish('changed'));
  await expect(page.getByRole('alert')).toContainText('草稿有变化');
  await expect(result).toHaveCount(0);
  await start.click();
  await expect(page.getByText('正在用 AI 检查错别字…')).toBeVisible();
  await stop.click();
  await expect(page.getByRole('alert')).toContainText('停止请求未送达');
  await stop.click();
  await expect(page.getByRole('alert')).toContainText('已取消');
  await expect(result).toHaveCount(0);
  const calls = await requests(page);
  const scan = calls.filter(r => r.cmd === 'preflight_scan').at(-1)!.args.run;
  expect(scan).toBeTruthy();
  expect(calls.filter(r => r.cmd === 'ai_find_typos').at(-1)!.args).toEqual({ id: 'd1', revision: 1, run: scan });
  expect(calls.filter(r => r.cmd === 'preflight_cancel').map(r => r.args.run)).toEqual([scan, scan]);
  await start.click();
  await expect(page.getByText('正在用 AI 检查错别字…')).toBeVisible();
  expect((await requests(page)).at(-1)!.args.run).not.toBe(scan);
  await page.evaluate(() => (window as unknown as StudioWindow).finish('success'));
  await expect(result).toContainText('押今→押金');
});

test('校字跳过了带联系方式的行，结果里说清几行', async ({ page }) => {
  await open(page, 'preflight');
  await page.getByText('再用 AI 查错别字', { exact: false }).click();
  await page.locator('[data-preflight=scan]').click();
  await expect(page.getByText('正在用 AI 检查错别字…')).toBeVisible();
  await page.evaluate(() => (window as unknown as StudioWindow).finish('private'));
  await expect(page.getByTestId('preflight-typo-skipped')).toContainText('2');
  await expect(page.locator('[data-preflight=result]')).toContainText('押今→押金');
});
