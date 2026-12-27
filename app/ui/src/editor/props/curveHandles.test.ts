import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { editCurve, handles, speedAt, visibleHandles, type Pts } from './curveHandles.ts';

const fx = JSON.parse(readFileSync(new URL('./curveHandles.fixture.json', import.meta.url), 'utf8')) as Record<string, Pts[] | string>;
const cut = Object.entries(fx).flatMap(([k, v]) => (typeof v === 'string' ? [] : v.map((p, i) => [`${k}#${i}`, p] as const)));

test('切过的曲线只拿十来个手柄，跟原曲线处处倍速差不过 5%，头尾不动', () => {
  assert.ok(cut.length >= 6 && cut.some(([, p]) => p.length >= 60), '要有切出六七十个点的真实曲线');
  for (const [name, p] of cut) {
    const h = handles(p);
    assert.ok(h.length <= 12, `${name}：${p.length} 个点化简后还有 ${h.length} 个`);
    assert.deepEqual([h[0], h.at(-1)], [p[0], p.at(-1)], name);
    assert.ok(h.every((x) => p.includes(x)), `${name}：手柄要是原来的点`);
    for (let i = 0; i <= 1000; i++) {
      const u = i / 1000, e = Math.abs(Math.log(speedAt(h, u) / speedAt(p, u)));
      assert.ok(e <= Math.log(1.05) + 1e-9, `${name}：u=${u} 倍速差 ${(Math.exp(e) * 100 - 100).toFixed(1)}%`);
    }
  }
});

test('点不多的（预设、自己加的）原样当手柄', () => {
  const hero: Pts = [[0, 1], [0.2, 5], [0.36, 5], [0.46, 0.4], [0.62, 0.4], [0.72, 5], [0.86, 5], [1, 1]];
  assert.equal(handles(hero), hero);
  const flat: Pts = [[0, 1], [0.5, 1], [1, 1]];
  assert.equal(handles(flat), flat);
});

test('重采样成几百个细点的曲线删一个手柄，前后手柄之间的细点一起去掉', () => {
  const marks: Pts = [[0, 1], [0.25, 4], [0.5, 0.5], [0.75, 3], [1, 1]];
  const dense: Pts = Array.from({ length: 201 }, (_, i) => [i / 200, speedAt(marks, i / 200)]);
  const base = visibleHandles(dense, 0);
  const at = base.length >> 1;
  const left = base[at - 1]!, right = base[at + 1]!;
  const after = editCurve(dense, base, base.filter((_, j) => j !== at));
  assert.deepEqual(after.filter(([u]) => u >= left[0] && u <= right[0]), [left, right]);
  assert.equal(visibleHandles(after, left[0]).length, base.length - 1);
  for (let i = 0; i <= 10; i++) {
    const u = left[0] + (right[0] - left[0]) * i / 10;
    assert.equal(speedAt(after, u), speedAt([left, right], u));
  }
});
