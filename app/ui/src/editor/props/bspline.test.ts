import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { curveFn, curvePoints } from './bspline.ts';

type Case = { name: string; points: [number, number][]; ys: number[] };
const fx = JSON.parse(readFileSync(new URL('./bspline.fixture.json', import.meta.url), 'utf8')) as { xs: number[]; curves: Case[] };

test('每条曲线在每个 x 上都跟画面引擎一位不差', () => {
  assert.ok(fx.curves.length >= 10 && fx.xs.length === 65, '标准答案读全了');
  for (const c of fx.curves) {
    const f = curveFn(c.points);
    fx.xs.forEach((x, i) => assert.ok(Object.is(f(x), c.ys[i]), `${c.name}：x = ${x} 画 ${f(x)}，画面引擎 ${c.ys[i]}`));
  }
});

test('点的整理跟画面引擎一样', () => {
  assert.deepEqual(curvePoints([[0.7, 0.6], [0.3, 0.5], [1.2, 0.9], [-0.1, 0.1], [0.5, 0.4]]),
    [[0, 0.1], [0.3, 0.5], [0.5, 0.5], [0.7, 0.6], [1, 0.9]].map((p) => p.map(Math.fround)));
  assert.deepEqual(curvePoints([[0.5, 0.3], [0.5005, 0.9]]), [[0, 0], [0.5, 0.3], [1, 1]].map((p) => p.map(Math.fround)), 'x 挨得太近只留前一个');
});
