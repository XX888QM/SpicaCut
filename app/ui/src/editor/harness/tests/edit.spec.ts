import { expect, test, type Page } from '@playwright/test';

type Ed = { store: { state: { project: { tracks: { id: string; main?: boolean; kind: string; clips: { id: string; start: number; src_in: number; src_out: number }[] }[] } }; set: (s: unknown) => void }; backend: { log: unknown[][] } };
const ed = <T,>(page: Page, f: (e: Ed) => T) => page.evaluate(`(${f.toString()})(window.__ed)`) as Promise<T>;
let seen = 0;
async function lastOps(page: Page) {
  await expect.poll(() => ed(page, (e) => e.backend.log.length)).toBeGreaterThan(seen);
  seen = await ed(page, (e) => e.backend.log.length);
  return ed(page, (e) => e.backend.log.at(-1));
}
const mainClips = (page: Page) => ed(page, (e) => e.store.state.project.tracks.find((t) => t.main)!.clips.map((c) => ({ id: c.id, start: c.start, len: c.src_out - c.src_in })));
const box = async (page: Page, id: string) => (await page.locator(`.ed-row [data-clip-id="${id}"]`).first().boundingBox())!;

test.beforeEach(async ({ page }) => {
  seen = 0;
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/');
  await page.locator('[data-clip-id="v1"]').waitFor();
});

test('分割、裁边、波纹删除、拖到新轨道、撤销', async ({ page }) => {
  const before = await ed(page, (e) => JSON.stringify(e.store.state.project.tracks));

  await page.locator('[data-clip-id="v2"]').click();
  const b2 = await box(page, 'v2');
  await page.getByTestId('ruler').click({ position: { x: b2.x + b2.width / 2 - (await page.getByTestId('ruler').boundingBox())!.x, y: 10 } });
  await page.getByTestId('split').click();
  const split = (await lastOps(page)) as { op: string; clip: string; at: number }[];
  expect(split).toHaveLength(1);
  expect(split[0]).toMatchObject({ op: 'split', clip: 'v2' });
  await expect.poll(async () => (await mainClips(page)).length).toBe(8);

  await page.locator('[data-clip-id="v3"]').click();
  const b3 = await box(page, 'v3');
  const old = await mainClips(page);
  await page.mouse.move(b3.x + b3.width - 3, b3.y + b3.height / 2);
  await page.mouse.down();
  await page.mouse.move(b3.x + b3.width - 23, b3.y + b3.height / 2, { steps: 4 });
  await page.mouse.move(b3.x + b3.width - 43, b3.y + b3.height / 2, { steps: 4 });
  await page.mouse.up();
  const trim = (await lastOps(page)) as { op: string; clip: string; edge: string; to: number }[];
  expect(trim[0]).toMatchObject({ op: 'trim', clip: 'v3', edge: 'end' });
  await expect.poll(async () => (await mainClips(page)).find((c) => c.id === 'v3')!.len).toBeLessThan(old.find((c) => c.id === 'v3')!.len);
  const after = await mainClips(page);
  for (let i = 1; i < after.length; i++) expect(Math.abs(after[i]!.start - (after[i - 1]!.start + after[i - 1]!.len))).toBeLessThan(2);

  await page.locator('[data-clip-id="v5"]').click();
  const endBefore = after.at(-1)!.start + after.at(-1)!.len, lenV5 = after.find((c) => c.id === 'v5')!.len;
  await page.keyboard.press('Delete');
  expect(await lastOps(page)).toEqual([{ op: 'delete', clips: ['v5'], ripple: false }]);
  await expect.poll(async () => { const m = await mainClips(page); return m.at(-1)!.start + m.at(-1)!.len; }).toBe(endBefore - lenV5);

  const b6 = await box(page, 'v6');
  const top = (await page.locator('.ed-row').first().boundingBox())!;
  await page.mouse.move(b6.x + b6.width / 2, b6.y + b6.height / 2);
  await page.mouse.down();
  await page.mouse.move(b6.x + b6.width / 2 + 10, b6.y - 30, { steps: 5 });
  await page.mouse.move(b6.x + b6.width / 2 + 20, top.y - 16, { steps: 8 });
  await expect(page.locator('.ed-newlane')).toBeVisible();
  await page.mouse.up();
  const drag = (await lastOps(page)) as { op: string; kind?: string; id?: string; clip?: string; track?: string }[];
  expect(drag[0]).toMatchObject({ op: 'add_track', kind: 'video' });
  expect(drag[1]).toMatchObject({ op: 'move', clip: 'v6', track: drag[0]!.id });
  await expect.poll(() => ed(page, (e) => e.store.state.project.tracks.find((t) => t.clips.some((c) => c.id === 'v6'))!.main ?? false)).toBe(false);
  await expect(page.locator('.ed-row').first().locator('[data-clip-id="v6"]')).toHaveCount(1);

  for (let i = 0; i < 4; i++) { await page.keyboard.press('Meta+z'); await page.waitForTimeout(60); }
  await expect.poll(() => ed(page, (e) => JSON.stringify(e.store.state.project.tracks))).toBe(before);
  await page.keyboard.press('Meta+Shift+z');
  await expect.poll(async () => (await mainClips(page)).length).toBe(8);
});

