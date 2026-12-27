import { expect, test } from '@playwright/test';

type StudioWindow = Window & { __studio: { open(tool: string, options: object): void } };

test.beforeEach(async ({ page }) => {
  await page.goto('/studio.html');
  await page.waitForFunction(() => !!(window as unknown as StudioWindow).__studio);
});

test('按平台分别构图，同一原稿有一项失败时仅重试该项，导出列表只含独立副本', async ({ page }) => {
  await page.evaluate(async () => {
    const { mock } = await import(performance.getEntriesByType('resource').find(r => r.name.includes('/api/mock.ts'))!.name);
    const call = mock.call.bind(mock);
    const ids: Record<string, string> = { douyin: 'd2', red: 'd3', moments: 'd4' };
    const requests: unknown[] = [];
    mock.call = async (cmd: string, args: { id: string; platform: string; preview: boolean; mode: string; seconds: number; revision: number }) => {
      if (cmd !== 'platform_version') return call(cmd, args);
      if (args.preview) return { duration: 2000000, tracked: 0, centered: 1, captions: 0 };
      requests.push([args.id, args.revision, args.platform, args.mode, args.seconds]);
      sessionStorage.setItem('platforms', JSON.stringify(requests));
      if (requests.length === 2) throw new Error('保存失败');
      return { draft: { id: ids[args.platform] } };
    };
    (window as unknown as StudioWindow).__studio.open('platforms', { draftId: 'd1' });
  });
  await page.getByRole('radio', { name: '居中铺满' }).click();
  await page.getByRole('button', { name: '应用到全部平台' }).click();
  await page.locator('[data-platform=red] label').click();
  await page.getByRole('radio', { name: '完整画面' }).click();
  await page.locator('[data-platform=moments] label').click();
  await page.getByRole('radio', { name: '30 秒' }).click();
  await page.locator('[data-platform-create]').click();
  await expect(page.locator('[data-platform=red]')).toContainText('保存失败');
  await expect(page.locator('[data-edit]')).toHaveCount(2);
  await page.locator('[data-platform-retry=red]').click();
  await expect(page.locator('[data-edit]')).toHaveCount(3);
  expect(await page.evaluate(() => JSON.parse(sessionStorage.getItem('platforms')!))).toEqual([
    ['d1', 0, 'douyin', 'center', 15], ['d1', 0, 'red', 'fit', 15],
    ['d1', 0, 'moments', 'center', 30], ['d1', 0, 'red', 'fit', 15],
  ]);
  await page.locator('[data-platform-export]').click();
  await expect(page.locator('[data-queue-one]')).toHaveCount(3);
  await expect(page.locator('[data-queue-one=d1]')).toHaveCount(0);
});

test('不接受源稿或重复编号，原稿变动即停止后续平台并保留已完成副本', async ({ page }) => {
  await page.evaluate(async () => {
    const { mock } = await import(performance.getEntriesByType('resource').find(r => r.name.includes('/api/mock.ts'))!.name);
    const call = mock.call.bind(mock);
    const ids = ['d2', 'd1', 'd2'];
    let count = 0;
    mock.call = async (cmd: string, args: { preview: boolean }) => {
      if (cmd !== 'platform_version') return call(cmd, args);
      if (args.preview) return { duration: 1000000, tracked: 0, centered: 1, captions: 0 };
      sessionStorage.setItem('attempts', String(++count));
      if (count === 4) throw { code: 'stale', message: '原稿已变化' };
      return { draft: { id: ids[count - 1] } };
    };
    (window as unknown as StudioWindow).__studio.open('platforms', { draftId: 'd1' });
  });
  await page.locator('[data-platform-all]').click();
  await page.locator('[data-platform-create]').click();
  await expect(page.locator('[data-platform-retry]')).toHaveCount(2);
  await expect(page.locator('[data-platform-create]')).toBeDisabled();
  await expect(page.locator('[data-edit]')).toHaveCount(1);
  await expect(page.locator('[data-edit]')).toHaveAttribute('data-draft', 'd2');
  expect(await page.evaluate(() => sessionStorage.getItem('attempts'))).toBe('4');
});

