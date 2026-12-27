import { expect, test, type Locator, type Page } from '@playwright/test';
import type { Op, Project, ProjectChanged } from '../../types';

type HarnessWindow = Window & {
  __ed: {
    backend: { ai(ops: Op[]): ProjectChanged; log: Op[][]; steps: Op[][] };
    store: {
      state: { project: Project; live: ProjectChanged | null; zoom: number };
      changed(e: ProjectChanged): void;
      set(change: { zoom: number }): void;
      undo(): Promise<void>;
    };
  };
  __flightFrames: FlightFrame[];
  __sawLive: boolean;
};

type CursorSample = {
  track: string;
  label: string;
  color: string;
  x: number;
  y: number;
  opacity: number;
  hitBlocked: boolean;
};

type FlightFrame = { portaled: boolean; visibleTrails: number; cursors: CursorSample[]; height: number; zoom: number };

test.use({ reducedMotion: 'no-preference' });

const existingEdits: Op[] = [
  { op: 'split', clip: 'v2', at: 4_700_000 },
  { op: 'move', clip: 'x2', start: 7_000_000 },
  { op: 'set', clip: 'a1', path: '/audio/volume', value: 0.42 },
];

const newClips: Op[] = [
  { op: 'add_cue', track: 'tC', id: 'flight-cue', cue: { start: 25_150_000, end: 26_300_000, text: '新增字幕' } },
  { op: 'add_track', kind: 'audio', id: 'flight-audio-track', name: '新增音轨', at: 0 },
  { op: 'add_clip', track: 'flight-audio-track', clip: {
    id: 'flight-audio', name: '新增音频', start: 18_500_000, src_in: 0, src_out: 2_000_000,
    source: { type: 'audio', path: 'media/flight-audio.m4a', duration: 2_000_000 },
  } },
];

const clip = (page: Page, id: string) => page.locator(`.ed-row [data-clip-id="${id}"]`);
const row = (page: Page, id: string) => page.locator(`.ed-row[data-track="${id}"]`);

async function open(page: Page, { width = 1440, height = 900, query = '' } = {}) {
  await page.setViewportSize({ width, height });
  await page.goto(`/${query}`);
  await clip(page, 'v1').waitFor();
}

async function sendAI(page: Page, ops: Op[], { capture = false, queued = [] }: { capture?: boolean; queued?: Op[] } = {}) {
  return page.evaluate(({ ops, capture, queued }) => {
    const w = window as unknown as HarnessWindow;
    const { backend, store } = w.__ed;
    const first = backend.ai(ops);
    const last = queued.length ? backend.ai(queued) : first;
    if (capture) {
      const frames: FlightFrame[] = [];
      w.__flightFrames = frames;
      const sample = () => {
        const overlay = document.querySelector('[data-testid=live-flights]');
        if (overlay) {
          const cursors = Array.from(overlay.querySelectorAll<HTMLElement>('[data-testid=live-cursor]'), (cursor) => {
            const { x, y } = cursor.getBoundingClientRect();
            const pointer = (cursor.querySelector('svg') ?? cursor).getBoundingClientRect();
            const hit = document.elementFromPoint(pointer.x + pointer.width / 2, pointer.y + pointer.height / 2);
            const style = getComputedStyle(cursor);
            return {
              track: cursor.dataset.track ?? '', label: cursor.textContent?.trim() ?? '',
              color: style.color, x, y, opacity: Number(style.opacity), hitBlocked: overlay.contains(hit),
            };
          });
          const visibleTrails = Array.from(overlay.querySelectorAll('path.ed-live-trail')).filter((path) => {
            const style = getComputedStyle(path);
            return path instanceof SVGPathElement && path.hasAttribute('d') && path.getTotalLength() > 1 &&
              style.stroke !== 'none' && Number(style.opacity) * Number(style.strokeOpacity) > 0;
          }).length;
          frames.push({ portaled: overlay.parentElement === document.body, visibleTrails, cursors, height: innerHeight, zoom: store.state.zoom });
        }
        if (store.state.project !== last.project || store.state.live || overlay) requestAnimationFrame(sample);
      };
      requestAnimationFrame(sample);
    }
    return first.created;
  }, { ops, capture, queued });
}

async function finished(page: Page) {
  await expect(page.getByTestId('live-skip')).toHaveCount(0, { timeout: 12_000 });
  await expect(page.getByTestId('live-flights')).toHaveCount(0);
  expect(await page.evaluate(() => (window as unknown as HarnessWindow).__ed.store.state.live)).toBeNull();
}

