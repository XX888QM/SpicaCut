import { expect, test, type Page } from '@playwright/test';

type Ed = { store: { set: (s: unknown) => void; state: { project: { tracks: { kind: string; clips: { id: string; start: number; source: { type: string; text?: string } }[] }[] } } }; backend: { log: unknown[][]; featureCalls: { name: string; input: Record<string, unknown> }[] } };
const ed = <T,>(page: Page, f: string) => page.evaluate(`(${f})(window.__ed)`) as Promise<T>;
const CJK = /[㐀-鿿　-〿＀-￯]/;
let seen = 0;
async function lastOps(page: Page) {
  await expect.poll(() => ed<number>(page, '(e) => e.backend.log.length')).toBeGreaterThan(seen);
  seen = await ed<number>(page, '(e) => e.backend.log.length');
  return ed<{ op: string; path?: string; value?: unknown; clip?: string }[]>(page, '(e) => e.backend.log.at(-1)');
}
async function open(page: Page, q: string) {
  seen = 0;
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto(`/?${q}`);
  await page.locator('[data-clip-id="v1"]').waitFor();
}
const leftover = (page: Page, sel: string) => page.locator(sel).evaluateAll((els, re) => {
  const r = new RegExp(re);
  const out: string[] = [];
  for (const el of els) {
    const walk = document.createTreeWalker(el, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT);
    for (let n: Node | null = walk.currentNode; n; n = walk.nextNode()) {
      const el = n instanceof Element ? n : n.parentElement;
      if (el?.closest('.ed-clip, .ed-cues, textarea, .ed-tl-tab, .ed-preset-label, option, [data-testid=feat-note]')) continue;
      if (n.nodeType === Node.TEXT_NODE && r.test(n.textContent ?? '')) out.push((n.textContent ?? '').trim());
      if (n instanceof Element) for (const a of ['aria-label', 'title', 'placeholder']) { const v = n.getAttribute(a); if (v && r.test(v)) out.push(`${a}=${v}`); }
    }
  }
  return [...new Set(out)];
}, CJK.source);

test('英文界面：分割、加一段字改字、拉滑块、点功能按钮，都不靠中文', async ({ page }) => {
  await open(page, 'lang=en');
  await expect(page.getByTestId('split')).toHaveAttribute('aria-label', 'Split');
  expect(await page.evaluate(() => document.documentElement.lang)).toBe('en-US');

  await page.locator('[data-clip-id="v2"]').click();
  const b2 = (await page.locator('.ed-row [data-clip-id="v2"]').boundingBox())!;
  const ruler = (await page.getByTestId('ruler').boundingBox())!;
  await page.getByTestId('ruler').click({ position: { x: b2.x + b2.width / 2 - ruler.x, y: 10 } });
  await page.getByTestId('split').click();
  expect((await lastOps(page))[0]).toMatchObject({ op: 'split', clip: 'v2' });

  await page.getByTestId('lanes').evaluate((el) => {
    const dt = new DataTransfer();
    dt.setData('application/x-yunxin-material', JSON.stringify({ from: 'library', item: { id: 'outline', group: '', name: 'Outline', kind: 'text', ref: 'outline' } }));
    const r = el.getBoundingClientRect();
    for (const type of ['dragover', 'drop']) el.dispatchEvent(new DragEvent(type, { bubbles: true, cancelable: true, dataTransfer: dt, clientX: r.left + 40, clientY: r.top + 10 }));
  });
  const added = await lastOps(page);
  expect(added.some((o) => o.op === 'add_clip' || o.op === 'insert_clip' || o.op === 'add_track')).toBe(true);
  const textId = await ed<string>(page, "(e) => e.store.state.project.tracks.filter((t) => t.kind === 'text').flatMap((t) => t.clips).filter((c) => c.source.type === 'text').at(-1).id");
  await ed(page, `(e) => e.store.set({ selection: ['${textId}'] })`);
  const box = page.locator('[data-testid=props] [data-section="text"] textarea');
  await box.fill('Book 3 days ahead');
  await box.blur();
  expect((await lastOps(page))[0]).toMatchObject({ op: 'set', clip: textId, path: '/source/text', value: 'Book 3 days ahead' });

  await page.locator('[data-clip-id="v1"]').click();
  await page.getByTestId('props').getByRole('tab').first().click();
  const scale = page.locator('[data-testid=props] [data-section="transform"] .ed-row-ctl input[inputmode=decimal]').first();
  await scale.fill('150');
  await scale.press('Enter');
  expect((await lastOps(page)).map((o) => [o.path, o.value])).toEqual([['/visual/transform/scale_x', 1.5], ['/visual/transform/scale_y', 1.5]]);

  await page.locator('[data-testid=feat-steady] button').first().click();
  await expect(page.getByTestId('runbar')).toHaveCount(0, { timeout: 20_000 });
  expect(await ed(page, '(e) => e.backend.featureCalls.at(-1)')).toEqual({ name: 'yunxin.motion-edit', input: { clip: 'v1', steady: 'least' } });

  expect(await leftover(page, '[role=toolbar], [data-testid=props], .ed-tl-heads, .ed-player-bar, .ed-panel-head')).toEqual([]);
});

