import { test } from 'node:test';
import assert from 'node:assert/strict';
import { latestOnly } from './attachQueue.ts';

function rng(seed: number) {
  let x = seed >>> 0 || 1;
  return (n: number) => {
    x ^= x << 13; x >>>= 0;
    x ^= x >>> 17;
    x ^= x << 5; x >>>= 0;
    return x % n;
  };
}

const tick = () => new Promise((r) => setTimeout(r, 0));

test('播放器框一个一个报：任意穿插下只发最后一下、同时最多一下、报完才放行', async () => {
  for (let seed = 1; seed <= 120; seed++) {
    const r = rng(seed * 2654435761);
    const send = latestOnly();
    const sent: string[] = [];
    const answer: ((ok: boolean) => void)[] = [];
    let inFlight = 0;
    let most = 0;
    let flying: string | null = null;
    let waiting: string | null = null;
    const want: string[] = [];
    let last: string | null = null;
    const idles: { done: boolean; expect: boolean }[] = [];
    const log: string[] = [];
    const steps = 3 + r(25);
    for (let step = 0; step < steps; step++) {
      const what = r(10);
      if (what < 5) {
        const label = `${'ABC'[r(3)]}#${step}${r(4) === 0 ? ' 卸下 0' : ''}`;
        log.push(`报 ${label}`);
        last = label;
        send(() => {
          sent.push(label);
          most = Math.max(most, ++inFlight);
          return new Promise<void>((ok, bad) => answer.push((good) => { inFlight--; if (good) ok(); else bad(new Error(label)); }));
        });
        if (flying === null) { flying = label; want.push(label); } else { waiting = label; }
      } else if (what < 8) {
        if (!answer.length) continue;
        const good = r(4) !== 0;
        log.push(good ? '回来了' : '出错了');
        answer.shift()!(good);
        await tick();
        if (waiting !== null) { flying = waiting; waiting = null; want.push(flying); } else { flying = null; idles.forEach((w) => { w.expect = true; }); }
      } else {
        log.push('等报完');
        const w = { done: false, expect: flying === null };
        idles.push(w);
        void send.idle(60_000).then(() => { w.done = true; });
      }
      await tick();
      const ctx = `种子 ${seed}：${log.join(' → ')}`;
      assert.deepEqual(sent, want, `${ctx}：发出去的跟模型不一样`);
      assert.ok(most <= 1, `${ctx}：同时有两下在路上`);
      for (const w of idles) assert.equal(w.done, w.expect, `${ctx}：${w.expect ? '报完了还没放行' : '还没报完就放行了'}`);
    }
    while (answer.length) {
      answer.shift()!(true);
      await tick();
      await tick();
    }
    const ctx = `种子 ${seed}：${log.join(' → ')}`;
    if (last !== null) assert.equal(sent.at(-1), last, `${ctx}：全部回来后最后发的不是最后报的`);
    for (const w of idles) assert.ok(w.done, `${ctx}：都报完了还有人在等`);
    assert.equal(inFlight, 0);
  }
});