async function expectExistingEdits(page: Page, splitId: string) {
  await expect(clip(page, splitId)).toBeVisible();
  const actual = await page.evaluate((id) => {
    const tracks = (window as unknown as HarnessWindow).__ed.store.state.project.tracks;
    const find = (track: string, clip: string) => tracks.find((t) => t.id === track)?.clips.find((c) => c.id === clip);
    return {
      split: find('tM', id)?.start,
      leftLength: (find('tM', 'v2')?.src_out ?? 0) - (find('tM', 'v2')?.src_in ?? 0),
      moved: find('tT', 'x2')?.start,
      volume: find('tA', 'a1')?.audio?.volume,
    };
  }, splitId);
  expect(actual).toEqual({ split: 4_700_000, leftLength: 1_300_000, moved: 7_000_000, volume: 0.42 });
}

async function box(locator: Locator) {
  const bounds = await locator.boundingBox();
  expect(bounds, `Bounds for ${locator}`).not.toBeNull();
  return bounds!;
}

function flightFor(frames: FlightFrame[], track: string) {
  const samples = frames.flatMap(({ cursors }) => cursors.filter((cursor) => cursor.track === track));
  expect(samples.length, `Samples for ${track}`).toBeGreaterThan(1);
  const visible = samples.filter(({ opacity }) => opacity > 0.1);
  expect(visible.length, `Visible cursor for ${track}`).toBeGreaterThan(0);
  const start = samples[0]!;
  const end = visible.at(-1)!;
  expect(start.x - end.x, `Travel to the left for ${track}`).toBeGreaterThan(30);
  expect(end.y - start.y, `Travel down to the timeline for ${track}`).toBeGreaterThan(30);
  return { start, end };
}

async function observeLiveMounts(page: Page) {
  await page.evaluate(() => {
    const w = window as unknown as HarnessWindow;
    w.__sawLive = false;
    const selector = '[data-testid=live-flights], [data-testid=live-skip]';
    new MutationObserver((records) => {
      for (const record of records) for (const node of record.addedNodes) {
        if (node instanceof Element && (node.matches(selector) || node.querySelector(selector))) w.__sawLive = true;
      }
    }).observe(document.body, { childList: true, subtree: true });
  });
}

async function expectNoLiveMounts(page: Page) {
  await finished(page);
  expect(await page.evaluate(() => (window as unknown as HarnessWindow).__sawLive)).toBe(false);
}

test('同批视频、文字、音频编辑从右侧对话飞入各轨，显示彩色光标和轨迹', async ({ page }) => {
  await open(page, { query: '?chat=open' });
  const panel = page.locator('.hx-chat[data-open]');
  await panel.evaluate((el) => el.setAttribute('data-live-source', 'panel'));
  const source = await box(panel);
  const [splitId] = await sendAI(page, existingEdits, { capture: true });
  await expectExistingEdits(page, splitId!);
  await finished(page);

  const tracks = ['tM', 'tT', 'tA'];
  const frames = await page.evaluate(() => (window as unknown as HarnessWindow).__flightFrames);
  const parallel = frames.find(({ cursors, visibleTrails }) => visibleTrails >= 2 &&
    tracks.every((track) => cursors.some((cursor) => cursor.track === track && cursor.opacity > 0.1)));
  expect(parallel, 'Simultaneous cursors and multiple visible trails').toBeDefined();
  expect(parallel!.portaled).toBe(true);
  const active = parallel!.cursors.filter(({ track, opacity }) => tracks.includes(track) && opacity > 0.1);
  expect(new Set(active.map(({ color }) => color)).size).toBeGreaterThan(1);
  expect(active.every(({ label }) => label.length > 0)).toBe(true);
  expect(frames.some(({ cursors }) => cursors.some(({ hitBlocked }) => hitBlocked))).toBe(false);

  for (const track of tracks) {
    const { start, end } = flightFor(frames, track);
    const target = await box(row(page, track));
    expect(start.x).toBeGreaterThanOrEqual(source.x - 12);
    expect(start.x).toBeLessThanOrEqual(source.x + source.width + 12);
    expect(start.y).toBeGreaterThanOrEqual(source.y - 12);
    expect(start.y).toBeLessThanOrEqual(source.y + source.height + 12);
    expect(end.y).toBeGreaterThanOrEqual(target.y - 12);
    expect(end.y).toBeLessThanOrEqual(target.y + target.height + 12);
  }
});

