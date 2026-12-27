import { expect, test, type Page } from '@playwright/test';

type StudioWindow = Window & { __studio: { open(tool: string, options?: object): void; jump(id: string, us: number): void; disable(on: boolean): void } };

async function openBatch(page: Page) {
  await page.goto('/studio.html');
  await page.waitForFunction(() => !!(window as unknown as StudioWindow).__studio);
  await page.evaluate(() => (window as unknown as StudioWindow).__studio.open('batch'));
  await expect(page.getByTestId('batch')).toBeVisible({ timeout: 30_000 });
}
const title = (page: Page) => page.getByRole('textbox', { name: '车型 / 名称' });
const confirmBar = (page: Page) => page.getByTestId('confirm-leave');

test('填了一组还没生成，工作区遮罩要盖上来：弹窗不卸掉，先问；继续填写时填的都在，放弃才关', async ({ page }) => {
  await openBatch(page);
  await title(page).fill('样车一号');
  await page.evaluate(() => (window as unknown as StudioWindow).__studio.disable(true));
  await expect(page.getByTestId('workspace-overlay')).toBeVisible();
  await expect(confirmBar(page), '没问就把填好的分组丢了').toBeVisible();
  await expect(page.getByTestId('batch')).toBeAttached();
  await page.getByRole('button', { name: '继续填写' }).click();
  await expect(confirmBar(page)).toHaveCount(0);
  await expect(title(page)).toHaveValue('样车一号');

  await page.evaluate(() => (window as unknown as StudioWindow).__studio.disable(false));
  await expect(page.getByTestId('workspace-overlay')).toHaveCount(0);
  await page.evaluate(() => (window as unknown as StudioWindow).__studio.disable(true));
  await expect(confirmBar(page)).toBeVisible();
  await page.getByRole('button', { name: '放弃未生成内容' }).click();
  await expect(page.getByTestId('batch')).toHaveCount(0);
  await expect(page.getByRole('dialog')).toHaveCount(0);
});

test('没填东西时工作区遮罩盖上来，弹窗直接关，不多问', async ({ page }) => {
  await openBatch(page);
  await page.evaluate(() => (window as unknown as StudioWindow).__studio.disable(true));
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(confirmBar(page)).toHaveCount(0);
});

test('填了没生成时点打开草稿、去导出：真弹窗先问，继续填写不走，放弃才走', async ({ page }) => {
  await openBatch(page);
  await title(page).fill('样车二号');
  await page.evaluate(() => (window as unknown as StudioWindow).__studio.jump('d1', 120_000));
  await expect(confirmBar(page)).toBeVisible();
  expect(await page.evaluate(() => location.hash), '确认前不能把底下的页面切走').not.toContain('#/edit/d1');
  await page.getByRole('button', { name: '继续填写' }).click();
  await expect(title(page)).toHaveValue('样车二号');

  await page.evaluate(() => (window as unknown as StudioWindow).__studio.open('jobs', { draftIds: ['d1'] }));
  await expect(confirmBar(page)).toBeVisible();
  await expect(page.locator('[data-studio=batch]')).toBeAttached();
  await page.getByRole('button', { name: '放弃未生成内容' }).click();
  await expect(page.locator('[data-studio=jobs]')).toBeVisible();

  await page.evaluate(() => (window as unknown as StudioWindow).__studio.open('batch'));
  await title(page).fill('样车三号');
  await page.evaluate(() => (window as unknown as StudioWindow).__studio.jump('d1', 120_000));
  await page.getByRole('button', { name: '放弃未生成内容' }).click();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  expect(await page.evaluate(() => location.hash)).toBe('#/edit/d1');
});

async function reopen(page: Page, tool = 'batch', options: object = {}) {
  await page.reload();
  await page.waitForFunction(() => !!(window as unknown as StudioWindow).__studio);
  await page.evaluate(([tl, o]) => (window as unknown as StudioWindow).__studio.open(tl as string, o as object), [tool, options] as const);
  await expect(page.locator(`[data-studio=${tool}]`)).toBeAttached({ timeout: 30_000 });
}

