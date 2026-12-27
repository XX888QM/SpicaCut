import assert from 'node:assert/strict';
import { test } from 'node:test';
import { clampMarks, marksOf, NO_MARKS } from './marks.ts';

type M = { from: number | null; to: number | null };

function rule(m: M, total: number, got: M): string | null {
  if (!(total > 0)) return got.from === null && got.to === null ? null : '没时长却留了入出点';
  if (got.from !== null && !(got.from >= 0 && got.from < total)) return '入点不在 [0, 时长)';
  if (got.to !== null && !(got.to > 0 && got.to <= total)) return '出点不在 (0, 时长]';
  if (got.from !== null && got.to !== null && got.from >= got.to) return '入点不在出点前面';
  const validFrom = m.from !== null && m.from >= 0 && m.from < total ? m.from : null;
  if (got.from !== validFrom) return '合法的入点必须原样留着、不合法的丢掉';
  const clampedTo = m.to !== null && m.to > 0 ? Math.min(m.to, total) : null;
  const wantTo = validFrom !== null && clampedTo !== null && validFrom >= clampedTo ? null : clampedTo;
  if (got.to !== wantTo) return `出点应为 ${wantTo}`;
  return null;
}

const marks: (number | null)[] = [null, ...Array.from({ length: 11 }, (_, i) => i - 2)];

test('B229（穷举）：时长 {-1,0,1..6} × 入点 {无,-2..8} × 出点 {无,-2..8}（8×12×12=1152 组）收回都合规矩，收两次跟一次一样', () => {
  let n = 0;
  for (let total = -1; total <= 6; total++) {
    for (const from of marks) {
      for (const to of marks) {
        n++;
        const got = clampMarks({ from, to }, total);
        const why = rule({ from, to }, total, got);
        assert.equal(why, null, `时长 ${total} 入点 ${from} 出点 ${to} → ${JSON.stringify(got)}：${why}`);
        assert.deepEqual(clampMarks(got, total), got, `不幂等：${JSON.stringify({ from, to, total })}`);
      }
    }
  }
  assert.equal(n, 1152);
});

test('B229（穷举）：素材清单读出来的入出点，图片和没时长的一律不留，视频声音照时长收回（3 种 × 9 种时长 × 12 × 12）', () => {
  for (const kind of ['video', 'audio', 'image']) {
    for (const duration of [undefined, -1, 0, 1, 2, 3, 4, 5, 6]) {
      for (const from of marks) {
        for (const to of marks) {
          const item = { kind, ...(duration === undefined ? {} : { duration }), ...(from === null ? {} : { markIn: from }), ...(to === null ? {} : { markOut: to }) };
          const got = marksOf(item);
          const total = kind === 'image' ? 0 : (duration ?? 0);
          assert.equal(rule({ from, to }, total, got), null, JSON.stringify(item));
          if (kind === 'image' || !(total > 0)) assert.deepEqual(got, NO_MARKS);
        }
      }
    }
  }
});

function rng(seed: number) {
  let x = seed | 1;
  return () => {
    x ^= x << 13; x ^= x >>> 17; x ^= x << 5;
    return (x >>> 0) / 0x100000000;
  };
}

test('B229：整数微秒的大范围随机（含 0、1、时长±1、很大的数）：收回合规矩且幂等', () => {
  const r = rng(229);
  const edge = (total: number) => [null, -1, 0, 1, total - 1, total, total + 1, Number.MAX_SAFE_INTEGER, -Number.MAX_SAFE_INTEGER];
  for (let i = 0; i < 50_000; i++) {
    const total = r() < 0.1 ? Math.floor(r() * 3) - 1 : Math.floor(r() * 400_000_000);
    const pick = () => (r() < 0.4 ? edge(total)[Math.floor(r() * 9)]! : Math.floor(r() * total * 1.5) - 5);
    const m = { from: pick(), to: pick() };
    const got = clampMarks(m, total);
    assert.equal(rule(m, total, got), null, `第 ${i} 组 ${JSON.stringify({ ...m, total })} → ${JSON.stringify(got)}`);
    assert.deepEqual(clampMarks(got, total), got);
  }
});

test('收回后入点一定在 [0, 时长)、出点在 (0, 时长]、收两次跟一次一样：小数微秒也成立', () => {
  const r = rng(4646);
  for (let i = 0; i < 20_000; i++) {
    const total = 1 + Math.floor(r() * 10);
    const m = { from: r() * (total + 1) - 0.5, to: r() * (total + 1) - 0.5 };
    const got = clampMarks(m, total);
    assert.ok(got.from === null || (got.from >= 0 && got.from < total), `${JSON.stringify({ ...m, total })} → ${JSON.stringify(got)}`);
    assert.ok(got.to === null || (got.to > 0 && got.to <= total), `${JSON.stringify({ ...m, total })} → ${JSON.stringify(got)}`);
    assert.deepEqual(clampMarks(got, total), got);
  }
});
