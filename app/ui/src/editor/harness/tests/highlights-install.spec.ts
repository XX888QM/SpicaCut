import { expect, test, type Page } from '@playwright/test';

type StudioWindow = Window & {
  __studio: { open(tool: string, options: object): void };
  listens: { id: string; revision: number }[];
  queries: string[];
};

async function open(page: Page, result: 'ready' | 'silent' | 'missing' | 'retry') {
  await page.goto('/studio.html');
  await page.waitForFunction(() => !!(window as unknown as StudioWindow).__studio);
  await page.evaluate(async result => {
    const w = window as unknown as StudioWindow;
    const load = (path: string) => import(performance.getEntriesByType('resource').find(r => r.name.includes(path))!.name);
    const { mock } = await load('/api/mock.ts');
    const { PackPrompt } = await load('/settings/askInstallPack.tsx');
    const { createRoot } = (await load('/react-dom_client.js')).default;
    const { createElement } = (await load('/react.js')).default;
    createRoot(document.body.appendChild(document.createElement('div'))).render(createElement(PackPrompt));
    const call = mock.call.bind(mock);
    let installed = false;
    w.listens = [];
    w.queries = [];
    mock.call = async (cmd: string, args: { id: string; revision: number; feature: string }) => {
      if (cmd === 'project_snapshot') {
        const snap = await call(cmd, { id: 'd1' });
        snap.revision = 17;
        snap.project.tracks = snap.project.tracks.filter((track: { kind: string }) => track.kind !== 'caption');
        return snap;
      }
      if (cmd === 'highlight_listen') {
        w.listens.push(args);
        const state = args.id === 'd2' ? 'silent' : result === 'retry' ? installed ? 'ready' : 'missing' : result;
        const lines = state === 'ready' ? [{ at: 0, end: 12, text: '听写后的标题' }] : [];
        return { lines: [], data: { state, lines } };
      }
      if (cmd === 'models_missing') { w.queries.push(args.feature); return ['speech']; }
      if (cmd === 'models_list') return [{ id: 'speech', name: '语音识别', noUrl: true, downloadSize: 1, files: [], status: installed ? 'installed' : 'missing' }];
      if (cmd === 'models_locate') return [];
      if (cmd === 'dialog_pick_files') return ['speech.bin'];
      if (cmd === 'models_install_file') { installed = args.id === 'speech'; return; }
      return call(cmd, args);
    };
    w.__studio.open('highlights', { draftId: 'd1' });
  }, result);
}

const requests = (page: Page) => page.evaluate(() => {
  const { listens, queries } = window as unknown as StudioWindow;
  return { listens, queries };
});
const draft = { id: 'd1', revision: 17 };

for (const state of ['ready', 'silent'] as const) {
  test('已有听写或无声时不查包 · ' + state, async ({ page }) => {
    await open(page, state);
    if (state === 'ready') await expect(page.getByTestId('highlights-title')).toHaveValue('听写后的标题');
    else await expect(page.getByText(/没有听出人声/)).toBeVisible();
    expect(await requests(page)).toEqual({ listens: [draft], queries: [] });
  });
}

for (const state of ['retry', 'missing'] as const) {
  test('从文件安装后仅按原稿版本重试一次 · ' + state, async ({ page }) => {
    await open(page, state);
    await page.getByTestId('from-file-speech').click();
    await expect(page.getByTestId('highlights-title')).toBeEnabled();
    if (state === 'retry') await expect(page.getByTestId('highlights-title')).toHaveValue('听写后的标题');
    else await expect(page.getByText(/语音识别包未安装/)).toBeVisible();
    expect(await requests(page)).toEqual({ listens: [draft, draft], queries: ['asr'] });
  });
}

test('取消安装后保留手选标题和起点', async ({ page }) => {
  await open(page, 'missing');
  const install = page.getByTestId('from-file-speech');
  await install.press('Escape');
  await page.getByTestId('highlights-title').fill('手选标题');
  await page.getByTestId('highlights-start').fill('1');
  await page.getByRole('button', { name: '本地听写并重新推荐' }).click();
  await install.press('Escape');
  await expect(page.getByTestId('highlights-title')).toBeEnabled();
  await expect(page.getByTestId('highlights-title')).toHaveValue('手选标题');
  await expect(page.getByTestId('highlights-start')).toHaveValue('1');
  expect(await requests(page)).toEqual({ listens: [draft, draft], queries: ['asr', 'asr'] });
});

test('安装完成前切稿，不重试旧稿也不改新稿', async ({ page }) => {
  await open(page, 'retry');
  const install = page.getByTestId('from-file-speech');
  await expect(install).toBeVisible();
  await page.evaluate(() => dispatchEvent(new CustomEvent('yx-studio-open', { detail: { tool: 'highlights', draftId: 'd2' } })));
  await expect(page.getByText(/没有听出人声/)).toBeAttached();
  await install.evaluate(button => button.click());
  await expect(install).toHaveCount(0);
  await expect(page.getByTestId('highlights-title')).not.toHaveValue('听写后的标题');
  expect(await requests(page)).toEqual({ listens: [draft, { ...draft, id: 'd2' }], queries: ['asr'] });
});