test('填了一组还没生成：关掉再开内容还在、说一声是接着上次的；点放弃以后再开就是空的', async ({ page }) => {
  await openBatch(page);
  await title(page).fill('样车一号');
  await reopen(page);
  await expect(title(page), '关窗口再开，填的没了').toHaveValue('样车一号');
  await expect(page.getByTestId('batch-restored')).toBeVisible();
  await page.getByRole('dialog').getByRole('button', { name: '关闭' }).click();
  await expect(confirmBar(page)).toBeVisible();
  await page.getByRole('button', { name: '放弃未生成内容' }).click();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await reopen(page);
  await expect(title(page), '放弃了还恢复').toHaveValue('');
  await expect(page.getByTestId('batch-restored')).toHaveCount(0);
});

test('都生成好了就不再留：再开是空的', async ({ page }) => {
  const plan = { instruction: '一条视频，不要配音，不要配乐' };
  await page.goto('/studio.html');
  await page.waitForFunction(() => !!(window as unknown as StudioWindow).__studio);
  await page.evaluate((o) => (window as unknown as StudioWindow).__studio.open('batch', o), plan);
  await title(page).fill('样车二号');
  await page.getByRole('button', { name: '添加画面' }).click();
  await expect(page.getByRole('button', { name: '移除 新拍的.mp4' })).toBeVisible();
  await page.locator('[data-batch=create]').click();
  await expect(page.locator('[data-draft-id="made-1"]'), '假的「生成」没成').toBeAttached();
  await reopen(page, 'batch', plan);
  await expect(title(page), '生成完了还恢复').toHaveValue('');
  await expect(page.getByTestId('batch-restored')).toHaveCount(0);
});

test('按草稿分开记：配画面的说明写在草稿一里，草稿二打开是空的，回草稿一还在', async ({ page }) => {
  const say = (page: Page) => page.locator('[data-studio=broll] textarea');
  await page.goto('/studio.html');
  await page.waitForFunction(() => !!(window as unknown as StudioWindow).__studio);
  await page.evaluate(() => (window as unknown as StudioWindow).__studio.open('broll', { draftId: 'd1' }));
  await say(page).fill('第 3 秒放门店外景');
  await reopen(page, 'broll', { draftId: 'd2' });
  await expect(say(page), '串到别的草稿了').toHaveValue('');
  await page.getByRole('dialog').getByRole('button', { name: '关闭' }).click();
  await page.evaluate(() => (window as unknown as StudioWindow).__studio.open('broll', { draftId: 'd1' }));
  await expect(say(page), '关窗口再开，写的说明没了').toHaveValue('第 3 秒放门店外景');
});

test('带着内容点关闭，选「留着下次填」：关掉，再开内容还在', async ({ page }) => {
  await openBatch(page);
  await title(page).fill('样车三号');
  await page.getByRole('dialog').getByRole('button', { name: '关闭' }).click();
  await expect(confirmBar(page)).toBeVisible();
  await page.getByTestId('keep-later').click();
  await expect(page.getByRole('dialog'), '留着下次填应该关掉').toHaveCount(0);
  await page.evaluate(() => (window as unknown as StudioWindow).__studio.open('batch'));
  await expect(title(page), '留着下次填，再开没了').toHaveValue('样车三号');
  await reopen(page);
  await expect(title(page), '退出再开也该在').toHaveValue('样车三号');
});

test('品牌库改了没存：关的时候也能问「留着下次填」，关掉再开改的都在；点放弃就回到原来的', async ({ page }) => {
  const company = (page: Page) => page.getByTestId('brand-company');
  await page.goto('/studio.html');
  await page.waitForFunction(() => !!(window as unknown as StudioWindow).__studio);
  await page.evaluate(() => (window as unknown as StudioWindow).__studio.open('brand'));
  await expect(company(page)).toBeVisible({ timeout: 30_000 });
  const before = await company(page).inputValue();
  await company(page).fill('星河租车 · 高新店');
  await page.getByTestId('brand-contact').fill('高新路 88 号');
  await reopen(page, 'brand');
  await expect(company(page), '关窗口再开，改的店名没了').toHaveValue('星河租车 · 高新店');
  await expect(page.getByTestId('brand-contact')).toHaveValue('高新路 88 号');
  await page.getByRole('dialog').getByRole('button', { name: '关闭' }).click();
  await expect(confirmBar(page)).toBeVisible();
  await page.getByTestId('keep-later').click();
  await page.evaluate(() => (window as unknown as StudioWindow).__studio.open('brand'));
  await expect(company(page)).toHaveValue('星河租车 · 高新店');
  await page.getByRole('dialog').getByRole('button', { name: '关闭' }).click();
  await confirmBar(page).getByRole('button', { name: '放弃修改' }).click();
  await reopen(page, 'brand');
  await expect(company(page), '放弃了还恢复').toHaveValue(before);
});