test('同轨拖动发 move，吸附到别的片段边上', async ({ page }) => {
  const x2 = await box(page, 'x2');
  const x3 = await box(page, 'x3');
  const target = x3.x - x2.width - 4 - x2.x;
  await page.mouse.move(x2.x + 10, x2.y + x2.height / 2);
  await page.mouse.down();
  await page.mouse.move(x2.x + 10 + target / 2, x2.y + x2.height / 2, { steps: 5 });
  await page.mouse.move(x2.x + 10 + target, x2.y + x2.height / 2, { steps: 5 });
  await page.mouse.up();
  const ops = (await lastOps(page)) as { op: string; clip: string; start: number }[];
  expect(ops).toHaveLength(1);
  expect(ops[0]).toMatchObject({ op: 'move', clip: 'x2' });
  const p = await ed(page, (e) => { const t = e.store.state.project.tracks.find((x) => x.id === 'tT')!; const a = t.clips.find((c) => c.id === 'x2')!, b = t.clips.find((c) => c.id === 'x3')!; return { end: a.start + a.src_out - a.src_in, next: b.start }; });
  expect(p.end).toBe(p.next);
});

test('快捷键：Q/W 裁到播放头，空格播放', async ({ page }) => {
  await page.locator('[data-clip-id="v1"]').click();
  await page.evaluate(() => (window as unknown as { __ed: { store: { seek: (t: number) => void } } }).__ed.store.seek(1_000_000));
  await page.keyboard.press('q');
  expect(await lastOps(page)).toEqual([{ op: 'trim', clip: 'v1', edge: 'start', to: 1_000_000, ripple: true }]);
  await page.locator('[data-clip-id="v2"]').click();
  await page.evaluate(() => (window as unknown as { __ed: { store: { seek: (t: number) => void } } }).__ed.store.seek(4_000_000));
  await page.keyboard.press('w');
  expect(await lastOps(page)).toEqual([{ op: 'trim', clip: 'v2', edge: 'end', to: 4_000_000, ripple: true }]);
  const t0 = Number(await page.getByTestId('playhead').getAttribute('data-t'));
  await page.keyboard.press('Space');
  await page.waitForTimeout(400);
  await page.keyboard.press('Space');
  expect(Number(await page.getByTestId('playhead').getAttribute('data-t'))).toBeGreaterThan(t0 + 200_000);
});

test('右键菜单、属性面板改值发 set', async ({ page }) => {
  await page.locator('[data-clip-id="v1"]').click({ button: 'right' });
  await expect(page.getByTestId('clip-menu')).toBeVisible();
  await page.getByRole('menuitem', { name: '镜像' }).click();
  expect(await lastOps(page)).toEqual([{ op: 'mirror', clip: 'v1' }]);
  await page.getByRole('textbox', { name: '缩放数值' }).fill('120');
  await page.getByRole('textbox', { name: '缩放数值' }).press('Enter');
  expect(await lastOps(page)).toEqual([{ op: 'set', clip: 'v1', path: '/visual/transform/scale_x', value: 1.2 }, { op: 'set', clip: 'v1', path: '/visual/transform/scale_y', value: 1.2 }]);
});

