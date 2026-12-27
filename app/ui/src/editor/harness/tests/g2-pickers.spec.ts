import { expect, test, type Page } from '@playwright/test';

type Clip = { id: string; source: { type: string; params?: { fill?: Record<string, unknown> }; style?: { font?: string } } };
type Ed = {
  store: { state: { project: { tracks: { id: string; clips: Clip[] }[] } }; apply: (ops: unknown[]) => Promise<void>; undo: () => Promise<void>; set: (s: unknown) => void };
  backend: { log: unknown[][] };
};
const ed = <T,>(page: Page, f: (e: Ed) => T) => page.evaluate(`(${f.toString()})(window.__ed)`) as Promise<T>;
const batches = (page: Page) => ed(page, (e) => e.backend.log.length);
const clipOf = (page: Page, id: string) => page.evaluate((id) => (window as unknown as { __ed: Ed }).__ed.store.state.project.tracks.flatMap((t) => t.clips).find((c) => c.id === id)!, id);
const fill = async (page: Page, id: string) => (await clipOf(page, id)).source.params?.fill ?? {};
const shot = async (page: Page, name: string) => { if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/${name}.png` }); };

async function open(page: Page) {
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.goto('/');
  await page.locator('[data-clip-id="v1"]').waitFor();
}

test('模板：点开一格的取景，放大、挪、换放法各是一步撤销；藏一层、再露出来；撤销回到原样', async ({ page }) => {
  await open(page);
  await ed(page, (e) => e.store.apply([
    { op: 'add_track', kind: 'video', id: 'g2' },
    { op: 'add_clip', track: 'g2', clip: { id: 'burn1', start: 0, src_in: 0, src_out: 12_000_000, source: { type: 'template', template: 'burn', duration: 12_000_000, params: { fill: { media: [{ path: 'a.jpg', video: false }] } } } } },
  ]));
  await ed(page, (e) => e.store.set({ selection: ['burn1'], focus: 'words' }));
  const props = page.getByTestId('props');
  await expect(props.getByTestId('tpl-words')).toBeVisible();
  await expect(props.locator('[data-frame="1"]')).toHaveCount(0);
  await props.getByRole('button', { name: '调画面 2 的取景' }).click();
  const box = props.locator('[data-frame="1"]');
  await expect(box).toBeVisible();
  const num = async (label: string, v: number) => { const i = box.getByRole('textbox', { name: `${label}数值`, exact: true }); await i.fill(String(v)); await i.press('Enter'); };
  const n0 = await batches(page);
  await num('取景放大', 200);
  await expect.poll(() => fill(page, 'burn1')).toMatchObject({ frames: { 1: { fit: 'cover', x: 0.5, y: 0.5, zoom: 2 } } });
  await num('左右', 0);
  await expect.poll(() => fill(page, 'burn1')).toMatchObject({ frames: { 1: { x: 0, zoom: 2 } } });
  await box.getByRole('tab', { name: '整张放进' }).click();
  await expect.poll(() => fill(page, 'burn1')).toMatchObject({ frames: { 1: { fit: 'contain', x: 0, zoom: 2 } } });
  expect(await batches(page)).toBe(n0 + 3);
  expect(Object.keys((await fill(page, 'burn1')).frames as object)).toEqual(['1']);
  expect((await fill(page, 'burn1')).media).toEqual([{ path: 'a.jpg', video: false }]);
  await box.getByRole('button', { name: '取景复原' }).click();
  await expect.poll(async () => (await fill(page, 'burn1')).frames).toBeUndefined();
  await ed(page, (e) => e.store.undo());
  await expect.poll(() => fill(page, 'burn1')).toMatchObject({ frames: { 1: { fit: 'contain' } } });

  await props.locator('[data-section="tpl_layers"] .ed-sec-title').click();
  const layer = (i: number) => props.locator(`[data-layer="${i}"]`);
  await expect(layer(17)).toContainText('背景');
  await layer(17).getByRole('switch', { name: '显示「背景」' }).click();
  await expect.poll(async () => (await fill(page, 'burn1')).hide).toEqual([17]);
  await expect(layer(17)).toHaveAttribute('data-off', '');
  await layer(7).getByRole('switch').click();
  await expect.poll(async () => (await fill(page, 'burn1')).hide).toEqual([7, 17]);
  await shot(page, 'g2-template');
  await layer(17).getByRole('switch').click();
  await expect.poll(async () => (await fill(page, 'burn1')).hide).toEqual([7]);
  await ed(page, (e) => e.store.undo());
  await expect.poll(async () => (await fill(page, 'burn1')).hide).toEqual([7, 17]);
  await ed(page, (e) => e.store.undo());
  await ed(page, (e) => e.store.undo());
  await expect.poll(async () => (await fill(page, 'burn1')).hide).toBeUndefined();
});

test('文字模板只有一层：不出「模板图层」，也没有取景', async ({ page }) => {
  await open(page);
  await ed(page, (e) => e.store.apply([
    { op: 'add_track', kind: 'video', id: 'g2' },
    { op: 'add_clip', track: 'g2', clip: { id: 'rail1', start: 0, src_in: 0, src_out: 3_000_000, source: { type: 'template', template: 'text:rail', duration: 3_000_000, params: { secs: 3 } } } },
  ]));
  await ed(page, (e) => e.store.set({ selection: ['rail1'], focus: 'words' }));
  const props = page.getByTestId('props');
  await expect(props.getByTestId('tpl-words')).toBeVisible();
  await expect(props.locator('[data-section="tpl_layers"]')).toHaveCount(0);
  await expect(props.locator('[data-slot-frame]')).toHaveCount(0);
});

test('字体选择器：分组、每行用自己的字样、只画看得见的行、搜、键盘选、缺字体提醒，选了写进草稿', async ({ page }) => {
  const list = [
    ...Array.from({ length: 150 }, (_, i) => ({ family: `CJK Font ${i}`, name: `中文字体${i}`, pack: false, cjk: true })),
    { family: 'Songti SC', name: '宋体', pack: false, cjk: true },
    ...Array.from({ length: 250 }, (_, i) => ({ family: `Latin Face ${i}`, name: `Latin Face ${i}`, pack: false, cjk: false })),
  ];
  await page.addInitScript((fonts) => { Object.assign(window, {
    __TAURI_INTERNALS__: { invoke: async (cmd: string) => {
      if (cmd.startsWith('plugin:event|')) return 1;
      if (cmd === 'fonts_list') return fonts;
      throw new Error(`样机没有 ${cmd}`);
    }, transformCallback: () => 0, unregisterCallback() {} },
    __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
  }); }, list);
  await open(page);
  const text = await ed(page, (e) => e.store.state.project.tracks.flatMap((t) => t.clips).find((c) => c.source.type === 'text')!.id);
  await ed(page, (e) => e.store.apply([{ op: 'set', clip: (e.store.state.project.tracks.flatMap((t) => t.clips).find((c) => c.source.type === 'text')!).id, path: '/source/style/font', value: 'Gone Font' }]));
  await ed(page, (e) => e.store.set({ selection: [e.store.state.project.tracks.flatMap((t) => t.clips).find((c) => c.source.type === 'text')!.id] }));
  const props = page.getByTestId('props');
  await props.getByRole('tab', { name: '文本', exact: true }).click();
  const trigger = props.getByRole('combobox', { name: '字体', exact: true });
  await expect(trigger).toContainText('Gone Font（这台电脑没有，先用默认字体画）');
  await expect(trigger).toHaveAttribute('data-gone', '');
  await trigger.click();
  const pop = page.locator('.ed-font-pop');
  await expect(pop).toBeVisible();
  await expect(pop.locator('.ed-font-search')).toBeFocused();
  await expect(pop.locator('.ed-font-head').first()).toHaveText('草稿里用到的');
  const gone = pop.locator('[data-family="Gone Font"]');
  await expect(gone.locator('.ed-font-warn')).toHaveCount(1);
  await expect(gone).toHaveAttribute('aria-selected', 'true');
  expect(await pop.getByRole('option').count()).toBeLessThan(30);
  await shot(page, 'g2-font-picker');
  expect(await pop.locator('[data-family="CJK Font 0"] .ed-font-name').evaluate((el) => getComputedStyle(el).fontFamily)).toContain('CJK Font 0');
  await pop.locator('.ed-font-list').evaluate((el) => { el.scrollTop = el.scrollHeight; });
  await expect(pop.locator('[data-family="Latin Face 249"]')).toBeVisible();
  await expect(pop.locator('[data-family="CJK Font 0"]')).toHaveCount(0);
  await pop.locator('.ed-font-search').fill('宋');
  await expect(pop.getByRole('option')).toHaveCount(1);
  const n0 = await batches(page);
  await pop.locator('.ed-font-search').press('Enter');
  await expect(pop).toHaveCount(0);
  await expect.poll(async () => (await clipOf(page, text)).source.style?.font).toBe('Songti SC');
  expect(await batches(page)).toBe(n0 + 1);
  await expect(trigger).toContainText('宋体');
  await trigger.click();
  await expect(pop.locator('.ed-font-head', { hasText: '最近用的' })).toHaveCount(1);
  await pop.locator('.ed-font-search').fill('Latin Face 1');
  await pop.locator('.ed-font-search').press('ArrowDown');
  await pop.locator('.ed-font-search').press('Enter');
  await expect.poll(async () => (await clipOf(page, text)).source.style?.font).toMatch(/^Latin Face 1\d+$/);
  await trigger.click();
  await page.keyboard.press('Escape');
  await expect(pop).toHaveCount(0);
  await expect(trigger).toBeFocused();
  await trigger.click();
  await pop.getByRole('option', { name: '默认（思源黑体）' }).click();
  await expect.poll(async () => (await clipOf(page, text)).source.style?.font).toBe('');
});

test('字体试看：指着一款字画面先换（只发给播放器，不写草稿、不进撤销）；快速划过停在最后一个；移出、Esc、点选都收起', async ({ page }) => {
  const list = Array.from({ length: 40 }, (_, i) => ({ family: `Face ${i}`, name: `Face ${i}`, pack: false, cjk: i < 20 }));
  await page.addInitScript((fonts) => { Object.assign(window, {
    __TAURI_INTERNALS__: { invoke: async (cmd: string) => {
      if (cmd.startsWith('plugin:event|')) return 1;
      if (cmd === 'fonts_list') return fonts;
      throw new Error(`样机没有 ${cmd}`);
    }, transformCallback: () => 0, unregisterCallback() {} },
    __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
  }); }, list);
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.goto('/?native=1');
  await page.locator('[data-clip-id="v1"]').waitFor();
  await page.evaluate(() => { const w = window as unknown as { __trials: unknown[]; __ed: { backend: { preview: Record<string, unknown> } } };
    w.__trials = [];
    w.__ed.backend.preview.trial = async (ops: unknown) => { w.__trials.push(ops); await new Promise((r) => setTimeout(r, 40)); }; });
  const trials = () => page.evaluate(() => (window as unknown as { __trials: ({ value: string }[] | null)[] }).__trials);
  const lastTrial = async () => { const t = await trials(); return t.length ? (t.at(-1) === null ? null : t.at(-1)![0]!.value) : 'none'; };
  const text = await ed(page, (e) => e.store.state.project.tracks.flatMap((t) => t.clips).find((c) => c.source.type === 'text')!.id);
  await ed(page, (e) => e.store.set({ selection: [e.store.state.project.tracks.flatMap((t) => t.clips).find((c) => c.source.type === 'text')!.id] }));
  const props = page.getByTestId('props');
  await props.getByRole('tab', { name: '文本', exact: true }).click();
  const fontBefore = (await clipOf(page, text)).source.style?.font ?? '';
  const n0 = await batches(page);
  const undo0 = await page.evaluate(() => (window as unknown as { __ed: { store: { canUndo: boolean } } }).__ed.store.canUndo);
  const trigger = props.getByRole('combobox', { name: '字体', exact: true });
  await trigger.click();
  const pop = page.locator('.ed-font-pop');
  const row = (f: string) => pop.locator(`[data-family="${f}"]`);
  await row('Face 3').hover();
  await expect.poll(lastTrial).toBe('Face 3');
  const t0 = (await trials())[0]!;
  expect(t0).toEqual([{ op: 'set', clip: text, path: '/source/style/font', value: 'Face 3' }]);
  expect(await batches(page)).toBe(n0);
  expect((await clipOf(page, text)).source.style?.font ?? '').toBe(fontBefore);
  expect(await page.evaluate(() => (window as unknown as { __ed: { store: { canUndo: boolean; state: { unsaved?: boolean } } } }).__ed.store.state.unsaved ?? false)).toBe(false);
  expect(await page.evaluate(() => (window as unknown as { __ed: { store: { canUndo: boolean } } }).__ed.store.canUndo)).toBe(undo0);
  const before = (await trials()).length;
  const swept = await page.evaluate(() => {
    const view = document.querySelector('.ed-font-list')!.getBoundingClientRect();
    return [...document.querySelectorAll<HTMLElement>('.ed-font-opt')].map((el) => ({ f: el.dataset.family!, r: el.getBoundingClientRect() }))
      .filter(({ f, r }) => /^Face ([4-9]|1\d)$/.test(f) && r.top >= view.top && r.bottom <= view.bottom)
      .map(({ f, r }) => ({ f, x: r.left + r.width / 2, y: r.top + r.height / 2 }));
  });
  expect(swept.length).toBeGreaterThanOrEqual(5);
  for (const p of swept) await page.mouse.move(p.x, p.y);
  const end = swept.at(-1)!.f;
  await expect.poll(lastTrial).toBe(end);
  await page.waitForTimeout(150);
  expect(await lastTrial()).toBe(end);
  expect((await trials()).length - before).toBeLessThan(swept.length);
  await pop.locator('.ed-font-search').hover();
  await expect.poll(lastTrial).toBe(null);
  await row('Face 2').hover();
  await expect.poll(lastTrial).toBe('Face 2');
  await pop.locator('.ed-font-search').press('ArrowDown');
  await expect.poll(lastTrial).toBe('Face 3');
  await page.keyboard.press('Escape');
  await expect(pop).toHaveCount(0);
  await expect.poll(lastTrial).toBe(null);
  expect(await batches(page)).toBe(n0);
  await trigger.click();
  await row('Face 7').hover();
  await expect.poll(lastTrial).toBe('Face 7');
  await row('Face 7').click();
  await expect.poll(lastTrial).toBe(null);
  await expect.poll(async () => (await clipOf(page, text)).source.style?.font).toBe('Face 7');
  expect(await batches(page)).toBe(n0 + 1);
  await trigger.click();
  await pop.getByRole('option', { name: '默认（思源黑体）' }).hover();
  await expect.poll(lastTrial).toBe('');
  await ed(page, (e) => e.store.set({ selection: [] }));
  await expect.poll(lastTrial).toBe(null);
});

test('模板视频那一格：设从第几秒开始放（夹在剩下刚好放完以内，一步撤销）；照片那格没有；视频不够长只能从头放', async ({ page }) => {
  await open(page);
  await ed(page, (e) => e.store.apply([
    { op: 'add_track', kind: 'video', id: 'g2' },
    { op: 'add_clip', track: 'g2', clip: { id: 'burnv', start: 0, src_in: 0, src_out: 12_000_000, source: { type: 'template', template: 'burn', duration: 12_000_000,
      params: { fill: { media: [{ path: 'v.mp4', video: true, secs: 10 }, { path: 'a.jpg', video: false }, { path: 'short.mp4', video: true, secs: 1 }] } } } } },
  ]));
  await ed(page, (e) => e.store.set({ selection: ['burnv'], focus: 'words' }));
  const props = page.getByTestId('props');
  await props.getByRole('button', { name: '调画面 1 的取景' }).click();
  const start = props.getByTestId('tpl-start-0').getByRole('textbox', { name: '从第几秒开始放数值', exact: true });
  const n0 = await batches(page);
  await start.fill('9'); await start.press('Enter');
  await expect.poll(async () => (await fill(page, 'burnv')).starts).toEqual({ 0: 7.5 });
  expect(await batches(page)).toBe(n0 + 1);
  await expect(props.locator('[data-slot="0"]')).toContainText('从第 7.5 秒');
  await start.fill('3.2'); await start.press('Enter');
  await expect.poll(async () => (await fill(page, 'burnv')).starts).toEqual({ 0: 3.2 });
  await ed(page, (e) => e.store.undo());
  await expect.poll(async () => (await fill(page, 'burnv')).starts).toEqual({ 0: 7.5 });
  await props.getByRole('button', { name: '调画面 2 的取景' }).click();
  await expect(props.getByTestId('tpl-start-1')).toHaveCount(0);
  await expect(props.locator('[data-start-none]')).toHaveCount(0);
  await props.getByRole('button', { name: '调画面 3 的取景' }).click();
  await expect(props.locator('[data-start-none="2"]')).toBeVisible();
  await expect(props.getByTestId('tpl-start-2')).toHaveCount(0);
});

test('选了几段字：试看发的就是点选后几段一起改的那一批（几段一起预览），点选写进去的跟试看的一样', async ({ page }) => {
  const list = Array.from({ length: 12 }, (_, i) => ({ family: `Face ${i}`, name: `Face ${i}`, pack: false, cjk: true }));
  await page.addInitScript((fonts) => { Object.assign(window, {
    __TAURI_INTERNALS__: { invoke: async (cmd: string) => {
      if (cmd.startsWith('plugin:event|')) return 1;
      if (cmd === 'fonts_list') return fonts;
      throw new Error(`样机没有 ${cmd}`);
    }, transformCallback: () => 0, unregisterCallback() {} },
    __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
  }); }, list);
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.goto('/?native=1');
  await page.locator('[data-clip-id="v1"]').waitFor();
  await page.evaluate(() => { const w = window as unknown as { __trials: unknown[]; __ed: { backend: { preview: Record<string, unknown> } } };
    w.__trials = [];
    w.__ed.backend.preview.trial = async (ops: unknown) => { w.__trials.push(ops); }; });
  const [a, b] = await ed(page, async (e) => {
    const tr = e.store.state.project.tracks.find((t) => t.clips.some((c) => c.source.type === 'text'))!;
    const c = tr.clips.find((x) => x.source.type === 'text')! as unknown as { id: string; source: unknown; start: number; src_in: number; src_out: number };
    const end = Math.max(...tr.clips.map((x) => (x as unknown as { start: number; src_out: number; src_in: number }).start + (x as unknown as { src_out: number }).src_out - (x as unknown as { src_in: number }).src_in));
    await e.store.apply([{ op: 'add_clip', track: tr.id, clip: { id: 'g2two', start: end + 1_000_000, src_in: 0, src_out: 2_000_000, source: c.source } }]);
    return [c.id, 'g2two'];
  });
  await ed(page, (e) => e.store.set({ selection: [e.store.state.project.tracks.flatMap((t) => t.clips).find((c) => c.source.type === 'text')!.id, 'g2two'] }));
  const props = page.getByTestId('props');
  await props.getByRole('tab', { name: '文本', exact: true }).click();
  await props.getByRole('combobox', { name: '字体', exact: true }).click();
  const row = page.locator('.ed-font-pop [data-family="Face 5"]');
  await row.hover();
  const trial = async () => page.evaluate(() => (window as unknown as { __trials: unknown[] }).__trials.at(-1)) as Promise<{ clip: string; value: string }[] | null>;
  await expect.poll(async () => (await trial())?.length).toBe(2);
  const tried = (await trial())!;
  expect(tried.map((o) => [o.clip, o.value]).sort()).toEqual([[a, 'Face 5'], [b, 'Face 5']].sort());
  const n0 = await batches(page);
  await row.click();
  await expect.poll(() => batches(page)).toBe(n0 + 1);
  expect(await ed(page, (e) => e.backend.log.at(-1))).toEqual(tried);
});