test('窄窗口横向滚动后，新增字幕和音频飞到各自片段的可见位置', async ({ page }) => {
  await open(page, { width: 860, height: 1040 });
  const lanes = page.getByTestId('lanes');
  const offset = await lanes.evaluate((el) => {
    el.scrollLeft = Math.round(el.clientWidth / 3);
    return el.scrollLeft;
  });
  expect(offset).toBeGreaterThan(0);
  await sendAI(page, newClips, { capture: true });

  const cue = row(page, 'tC').locator('[data-clip-id="flight-cue"]');
  const audio = row(page, 'flight-audio-track').locator('[data-clip-id="flight-audio"]');
  await expect(cue).toContainText('新增字幕', { timeout: 12_000 });
  await expect(audio).toContainText('新增音频');
  await finished(page);
  const ranges = await page.evaluate(() => (window as unknown as HarnessWindow).__ed.store.state.project.tracks
    .flatMap(({ clips }) => clips.filter(({ id }) => id === 'flight-cue' || id === 'flight-audio'))
    .map(({ id, start, src_in, src_out }) => ({ id, start, end: start + src_out - src_in })));
  expect(ranges).toEqual(expect.arrayContaining([
    { id: 'flight-cue', start: 25_150_000, end: 26_300_000 },
    { id: 'flight-audio', start: 18_500_000, end: 20_500_000 },
  ]));

  const frames = await page.evaluate(() => (window as unknown as HarnessWindow).__flightFrames);
  const viewport = await box(lanes);
  for (const [track, finalClip] of [['tC', cue], ['flight-audio-track', audio]] as const) {
    const { end } = flightFor(frames, track);
    const target = await box(finalClip);
    expect(end.x).toBeGreaterThanOrEqual(Math.max(viewport.x, target.x) - 12);
    expect(end.x).toBeLessThanOrEqual(Math.min(viewport.x + viewport.width, target.x + target.width) + 12);
    expect(end.y).toBeGreaterThanOrEqual(target.y - 12);
    expect(end.y).toBeLessThanOrEqual(target.y + target.height + 12);
  }
  expect(await lanes.evaluate((el) => el.scrollLeft)).toBeGreaterThan(0);
});

test('跳过正在飞行的光标后立即显示已排队的编辑并移除全部动画', async ({ page }) => {
  await open(page);
  const [splitId] = await sendAI(page, existingEdits, { queued: [{ op: 'trim', clip: 'v4', edge: 'end', to: 14_200_000 }] });
  await expect(page.getByTestId('live-cursor').first()).toBeAttached();
  await page.getByTestId('live-skip').click();

  const result = await page.evaluate(() => {
    const { project, live } = (window as unknown as HarnessWindow).__ed.store.state;
    const v4 = project.tracks.find((t) => t.main)!.clips.find((c) => c.id === 'v4')!;
    return { live, end: v4.start + v4.src_out - v4.src_in };
  });
  expect(result).toEqual({ live: null, end: 14_200_000 });
  await expectExistingEdits(page, splitId!);
  await finished(page);
  await expect(page.locator('.ed-live, .ed-live-trail')).toHaveCount(0);
});

for (const [how, act] of [
  ['按 ⌘B', (page: Page) => page.keyboard.press('Meta+b')],
  ['用鼠标点工具条「分割」', (page: Page) => page.locator('[data-testid=split]').click()],
] as const) {
  test(`AI 剪辑动画放着时${how}：先换成最新的草稿再动手，不按还在演的旧版本算（#32）`, async ({ page }) => {
    await open(page);
    await page.evaluate(() => {
      const { store } = (window as unknown as { __ed: { store: { seek(t: number): void; set(p: { selection: string[] }): void } } }).__ed;
      store.seek(1_000_000);
      store.set({ selection: [] });
    });
    await sendAI(page, [{ op: 'delete', clips: ['v1'], ripple: true }]);
    await page.getByTestId('live-flights').waitFor();
    expect(await page.evaluate(() => !!(window as unknown as HarnessWindow).__ed.store.state.live), '动画应还在放').toBe(true);
    await act(page);
    await expect.poll(() => page.evaluate(() => (window as unknown as HarnessWindow).__ed.backend.log.at(-1))).toEqual([{ op: 'split', clip: 'v2', at: 1_000_000 }]);
    const after = await page.evaluate(() => {
      const { project, live } = (window as unknown as HarnessWindow).__ed.store.state;
      return { live, main: project.tracks.find((t) => t.main)!.clips.slice(0, 3).map((c) => [c.id, c.start]) };
    });
    expect(after.live).toBeNull();
    expect(after.main[0]).toEqual(['v2', 0]);
    expect(after.main[1]![1]).toBe(1_000_000);
    await finished(page);
  });
}