test('AI 改动会演一遍再换上', async ({ page }) => {
  const n = (await mainClips(page)).length;
  await page.evaluate(() => (window as unknown as { __aiDemo: () => void }).__aiDemo());
  await expect(page.getByTestId('live-skip')).toBeVisible();
  await expect(page.locator('.ed-live-strike')).toHaveCount(2);
  await expect(page.locator('.ed-live-strike').first()).toContainText('口误');
  await expect(page.getByTestId('live-skip')).toBeHidden({ timeout: 10_000 });
  expect((await mainClips(page)).length).toBe(n);
});

test('从素材面板拖到时间线：落边缘插入主轨，落片段中间弹换素材确认后替换', async ({ page }) => {
  const b3 = await box(page, 'v3');
  const n = (await mainClips(page)).length;
  const item = { from: 'media', item: { path: 'media/车辆介绍.mp4', name: '车辆介绍', kind: 'video', duration: 5_000_000, hasAudio: true, size: 1, addedAt: 0 } };
  const dropAt = async (at: { x: number; y: number }, it: object = item) => page.evaluate(({ at, item }) => {
    const el = document.querySelector('[data-testid=lanes]')!;
    const dt = new DataTransfer();
    dt.setData('application/x-yunxin-material', JSON.stringify(item));
    for (const type of ['dragenter', 'dragover', 'drop']) el.dispatchEvent(new DragEvent(type, { dataTransfer: dt, clientX: at.x, clientY: at.y, bubbles: true, cancelable: true }));
  }, { at, item: it });

  await dropAt({ x: b3.x + 4, y: b3.y + b3.height / 2 });
  const ops = (await lastOps(page)) as { op: string; track: string; at: number; clip: { name: string } }[];
  expect(ops).toHaveLength(1);
  expect(ops[0]).toMatchObject({ op: 'insert_clip', track: 'tM', clip: { name: '车辆介绍' } });
  await expect.poll(async () => (await mainClips(page)).length).toBe(n + 1);
  await expect(page.locator('.ed-row[data-main] .ed-clip-name', { hasText: '车辆介绍' })).toHaveCount(1);

  const b2 = await box(page, 'v2');
  await dropAt({ x: b2.x + b2.width / 2, y: b2.y + b2.height / 2 });
  await expect(page.getByTestId('replace-panel')).toBeVisible();
  await expect(page.getByTestId('replace-masked')).toHaveCount(0);
  await page.getByTestId('replace-go').click();
  const repOps = (await lastOps(page)) as { op: string; clip: string }[];
  expect(repOps).toEqual([{ op: 'replace_source', clip: 'v2', source: { type: 'video', path: 'media/车辆介绍.mp4', duration: 5_000_000 } }]);

  await expect.poll(() => ed(page, (e) => JSON.stringify(e.store.state.project.tracks.find((t) => t.main)!.clips.find((c) => c.id === 'v2')))).toContain('车辆介绍.mp4');
  await ed(page, (e) => {
    const p = structuredClone(e.store.state.project);
    Object.assign(p.tracks.find((t) => t.main)!.clips.find((c) => c.id === 'v4')!, { face_mask: { from: 0, fps: 30, cell: 0.05, frames: [], ok: false, faces: false, picks: [{ at: 0, x: 0.1, y: 0.1, w: 0.2, h: 0.2 }] } });
    e.store.set({ project: p });
  });
  const b4 = await box(page, 'v4'), mid4 = { x: b4.x + b4.width / 2, y: b4.y + b4.height / 2 };
  await dropAt(mid4);
  await expect(page.getByTestId('replace-masked')).toHaveAttribute('data-risk', 'manual');
  await page.getByTestId('replace-cancel').click();
  await expect(page.getByTestId('replace-panel')).toHaveCount(0);
  await dropAt(mid4, { from: 'media', item: { path: 'media/照片1.png', name: '照片1.png', kind: 'image', width: 1080, height: 1440, hasAudio: false, size: 1, addedAt: 1 } });
  await expect(page.getByTestId('replace-masked')).toHaveAttribute('data-risk', 'blocked');
  await expect(page.getByTestId('replace-go')).toHaveCount(0);
  await page.getByTestId('replace-cancel').click();
  await expect(page.getByTestId('replace-panel')).toHaveCount(0);
  expect(await ed(page, (e) => e.backend.log.length)).toBe(seen);
  await dropAt(mid4);
  await page.getByTestId('replace-go').click();
  expect(await lastOps(page)).toEqual([{ op: 'replace_source', clip: 'v4', source: { type: 'video', path: 'media/车辆介绍.mp4', duration: 5_000_000 } }]);
  await expect.poll(() => ed(page, (e) => JSON.stringify(e.store.state.project.tracks.find((t) => t.main)!.clips.find((c) => c.id === 'v4')))).toContain('车辆介绍.mp4');
});

