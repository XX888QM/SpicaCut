import { expect, test, type Page } from '@playwright/test';

type Tf = { x: number; y: number; scale_x: number; scale_y: number; rotation: number };
type Clip = { id: string; source: { max_width?: number }; disabled?: boolean; visual?: { transform: Tf } };
type Ed = {
  store: { state: { project: { tracks: { id: string; kind: string; main?: boolean; locked?: boolean; clips: Clip[] }[] }; selection: string[]; playhead: number; range: [number, number] | null }; apply: (ops: unknown[]) => Promise<void>; undo: () => Promise<void>; seek: (t: number) => void; set: (s: unknown) => void };
  backend: { log: unknown[][]; pv: string[] };
};
type Op = { op: string; clip?: string; track?: string; path?: string; value?: unknown };
const ed = <T,>(page: Page, f: (e: Ed) => T) => page.evaluate(`(${f.toString()})(window.__ed)`) as Promise<T>;
const batches = (page: Page) => ed(page, (e) => e.backend.log.length);
const last = (page: Page) => ed(page, (e) => e.backend.log.at(-1)) as Promise<Op[]>;
const tfOf = (page: Page, id: string) => page.evaluate((id) => {
  const p = (window as unknown as { __ed: Ed }).__ed.store.state.project;
  return p.tracks.flatMap((t) => t.clips).find((c) => c.id === id)!.visual!.transform;
}, id);
const stage = async (page: Page) => { const b = (await page.getByTestId('stage').boundingBox())!; return { ...b, k: b.width / 1080 }; };

async function open(page: Page, query = '') {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto(`/${query}`);
  await page.locator('[data-clip-id="v1"]').waitFor();
  await ed(page, (e) => e.store.apply([
    { op: 'set', clip: 'x1', path: '/visual/transform/y', value: -600 },
    { op: 'set_track', track: 'tC', path: '/caption_style/transform/y', value: 700 },
    { op: 'set', clip: 'p1', path: '/visual/transform/x', value: 200 },
    { op: 'set', clip: 'p1', path: '/visual/transform/y', value: 300 },
  ]));
  await ed(page, (e) => { e.store.seek(1_000_000); e.store.set({ selection: [] }); });
  await expect.poll(() => tfOf(page, 'p1')).toMatchObject({ x: 200, y: 300 });
}
async function drag(page: Page, x: number, y: number, dx: number, dy: number, before?: () => Promise<void>, alt = false) {
  await page.mouse.move(x, y);
  await page.mouse.down();
  if (alt) await page.keyboard.down('Alt');
  await page.mouse.move(x + dx / 2, y + dy / 2, { steps: 4 });
  await page.mouse.move(x + dx, y + dy, { steps: 4 });
  await before?.();
  await page.mouse.up();
  if (alt) await page.keyboard.up('Alt');
}
async function dragOps(page: Page, x: number, y: number, dx: number, dy: number, before?: () => Promise<void>, alt = false) {
  const n = await batches(page);
  await drag(page, x, y, dx, dy, before, alt);
  await expect.poll(() => batches(page)).toBe(n + 1);
  await page.waitForTimeout(50);
  expect(await batches(page), '一次拖动发了不止一批').toBe(n + 1);
  return last(page);
}

test('挪到离画面中线 3 个屏幕像素：吸住（x = 0）、画竖的参考线、松手线没了；按着 ⌥ 不吸；一次拖 = 一批 = 一步撤销', async ({ page }) => {
  await open(page);
  const st = await stage(page), k = st.k;
  const px = st.x + (540 + 200) * k, py = st.y + (960 + 300) * k;
  const n0 = await batches(page);
  const snapped = await dragOps(page, px, py, -200 * k + 3, 0, async () => {
    const g = page.getByTestId('snap-guide');
    await expect(g).toHaveCount(1);
    await expect(g).toHaveAttribute('data-axis', 'x');
    const gb = (await g.boundingBox())!;
    expect(Math.abs(gb.x - (st.x + 540 * k))).toBeLessThan(1.5);
    await expect(page.getByTestId('drag-hint')).toHaveText(/X 0\s+Y 300/);
  });
  expect(snapped).toEqual([{ op: 'set', clip: 'p1', path: '/visual/transform/x', value: 0 }]);
  expect(await batches(page)).toBe(n0 + 1);
  await expect(page.getByTestId('snap-guide')).toHaveCount(0);
  await expect(page.getByTestId('drag-hint')).toHaveCount(0);
  await ed(page, (e) => e.store.undo());
  await expect.poll(() => tfOf(page, 'p1')).toMatchObject({ x: 200 });
  const got = (await dragOps(page, px, py, -200 * k + 3, 0, async () => { await expect(page.getByTestId('snap-guide')).toHaveCount(0); }, true))[0]!;
  expect(got).toMatchObject({ op: 'set', clip: 'p1', path: '/visual/transform/x' });
  expect(got.value).toBe(Math.round(200 + (-200 * k + 3) / k));
  expect(got.value).not.toBe(0);
});

