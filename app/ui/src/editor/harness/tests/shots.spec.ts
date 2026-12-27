import { test } from '@playwright/test';

const shotsDir = () => process.env.SHOTS ?? test.info().outputDir;
for (const [w, h] of [[2560, 1323], [1440, 900]] as const) {
  test(`剪辑页 ${w}x${h}`, async ({ page }) => {
    await page.setViewportSize({ width: w, height: h });
    await page.goto('/?sel=v2&t=4.2');
    await page.waitForTimeout(800);
    await page.screenshot({ path: `${shotsDir()}/edit-${w}x${h}.png` });
    for (const tab of ['音频', '变速', '动画', '调节']) {
      await page.getByRole('tab', { name: tab, exact: true }).click();
      if (tab === '变速') await page.getByRole('tab', { name: '曲线变速' }).click();
      await page.waitForTimeout(200);
      await page.locator('[data-testid=props]').screenshot({ path: `${shotsDir()}/props-${tab}-${w}.png` });
    }
  });
}

test('演播、字幕/文字属性、拖动中', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/');
  await page.locator('[data-clip-id="v1"]').waitFor();
  await page.evaluate(() => (window as unknown as { __aiDemo: () => void }).__aiDemo());
  await page.waitForFunction(() => [...document.querySelectorAll<HTMLElement>('[data-testid=live-cursor]')].filter(el => Number(el.style.opacity) > .7).length >= 3);
  await page.screenshot({ path: `${shotsDir()}/live-mid.png` });
  await page.getByTestId('live-skip').waitFor({ state: 'hidden', timeout: 10_000 });
  await page.locator('.ed-tl').screenshot({ path: `${shotsDir()}/live-settle.png` });
  await page.locator('[data-clip-id="s2"]').click();
  await page.locator('[data-testid=props]').screenshot({ path: `${shotsDir()}/props-caption.png` });
  await page.getByRole('tab', { name: '逐句改' }).click();
  await page.locator('[data-testid=props]').screenshot({ path: `${shotsDir()}/props-caption-cues.png` });
  await page.locator('[data-clip-id="x1"]').click();
  await page.locator('[data-testid=props]').screenshot({ path: `${shotsDir()}/props-text.png` });
  await page.locator('[data-clip-id="a1"]').click();
  await page.locator('[data-testid=props]').screenshot({ path: `${shotsDir()}/props-audio.png` });
  const b = (await page.locator('[data-clip-id="x3"]').boundingBox())!;
  await page.mouse.move(b.x + 10, b.y + 8); await page.mouse.down();
  await page.mouse.move(b.x + 60, b.y + 8, { steps: 6 });
  await page.locator('.ed-tl').screenshot({ path: `${shotsDir()}/drag-mid.png` });
  await page.mouse.up();
});

test('500 段：滚动、缩放每帧耗时', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/?n=500');
  await page.locator('[data-clip-id="v1"]').waitFor();
  const r = await page.evaluate(async () => {
    const el = document.querySelector('.ed-tl-scroll') as HTMLElement;
    const st = (window as unknown as { __ed: { store: { set: (p: object) => void } } }).__ed.store;
    st.set({ zoom: 60 });
    await new Promise((r) => setTimeout(r, 300));
    const gaps: number[] = []; let last = performance.now();
    for (let i = 0; i < 120; i++) {
      el.scrollLeft += 80;
      if (i % 30 === 29) st.set({ zoom: 60 + i / 3 });
      await new Promise((r) => requestAnimationFrame(r));
      const now = performance.now(); gaps.push(now - last); last = now;
    }
    gaps.sort((a, b) => a - b);
    return { clips: document.querySelectorAll('.ed-row .ed-clip').length, median: gaps[60], p95: gaps[114], max: gaps[119] };
  });
  console.log('500 段', JSON.stringify(r));
  await page.screenshot({ path: `${shotsDir()}/many-500.png` });
});

test('第六波 I1：时间线页签、页签菜单、删之前问', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/');
  await page.locator('[data-clip-id="v1"]').waitFor();
  const ed = (ops: unknown[]) => page.evaluate((o) => (window as unknown as { __ed: { store: { apply: (ops: unknown[]) => Promise<void> } } }).__ed.store.apply(o), ops);
  await ed([{ op: 'add_timeline', id: 'tlA', name: '竖版 15 秒' }]);
  await ed([{ op: 'duplicate_timeline', timeline: 'tlA', id: 'tlB', name: '横版预告' }]);
  await ed([{ op: 'switch_timeline', timeline: (await page.evaluate(() => (window as unknown as { __ed: { store: { state: { project: { timelines: { id: string }[] } } } } }).__ed.store.state.project.timelines[0]!.id)) }]);
  await page.waitForTimeout(300);
  await page.screenshot({ path: `${shotsDir()}/tl-tabs-1440.png` });
  await page.locator('.ed-tl').screenshot({ path: `${shotsDir()}/tl-tabs.png` });
  await page.locator('[data-tl-tab="tlA"]').hover();
  await page.locator('[data-tl-tab="tlA"] [data-testid=tl-tab-menu]').click();
  await page.locator('.ed-tl').screenshot({ path: `${shotsDir()}/tl-tab-menu.png` });
  await page.getByTestId('tl-menu').getByRole('menuitem', { name: '删除' }).click();
  await page.locator('.ed-tl').screenshot({ path: `${shotsDir()}/tl-delete-ask.png` });
  await page.keyboard.press('Escape');
  await page.getByTestId('tl-new').click();
  await page.locator('.ed-tl').screenshot({ path: `${shotsDir()}/tl-new-menu.png` });
});

test('第六波 I1：封面框（样式、副标题、让 AI 挑之后的几帧几版）', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/');
  await page.locator('[data-clip-id="v1"]').waitFor();
  await page.getByTestId('cover').click();
  await page.waitForTimeout(300);
  await page.screenshot({ path: `${shotsDir()}/cover-1440.png` });
  await page.getByTestId('cover-designer').screenshot({ path: `${shotsDir()}/cover-box.png` });
  await page.getByTestId('cover-designer').locator('[data-tab=auto]').click();
  await page.getByTestId('cover-auto').click();
  await page.getByTestId('cover-designs').waitFor();
  await page.waitForTimeout(300);
  await page.getByTestId('cover-designer').screenshot({ path: `${shotsDir()}/cover-box-ai.png` });
  await page.screenshot({ path: `${shotsDir()}/cover-ai-1440.png` });
});

test('第六波 I1：美颜页（预设、分组、识别人脸）', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1300 });
  await page.goto('/?sel=v2&t=4.2');
  await page.locator('[data-clip-id="v2"]').waitFor();
  await page.getByRole('tab', { name: '画面', exact: true }).click();
  await page.locator('[data-testid=props] .ed-props-body > .ed-seg [role=tab]', { hasText: '美颜' }).click();
  await page.locator('[data-testid=props] [data-section=beauty] [role=checkbox]').first().click();
  await page.waitForTimeout(1200);
  await page.getByRole('button', { name: '人像' }).click();
  await page.waitForTimeout(300);
  await page.locator('[data-testid=props]').screenshot({ path: `${shotsDir()}/beauty.png` });
});
