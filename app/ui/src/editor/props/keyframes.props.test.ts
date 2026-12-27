import { test } from 'node:test';
import assert from 'node:assert/strict';
import { keyframeOps } from './keyframes.ts';

function rng(seed: number) { let x = (seed | 0) || 1; return () => { x ^= x << 13; x ^= x >>> 17; x ^= x << 5; return (x >>> 0) / 4294967296; }; }
const PROPS = ['visual/opacity', 'visual/transform/x', 'visual/transform/scale_x', 'audio/volume', '中文属性', '', 'a b'];

test('一颗菱形控制多个属性（随机）：每个属性出一条操作、顺序不变、点的时刻和片段一样；加的带当下的值，删的不带值', () => {
  for (let seed = 1; seed <= 5000; seed++) {
    const r = rng(seed * 421 + 7);
    const n = Math.floor(r() * 7);
    const values: [string, number][] = Array.from({ length: n }, () => [PROPS[Math.floor(r() * PROPS.length)]!, [0, -1, 1, 0.5, 1e9, -1e-9, 3.14159][Math.floor(r() * 7)]!]);
    const at = Math.floor(r() * 1e10), remove = r() < 0.5, clip = r() < 0.2 ? '' : 'c' + seed;
    const frozen = JSON.stringify(values);
    const ops = keyframeOps(clip, at, remove, values);
    assert.equal(JSON.stringify(values), frozen, '输入被改了');
    assert.equal(ops.length, values.length, `seed ${seed}`);
    ops.forEach((op, i) => {
      assert.equal(op.op, remove ? 'remove_keyframe' : 'set_keyframe');
      assert.equal(op.clip, clip);
      assert.equal(op.prop, values[i]![0]);
      assert.equal(op.at, at);
      if (remove) assert.ok(!('value' in op), `seed ${seed} 删除不该带值`);
      else assert.equal((op as { value?: number }).value, values[i]![1], `seed ${seed} 值`);
    });
  }
  assert.deepEqual(keyframeOps('c', 0, false, []), []);
});