test('吸画面中线（横的）：上边贴到 960、画横的参考线；9 个屏幕像素外不吸', async ({ page }) => {
  await open(page);
  const st = await stage(page), k = st.k;
  const top = 960 + 300 - 76.8 / 2;
  const px = st.x + 740 * k, py = st.y + 1260 * k;
  const op = (await dragOps(page, px, py, 0, (960 - top) * k + 4, async () => {
    await expect(page.getByTestId('snap-guide')).toHaveCount(1);
    await expect(page.getByTestId('snap-guide')).toHaveAttribute('data-axis', 'y');
  }))[0]!;
  expect(op.path).toBe('/visual/transform/y');
  expect(Math.abs((op.value as number) - (300 + 960 - top))).toBeLessThan(0.01);
  await ed(page, (e) => e.store.undo());
  await expect.poll(() => tfOf(page, 'p1')).toMatchObject({ y: 300 });
  const far = await dragOps(page, px, py, 0, (960 - top) * k + 9, async () => { await expect(page.getByTestId('snap-guide')).toHaveCount(0); });
  expect(Math.abs((far[0]!.value as number) - (300 + ((960 - top) * k + 9) / k))).toBeLessThanOrEqual(1);
  expect(Math.abs((far[0]!.value as number) - (300 + 960 - top))).toBeGreaterThan(4 / k);
});

test('吸别的层：p1 的上边挪到离标题下边 3 个屏幕像素 → 贴上、横线画在标题下边', async ({ page }) => {
  await open(page);
  await ed(page, (e) => e.store.apply([{ op: 'set', clip: 'x1', path: '/source/text', value: '标题' }, { op: 'set', clip: 'x1', path: '/visual/transform/x', value: -300 }]));
  await expect.poll(() => tfOf(page, 'x1')).toMatchObject({ x: -300 });
  const st = await stage(page), k = st.k;
  await ed(page, (e) => e.store.set({ selection: ['x1'] }));
  const xf = (await page.getByTestId('sel-frame').boundingBox())!;
  const titleBottom = (xf.y + xf.height - st.y) / k;
  await ed(page, (e) => e.store.set({ selection: [] }));
  const p1Top = 960 + 300 - 76.8 / 2, px = st.x + 740 * k, py = st.y + 1260 * k;
  const ops = await dragOps(page, px, py, 0, (titleBottom - p1Top) * k - 3, async () => {
    const g = page.getByTestId('snap-guide');
    await expect(g).toHaveCount(1);
    await expect(g).toHaveAttribute('data-axis', 'y');
    expect(Math.abs((await g.boundingBox())!.y - (xf.y + xf.height))).toBeLessThan(1.5);
  });
  expect(ops).toHaveLength(1);
  expect(ops[0]).toMatchObject({ op: 'set', clip: 'p1', path: '/visual/transform/y' });
  expect(Math.abs((ops[0]!.value as number) - (300 + titleBottom - p1Top))).toBeLessThan(1.5);
});