test('AI 剪辑动画放着时在属性面板改字、拖滑块：一按就落到最新再改，AI 改的、用户改的都在；撤销先撤用户的（#32 属性面板）', async ({ page }) => {
  type Ed = { store: { set(p: { selection: string[] }): void; undo(): Promise<void>; state: { project: Project; live: ProjectChanged | null } }; backend: { log: Op[][] } };
  const ed = <T,>(f: (e: Ed) => T) => page.evaluate(`(${f.toString()})(window.__ed)`) as Promise<Awaited<T>>;
  const x1 = (key: 'text' | 'all') => page.evaluate((k) => {
    const { project } = (window as unknown as { __ed: Ed }).__ed.store.state;
    const c = project.tracks.flatMap((t) => t.clips).find((x) => x.id === 'x1')!;
    const x2 = project.tracks.flatMap((t) => t.clips).find((x) => x.id === 'x2')!;
    return k === 'text' ? (c.source as { text: string }).text : JSON.stringify({ c, x2: x2.start });
  }, key);
  await open(page);
  await page.evaluate(() => (window as unknown as { __ed: Ed }).__ed.store.set({ selection: ['x1'] }));
  const box = page.locator('[data-testid=props] [data-section="text"] textarea');
  const before = await x1('text');
  await expect(box).toHaveValue(before);
  await sendAI(page, [{ op: 'set', clip: 'x1', path: '/source/text', value: 'AI 改过的标题' }, { op: 'move', clip: 'x2', start: 7_000_000 }]);
  await page.getByTestId('live-flights').waitFor();
  expect(await page.evaluate(() => !!(window as unknown as HarnessWindow).__ed.store.state.live), '动画应还在放').toBe(true);
  await box.click();
  expect(await box.inputValue(), '一按面板还是旧字').toBe('AI 改过的标题');
  await box.press('End');
  await box.pressSequentially('！');
  await box.blur();
  await expect.poll(() => x1('text'), { message: '用户改的字把 AI 改的冲掉了' }).toBe('AI 改过的标题！');
  const afterText = await x1('all');
  expect(JSON.parse(afterText).x2).toBe(7_000_000);

  await page.waitForTimeout(3100);
  await sendAI(page, [{ op: 'move', clip: 'x2', start: 6_000_000 }]);
  await page.getByTestId('live-flights').waitFor();
  const slider = page.locator('[data-testid=props] input[type=range]').first();
  const mid = await slider.evaluate((el: HTMLInputElement) => String((Number(el.min) + Number(el.max)) / 2 === Number(el.value) ? Number(el.max) : (Number(el.min) + Number(el.max)) / 2));
  await slider.fill(mid);
  await slider.blur();
  await expect.poll(() => ed((e) => e.store.state.live)).toBeNull();
  await expect.poll(async () => JSON.parse(await x1('all')).x2, { message: 'AI 第二批没进去' }).toBe(6_000_000);
  const size = async () => (JSON.parse(await x1('all')).c.source.style?.size ?? null) as number | null;
  await expect.poll(size, { message: '拉的滑块没写进去' }).toBe(Number(mid));
  expect(await x1('text')).toBe('AI 改过的标题！');

  const seen: string[] = [];
  const now = async () => { const a = JSON.parse(await x1('all')); return [a.c.source.style?.size === Number(mid) ? '滑块' : '-', a.x2, a.c.source.text].join(' '); };
  seen.push(await now());
  for (let i = 0; i < 8 && !seen.at(-1)!.endsWith(before); i++) {
    await ed((e) => e.store.undo());
    const s = await now();
    if (s !== seen.at(-1)) seen.push(s);
  }
  const x2was = JSON.parse(await x1('all')).x2;
  expect(seen).toEqual([`滑块 6000000 AI 改过的标题！`, `- 6000000 AI 改过的标题！`, `- 7000000 AI 改过的标题！`, `- 7000000 AI 改过的标题`, `- ${x2was} ${before}`]);
});