test('发布文案按草稿记：草稿一里填的主题、要点关掉再开还在，草稿二是空的', async ({ page }) => {
  const topic = (page: Page) => page.getByTestId('publish-topic');
  const points = (page: Page) => page.getByRole('textbox', { name: '内容要点' });
  await page.goto('/studio.html');
  await page.waitForFunction(() => !!(window as unknown as StudioWindow).__studio);
  await page.evaluate(() => (window as unknown as StudioWindow).__studio.open('publish', { draftId: 'd1' }));
  await expect(topic(page)).toBeVisible({ timeout: 30_000 });
  await topic(page).fill('周末自驾租车');
  await points(page).fill('提前三天订\n还车加满油');
  await reopen(page, 'publish', { draftId: 'd2' });
  await expect(points(page), '串到别的草稿了').toHaveValue('');
  await page.getByRole('dialog').getByRole('button', { name: '关闭' }).click();
  await page.evaluate(() => (window as unknown as StudioWindow).__studio.open('publish', { draftId: 'd1' }));
  await expect(topic(page), '关窗口再开，主题没了').toHaveValue('周末自驾租车');
  await expect(points(page)).toHaveValue('提前三天订\n还车加满油');
});

test('拆条挑到一半：改过的标题关掉再开还在', async ({ page }) => {
  const heading = (page: Page) => page.getByTestId('highlights-title');
  await page.goto('/studio.html');
  await page.waitForFunction(() => !!(window as unknown as StudioWindow).__studio);
  await page.evaluate(() => (window as unknown as StudioWindow).__studio.open('highlights', { draftId: 'd1' }));
  await expect(heading(page)).toBeVisible({ timeout: 30_000 });
  await heading(page).fill('取车先拍照这一段');
  await reopen(page, 'highlights', { draftId: 'd1' });
  await expect(heading(page), '关窗口再开，改的标题没了').toHaveValue('取车先拍照这一段');
});

test('按字幕补画面：分析后改的勾选、秒数、换的素材，关掉再开按时刻对回去', async ({ page }) => {
  const at = '00:00:03:00';
  const pick = (page: Page) => page.getByRole('checkbox', { name: `选择 ${at} 的画面` });
  const media = (page: Page) => page.getByRole('combobox', { name: `替换 ${at} 的画面` });
  const secs = (page: Page) => media(page).locator('xpath=..').locator('input[type=number]');
  await page.goto('/studio.html');
  await page.waitForFunction(() => !!(window as unknown as StudioWindow).__studio);
  await page.evaluate(() => (window as unknown as StudioWindow).__studio.open('broll', { draftId: 'd1' }));
  await page.locator('[data-studio=broll] textarea').fill('车', { timeout: 30_000 });
  await page.getByRole('button', { name: '重新匹配' }).click();
  await expect(pick(page)).toBeVisible({ timeout: 30_000 });
  await pick(page).uncheck();
  const other = await media(page).locator('option').evaluateAll((os, now) => os.map((o) => (o as HTMLOptionElement).value).find((v) => v !== now), await media(page).inputValue());
  await media(page).selectOption(other!);
  await expect(media(page)).toHaveValue(other!);
  await expect(media(page)).toBeEnabled();
  await secs(page).fill('1.5');
  await secs(page).blur();
  await reopen(page, 'broll', { draftId: 'd1' });
  await expect(pick(page)).toBeVisible({ timeout: 30_000 });
  await expect(pick(page), '取消的勾没留住').not.toBeChecked();
  await expect(media(page), '换的素材没留住').toHaveValue(other!);
  await expect(secs(page), '改的秒数没留住').toHaveValue('1.5');
});

test('对话带要求填一组后从首页接着填，换要求先确认', async ({ page }) => {
  await openBatch(page);
  const instruction = '做一条视频，不要配音';
  await reopen(page, 'batch', { instruction });
  await title(page).fill('上次的车');
  await page.getByRole('dialog').getByRole('button', { name: '关闭' }).click();
  await page.getByTestId('keep-later').click();
  await reopen(page);
  await expect(title(page)).toHaveValue('上次的车');
  await expect(page.getByRole('textbox', { name: '用一句话填写成片设置' })).toHaveValue(instruction);
  await reopen(page, 'batch', { instruction: '做两条视频' });
  await page.getByTestId('studio-resume').click();
  await expect(title(page)).toHaveValue('上次的车');
  await reopen(page, 'batch', { instruction: '做两条视频' });
  await page.getByTestId('studio-replace').click();
  await expect(title(page)).toHaveValue('');
  await expect(page.getByRole('textbox', { name: '用一句话填写成片设置' })).toHaveValue('做两条视频');
});