test('放大到 200%、再挪开：吸附距离照样是 6 个屏幕像素（3 个屏幕像素 = 1.5 舞台像素吸住），参考线画在放大后的画面正中', async ({ page }) => {
  await open(page);
  await page.getByTestId('viewer-zoom').click();
  await page.getByTestId('viewer-zoom-menu').getByRole('menuitemradio', { name: '200%' }).click();
  await expect(page.getByTestId('stage-wrap')).toHaveAttribute('data-zoomed', '');
  await page.mouse.move(700, 400);
  await page.mouse.wheel(300, 600);
  await page.waitForTimeout(100);
  const st = await stage(page), k = st.k;
  expect(Math.abs(k - 2)).toBeLessThan(0.01);
  const wrap = (await page.getByTestId('stage-wrap').boundingBox())!;
  const px = st.x + 740 * k, py = st.y + 1260 * k;
  expect(px > wrap.x && px < wrap.x + wrap.width && py > wrap.y && py < wrap.y + wrap.height, 'p1 没挪进视野').toBe(true);
  expect(await dragOps(page, px, py, -200 * k + 3, 0, async () => {
    const gb = (await page.getByTestId('snap-guide').boundingBox())!;
    expect(Math.abs(gb.x - (st.x + 540 * k))).toBeLessThan(1.5);
  })).toEqual([{ op: 'set', clip: 'p1', path: '/visual/transform/x', value: 0 }]);
  await ed(page, (e) => e.store.undo());
  await expect.poll(() => tfOf(page, 'p1')).toMatchObject({ x: 200 });
  expect((await dragOps(page, px, py, -200 * k + 8, 0, async () => { await expect(page.getByTestId('snap-guide')).toHaveCount(0); }))[0]!.value).toBe(4);
});

test('拉把手：右下角等比、左上角不动；右边只拉宽、右边吸到画面右边；⇧ 转 15° 一档；读数跟着写', async ({ page }) => {
  await open(page);
  const st = await stage(page), k = st.k;
  await page.mouse.click(st.x + 740 * k, st.y + 1260 * k);
  await expect.poll(() => ed(page, (e) => e.store.state.selection)).toEqual(['p1']);
  const f0 = (await page.getByTestId('sel-frame').boundingBox())!;
  const se = (await page.locator('[data-handle=se]').boundingBox())!;
  const ops = await dragOps(page, se.x + se.width / 2, se.y + se.height / 2, 96 * k, 38.4 * k, async () => { await expect(page.getByTestId('drag-hint')).toHaveText(/×/); });
  const v = Object.fromEntries(ops.map((o) => [o.path!.split('/').pop(), o.value as number]));
  expect(Math.abs(v.scale_x! - v.scale_y!)).toBeLessThan(0.002);
  expect(v.scale_x).toBeGreaterThan(1.3);
  const f1 = (await page.getByTestId('sel-frame').boundingBox())!;
  expect(Math.abs(f1.x - f0.x)).toBeLessThan(1.5);
  expect(Math.abs(f1.y - f0.y)).toBeLessThan(1.5);
  await ed(page, (e) => e.store.undo());
  await expect.poll(() => tfOf(page, 'p1')).toMatchObject({ scale_x: 1 });
  const e1 = (await page.locator('[data-handle=e]').boundingBox())!;
  const right = st.x + 1080 * k;
  await page.keyboard.down('Control');
  const r = Object.fromEntries((await dragOps(page, e1.x + e1.width / 2, e1.y + e1.height / 2, right - 4 - (e1.x + e1.width / 2), 0, async () => { await expect(page.getByTestId('snap-guide')).toHaveCount(1); })).map((o) => [o.path!.split('/').pop(), o.value as number]));
  await page.keyboard.up('Control');
  expect(r.scale_y).toBeUndefined();
  const f2 = (await page.getByTestId('sel-frame').boundingBox())!;
  expect(Math.abs(f2.x + f2.width - right)).toBeLessThan(1.5);
  expect(Math.abs(f2.x - f0.x)).toBeLessThan(1.5);
  await ed(page, (e) => e.store.undo());
  await expect.poll(() => tfOf(page, 'p1')).toMatchObject({ scale_x: 1 });
  const rot = (await page.locator('[data-handle=rotate]').boundingBox())!;
  const c = [f0.x + f0.width / 2, f0.y + f0.height / 2];
  await page.keyboard.down('Shift');
  const ang = (40 * Math.PI) / 180, R = rot.y + rot.height / 2 - c[1]!;
  const turned = await dragOps(page, rot.x + rot.width / 2, rot.y + rot.height / 2, -Math.sin(ang) * R, Math.cos(ang) * R - R);
  await page.keyboard.up('Shift');
  const deg = turned.find((o) => o.path === '/visual/transform/rotation')!.value as number;
  expect(deg % 15).toBe(0);
  expect(Math.abs(deg - 45)).toBeLessThanOrEqual(15);
});