test('手动选中并删除片段时不显示飞行动画', async ({ page }) => {
  await open(page);
  await observeLiveMounts(page);
  await clip(page, 'x2').click();
  await page.keyboard.press('Delete');
  await expect(clip(page, 'x2')).toHaveCount(0);
  const last = await page.evaluate(() => (window as unknown as HarnessWindow).__ed.backend.log.at(-1));
  expect(last).toEqual([{ op: 'delete', clips: ['x2'], ripple: false }]);
  await expectNoLiveMounts(page);
});

test('系统启用减少动态效果后，同批编辑照常生效且不挂载飞行动画', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await open(page);
  await observeLiveMounts(page);
  const [splitId] = await sendAI(page, existingEdits);
  await expectExistingEdits(page, splitId!);
  await expectNoLiveMounts(page);
});

test('飞行期间开启减少动态效果，立即显示最新草稿，不重复执行操作', async ({ page }) => {
  await open(page);
  const [id] = await sendAI(page, existingEdits);
  await page.getByTestId('live-flights').waitFor();
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await finished(page);
  await expectExistingEdits(page, id!);
  expect(await page.evaluate(() => (window as unknown as HarnessWindow).__ed.backend.steps)).toEqual([existingEdits]);
});

test('撤销到达时清掉旧演示，晚到的落位不会覆盖撤销结果', async ({ page }) => {
  await open(page);
  const [id] = await sendAI(page, existingEdits);
  await page.getByTestId('live-flights').waitFor();
  await page.evaluate(() => (window as unknown as HarnessWindow).__ed.store.undo());
  await finished(page);
  await expect(clip(page, id!)).toHaveCount(0);
  await expect(clip(page, 'v2')).toBeVisible();
  expect(await page.evaluate(() => (window as unknown as HarnessWindow).__ed.store.state.project.tracks
    .find(t => t.id === 'tT')?.clips.find(c => c.id === 'x2')?.start)).toBe(9_000_000);
});

test('本机自动任务立即显示结果，不占用手动编辑，关闭侧栏也能看到落位', async ({ page }) => {
  await open(page);
  await page.locator('.hx-chat').evaluate(el => el.setAttribute('data-live-source', 'rail'));
  const placed = await page.evaluate(ops => {
    const { store, backend } = (window as unknown as HarnessWindow).__ed;
    const update = backend.ai(ops);
    store.changed({ ...update, by: 'ui', undoLabel: '生成字幕' });
    return store.state.live === null && store.state.project === update.project;
  }, newClips);
  expect(placed).toBe(true);
  await page.getByTestId('live-flights').waitFor();
  await clip(page, 'v1').click();
  await expect(clip(page, 'v1')).toHaveAttribute('aria-pressed', 'true');
  await page.getByTestId('live-skip').click();
  await finished(page);
  await expect(clip(page, 'flight-cue')).toBeVisible();
});

test('同批编辑有横向和纵向离屏目标时，只演可见的分割', async ({ page }) => {
  await open(page, { width: 960, height: 715 });
  const zoomIn = page.getByRole('button', { name: '放大', exact: true });
  await zoomIn.click();
  await zoomIn.click();

  const lanes = page.getByTestId('lanes');
  const view = await lanes.evaluate((el) => ({
    x: el.getBoundingClientRect().left,
    y: el.getBoundingClientRect().top,
    width: el.clientWidth,
    height: el.clientHeight,
    left: el.scrollLeft,
    top: el.scrollTop,
    zoom: (window as unknown as HarnessWindow).__ed.store.state.zoom,
  }));
  const toX = (seconds: number) => view.x + seconds * view.zoom - view.left;
  const main = await box(row(page, 'tM'));
  expect(toX(4.7)).toBeLessThan(view.x + view.width - 20);
  expect(main.y + main.height / 2).toBeLessThan(view.y + view.height - 8);
  expect(toX(25.15)).toBeGreaterThan(view.x + view.width + 20);
  expect(toX(7.8)).toBeLessThan(view.x + view.width - 20);

  const [splitId] = await sendAI(page, [
    { op: 'split', clip: 'v2', at: 4_700_000 },
    { op: 'add_cue', track: 'tC', id: 'offscreen-cue', cue: { start: 25_150_000, end: 26_300_000, text: '远处字幕' } },
    { op: 'add_track', kind: 'audio', id: 'spacer-audio-track', name: '第二音轨' },
    { op: 'add_track', kind: 'audio', id: 'offscreen-audio-track', name: '底部音轨' },
    { op: 'add_clip', track: 'offscreen-audio-track', clip: {
      id: 'offscreen-audio', start: 5_800_000, src_in: 0, src_out: 2_000_000,
      source: { type: 'audio', path: 'media/offscreen-audio.m4a', duration: 2_000_000 },
    } },
  ], { capture: true });
  await expect(clip(page, splitId!)).toBeVisible();
  await finished(page);

  const offscreenAudio = await box(row(page, 'offscreen-audio-track'));
  expect(offscreenAudio.y).toBeGreaterThan(view.y + view.height);
  expect(await lanes.evaluate(el => [el.scrollLeft, el.scrollTop])).toEqual([view.left, view.top]);
  const { ids, frames } = await page.evaluate(() => {
    const w = window as unknown as HarnessWindow;
    return { ids: w.__ed.store.state.project.tracks.flatMap(track => track.clips.map(c => c.id)), frames: w.__flightFrames };
  });
  expect(ids).toEqual(expect.arrayContaining([splitId, 'offscreen-cue', 'offscreen-audio']));
  const { end } = flightFor(frames, 'tM');
  expect(Math.abs(end.x - toX(4.7))).toBeLessThan(8);
  expect(Math.abs(end.y - (main.y + main.height / 2))).toBeLessThan(8);
  expect(frames.flatMap(({ cursors }) => cursors.filter(({ opacity }) => opacity > 0.01).map(({ track }) => track))
    .every(track => track === 'tM')).toBe(true);
  expect(Math.max(...frames.map(({ visibleTrails }) => visibleTrails))).toBe(1);
});