test('本机存不下时留着下次填不能关掉内容，恢复后能重试', async ({ page }) => {
  await openBatch(page);
  await page.evaluate(() => {
    const write = Storage.prototype.setItem;
    Storage.prototype.setItem = function (key, value) {
      if (key === 'yx.studio.batch.-' && !sessionStorage.getItem('writable')) throw new DOMException('quota');
      write.call(this, key, value);
    };
  });
  await title(page).fill('等待重试');
  await page.getByRole('dialog').getByRole('button', { name: '关闭' }).click();
  await page.getByTestId('keep-later').click();
  await expect(page.locator('[aria-label="车型 / 名称"]')).toHaveValue('等待重试');
  await expect(page.getByTestId('studio-storage-error')).toBeVisible();
  await page.evaluate(() => sessionStorage.setItem('writable', '1'));
  await page.getByTestId('keep-later').click();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await reopen(page);
  await expect(title(page)).toHaveValue('等待重试');
});

test('补画面恢复扫描失败后重试，仍按上次的时长和勾选还原', async ({ page }) => {
  await openBatch(page);
  await reopen(page, 'broll', { draftId: 'd1', instruction: '车' });
  const pick = page.getByRole('checkbox', { name: '选择 00:00:03:00 的画面' });
  await pick.uncheck();
  const saved = await page.evaluate(() => localStorage.getItem('yx.studio.broll.d1'));
  expect(saved).toBeTruthy();
  await page.getByRole('dialog').getByRole('button', { name: '关闭' }).click();
  await page.evaluate(async () => {
    const { mock } = await import(performance.getEntriesByType('resource').find(r => r.name.includes('/api/mock.ts'))!.name);
    const call = mock.call.bind(mock);
    let fail = true;
    mock.call = (cmd: string, args: unknown) => {
      if (cmd === 'media_shelf' && fail) { fail = false; return Promise.reject(new Error('scan unavailable')); }
      return call(cmd, args);
    };
    (window as unknown as StudioWindow).__studio.open('broll', { draftId: 'd1', instruction: '车' });
  });
  await expect(page.locator('[data-studio=broll] [role=alert]')).toBeVisible();
  expect(await page.evaluate(() => localStorage.getItem('yx.studio.broll.d1'))).toEqual(saved);
  await page.getByRole('button', { name: '重新匹配', exact: true }).click();
  await expect(pick).toBeVisible();
  await expect(pick).not.toBeChecked();
});

test('发布文案和补画面从对话切回首页，换要求仍能选择上次的修改', async ({ page }) => {
  await openBatch(page);
  for (const tool of ['publish', 'broll']) {
    const input = tool === 'publish' ? page.getByTestId('publish-points') : page.locator('[data-studio=broll] textarea');
    await reopen(page, tool, { draftId: 'd1', instruction: '上次要求' });
    await input.fill('手动修改');
    await reopen(page, tool, { draftId: 'd1' });
    await expect(input).toHaveValue('手动修改');
    await reopen(page, tool, { draftId: 'd1', instruction: '这次要求' });
    await page.getByTestId('studio-resume').click();
    await expect(input).toHaveValue('手动修改');
  }
});

