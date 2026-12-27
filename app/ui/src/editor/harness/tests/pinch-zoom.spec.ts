import { expect, test, type Page } from '@playwright/test';

type Ed = { store: { state: { zoom: number }; set: (s: unknown) => void } };
const zoomOf = (page: Page) => page.evaluate(() => (window as unknown as { __ed: Ed }).__ed.store.state.zoom);

async function open(page: Page) {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/');
  await page.locator('[data-clip-id="v1"]').waitFor();
}
const pinch = (page: Page, px: number, deltas: number[]) => page.evaluate(async ({ px, deltas }) => {
  const el = document.querySelector('.ed-tl-scroll') as HTMLElement;
  const zoom = () => (window as unknown as { __ed: Ed }).__ed.store.state.zoom;
  const r = el.getBoundingClientRect();
  const under = () => (el.scrollLeft + px) / zoom();
  const times = [under()], zooms = [zoom()], lefts = [el.scrollLeft];
  let prevented = true;
  for (const deltaY of deltas) {
    const e = new WheelEvent('wheel', { ctrlKey: true, deltaY, clientX: r.left + px, clientY: r.top + 20, bubbles: true, cancelable: true });
    el.dispatchEvent(e);
    prevented &&= e.defaultPrevented;
    await new Promise((ok) => requestAnimationFrame(() => requestAnimationFrame(ok)));
    times.push(under()); zooms.push(zoom()); lefts.push(el.scrollLeft);
  }
  return { times, zooms, lefts, prevented };
}, { px, deltas });
const setView = async (page: Page, z: number, left: number) => {
  await page.evaluate((z) => (window as unknown as { __ed: Ed }).__ed.store.set({ zoom: z }), z);
  await page.waitForTimeout(100);
  await page.evaluate((left) => { (document.querySelector('.ed-tl-scroll') as HTMLElement).scrollLeft = left; }, left);
  await page.waitForTimeout(100);
};

test('捏合放大缩小：鼠标下的时间不动，一步一步也不跳', async ({ page }) => {
  await open(page);
  await setView(page, 40, 300);
  const start = await page.evaluate(() => (document.querySelector('.ed-tl-scroll') as HTMLElement).scrollLeft);
  expect(start, '片子要够长才滚得动').toBeGreaterThan(100);
  for (const deltas of [[-50], [50], Array(10).fill(-8), Array(10).fill(8)]) {
    const r = await pinch(page, 400, deltas);
    expect(r.prevented, '要拦下默认行为，不然整个页面跟着缩放').toBe(true);
    const z = r.zooms;
    expect(z[z.length - 1]).not.toBe(z[0]);
    for (const t of r.times) expect(Math.abs(t - r.times[0]!), `${JSON.stringify(deltas)}：鼠标下的时间跳了`).toBeLessThan(1.5 / Math.min(...z));
  }
  await setView(page, 40, 300);
  const up = await pinch(page, 400, [-30]);
  expect(up.zooms[1]).toBeCloseTo(40 * Math.exp(0.3), 3);
});

test('捏到上限 600、下限 2 停住，再捏不动也不乱滚', async ({ page }) => {
  await open(page);
  await setView(page, 300, 500);
  const hi = await pinch(page, 300, [-1000, -1000, -1000]);
  expect(hi.zooms.slice(1)).toEqual([600, 600, 600]);
  expect(hi.lefts[3]).toBe(hi.lefts[2]);
  expect(hi.lefts[2]).toBe(hi.lefts[1]);
  const lo = await pinch(page, 300, [1000, 1000, 1000]);
  expect(lo.zooms.slice(1)).toEqual([2, 2, 2]);
  expect(lo.lefts[3]).toBe(lo.lefts[2]);
  expect(lo.lefts[2]).toBe(lo.lefts[1]);
  await setView(page, 600, 800);
  const back = await pinch(page, 300, [-100, 20]);
  expect(back.zooms[1]).toBe(600);
  expect(back.zooms[2]).toBeLessThan(600);
});