test('多选：⇧ 点加选、从画面外拉框选、几层一起挪（一批）；右键对齐、等距、重置；方向键挪（⇧ 10 像素）不动播放头', async ({ page }) => {
  await page.clock.install();
  await open(page);
  const st = await stage(page), k = st.k;
  await page.mouse.click(st.x + 740 * k, st.y + 1260 * k);
  await page.keyboard.down('Shift');
  await page.mouse.click(st.x + 540 * k, st.y + 360 * k);
  await page.keyboard.up('Shift');
  await expect.poll(() => ed(page, (e) => [...e.store.state.selection].sort())).toEqual(['p1', 'x1']);
  await expect(page.getByTestId('multi-frame')).toHaveCount(2);
  const n0 = await batches(page);
  const moved = await dragOps(page, st.x + 740 * k, st.y + 1260 * k, 0, 50 * k);
  expect(moved.map((o) => [o.clip, o.path])).toEqual([['p1', '/visual/transform/y'], ['x1', '/visual/transform/y']]);
  await page.mouse.click(st.x + 740 * k, st.y + 1310 * k, { button: 'right' });
  await expect(page.getByTestId('stage-menu')).toBeVisible();
  await page.getByTestId('stage-menu').locator('[data-item=align]').click();
  await page.getByTestId('stage-submenu').locator('[data-item=align-left]').click();
  await expect.poll(() => batches(page)).toBe(n0 + 2);
  const al = await last(page);
  expect(al.map((o) => [o.clip, o.path])).toEqual([['p1', '/visual/transform/x']]);
  await ed(page, (e) => e.store.undo());
  await expect.poll(() => tfOf(page, 'p1')).toMatchObject({ x: 200 });
  await page.mouse.click(st.x - 6, st.y + 20);
  await expect.poll(() => ed(page, (e) => e.store.state.selection)).toEqual([]);
  const p1 = await tfOf(page, 'p1');
  const cx = st.x + (540 + p1.x) * k, cy = st.y + (960 + p1.y) * k;
  await drag(page, st.x - 6, cy - 80 * k, cx + 150 * k - (st.x - 6), 160 * k, async () => { await expect(page.getByTestId('marquee')).toBeVisible(); });
  await expect.poll(() => ed(page, (e) => e.store.state.selection)).toEqual(['p1']);
  await page.mouse.click(cx, cy);
  await page.clock.pauseAt(await page.evaluate(() => Date.now() + 60_000));
  const before = await tfOf(page, 'p1'), ph = await ed(page, (e) => e.store.state.playhead), n1 = await batches(page);
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('Shift+ArrowDown');
  await page.clock.runFor(349);
  expect(await batches(page)).toBe(n1);
  await page.clock.runFor(1);
  await page.clock.resume();
  await expect.poll(() => batches(page)).toBe(n1 + 1);
  expect(await last(page)).toEqual([{ op: 'set', clip: 'p1', path: '/visual/transform/x', value: before.x + 3 }, { op: 'set', clip: 'p1', path: '/visual/transform/y', value: before.y + 10 }]);
  expect(await ed(page, (e) => e.store.state.playhead)).toBe(ph);
  await page.locator('[data-clip-id="v1"]').first().click();
  await page.keyboard.press('ArrowRight');
  await expect.poll(() => ed(page, (e) => e.store.state.playhead)).not.toBe(ph);
  await ed(page, (e) => { e.store.seek(1_000_000); e.store.set({ selection: ['p1'] }); });
  await page.mouse.click(cx + 3, cy + 10, { button: 'right' });
  await page.getByTestId('stage-menu').locator('[data-item=reset]').click();
  await expect.poll(() => tfOf(page, 'p1')).toMatchObject({ x: 0, y: 0 });
});

