import { test, type Page } from '@playwright/test';

const shotsDir = () => process.env.SHOTS ?? test.info().outputDir;
const ed = (page: Page, code: string) => page.evaluate(`(async (e) => { ${code} })(window.__ed)`);

for (const theme of ['dark', 'light'] as const) {
  test(`K2 截图 ${theme}`, async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto(`/?native=1&theme=${theme}`);
    await page.locator('[data-clip-id="v1"]').waitFor();
    await ed(page, `await e.store.apply([{ op: 'set', clip: 'a1', path: '/audio/fade_in', value: 1500000 }, { op: 'set', clip: 'a1', path: '/audio/fade_out', value: 2500000 },
      { op: 'set_keyframe', clip: 'a1', prop: 'volume', at: 3000000, value: 1 }, { op: 'set_keyframe', clip: 'a1', prop: 'volume', at: 3600000, value: 0.3 },
      { op: 'set_keyframe', clip: 'a1', prop: 'volume', at: 9000000, value: 0.3 }, { op: 'set_keyframe', clip: 'a1', prop: 'volume', at: 9600000, value: 1 }]);
      await e.store.apply([{ op: 'rotate', clip: 'v3', degrees: 90 }]); e.store.set({ selection: ['a1'] });`);
    await ed(page, `e.store.setTrackH('tA', 84); await e.store.apply([{ op: 'set_track', track: 'tT', path: '/name', value: '标题字' }]);`);
    await page.waitForTimeout(300);
    await page.locator('.ed-tl').screenshot({ path: `${shotsDir()}/volume-line-tracks-${theme}.png` });
    await page.locator('[data-track-head="tT"]').click({ button: 'right' });
    await page.locator('.ed-tl').screenshot({ path: `${shotsDir()}/track-menu-${theme}.png` });
    await page.keyboard.press('Escape');
    await page.getByTestId('steps-open').click();
    await page.waitForTimeout(200);
    await page.screenshot({ path: `${shotsDir()}/steps-${theme}.png`, clip: { x: 700, y: 480, width: 740, height: 420 } });
    await page.getByTestId('steps-open').click();
    await page.locator('.ed-row [data-clip-id="v2"]').click({ button: 'right' });
    await page.getByTestId('clip-menu').getByRole('menuitem', { name: '重选片段' }).click();
    await page.keyboard.press('Shift+ArrowRight');
    await page.waitForTimeout(300);
    await page.screenshot({ path: `${shotsDir()}/reselect-${theme}.png` });
    await page.keyboard.press('Escape');
    await ed(page, `e.store.seek(1000000); e.store.set({ selection: [] }); e.backend.levels = { peak: [0.5, 1.2], rms: [0.3, 0.5] };`);
    await page.waitForTimeout(400);
    await page.getByTestId('player').screenshot({ path: `${shotsDir()}/meters-${theme}.png` });
    await ed(page, `e.store.set({ selection: [] }); await e.store.apply([{ op: 'set_project', path: '/stage/fps', value: { num: 30000, den: 1001 } }, { op: 'set_project', path: '/stage/motion_blur', value: { samples: 8, shutter: 0.5 } }]);`);
    await page.waitForTimeout(200);
    await page.locator('[data-testid=props]').screenshot({ path: `${shotsDir()}/draft-fps-${theme}.png` });
  });
}

for (const theme of ['dark', 'light'] as const) {
  test(`K2 截图 画面放大 ${theme}`, async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto(`/?theme=${theme}`);
    await page.locator('[data-clip-id="v1"]').waitFor();
    await ed(page, `e.store.seek(1000000); e.store.set({ selection: ['x1'] });`);
    await page.waitForTimeout(200);
    await page.getByTestId('viewer-zoom').click();
    await page.getByTestId('viewer-zoom-menu').getByRole('menuitemradio', { name: '200%' }).click();
    await page.waitForTimeout(300);
    await page.getByTestId('player').screenshot({ path: `${shotsDir()}/player-zoom200-${theme}.png` });
  });
}

test('K2 截图 英文操作记录', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/?lang=en');
  await page.locator('[data-clip-id="v1"]').waitFor();
  await ed(page, `await e.store.apply([{ op: 'split', clip: 'v2', at: 5000000 }]); await e.store.apply([{ op: 'slip', clip: 'v4', by: 500000 }]); await e.store.apply([{ op: 'set', clip: 'x1', path: '/visual/opacity', value: 0.5 }, { op: 'set', clip: 'x2', path: '/visual/opacity', value: 0.5 }]); await e.store.undo();`);
  await page.getByTestId('steps-open').click();
  await page.waitForTimeout(200);
  await page.screenshot({ path: `${shotsDir()}/steps-en.png`, clip: { x: 700, y: 480, width: 740, height: 420 } });
});
