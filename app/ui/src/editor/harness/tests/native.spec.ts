import { expect, test, type Page } from '@playwright/test';

const shotsDir = () => process.env.SHOTS ?? test.info().outputDir;
const rect = (page: Page) => page.evaluate(() => (window as unknown as { __stageRect: DOMRect }).__stageRect);
const pv = (page: Page) => page.evaluate(() => (window as unknown as { __ed: { backend: { pv: string[] } } }).__ed.backend.pv.slice());

for (const [w, h] of [[2560, 1323], [1440, 900], [1200, 700]] as const) {
  test(`画面框在播放器卡片里 ${w}x${h}`, async ({ page }) => {
    await page.setViewportSize({ width: w, height: h });
    await page.goto('/?native=1');
    await page.locator('[data-clip-id="v1"]').waitFor();
    for (const ratio of ['9:16', '16:9', '1:1']) {
      if (ratio !== '9:16') { await page.getByTestId('viewer-ratio').click(); await page.locator('.ed-ratio-menu').getByTestId('draft-ratio').selectOption(ratio); }
      await page.waitForTimeout(150);
      const r = await rect(page), card = (await page.locator('.hx-player').boundingBox())!;
      expect(r.width).toBeGreaterThan(50);
      expect(r.x).toBeGreaterThanOrEqual(card.x); expect(r.y).toBeGreaterThanOrEqual(card.y + 30);
      expect(r.x + r.width).toBeLessThanOrEqual(card.x + card.width); expect(r.y + r.height).toBeLessThanOrEqual(card.y + card.height - 36);
      const [sw, sh] = ratio.split(':').map(Number);
      expect(Math.abs(r.width / r.height - sw! / sh!)).toBeLessThan(0.02);
    }
    const bg = await page.evaluate(() => [document.documentElement, document.body, document.querySelector('.hx-player')!, document.querySelector('.hx-timeline')!].map((e) => getComputedStyle(e).backgroundColor));
    expect(bg.slice(0, 3)).toEqual(['rgba(0, 0, 0, 0)', 'rgba(0, 0, 0, 0)', 'rgba(0, 0, 0, 0)']);
    expect(bg[3]).not.toBe('rgba(0, 0, 0, 0)');
    await page.screenshot({ path: `${shotsDir()}/native-hole-${w}x${h}.png` });
  });
}

test('框跟着变：窗口变小、选中后白框跟画面框重合', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/?native=1');
  await page.locator('[data-clip-id="v1"]').waitFor();
  const a = await rect(page);
  await page.setViewportSize({ width: 1200, height: 700 });
  await expect.poll(async () => (await rect(page)).height).toBeLessThan(a.height);
  await page.locator('[data-clip-id="v1"]').click();
  await page.evaluate(() => (window as unknown as { __ed: { store: { seek: (t: number) => void } } }).__ed.store.seek(1_000_000));
  const f = (await page.getByTestId('sel-frame').boundingBox())!, r = await rect(page);
  for (const [x, y] of [[f.x, r.x], [f.y, r.y], [f.width, r.width], [f.height, r.height]]) expect(Math.abs(x! - y!)).toBeLessThan(1.5);
});

test('播放、拖播放头都走预览命令，时间码跟 preview:state', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/?native=1');
  await page.locator('[data-clip-id="v1"]').waitFor();
  await page.getByTestId('play').click();
  await page.waitForTimeout(500);
  await page.getByTestId('play').click();
  expect(await pv(page)).toEqual(expect.arrayContaining(['play', 'pause']));
  const t = Number(await page.getByTestId('playhead').getAttribute('data-t'));
  expect(t).toBeGreaterThan(300_000);
  const ruler = (await page.getByTestId('ruler').boundingBox())!;
  await page.mouse.move(ruler.x + 100, ruler.y + 10); await page.mouse.down();
  await page.mouse.move(ruler.x + 200, ruler.y + 10, { steps: 5 }); await page.mouse.up();
  const log = await pv(page);
  expect(log.some((x) => x.startsWith('seek'))).toBe(true);
  expect(log).toContain('scrub');
  expect(log.at(-1)).toBe('scrub_end');
});