test('拆条只恢复匹配的源，已有字幕不追加存档里的旧听写', async ({ page }) => {
  await openBatch(page);
  await reopen(page, 'highlights', { draftId: 'd1' });
  const heading = page.getByTestId('highlights-title');
  await heading.fill('上次手选标题');
  const key = 'yx.studio.highlights.d1';
  const previous = await page.evaluate(key => localStorage.getItem(key)!, key);
  await page.evaluate(key => localStorage.setItem(key, JSON.stringify({ ...JSON.parse(localStorage.getItem(key)!), source: 'changed' })), key);
  await reopen(page, 'highlights', { draftId: 'd1' });
  await expect(page.getByTestId('highlights-restart')).toBeVisible();
  await expect(heading).toHaveCount(0);
  await page.getByRole('dialog').getByRole('button', { name: '关闭' }).click();
  expect(await page.evaluate(key => JSON.parse(localStorage.getItem(key)!).picks[0].title, key)).toEqual('上次手选标题');
  await page.evaluate(async ({ key, previous }) => {
    localStorage.setItem(key, JSON.stringify({ ...JSON.parse(previous), rows: [{ start: 0, end: 1e6, text: '旧听写' }] }));
    const { mock } = await import(performance.getEntriesByType('resource').find(r => r.name.includes('/api/mock.ts'))!.name);
    const call = mock.call.bind(mock);
    mock.call = (cmd: string, args: { cut?: { cues: unknown[] } }) => {
      if (cmd === 'highlight_create') sessionStorage.setItem('cues', JSON.stringify(args.cut!.cues));
      return call(cmd, args);
    };
    (window as unknown as StudioWindow).__studio.open('highlights', { draftId: 'd1' });
  }, { key, previous });
  await expect(heading).toHaveValue('上次手选标题');
  await page.getByTestId('highlights-create').click();
  await expect.poll(() => page.evaluate(() => sessionStorage.getItem('cues'))).toEqual('[]');
});

test('批量入队失败后中途停止，返回可单独补交且不重复成功项', async ({ page }) => {
  await openBatch(page);
  await page.evaluate(async () => {
    const { mock } = await import(performance.getEntriesByType('resource').find(r => r.name.includes('/api/mock.ts'))!.name);
    const call = mock.call.bind(mock);
    const ids: string[] = [];
    mock.call = async (cmd: string, args: { id: string }) => {
      if (cmd === 'export_start') {
        ids.push(args.id);
        sessionStorage.setItem('started', ids.join(','));
        if (ids.length === 1) throw new Error('queue unavailable');
        if (ids.length === 2) await new Promise(resolve => window.addEventListener('proceed', resolve, { once: true }));
      }
      return call(cmd, args);
    };
    (window as unknown as StudioWindow).__studio.open('jobs', { draftIds: ['d1', 'd2', 'd3', 'd2'] });
  });
  await page.getByTestId('jobs-submit').click();
  const started = () => page.evaluate(() => sessionStorage.getItem('started'));
  await expect.poll(started).toEqual('d1,d2');
  await page.getByRole('button', { name: '停止添加' }).click();
  await page.evaluate(() => window.dispatchEvent(new Event('proceed')));
  await expect(page.locator('[data-queue-one]')).toHaveCount(2);
  await expect(page.locator('[data-queue-one="d2"]')).toHaveCount(0);
  await page.getByRole('button', { name: '任务中心' }).click();
  await page.getByRole('button', { name: '返回未入队草稿（2）' }).click();
  await page.locator('[data-queue-one="d3"]').click();
  await expect(page.locator('[data-queue-one]')).toHaveCount(1);
  await page.getByTestId('jobs-submit').click();
  await expect(page.getByTestId('jobs-center')).toBeVisible();
  expect(await started()).toEqual('d1,d2,d3,d1');
});

test('品牌从甲切换到乙，批量和拆条继续使用各自存档里的甲', async ({ page }) => {
  await openBatch(page);
  await reopen(page, 'brand');
  await page.getByTestId('brand-company').fill('甲门店');
  await page.getByTestId('brand-save').click();
  await expect(page.getByTestId('brand-save')).toHaveCount(0);
  await reopen(page);
  await title(page).fill('甲的样车');
  await page.locator('[data-batch=brand]').click();
  await reopen(page, 'highlights', { draftId: 'd1' });
  await page.getByTestId('highlights-title').fill('甲的片段');
  await page.getByText('套用「甲门店」品牌资料').click();
  await reopen(page, 'brand');
  await page.getByTestId('brand-new').click();
  await page.getByTestId('brand-company').fill('乙门店');
  await page.getByTestId('brand-save').click();
  await expect(page.getByTestId('brand-save')).toHaveCount(0);
  await reopen(page);
  await expect(page.getByRole('textbox', { name: '门店 / 品牌' })).toHaveValue('甲门店');
  await reopen(page, 'highlights', { draftId: 'd1' });
  await expect(page.getByRole('checkbox', { name: '套用「甲门店」品牌资料' })).toBeChecked();
  await page.evaluate(() => {
    const key = 'yx.studio.batch.-';
    const saved = JSON.parse(localStorage.getItem(key)!);
    delete saved.brandId;
    localStorage.setItem(key, JSON.stringify(saved));
  });
  await reopen(page);
  await expect(page.getByRole('textbox', { name: '门店 / 品牌' })).toHaveValue('');
  await expect(page.locator('[data-batch=brand]')).toHaveAttribute('aria-pressed', 'false');
  await expect(title(page)).toHaveValue('甲的样车');
});

