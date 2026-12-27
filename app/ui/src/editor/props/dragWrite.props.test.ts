import assert from 'node:assert/strict';
import { test } from 'node:test';
import { dragWriter } from './dragWrite.ts';
import type { Op } from '../types';

function rng(seed: number) { let x = (seed | 0) || 1; return () => { x ^= x << 13; x ^= x >>> 17; x ^= x << 5; return (x >>> 0) / 4294967296; }; }
const set = (value: number): Op[] => [{ op: 'set', clip: 'c', path: '/visual/opacity', value }];
const valueOf = (ops: Op[]) => (ops[0] as { value: number }).value;
async function settle() { for (let i = 0; i < 12; i++) await Promise.resolve(); }

test('拖动写入（随机的 move/end 脚本和随机的写完时机）：同一时刻只写一批；顺序不乱；每个 end 一定写到；最后一次调用一定写到；被盖掉的只会是同一次拖动里后面还有新值的 move', async () => {
  for (let seed = 1; seed <= 20000; seed++) {
    const r = rng(seed * 7001 + 3);
    const done: { resolve: () => void }[] = [];
    const applied: { value: number; group: string | undefined }[] = [];
    let inflight = 0, maxInflight = 0;
    const w = dragWriter((ops, group) => {
      applied.push({ value: valueOf(ops), group });
      inflight++;
      maxInflight = Math.max(maxInflight, inflight);
      return new Promise<void>((resolve) => { done.push({ resolve: () => { inflight--; resolve(); } }); });
    });
    type Call = { value: number; kind: 'move' | 'end'; drag: number };
    const calls: Call[] = [];
    let drag = 0, open = false, n = 0;
    const steps = 2 + Math.floor(r() * 20);
    for (let s = 0; s < steps; s++) {
      const k = r();
      if (k < 0.3 && done.length) { done.shift()!.resolve(); await settle(); continue; }
      const value = ++n;
      if (k < 0.7) {
        if (!open) { drag++; open = true; }
        calls.push({ value, kind: 'move', drag });
        w.move(set(value));
      } else {
        if (!open) drag++;
        calls.push({ value, kind: 'end', drag });
        open = false;
        w.end(set(value));
      }
      assert.ok(maxInflight <= 1, `seed ${seed} 同时写了 ${maxInflight} 批`);
    }
    while (done.length) { done.shift()!.resolve(); await settle(); }
    await settle();
    const info = `seed ${seed} 调用 ${JSON.stringify(calls.map((c) => c.kind.charAt(0) + c.value + '/d' + c.drag))} 写了 ${JSON.stringify(applied.map((a) => a.value))}`;
    assert.ok(maxInflight <= 1, info);
    const got = applied.map((a) => a.value);
    assert.deepEqual(got, [...got].sort((a, b) => a - b), info + ' 顺序乱了');
    assert.equal(new Set(got).size, got.length, info);
    for (const c of calls) {
      const wasWritten = got.includes(c.value);
      if (c.kind === 'end') assert.ok(wasWritten, `${info} 松手/数字框的 ${c.value} 没写`);
      else if (!wasWritten) assert.ok(calls.some((o) => o.drag === c.drag && o.value > c.value), `${info} move ${c.value} 被丢了，但后面没有同一次拖动的新值`);
    }
    if (calls.length) assert.ok(got.includes(calls.at(-1)!.value), info + ' 最后一次没写');
    const groupOf = new Map<number, Set<string>>();
    for (const a of applied) {
      const c = calls.find((x) => x.value === a.value)!;
      const hasMove = calls.some((x) => x.drag === c.drag && x.kind === 'move');
      if (!hasMove) assert.equal(a.group, undefined, `${info} 单独提交不该带组`);
      else {
        assert.ok(a.group, `${info} 拖动里的 ${a.value} 没带组`);
        groupOf.set(c.drag, (groupOf.get(c.drag) ?? new Set()).add(a.group!));
      }
    }
    for (const [d, s] of groupOf) assert.equal(s.size, 1, `${info} 第 ${d} 次拖动用了多个组`);
    const all = [...groupOf.values()].map((s) => [...s][0]);
    assert.equal(new Set(all).size, all.length, `${info} 不同拖动共用了组`);
  }
});