test('右键：隐藏这段 → 叫回来；置顶放到新开的最上面一条轨；单独导出把入出点设成那段；锁着的轨只能复制', async ({ page }) => {
  await open(page);
  const st = await stage(page), k = st.k;
  const at = { x: st.x + 740 * k, y: st.y + 1260 * k };
  await page.mouse.click(at.x, at.y, { button: 'right' });
  await page.getByTestId('stage-menu').locator('[data-item=hide]').click();
  await expect.poll(() => last(page)).toEqual([{ op: 'set', clip: 'p1', path: '/disabled', value: true }]);
  await page.mouse.click(st.x + 100 * k, st.y + 1500 * k, { button: 'right' });
  await page.getByTestId('stage-menu').locator('[data-item=gone]').click();
  await page.getByTestId('stage-submenu').locator('[data-item="show-p1"]').click();
  await expect.poll(() => last(page)).toEqual([{ op: 'set', clip: 'p1', path: '/disabled', value: false }]);
  await page.mouse.click(at.x, at.y, { button: 'right' });
  const nf = await batches(page);
  await page.getByTestId('stage-menu').locator('[data-item=front]').click();
  await expect.poll(() => batches(page)).toBe(nf + 1);
  const fr = await last(page);
  expect(fr[0]).toMatchObject({ op: 'add_track', kind: 'text' });
  expect(fr[1]).toMatchObject({ op: 'move', clip: 'p1', track: (fr[0] as { id: string }).id });
  await expect.poll(() => ed(page, (e) => e.store.state.project.tracks.at(-1)!.clips.map((c) => c.id))).toEqual(['p1']);
  await page.mouse.click(at.x, at.y, { button: 'right' });
  await page.getByTestId('stage-menu').locator('[data-item=export]').click();
  await expect.poll(() => ed(page, (e) => e.store.state.range)).not.toBeNull();
  await page.mouse.click(at.x, at.y, { button: 'right' });
  await page.getByTestId('stage-menu').locator('[data-item=lock]').click();
  await expect.poll(() => ed(page, (e) => e.store.state.project.tracks.at(-1)!.locked)).toBe(true);
  const n = await batches(page);
  await drag(page, at.x, at.y, 40, 0);
  await expect(page.locator('.ed-toast')).toContainText('锁');
  expect(await batches(page)).toBe(n);
  await page.mouse.click(at.x, at.y, { button: 'right' });
  await expect(page.getByTestId('stage-menu').locator('[data-item=delete]')).toBeDisabled();
  await expect(page.getByTestId('stage-menu').locator('[data-item=copy]')).toBeEnabled();
});

test('在画面上裁剪：选中按 C 进、拉右边、完成 = 一批改右边；挑 1:1；Esc 不改；镜像过的拉看着的右边改的是素材的左边；双击、右键也能进；原生预览先整幅画出来、出去收起', async ({ page }) => {
  await open(page, '?native=1');
  const st = await stage(page), k = st.k;
  await page.mouse.click(st.x + 100 * k, st.y + 1500 * k);
  await expect.poll(() => ed(page, (e) => e.store.state.selection)).toEqual(['v1']);
  await page.keyboard.press('c');
  await expect(page.getByTestId('crop-rect')).toBeVisible();
  await expect.poll(() => page.evaluate(() => (window as unknown as { __ed: { backend: { pv: string[] } } }).__ed.backend.pv.at(-1))).toBe('uncrop v1');
  const full = (await page.getByTestId('crop-full').boundingBox())!;
  expect(Math.abs(full.width - st.width)).toBeLessThan(2);
  const e1 = (await page.locator('[data-crop-handle=e]').boundingBox())!;
  await drag(page, e1.x + e1.width / 2, e1.y + e1.height / 2, -200 * k, 0);
  const n = await batches(page);
  await page.getByTestId('crop-done').click();
  await expect.poll(() => batches(page)).toBe(n + 1);
  const ops = await last(page);
  expect(ops).toHaveLength(1);
  expect(ops[0]).toMatchObject({ op: 'set', clip: 'v1', path: '/visual/crop/right' });
  expect(Math.abs((ops[0]!.value as number) - 200 / 1080)).toBeLessThan(0.01);
  await expect(page.getByTestId('crop-rect')).toHaveCount(0);
  await expect.poll(() => page.evaluate(() => (window as unknown as { __ed: { backend: { pv: string[] } } }).__ed.backend.pv.at(-1))).toBe('uncrop ');
  await ed(page, (e) => e.store.undo());
  await expect.poll(() => ed(page, (e) => e.store.state.project.tracks.find((t) => t.main)!.clips[0]!)).toMatchObject({ id: 'v1' });
  await page.mouse.dblclick(st.x + 100 * k, st.y + 1500 * k);
  await page.getByTestId('crop-bar').locator('[data-aspect="1:1"]').click();
  await page.keyboard.press('Enter');
  await expect.poll(() => batches(page)).toBe(n + 2);
  const sq = Object.fromEntries((await last(page)).map((o) => [o.path!.split('/').pop(), o.value as number]));
  expect(Object.keys(sq).sort()).toEqual(['bottom', 'top']);
  expect(Math.abs(sq.top! - 420 / 1920)).toBeLessThan(0.002);
  await ed(page, (e) => e.store.undo());
  await page.mouse.click(st.x + 100 * k, st.y + 1500 * k, { button: 'right' });
  await page.getByTestId('stage-menu').locator('[data-item=crop]').click();
  const e2 = (await page.locator('[data-crop-handle=e]').boundingBox())!;
  await drag(page, e2.x + e2.width / 2, e2.y + e2.height / 2, -100 * k, 0);
  await page.keyboard.press('Escape');
  await expect(page.getByTestId('crop-rect')).toHaveCount(0);
  await page.waitForTimeout(100);
  expect(await batches(page)).toBe(n + 2);
  await ed(page, (e) => e.store.apply([{ op: 'set', clip: 'v1', path: '/visual/transform/flip_h', value: true }]));
  await expect.poll(() => tfOf(page, 'v1')).toMatchObject({ flip_h: true });
  await ed(page, (e) => e.store.set({ selection: ['v1'] }));
  await page.mouse.click(st.x + 100 * k, st.y + 1500 * k);
  await page.keyboard.press('c');
  const e3 = (await page.locator('[data-crop-handle=e]').boundingBox())!;
  await drag(page, e3.x + e3.width / 2, e3.y + e3.height / 2, -200 * k, 0);
  await page.keyboard.press('Enter');
  await expect.poll(async () => (await last(page))[0]!.path).toBe('/visual/crop/left');
});

