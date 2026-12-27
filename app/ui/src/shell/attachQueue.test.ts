import { test } from 'node:test';
import assert from 'node:assert/strict';
import { latestOnly } from './attachQueue.ts';

test('播放器框一个一个报：正在报时来的只发最后一下，按先后发完；前一下出错不挡后面的（#13 来回切草稿）', async () => {
  const send = latestOnly();
  const sent: string[] = [];
  let inFlight = 0, most = 0;
  const done: (() => void)[] = [];
  const report = (what: string, fail = false) => send(() => {
    sent.push(what);
    most = Math.max(most, ++inFlight);
    return new Promise<void>((ok, bad) => done.push(() => { inFlight--; if (fail) bad(new Error(what)); else ok(); }));
  });
  const settle = async () => { while (done.length) { done.shift()!(); await new Promise((r) => setTimeout(r, 0)); } };

  report('A 框', true);
  report('A 卸下 0');
  report('B 框');
  report('B 框（挪了一点）');
  assert.deepEqual(sent, ['A 框'], '前一下还没回来，后面的不能并发出去');
  await settle();
  assert.deepEqual(sent, ['A 框', 'B 框（挪了一点）'], '只发最后一下，旧页晚到的不会排在新页后面');
  assert.equal(most, 1);

  report('A 框');
  assert.deepEqual(sent.at(-1), 'A 框');
  await settle();
  assert.equal(sent.length, 3);
});

test('idle：没在报马上好；正在报时等这一队报完（连排着的最后一下）；等太久就失败', async () => {
  const send = latestOnly();
  await send.idle(10);
  const done: (() => void)[] = [];
  const report = () => send(() => new Promise<void>((ok) => done.push(ok)));
  report();
  report();
  let ready = false;
  const waited = send.idle(1000).then(() => { ready = true; });
  await new Promise((r) => setTimeout(r, 5));
  assert.equal(ready, false, '框还没报完就放行了');
  done.shift()!();
  await new Promise((r) => setTimeout(r, 5));
  assert.equal(ready, false, '排着的那一下还没报');
  done.shift()!();
  await waited;
  report();
  await assert.rejects(send.idle(20), /timeout/);
  done.shift()!();
});
