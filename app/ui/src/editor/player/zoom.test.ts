import { test } from 'node:test';
import assert from 'node:assert/strict';
import { fitView, kMax, panView, zoomView } from './zoom.ts';

const room = { w: 600, h: 500 }, SW = 1080, SH = 1920;
const kFit = Math.min((room.w - 24) / SW, (room.h - 24) / SH);
test('适应：整张放进去、居中', () => {
  const f = fitView(null, room, kFit, SW, SH);
  assert.equal(f.k, kFit);
  assert.equal(f.TOP, Math.round((room.h - f.H) / 2));
});
test('以鼠标处为中心放大：那个舞台点还在鼠标下面', () => {
  const at: [number, number] = [320, 200];
  const before = fitView(null, room, kFit, SW, SH);
  const p = [(at[0] - before.L) / before.k, (at[1] - before.TOP) / before.k];
  const v = zoomView(null, 3, at, room, kFit, SW, SH)!;
  const after = fitView(v, room, kFit, SW, SH);
  assert.ok(Math.abs(after.L + p[0]! * after.k - at[0]) <= 1, '横着偏了');
  assert.ok(Math.abs(after.TOP + p[1]! * after.k - at[1]) <= 1, '竖着偏了');
  assert.equal(zoomView(v, 1 / 3, at, room, kFit, SW, SH), null);
  assert.ok(Math.abs(fitView(zoomView(v, 1000, at, room, kFit, SW, SH), room, kFit, SW, SH).k - 2) < 1e-9);
  assert.ok(Math.abs(kMax(2160, 3840) - 4000 / 3840) < 1e-9);
});
test('挪：比播放器大的那边不挪出空白（最多露 12px 边）', () => {
  const v = zoomView(null, 4, [300, 250], room, kFit, SW, SH)!;
  const far = fitView(panView(v, 1e6, 1e6, room, kFit, SW, SH), room, kFit, SW, SH);
  assert.equal(far.L + far.W, room.w - 12);
  assert.equal(far.TOP + far.H, room.h - 12);
  const back = fitView(panView(v, -1e6, -1e6, room, kFit, SW, SH), room, kFit, SW, SH);
  assert.equal(back.L, 12);
  assert.equal(back.TOP, 12);
});