test('文字拉侧边换行不拉瘦字，⌥ 量距，组缩放一批发出', async ({ page }) => {
  await open(page);
  await ed(page, (e) => e.store.set({ selection: ['p1'] }));
  const handle = page.locator('[data-handle=e]');
  await expect(handle).toBeVisible();
  const b = (await handle.boundingBox())!, st = await stage(page);
  const ops = await dragOps(page, b.x + b.width / 2, b.y + b.height / 2, -40 * st.k, 0);
  expect(ops).toHaveLength(1);
  expect(ops[0]).toMatchObject({ op: 'set', clip: 'p1', path: '/source/max_width' });
  expect(ops[0]!.value as number).toBeCloseTo(112 / 1080, 1);
  await expect.poll(() => ed(page, (e) => e.store.state.project.tracks.flatMap((t) => t.clips).find((c) => c.id === 'p1')!.source.max_width)).toBe(ops[0]!.value);
  await expect.poll(() => tfOf(page, 'p1')).toMatchObject({ scale_x: 1, scale_y: 1 });
  await page.keyboard.down('Alt');
  await page.mouse.move(st.x + 10, st.y + 30);
  await expect(page.getByTestId('stage-distance').first()).toBeVisible();
  await page.keyboard.up('Alt');
  await expect(page.getByTestId('stage-distance')).toHaveCount(0);
  await ed(page, (e) => e.store.set({ selection: ['p1', 'x1'] }));
  const se = page.locator('[data-group-handle=se]');
  await expect(se).toBeVisible();
  const r = (await se.boundingBox())!;
  const grouped = await dragOps(page, r.x + r.width / 2, r.y + r.height / 2, -20, -30);
  expect(grouped.filter((x) => x.path === '/visual/transform/scale_x').map((x) => x.clip).sort()).toEqual(['p1', 'x1']);
  await ed(page, (e) => e.store.undo());
  await expect.poll(() => tfOf(page, 'p1')).toMatchObject({ scale_x: 1 });
});

test('右键蒙版能拖动和调圆角，Esc 收起，图层能隐藏再恢复', async ({ page }) => {
  await open(page);
  const st = await stage(page);
  await page.mouse.click(st.x + 100 * st.k, st.y + 1500 * st.k, { button: 'right' });
  await page.getByTestId('stage-menu').locator('[data-item=mask]').click();
  await page.getByTestId('stage-submenu').locator('[data-item=mask-rect]').click();
  await expect(page.getByTestId('mask-edit')).toHaveAttribute('data-shape', 'rect');
  for (const [handle, path] of [['move', '/visual/mask/x'], ['radius', '/visual/mask/radius']] as const) {
    const box = (await page.locator(`[data-mask-handle="${handle}"]`).boundingBox())!;
    const ops = await dragOps(page, box.x + box.width / 2, box.y + box.height / 2, 16, 0);
    expect(ops[0]).toMatchObject({ clip: 'v1', path });
    expect(ops[0]!.value as number).toBeGreaterThan(0);
  }
  await page.keyboard.press('Escape');
  await expect(page.getByTestId('mask-edit')).toHaveCount(0);
  await page.getByTestId('viewer-layers').click();
  const row = page.locator('[data-layer-id="p1"]');
  await row.locator('button').nth(1).click();
  await expect.poll(() => last(page)).toEqual([{ op: 'set', clip: 'p1', path: '/disabled', value: true }]);
  await row.locator('button').nth(1).click();
  await expect.poll(() => last(page)).toEqual([{ op: 'set', clip: 'p1', path: '/disabled', value: false }]);
  await page.keyboard.press('Escape');
  await expect(page.getByTestId('layer-list')).toHaveCount(0);
});

