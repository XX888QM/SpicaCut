import assert from 'node:assert/strict';
import { test } from 'node:test';
import { addPicks, togglePick } from './pick.ts';

function rng(seed: number) { let x = (seed | 0) || 1; return () => { x ^= x << 13; x ^= x >>> 17; x ^= x << 5; return (x >>> 0) / 4294967296; }; }
const PATHS = ['/a/1.jpg', '/a/2.jpg', '/素材/三 号.png', '/b/4.mp4', '/b/5.mp4', '/c/6.heic'];

test('B021（穷举 点击序列：6 张图里连点 0 到 6 次，共 55987 种）：多选时点一下选上、再点取消；已选的永远按点的先后排、不重复；点两张都留着', () => {
  let n = 0;
  const walk = (clicks: string[], len: number) => {
    if (clicks.length === len) {
      n++;
      let list: string[] = [];
      const model = new Map<string, number>();
      clicks.forEach((c, i) => {
        const before = [...list];
        list = togglePick(list, c, true);
        assert.deepEqual(before.includes(c) ? before.filter((x) => x !== c) : [...before, c], list, JSON.stringify(clicks));
        assert.equal(new Set(list).size, list.length);
        if (before.includes(c)) model.delete(c); else model.set(c, i);
      });
      assert.deepEqual(list, [...model].sort((a, b) => a[1] - b[1]).map(([p]) => p), JSON.stringify(clicks));
      return;
    }
    for (const p of PATHS) walk([...clicks, p], len);
  };
  for (let len = 0; len <= 6; len++) walk([], len);
  assert.equal(n, 1 + 6 + 36 + 216 + 1296 + 7776 + 46656);
});

test('B021：单选时永远不超过一个；点自己是取消；点别的是换成别的', () => {
  for (const a of PATHS) for (const b of PATHS) {
    assert.deepEqual(togglePick([a], b, false), a === b ? [] : [b]);
    assert.deepEqual(togglePick([], b, false), [b]);
    assert.deepEqual(togglePick([a, 'x'], b, false), a === b ? [] : [b]);
  }
});

test('B021：从电脑选来的几个（随机）：多选接在后面、去掉已有的和自己重复的、原来的顺序不动；两次连着选两批都留着；单选只要第一个', () => {
  for (let seed = 1; seed <= 20000; seed++) {
    const r = rng(seed * 101 + 7);
    const pool = [...PATHS, '/d/7.jpg', '/d/8.jpg'];
    const take = () => Array.from({ length: Math.floor(r() * 6) }, () => pool[Math.floor(r() * pool.length)]!);
    const list = [...new Set(take())], first = take(), second = take();
    const frozen = JSON.stringify([list, first, second]);
    const got = addPicks(list, first, true);
    assert.equal(JSON.stringify([list, first, second]), frozen, '输入被改了');
    assert.deepEqual(got.slice(0, list.length), list, `seed ${seed}`);
    assert.equal(new Set(got).size, got.length, `seed ${seed} 有重复`);
    assert.deepEqual(new Set(got), new Set([...list, ...first]), `seed ${seed}`);
    const twice = addPicks(got, second, true);
    assert.deepEqual(new Set(twice), new Set([...list, ...first, ...second]), `seed ${seed} 第二批把第一批盖掉了`);
    assert.deepEqual(twice.slice(0, got.length), got);
    assert.deepEqual(addPicks(got, first, true), got, '同一批再选一次不变');
    const one = addPicks(list, first, false);
    assert.deepEqual(one, first.length ? [first[0]] : list);
  }
});