test('放弃时旧存档无法清除要提示，可继续修改', async ({ page }) => {
  await openBatch(page);
  await title(page).fill('存档中的车');
  await page.evaluate(() => {
    const remove = Storage.prototype.removeItem;
    Storage.prototype.removeItem = function (key) {
      if (key === 'yx.studio.batch.-') throw new DOMException('remove failed');
      remove.call(this, key);
    };
  });
  await page.getByRole('dialog').getByRole('button', { name: '关闭' }).click();
  await page.getByRole('button', { name: '放弃未生成内容' }).click();
  await expect(page.getByTestId('studio-storage-error')).toBeVisible();
  await page.getByRole('button', { name: '继续填写' }).click();
  await expect(title(page)).toHaveValue('存档中的车');
  await title(page).fill('修改后的车');
  await reopen(page);
  await expect(title(page)).toHaveValue('修改后的车');
});

test('本批次入队失败后从历史重试成功，待补交列表同步移除且不串旧任务', async ({ page }) => {
  await openBatch(page);
  await page.evaluate(async () => {
    const { mock } = await import(performance.getEntriesByType('resource').find(r => r.name.includes('/api/mock.ts'))!.name);
    const call = mock.call.bind(mock);
    const jobs: { id: string; job: string; createdAt: number; output: string }[] = [];
    mock.call = async (cmd: string, args: { id: string; job: string; options: { output: string } }) => {
      if (cmd === 'export_start') {
        const item = { id: args.id, job: 'e2', output: args.options.output, kind: 'video', state: 'failed', retryable: true, progress: 0, createdAt: Date.now() };
        if (jobs.length === 0) jobs.push(item, { ...item, job: 'e1', createdAt: item.createdAt - 60000 });
        else jobs.push({ ...item, job: 'e3' });
        throw new Error('queue unavailable');
      }
      if (cmd === 'export_jobs') return jobs;
      if (cmd === 'export_retry') return { ...jobs[0], job: args.job + '0', state: 'running', retryable: false };
      return call(cmd, args);
    };
    (window as unknown as StudioWindow).__studio.open('jobs', { draftIds: ['d1'] });
  });
  await page.getByTestId('jobs-submit').click();
  await page.locator('[data-queue-one="d1"]').click();
  await page.getByRole('button', { name: '任务中心' }).click();
  await expect(page.locator('[data-job=e3]')).toBeVisible();
  await page.locator('[data-job=e1]').getByTestId('jobs-retry').click();
  await expect(page.getByRole('button', { name: '返回未入队草稿（1）' })).toBeVisible();
  await page.locator('[data-job=e2]').getByTestId('jobs-retry').click();
  await expect(page.getByRole('button', { name: '返回未入队草稿（1）' })).toHaveCount(0);
});

test('空白批次单独选只加字幕或无配乐，重开不恢复成默认开启', async ({ page }) => {
  await openBatch(page);
  const voice = page.getByRole('combobox', { name: '本机中文配音' });
  await voice.selectOption('');
  await reopen(page);
  await expect(voice).toHaveValue('');
  await page.getByRole('dialog').getByRole('button', { name: '关闭' }).click();
  await page.getByRole('button', { name: '放弃未生成内容' }).click();
  await page.evaluate(async () => {
    const { mock } = await import(performance.getEntriesByType('resource').find(r => r.name.includes('/api/mock.ts'))!.name);
    const call = mock.call.bind(mock);
    mock.call = (cmd: string, args: unknown) => cmd === 'library_list'
      ? Promise.resolve([{ id: 'song', name: '默认配乐', group_en: 'Music', ref: '/song.wav' }]) : call(cmd, args);
    (window as unknown as StudioWindow).__studio.open('batch');
  });
  const music = page.getByRole('combobox', { name: '背景音乐' });
  await expect(music).toHaveValue('/song.wav');
  await music.selectOption('');
  await page.getByRole('dialog').getByRole('button', { name: '关闭' }).click();
  await page.getByTestId('keep-later').click();
  await page.evaluate(() => (window as unknown as StudioWindow).__studio.open('batch'));
  await expect(music.locator('option')).toHaveCount(2);
  await expect(music).toHaveValue('');
});