test('全屏播放条、静音、倍速、进度、点画面暂停和退出不改草稿', async ({ page }) => {
  await open(page, '?native=1');
  const n = await batches(page);
  await page.getByTestId('pv-mute').click();
  await page.getByTestId('big').click();
  await expect(page.getByTestId('full-bar')).toBeVisible();
  await page.getByTestId('full-seek').press('End');
  await page.getByTestId('full-seek').press('Home');
  for (const rate of [1.5, 2, 3, 4, 0.25, 0.5, 0.75, 1]) {
    await page.getByTestId('full-rate').click();
    await expect(page.getByTestId('full-rate')).toHaveText(`${rate}×`);
  }
  await page.getByTestId('full-play').click();
  await page.getByTestId('full-cover').click();
  await page.getByTestId('full-exit').click();
  await expect(page.getByTestId('full-bar')).toHaveCount(0);
  await expect.poll(() => ed(page, (e) => e.backend.pv)).toEqual(expect.arrayContaining(['volume 1 true', 'fullscreen true', 'fullscreen false', 'rate 4', 'scrub', 'play', 'pause']));
  expect(await batches(page)).toBe(n);
});

test('画面选中后 Tab 到分隔条，方向键只调高度，重新点击画面才移动图层', async ({ page }) => {
  await open(page);
  const st = await stage(page), x = st.x + 740 * st.k, y = st.y + 1260 * st.k;
  await page.mouse.click(x, y);
  await expect.poll(() => ed(page, (e) => e.store.state.selection)).toEqual(['p1']);
  const before = await tfOf(page, 'p1');
  const head = page.locator('[data-track-head="tP"]');
  const separator = head.getByRole('separator');
  const height = Number(await separator.getAttribute('aria-valuenow'));
  await head.locator('.ed-head-tools button').last().focus();
  await page.keyboard.press('Tab');
  await expect(separator).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await expect(separator).toHaveAttribute('aria-valuenow', String(height + 4));
  await page.keyboard.press('Shift+Tab');
  expect(await tfOf(page, 'p1')).toEqual(before);
  await page.mouse.click(x, y);
  await page.keyboard.press('ArrowRight');
  await expect.poll(() => tfOf(page, 'p1')).toMatchObject({ x: before.x + 1, y: before.y });
});