test('飞行中增高窗口后在新轨道位置分割，落位后缩放不会从旧位置重播', async ({ page }) => {
  await open(page);
  const mainRow = row(page, 'tM');
  const originalTop = await mainRow.evaluate((el: HTMLElement) => el.offsetTop);
  const originalRow = await box(mainRow);
  const { x: splitX, zoom } = await page.getByTestId('lanes').evaluate(el => {
    const zoom = (window as unknown as HarnessWindow).__ed.store.state.zoom;
    return { x: el.getBoundingClientRect().left - el.scrollLeft + 4.7 * zoom, zoom };
  });

  const [splitId] = await sendAI(page, [
    { op: 'split', clip: 'v2', at: 4_700_000 },
    { op: 'move', clip: 'x2', start: 7_000_000 },
  ], { capture: true });
  await page.waitForFunction((rowTop) => (window as unknown as HarnessWindow).__flightFrames.at(-1)?.cursors
    .some(({ track, opacity, y }) => track === 'tM' && opacity > 0.25 && y < rowTop - 30), originalRow.y);
  const height = 1160;
  await page.setViewportSize({ width: 1440, height });

  const flip = await page.waitForFunction(() => {
    const el = document.querySelector<HTMLElement>('.ed-row [data-clip-id="x2"]');
    if (!el) return false;
    const animatesTransform = (animation: Animation) => animation.effect instanceof KeyframeEffect &&
      animation.effect.getKeyframes().some(frame => 'transform' in frame);
    const initial = el.getAnimations().find(a => a.playState === 'running' && animatesTransform(a));
    if (!initial) return false;
    const original = el.style.transform;
    const { store } = (window as unknown as HarnessWindow).__ed;
    store.set({ zoom: store.state.zoom * 1.15 });
    return new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve({
      zoomApplied: el.style.transform !== original,
      previousState: initial.playState,
      restarted: el.getAnimations().some(a => a !== initial && animatesTransform(a)),
    }))));
  });
  expect(await flip.jsonValue()).toEqual({ zoomApplied: true, previousState: 'idle', restarted: false });
  await expect(clip(page, splitId!)).toBeVisible();
  await finished(page);

  const resizedRow = await box(mainRow);
  expect((await mainRow.evaluate((el: HTMLElement) => el.offsetTop)) - originalTop).toBeGreaterThan(16);
  const landed = await page.evaluate(({ height, zoom }) => (window as unknown as HarnessWindow).__flightFrames
    .filter(f => f.height === height && f.zoom === zoom)
    .flatMap(({ cursors }) => cursors.filter(c => c.track === 'tM' && c.opacity > 0.1)).at(-1), { height, zoom });
  expect(landed, 'A visible split cursor after resize and before zoom').toBeDefined();
  expect(Math.abs(landed!.x - splitX)).toBeLessThan(8);
  expect(Math.abs(landed!.y - (resizedRow.y + resizedRow.height / 2))).toBeLessThan(8);
});
