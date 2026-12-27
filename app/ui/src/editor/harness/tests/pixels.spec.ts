import { expect, test, type Page } from '@playwright/test';
import { writeFileSync } from 'node:fs';
import { recording, sources } from '../sources';

const OUT = recording('pixels.json');
type W = { __step?: string; __rec: { name: string; before: unknown; ops: unknown[] }[]; __ed: { store: { set: (s: unknown) => void; state: { project: unknown } }; backend: { apply: (ops: unknown[]) => Promise<unknown> } } };

test('看画面：属性面板改的东西真画出来了（录给真 core + 画面引擎）', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1400 });
  await page.addInitScript(() => { Object.assign(window, {
    __TAURI_INTERNALS__: { invoke: async (cmd: string) => {
      if (cmd.startsWith('plugin:event|')) return 1;
      if (cmd === 'fonts_list') return [{ family: 'Songti SC', name: '宋体', pack: false, cjk: true }];
      throw new Error(`样机没有 ${cmd}`);
    }, transformCallback: () => 0, unregisterCallback() {} },
    __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
  }); });
  await page.goto('/?pixels=1');
  await page.locator('[data-clip-id="p1"]').waitFor();
  await page.evaluate(() => {
    const w = window as unknown as W, e = w.__ed, apply = e.backend.apply.bind(e.backend);
    w.__rec = [];
    e.backend.apply = (ops) => { w.__rec.push({ name: w.__step ?? '?', before: structuredClone(e.store.state.project), ops: structuredClone(ops) }); return apply(ops); };
  });
  const props = page.getByTestId('props');
  const tab = (name: string) => props.getByRole('tab', { name, exact: true }).click();
  const num = async (label: string, v: number) => { const i = props.getByRole('textbox', { name: `${label}数值`, exact: true }); await i.fill(String(v)); await i.press('Enter'); };
  const pair = async (name: string, v: number) => { const i = props.getByRole('textbox', { name: `位置 ${name}`, exact: true }); await i.fill(String(v)); await i.press('Enter'); };
  const chip = (name: string) => props.getByRole('button', { name, exact: true }).click();
  const tile = (name: string) => props.locator('.ed-tile', { hasText: name }).first().click();
  const check = (name: string) => props.getByRole('checkbox', { name: `${name}开关` }).click();
  const drag = async (l: ReturnType<typeof props.locator>, a: [number, number], b: [number, number]) => {
    await l.scrollIntoViewIfNeeded();
    const r = (await l.boundingBox())!;
    await page.mouse.move(r.x + a[0] * r.width, r.y + a[1] * r.height); await page.mouse.down();
    await page.mouse.move(r.x + b[0] * r.width, r.y + b[1] * r.height, { steps: 8 }); await page.mouse.up();
    await page.waitForTimeout(150);
  };
  const steps: [string, string, () => Promise<unknown>][] = [
    ['圆角', 'p1', async () => { await tab('画面'); await num('圆角', 20); }],
    ['入场动画', 'p1', async () => { await tab('动画'); await tile('渐显'); }],
    ['亮度', 'p1', async () => { await tab('调节'); await num('亮度', 50); }],
    ['饱和度', 'p1', () => num('饱和度', 100)],
    ['暗角', 'p1', () => num('暗角', 100)],
    ['滤镜', 'p1', () => props.getByRole('combobox', { name: '滤镜' }).selectOption('cream')],
    ['滤镜强度', 'p1', () => num('滤镜强度', 20)],
    ['LUT', 'p1', async () => { await props.locator('[data-section="lut"] .ed-sec-title').click(); await props.getByRole('button', { name: '导入 .cube' }).click(); }],
    ['智能抠像', 'pm', async () => { await tab('画面'); await tab('抠像'); await check('智能抠像'); }],
    ['色度抠图', 'pg', async () => { await tab('画面'); await tab('抠像'); await check('色度抠图（绿幕）'); }],
    ['美颜', 'ps', async () => { await tab('画面'); await tab('美颜'); await check('美颜'); }],
    ['HSL', 'ps', async () => { await tab('调节'); await tab('HSL'); await props.getByRole('radio', { name: '橙' }).click(); await num('饱和度', 100); }],
    ['曲线', 'ps', async () => { await tab('曲线'); await drag(props.getByTestId('tone-curve'), [0.5, 0.5], [0.5, 0.36]); }],
    ['色轮', 'ps', async () => { await tab('色轮'); const r = 0.4, a = (343 / 180) * Math.PI; await drag(props.getByTestId('wheel-midtones').locator('.ed-wheel-disc'), [0.5, 0.5], [0.5 + r * Math.cos(a), 0.5 - r * Math.sin(a)]); }],
    ['美型', 'pf', async () => { await tab('画面'); await tab('美颜'); await check('美型'); }],
    ['大眼', 'pf', () => num('大眼', 100)],
    ['字体', 'pt', async () => { await tab('文本'); await props.getByRole('combobox', { name: '字体', exact: true }).click(); await page.getByRole('option', { name: '宋体', exact: true }).click(); }],
    ['打字机', 'pt', async () => { await tab('动画'); await tab('入场'); await props.getByTestId('text-anims-in').locator('.ed-tile', { hasText: '打字机' }).click(); }],
    ['花字', 'pt', async () => { await tab('花字'); await tile('鎏金'); }],
    ['逐字高亮', 'pc', async () => { await tab('整体样式'); await tab('动画'); await check('逐字高亮'); }],
    ['字幕预设', 'pc', async () => { await tab('基础'); await tile('黄字'); }],
    ['镜像左右', 'pq', async () => { await tab('画面'); await tab('基础'); await chip('左右'); }],
    ['·镜像左右', 'pq', () => chip('左右')],
    ['镜像上下', 'pq', () => chip('上下')],
    ['·镜像上下', 'pq', () => chip('上下')],
    ...(['左', '上', '右', '下'] as const).flatMap((side): [string, string, () => Promise<unknown>][] => [[`裁剪${side}`, 'pq', () => num(side, 30)], [`·裁剪${side}`, 'pq', () => num(side, 0)]]),
    ['位置X', 'pq', () => pair('X', 60)],
    ['·位置X', 'pq', () => pair('X', 0)],
    ['位置Y', 'pq', () => pair('Y', 60)],
    ['·位置Y', 'pq', () => pair('Y', 0)],
    ['旋转', 'pq', () => num('旋转', 30)],
    ...['红', '橙', '黄', '绿', '青', '蓝', '紫', '品红'].map((c, i): [string, string, () => Promise<unknown>] => [`HSL${c}`, 'ph', async () => { if (i === 0) { await tab('调节'); await tab('HSL'); } await props.getByRole('radio', { name: c, exact: true }).click(); await num('饱和度', -100); }]),
    ...['红', '绿', '蓝'].map((c, i): [string, string, () => Promise<unknown>] => [`曲线${c}`, 'pw', async () => { if (i === 0) { await tab('调节'); await tab('曲线'); } await props.getByRole('tablist', { name: '曲线通道' }).getByRole('tab', { name: c }).click(); await drag(props.getByTestId('tone-curve'), [0.5, 0.5], [0.5, 0.3]); }]),
    ...['暗部', '中间调', '亮部'].map((z, i): [string, string, () => Promise<unknown>] => [`色轮${z}`, 'pw', async () => { if (i === 0) { await tab('调节'); await tab('色轮'); } await num(`${z}亮暗`, 100); }]),
    ['模糊铺底', '', () => props.locator('.ed-seg button', { hasText: '模糊铺底' }).click()],
  ];
  for (const [name, clip, act] of steps) {
    await page.evaluate(([n, c]) => { const w = window as unknown as W; w.__step = n; const at = (w.__ed.store.state.project as { tracks: { clips: { id: string; start: number }[] }[] }).tracks.flatMap((t) => t.clips).find((x) => x.id === c)?.start ?? 0; w.__ed.store.set({ selection: c ? [c] : [], playhead: at + 100000 }); }, [name, clip]);
    await page.waitForTimeout(150);
    await act();
    await expect.poll(() => page.evaluate((n) => (window as unknown as W).__rec.filter((r) => r.name === n).length, name), { message: `「${name}」没发出改动` }).toBeGreaterThan(0);
  }
  const dragged = (n: string) => n === '色轮' || n.startsWith('曲线');
  const all = (await page.evaluate(() => (window as unknown as W).__rec)).filter((r) => !r.name.startsWith('·'));
  const recs = all.filter((r, i) => !dragged(r.name) || all.findIndex((x) => x.name === r.name) === i)
    .map((r) => (dragged(r.name) ? { ...r, ops: all.filter((x) => x.name === r.name).at(-1)!.ops } : r));
  writeFileSync(OUT, JSON.stringify({ note: 'tests/pixels.spec.ts 录的：属性面板发的改动和发之前的草稿；contract 测试拿去真 core 改、画前后两帧比', sources: sources(), records: recs }, null, 1));
});
