import { test } from 'node:test';
import assert from 'node:assert/strict';
import { slotPicks } from './slots.ts';

const ALPHABET: (string | undefined)[] = [undefined, 'a', 'b', 'c'];

function oracle(picks: (string | undefined)[]): string[] {
  const chosen = picks.filter((x) => x !== undefined) as string[];
  if (!chosen.length) return [];
  const out: string[] = [];
  const seen: string[] = [];
  let turn = 0;
  for (const p of picks) {
    if (p !== undefined) { seen.push(p); out.push(p); }
    else if (!seen.length) out.push(chosen[0]!);
    else { out.push(seen[turn % seen.length]!); turn++; }
  }
  return out;
}

test('B052（穷举 长度 0 到 7、每格 {空,a,b,c}，共 21845 种）：选了的格子留在原位；空格用前面选过的轮着补、前面没有就用第一个选了的；一个都没选返回空；结果没有空洞', () => {
  let n = 0;
  const walk = (cur: (string | undefined)[], len: number) => {
    if (cur.length === len) {
      n++;
      const frozen = [...cur];
      const got = slotPicks(cur);
      assert.deepEqual(cur, frozen, '输入被改了');
      const chosen = cur.filter((x) => x !== undefined);
      if (!chosen.length) { assert.deepEqual(got, [], JSON.stringify(cur)); return; }
      assert.equal(got.length, cur.length, JSON.stringify(cur));
      assert.ok(got.every((x) => x !== undefined), JSON.stringify(cur));
      cur.forEach((p, i) => { if (p !== undefined) assert.equal(got[i], p, `${JSON.stringify(cur)} 第 ${i} 格选了的被挪了`); });
      assert.deepEqual(got, oracle(cur), JSON.stringify(cur));
      return;
    }
    for (const x of ALPHABET) walk([...cur, x], len);
  };
  for (let len = 0; len <= 7; len++) walk([], len);
  assert.equal(n, 1 + 4 + 16 + 64 + 256 + 1024 + 4096 + 16384);
});

test('B052：空格补的东西一定是前面选过的（开头的空格是第一个选了的）；选了 k 个不同素材时每个至少出现一次', () => {
  for (let len = 1; len <= 7; len++) {
    const total = 4 ** len;
    for (let code = 0; code < total; code++) {
      const picks = Array.from({ length: len }, (_, i) => ALPHABET[Math.floor(code / 4 ** i) % 4]);
      const got = slotPicks(picks);
      const chosen = picks.filter((x) => x !== undefined);
      if (!chosen.length) continue;
      picks.forEach((p, i) => {
        if (p !== undefined) return;
        const earlier = picks.slice(0, i).filter((x) => x !== undefined);
        assert.ok(earlier.length ? earlier.includes(got[i] as string) : got[i] === chosen[0], `${JSON.stringify(picks)} 第 ${i} 格补了 ${got[i]}`);
      });
      for (const c of new Set(chosen)) assert.ok(got.includes(c));
    }
  }
});