test('全屏 Esc 先关弹窗，再退出全屏，最后才取消时间线选区', async ({ page }) => {
  await open(page, '?native=1');
  await ed(page, (e) => e.store.set({ selection: ['v1'] }));
  const selected = () => ed(page, (e) => e.store.state.selection);
  await page.getByTestId('big').click();
  await expect(page.getByTestId('full-bar')).toBeVisible();
  await page.evaluate(() => {
    const dialog = document.createElement('dialog');
    dialog.setAttribute('aria-modal', 'true');
    dialog.style.visibility = 'visible';
    document.body.append(dialog);
    dialog.showModal();
  });
  await expect(page.getByRole('dialog')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(page.locator('dialog[aria-modal="true"]')).toHaveJSProperty('open', false);
  await expect(page.getByTestId('full-bar')).toBeVisible();
  expect(await selected()).toEqual(['v1']);
  await page.getByTestId('full-seek').press('Escape');
  await expect(page.getByTestId('full-bar')).toHaveCount(0);
  expect(await selected()).toEqual(['v1']);
  expect(await ed(page, (e) => e.backend.pv.filter((v) => v === 'fullscreen false'))).toHaveLength(1);
  await page.keyboard.press('Escape');
  await expect.poll(selected).toEqual([]);
});

test('双击文字模板打开改字并保存第一句', async ({ page }) => {
  await open(page);
  await ed(page, (e) => e.store.apply([
    { op: 'add_track', kind: 'video', id: 'tpl' },
    { op: 'add_clip', track: 'tpl', clip: { id: 'm3rail', start: 0, src_in: 0, src_out: 3_000_000, source: { type: 'template', template: 'text:rail', duration: 3_000_000 } } },
  ]));
  await page.getByTestId('stage').dblclick();
  const input = page.getByTestId('tpl-words').locator('[data-first]');
  await expect(input).toBeFocused();
  await input.fill('我的标题');
  await input.press('Enter');
  await expect.poll(async () => (await last(page))[0]).toMatchObject({ clip: 'm3rail', path: '/source/params', value: { fill: { texts: { 't.1': '我的标题' } } } });
});

test('画面右键只操作当前看得见的选中层', async ({ page }) => {
  await open(page);
  await ed(page, (e) => e.store.set({ selection: ['p1', 'v4'] }));
  const st = await stage(page);
  await page.mouse.click(st.x + 740 * st.k, st.y + 1260 * st.k, { button: 'right' });
  await expect(page.getByTestId('stage-menu')).toBeVisible();
  await expect.poll(() => ed(page, (e) => e.store.state.selection)).toEqual(['p1']);
  await page.keyboard.press('Escape');
  await expect(page.getByTestId('stage-menu')).toHaveCount(0);
});

test('普通复合进入子时间线，连进两层、改字、从路径直接回父层；再进复用，普通换页清空路径', async ({ page }) => {
  await open(page);
  await ed(page, (e) => e.store.apply([
    { op: 'add_track', kind: 'video', id: 'compound-track' },
    { op: 'add_clip', track: 'compound-track', clip: {
      id: 'outer', name: '片头组合', start: 0, src_in: 100_000, src_out: 2_900_000,
      source: { type: 'compound', tracks: [{ id: 'inside', kind: 'video', clips: [{
        id: 'inner', name: '内层组合', start: 0, src_in: 0, src_out: 3_000_000,
        source: { type: 'compound', tracks: [{ id: 'title-track', kind: 'text', clips: [{
          id: 'title-inner', start: 0, src_in: 0, src_out: 3_000_000, source: { type: 'text', text: '原来的字' }
        }] }] }
      }] }] },
    } },
  ]));
  const clip = (id: string) => page.locator(`.ed-row [data-clip-id="${id}"]`);
  const path = page.getByTestId('compound-path');
  const tabs = page.locator('[data-tl-tab]');
  await clip('outer').click({ button: 'right' });
  await page.getByTestId('clip-menu').getByRole('menuitem', { name: '进入复合片段编辑' }).click();
  await expect(path.locator('[aria-current=page]')).toHaveText('片头组合');
  await expect(tabs).toHaveCount(2);
  await clip('inner').dblclick();
  await expect(path.getByRole('button')).toHaveCount(2);
  await expect(tabs).toHaveCount(3);
  await ed(page, (e) => e.store.apply([{ op: 'set', clip: 'title-inner', path: '/source/text', value: '修改后的字' }]));
  await path.getByRole('button').first().click();
  await expect(path).toHaveCount(0);
  await expect.poll(() => ed(page, (e) => e.store.state.project.tracks.flatMap((t) => t.clips).find((c) => c.id === 'outer'))).toMatchObject({
    src_in: 100_000, src_out: 2_900_000,
    source: { tracks: [{ clips: [{ source: { tracks: [{ clips: [{ source: { text: '修改后的字' } }] }] } }] }] },
  });
  await clip('outer').click({ button: 'right' });
  await page.getByTestId('clip-menu').getByRole('menuitem', { name: '打开引用的时间线' }).click();
  await expect(clip('inner')).toBeVisible();
  await expect(tabs).toHaveCount(3);
  await expect(path.getByRole('button')).toHaveCount(1);
  await tabs.first().getByRole('tab').click();
  await expect(path).toHaveCount(0);
  await expect(clip('outer')).toBeVisible();
  await ed(page, (e) => e.store.apply([{ op: 'set_track', track: 'compound-track', path: '/locked', value: true }]));
  await clip('outer').dblclick();
  await expect(clip('inner')).toBeVisible();
  await expect(tabs).toHaveCount(3);
});