test('打过码的片段右键「替换素材…」：选择框取消、选了照片、确认框取消都不导入；点「换」才导入并用导入后的路径', async ({ page }) => {
  await ed(page, (e) => {
    const w = window as unknown as { __picks: string[]; __imported: string[] };
    w.__picks = ['', 'photo', '/Users/x/Movies/新拍的.mp4', '/Users/x/Movies/新拍的.mp4'];
    w.__imported = [];
    Object.assign(e.backend, {
      pickVideo: async () => { const p = w.__picks.shift(); if (p === 'photo') throw { code: 'invalid', message: '这段打过码，只能换成一个视频文件' }; return p || null; },
      importMedia: async (path: string) => { w.__imported.push(path); return { path: 'assets/新拍的.mp4', kind: 'video', duration: 60_000_000 }; },
    });
    const p = structuredClone(e.store.state.project);
    Object.assign(p.tracks.find((t) => t.main)!.clips.find((c) => c.id === 'v4')!, { face_mask: { from: 0, fps: 30, cell: 0.05, frames: [], ok: false, faces: false, picks: [{ at: 0, x: 0.1, y: 0.1, w: 0.2, h: 0.2 }] } });
    e.store.set({ project: p });
  });
  const left = () => page.evaluate(() => (window as unknown as { __picks: string[] }).__picks.length);
  const imported = () => page.evaluate(() => (window as unknown as { __imported: string[] }).__imported);
  const replace = async () => {
    await page.locator('.ed-row [data-clip-id="v4"]').first().click({ button: 'right' });
    await page.getByTestId('clip-menu').getByRole('menuitem', { name: '替换素材…' }).click();
  };
  await replace();
  await expect.poll(left).toBe(3);
  await replace();
  await expect.poll(() => ed(page, (e) => (e.store.state as { toast?: string | null }).toast)).toBe('这段打过码，只能换成一个视频文件');
  await expect(page.getByTestId('replace-panel')).toHaveCount(0);
  await replace();
  await expect(page.getByTestId('replace-masked')).toHaveAttribute('data-risk', 'manual');
  await page.getByTestId('replace-cancel').click();
  await expect(page.getByTestId('replace-panel')).toHaveCount(0);
  expect(await imported()).toEqual([]);
  expect(await ed(page, (e) => e.backend.log.length)).toBe(0);
  await replace();
  await page.getByTestId('replace-go').click();
  expect(await lastOps(page)).toEqual([{ op: 'replace_source', clip: 'v4', source: { type: 'video', path: 'assets/新拍的.mp4', duration: 60_000_000 } }]);
  expect(await imported()).toEqual(['/Users/x/Movies/新拍的.mp4']);
});

test('工具条上没有撤销重做（在顶栏），⌘Z 照常', async ({ page }) => {
  await expect(page.getByRole('toolbar', { name: '时间线工具' }).getByRole('button', { name: /撤销|重做/ })).toHaveCount(0);
});
