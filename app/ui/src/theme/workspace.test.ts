import { test } from 'node:test';
import assert from 'node:assert/strict';
import { fitWorkspace, readWorkspace, saveWorkspace } from './workspace.ts';
import { menuPosition } from './placement.ts';

const defaults = readWorkspace(null, 1440);

test('三种布局在最小窗口、正常窗口及各档缩放下保留播放器和时间线', () => {
  for (const [width, height] of [[1100, 700], [1440, 900], [2200, 1300]]) {
    for (const zoom of [0.8, 0.9, 1, 1.1, 1.2, 1.3]) {
      const w = Math.floor(width / zoom) - 8, h = Math.floor(height / zoom) - 88;
      for (const viewerLayout of ['standard', 'portraitLeft', 'portraitRight'] as const) {
        for (const chat of [false, true]) for (const media of [false, true]) for (const props of [false, null, true]) {
          for (const swapped of [false, true]) for (const n of [0, 1, 10000]) {
            const fit = fitWorkspace(w, h, { viewerLayout, chat, media, props, swapped, propsW: n, materialW: n, chatW: n, timelineH: n });
            const stage = w - 4 - (chat ? fit.chat.value : 44) - (fit.showMedia ? fit.media.value + 4 : 0) - (fit.showProps ? fit.inspector.value + 4 : 0);
            assert.ok(stage >= 340);
            assert.ok(h - fit.timeline.value - 4 >= 230);
            assert.ok(fit.timeline.value >= 190);
            for (const s of [fit.media, fit.inspector, fit.chat]) assert.ok(s.min <= s.value && s.value <= s.max);
            const [, top,, bottom] = fit.gridTemplate.split('"');
            assert.ok(top.includes('stage') && bottom.includes('time'));
            assert.equal(top.split(' ').length, bottom.split(' ').length);
            if (fit.kind !== 'standard') assert.equal(top.indexOf('stage') === 0, fit.kind === 'portraitLeft');
          }
        }
      }
    }
  }
});

test('互换、窄屏侧栏和放大恢复不会覆盖记住的宽度', () => {
  const prefs = { ...defaults, swapped: true, materialW: 432, propsW: 366 };
  const full = fitWorkspace(1432, 820, prefs);
  assert.equal(full.propsLeft, true);
  assert.equal(full.mediaLeft, false);
  assert.match(full.gridTemplate, /^"props stage media"/);
  const narrow = fitWorkspace(838, 452, prefs);
  assert.equal(narrow.showMedia, true);
  assert.equal(narrow.showProps, false);
  const forced = fitWorkspace(838, 452, { ...prefs, props: true });
  assert.equal(forced.showMedia, false);
  assert.equal(forced.showProps, true);
  assert.equal(fitWorkspace(1432, 820, prefs).media.value, 432);
  assert.equal(fitWorkspace(1432, 820, prefs).inspector.value, 366);
});

test('兼容旧布局，过滤非法值，并只重置工作区', () => {
  const data = new Map([['yx.viewerLayout', 'portraitLeft'], ['yx.materialW', '480'], ['yx.timelineH', 'Infinity'], ['yx.chat', '1'], ['yx.theme', 'light']]);
  const storage = {
    getItem: (key: string) => data.get(key) ?? null,
    setItem: (key: string, value: string) => data.set(key, value),
    removeItem: (key: string) => data.delete(key),
  };
  assert.deepEqual(readWorkspace(storage, 1440), { ...defaults, viewerLayout: 'portraitLeft', materialW: 480, chat: true });
  const edited = { ...defaults, media: false, props: true, swapped: true, chatW: 321, timelineH: 320 };
  saveWorkspace(storage, edited);
  assert.deepEqual(readWorkspace(storage, 1440), edited);
  saveWorkspace(storage, defaults);
  assert.deepEqual(readWorkspace(storage, 1440), defaults);
  assert.equal(data.get('yx.theme'), 'light');
});

test('菜单贴近底部会翻到上方，右键和缩放都不会超出窗口', () => {
  const v = { width: 846, height: 538 };
  const button = { left: 800, top: 480, right: 832, bottom: 512 };
  assert.deepEqual(menuPosition(button, 190, 232, v, true, false), { left: 642, top: 244 });
  for (const scale of [0.8, 1, 1.3]) for (const x of [0, 700, 845]) for (const y of [0, 450, 537]) {
    const w = 240 * scale, h = 300 * scale;
    const p = menuPosition({ left: x, right: x, top: y, bottom: y }, w, h, v, false, false);
    assert.ok(p.left >= 8 && p.top >= 8 && p.left + w <= v.width - 8 && p.top + h <= v.height - 8);
  }
});
