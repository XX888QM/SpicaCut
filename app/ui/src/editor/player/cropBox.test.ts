import { test } from 'node:test';
import assert from 'node:assert/strict';
import { aspectRatio, cropOfRect, dragCrop, fitAspect, panCrop, rectOfCrop } from './cropBox.ts';

const plain = { flip_h: false, flip_v: false }, mirrored = { flip_h: true, flip_v: false };

test('core 的裁剪 ↔ 看着的那块：镜像过的左右对调；来回换算一样', () => {
  const c = { left: 0.1, top: 0.2, right: 0.3, bottom: 0 };
  assert.deepEqual(rectOfCrop(c, plain, 1000, 500), { x: 100, y: 100, w: 600, h: 400 });
  assert.deepEqual(rectOfCrop(c, mirrored, 1000, 500), { x: 300, y: 100, w: 600, h: 400 });
  assert.deepEqual(cropOfRect(rectOfCrop(c, mirrored, 1000, 500), mirrored, 1000, 500), c);
  assert.deepEqual(cropOfRect({ x: 0, y: 0, w: 1000, h: 500 }, plain, 1000, 500), { left: 0, top: 0, right: 0, bottom: 0 });
});

test('拉右下角：右下跟手、左上不动、不出框；拉左边不过右边', () => {
  const r0 = { x: 100, y: 100, w: 400, h: 200 }, box = { w: 1000, h: 500 };
  assert.deepEqual(dragCrop(r0, { hx: 1, hy: 1 }, { x: 50, y: 30 }, box, null), { x: 100, y: 100, w: 450, h: 230 });
  assert.deepEqual(dragCrop(r0, { hx: 1, hy: 1 }, { x: 9999, y: 9999 }, box, null), { x: 100, y: 100, w: 900, h: 400 });
  assert.deepEqual(dragCrop(r0, { hx: -1, hy: 0 }, { x: 9999, y: 0 }, box, null), { x: 492, y: 100, w: 8, h: 200 });
});

test('定了 1:1：拉角保持 1:1、到框为止；拉边另一边绕中间跟着', () => {
  const r0 = { x: 100, y: 100, w: 200, h: 200 }, box = { w: 1000, h: 500 };
  const c = dragCrop(r0, { hx: 1, hy: 1 }, { x: 300, y: 10 }, box, 1);
  assert.equal(c.w, c.h);
  assert.ok(c.y + c.h <= 500, '出框了');
  const e = dragCrop(r0, { hx: 1, hy: 0 }, { x: 100, y: 0 }, box, 1);
  assert.deepEqual(e, { x: 100, y: 50, w: 300, h: 300 });
});

test('挑比例：放得下的最大一块，中心尽量不动；原始 = 素材自己的；框里拖不出框', () => {
  assert.deepEqual(fitAspect({ x: 0, y: 0, w: 1000, h: 500 }, 1, 1000, 500), { x: 250, y: 0, w: 500, h: 500 });
  assert.equal(aspectRatio('original', { w: 1920, h: 1080 }), 1920 / 1080);
  assert.equal(aspectRatio('9:16', { w: 1, h: 1 }), 9 / 16);
  assert.equal(aspectRatio('free', { w: 1, h: 1 }), null);
  assert.deepEqual(panCrop({ x: 100, y: 100, w: 400, h: 200 }, { x: -500, y: 900 }, { w: 1000, h: 500 }), { x: 0, y: 300, w: 400, h: 200 });
});