test('逐条检查、编辑文案、返回后保留选择和设置，逐条导出不重复', async ({ page }) => {
  await page.evaluate(async () => {
    const { mock } = await import(performance.getEntriesByType('resource').find(r => r.name.includes('/api/mock.ts'))!.name);
    const call = mock.call.bind(mock);
    const jobs: unknown[] = [];
    mock.call = async (cmd: string, args: { id: string; job: string; options: { output: string } }) => {
      if (cmd === 'app_info') return { ...await call(cmd, args), exportsDir: '/tmp' };
      if (cmd === 'export_jobs') return jobs;
      if (cmd === 'preflight_verify') {
        sessionStorage.setItem('verified', args.id + '/' + args.job);
        if (sessionStorage.getItem('replaced')) throw { code: 'stale', message: '成片已替换' };
        return;
      }
      if (cmd === 'app_play') {
        sessionStorage.setItem('played', args.job);
        return;
      }
      if (cmd === 'export_start') {
        const job = { job: 'e' + jobs.length, id: args.id, output: args.options.output, kind: 'video', state: 'done', progress: 1 };
        jobs.push(job);
        return job;
      }
      if (cmd === 'preflight_output') {
        sessionStorage.setItem('checked', args.id + '/' + args.job);
        return { issues: [], samples: 8, fps: 30, aspect: 9 / 16 };
      }
      return call(cmd, args);
    };
    (window as unknown as StudioWindow).__studio.open('jobs', { draftIds: ['d1', 'd2'] });
  });
  const batch = page.getByTestId('jobs-batch');
  await batch.locator('select').first().selectOption('720p');
  const check = batch.locator('[data-job-check=d2]');
  await check.click();
  await page.locator('[data-preflight=scan]').click();
  await expect(page.locator('[data-preflight=result]')).toBeVisible();
  await page.getByTestId('jobs-back').click();
  await expect(check).toBeFocused();
  await expect(batch.locator('li[aria-current=true]')).toContainText('需人工复查');
  await batch.locator('[data-job-publish=d2]').click();
  await page.getByTestId('publish-points').fill('周末自驾');
  await page.keyboard.press('Escape');
  await expect(batch.locator('select').first()).toHaveValue('720p');
  await batch.locator('[data-job-publish=d1]').click();
  await expect(page.getByTestId('publish-points')).toHaveValue('');
  await page.getByTestId('jobs-back').click();
  await batch.locator('[data-job-publish=d2]').click();
  await expect(page.getByTestId('publish-points')).toHaveValue('周末自驾');
  await page.getByTestId('jobs-back').click();
  await batch.locator('[data-queue-one=d2]').click();
  await expect(batch.locator('[data-queue-one=d2]')).toHaveCount(0);
  await page.getByTestId('jobs-submit').click();
  const jobs = page.getByTestId('jobs-center');
  await expect(jobs.locator('[data-job]')).toHaveCount(2);
  await expect(jobs.locator('[data-job-check=d2]')).toHaveText('检查成片');
  await jobs.locator('[data-job-check=d2]').click();
  await expect(page.getByRole('dialog')).toHaveAccessibleName('检查成片');
  expect(await page.evaluate(() => sessionStorage.getItem('verified'))).toBe('d2/e0');
  await page.locator('[data-preflight=scan]').click();
  await expect(page.locator('[data-preflight=result]')).toBeVisible();
  expect(await page.evaluate(() => sessionStorage.getItem('checked'))).toBe('d2/e0');
  await page.getByTestId('jobs-back').click();
  await expect(jobs.locator('li[aria-current=true]')).toContainText('已检查，未发现问题');
  await expect(jobs.locator('li[aria-current=true] [data-job-check=d2]')).toBeFocused();
  await jobs.locator('[data-job=e0]').getByRole('button', { name: '播放' }).click();
  expect(await page.evaluate(() => sessionStorage.getItem('played'))).toBe('e0');
  await page.evaluate(() => sessionStorage.setItem('replaced', 'true'));
  await jobs.locator('[data-job-check=d2]').click();
  await expect(jobs.getByRole('alert')).toHaveText('成片已替换');
  await expect(jobs.locator('[data-job=e0]')).not.toContainText('已检查，未发现问题');
  await expect(page.locator('[data-preflight=scan]')).toHaveCount(0);
});

test('同稿不同导出任务各自保存文案，预先核对当前来源，找不到草稿时禁止沿用旧文案', async ({ page }) => {
  await page.evaluate(async () => {
    const { mock } = await import(performance.getEntriesByType('resource').find(r => r.name.includes('/api/mock.ts'))!.name);
    const call = mock.call.bind(mock);
    localStorage.setItem('yx.studio.publish.d1', JSON.stringify({ instruction: '', points: '草稿共享要点' }));
    mock.call = async (cmd: string, args: { id: string }) => {
      if (cmd === 'export_jobs') return ['甲车', '乙车'].map((name, i) => ({
        job: 'e' + i, id: 'd1', createdAt: i + 1, output: '/tmp/' + name + '.mp4', kind: 'video', state: 'done', progress: 1,
      }));
      if (cmd === 'project_snapshot') {
        if (sessionStorage.getItem('deleted')) throw new Error('草稿已移除');
        const snapshot = await call(cmd, args);
        snapshot.project.name = '乙车现稿';
        return snapshot;
      }
      return call(cmd, args);
    };
    (window as unknown as StudioWindow).__studio.open('jobs', {});
  });
  const first = page.locator('[data-job=e0] [data-job-publish]');
  const second = page.locator('[data-job=e1] [data-job-publish]');
  const confirm = page.getByTestId('jobs-copy-confirm');
  const points = page.getByTestId('publish-points');
  await first.click();
  await expect(page.getByRole('dialog')).toContainText('导出任务 · 甲车.mp4');
  await expect(page.getByTestId('jobs-copy-source')).toContainText('当前草稿 · 乙车现稿');
  await expect(points).toHaveCount(0);
  await expect(page.getByTestId('publish-copy-all')).toHaveCount(0);
  await confirm.click();
  await expect(points).toHaveValue('');
  await points.fill('甲车报价');
  await page.getByTestId('jobs-back').click();
  await second.click();
  await confirm.click();
  await expect(points).toHaveValue('');
  await points.fill('乙车报价');
  await page.getByTestId('jobs-back').click();
  await first.click();
  await confirm.click();
  await expect(points).toHaveValue('甲车报价');
  await page.getByTestId('jobs-back').click();
  await page.evaluate(() => sessionStorage.setItem('deleted', 'true'));
  await first.click();
  await expect(page.getByRole('status')).toContainText('无法核对文案来源');
  await expect(confirm).toHaveCount(0);
  await expect(points).toHaveCount(0);
  expect(await page.evaluate(() => JSON.parse(localStorage.getItem('yx.studio.publish.d1')!).points)).toBe('草稿共享要点');
});
