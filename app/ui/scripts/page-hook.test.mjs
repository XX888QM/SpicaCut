import assert from 'node:assert/strict';
import test from 'node:test';
import { EventEmitter } from 'node:events';
import { pageHook, stopTestApp } from './page-hook.mjs';

test('已退出的验收进程不重复终止，正常退出只等一次', async () => {
  const app = new EventEmitter();
  let calls = 0;
  app.kill = () => {
    calls++;
    queueMicrotask(() => app.emit('exit', null, 'SIGTERM'));
    return true;
  };
  app.exitCode = 0;
  await stopTestApp(app);
  app.exitCode = null;
  app.signalCode = 'SIGTERM';
  await stopTestApp(app);
  assert.equal(calls, 0);
  app.signalCode = null;
  await stopTestApp(app);
  assert.equal(calls, 1);
  assert.equal(app.listenerCount('exit'), 0);
});

test('桌面验收只收本页回复，旧回包不串入下一步，未领取的操作超时即丢弃', async t => {
  const hook = await pageHook(5192);
  t.after(() => hook.close());
  const url = 'http://127.0.0.1:' + hook.port;
  const request = (path, body) => fetch(url + path, {
    method: body ? 'POST' : 'GET', body, headers: { Origin: 'http://localhost:5192' },
  });
  assert.equal((await fetch(url + '/hello')).status, 403);
  assert.equal(hook.ready, false);
  await request('/hello');
  assert.equal(hook.ready, true);
  await assert.rejects(hook.run('不应执行', 0.01), /未领取/);
  const first = hook.run('第一步', 5);
  const [id, code] = (await (await request('/next')).text()).split('\n');
  assert.equal(code, '第一步');
  await request('/result', id + '\n{"ok":1}');
  assert.equal(await first, 1);
  const next = request('/next');
  const second = hook.run('第二步', 5);
  const [id2, code2] = (await (await next).text()).split('\n');
  assert.equal(code2, '第二步');
  await request('/result', id + '\n{"ok":"上一轮迟到的回复"}');
  await request('/result', id2 + '\n{"ok":"本次回复"}');
  assert.equal(await second, '本次回复');
  await hook.restart(null);
  assert.equal(hook.ready, false);
});