test('中文界面照旧（同样几步，字一个不差）', async ({ page }) => {
  await open(page, 'lang=zh');
  await expect(page.getByTestId('split')).toHaveAttribute('aria-label', '分割');
  await expect(page.getByRole('toolbar', { name: '时间线工具' })).toBeVisible();
  await page.locator('[data-clip-id="v1"]').click();
  await expect(page.getByRole('tab', { name: '画面', exact: true })).toBeVisible();
  await expect(page.getByRole('textbox', { name: '缩放数值' })).toBeVisible();
});

const dir = process.env.SHOTS;
for (const theme of ['dark', 'light'] as const) {
  for (const lang of ['zh', 'en'] as const) {
    test(`截图 ${theme} ${lang}`, async ({ page }) => {
      test.skip(!dir, '没给 SHOTS');
      const at = `${dir}/${theme}-${lang}`;
      await open(page, `lang=${lang}&theme=${theme}&sel=v2&t=4.2`);
      await page.waitForTimeout(600);
      await page.screenshot({ path: `${at}-edit.png` });
      const props = page.getByTestId('props');
      const tabs = props.getByRole('tab');
      for (let i = 0; i < await tabs.count(); i++) {
        if (await props.locator('.ed-tabs').getByRole('tab').nth(i).count() === 0) continue;
        await props.locator('.ed-tabs').getByRole('tab').nth(i).click();
        const subs = props.locator('.ed-props-body > .ed-seg [role=tab]');
        for (let j = 0; j < Math.max(1, await subs.count()); j++) {
          if (await subs.count()) await subs.nth(j).click();
          await page.waitForTimeout(150);
          await props.screenshot({ path: `${at}-props-${i}-${j}.png` });
        }
      }
      await page.locator('[data-clip-id="v2"]').click({ button: 'right' });
      await page.getByTestId('clip-menu').screenshot({ path: `${at}-menu.png` });
      await page.keyboard.press('Escape');
      await page.getByTestId('cover').click();
      await page.getByTestId('cover-designer').screenshot({ path: `${at}-cover.png` });
      await page.keyboard.press('Escape');
      await page.locator('.ed-tl').screenshot({ path: `${at}-timeline.png` });
      await page.getByTestId('player').screenshot({ path: `${at}-player.png` });
      await page.locator('[data-clip-id="s2"]').click();
      await page.waitForTimeout(150);
      await props.screenshot({ path: `${at}-props-caption.png` });
      await page.locator('[data-clip-id="a1"]').click();
      await page.waitForTimeout(150);
      await props.screenshot({ path: `${at}-props-audio.png` });
    });
  }
}
