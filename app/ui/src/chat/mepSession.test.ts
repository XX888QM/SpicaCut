import test from 'node:test';
import assert from 'node:assert/strict';
import type { MepStatus } from '../api/types.ts';
import { createMepSession, type MepView } from './mepSession.ts';

function setup(id = 'a') {
  let open = false;
  const log: string[] = [];
  const views: MepView[] = [];
  const api = {
    id,
    read: async (): Promise<MepStatus> => ({ state: open ? 'open' : 'stopped' }),
    start: async () => { log.push('start'); open = true; return 'sample'; },
    copy: async (value: Promise<string>) => { assert.equal(await value, 'sample'); log.push('copy'); },
    stop: async () => { log.push('stop'); open = false; },
  };
  const session = createMepSession(api, view => views.push(view));
  return { session, api, log, views };
}

test('协作仅主动开启一次，复制后不把指令放进视图，切草稿自动关闭', async () => {
  const { session, views, log } = setup();
  await session.start();
  await session.refresh();
  assert.deepEqual(log, []);
  await Promise.all([session.start(), session.start()]);
  assert.deepEqual(log, ['start', 'copy']);
  assert.equal(views.at(-1)?.status?.state, 'open');
  assert.equal(views.at(-1)?.message, 'copied');
  assert.ok(!JSON.stringify(views).includes('sample'));
  await session.dispose();
  await session.dispose();
  await session.start();
  assert.deepEqual(log, ['start', 'copy', 'stop']);
});

test('复制立即失败也要先等授权完成再关闭，不回显异常', async () => {
  const { session, api, log, views } = setup();
  const opening = Promise.withResolvers<string>();
  api.start = () => opening.promise;
  api.copy = async () => { throw new Error('private'); };
  await session.refresh();
  const pending = session.start();
  await Promise.resolve();
  assert.deepEqual(log, []);
  opening.resolve('sample');
  await pending;
  assert.deepEqual(log, ['stop']);
  assert.equal(views.at(-1)?.message, 'copyError');
  assert.equal(views.at(-1)?.status?.state, 'stopped');
  assert.ok(!JSON.stringify(views).includes('private'));
});

test('授权尚未完成就离开编辑器，迟到的指令不能写入剪贴板或回填界面', async () => {
  const { session, api, log, views } = setup();
  const opening = Promise.withResolvers<string>();
  api.start = () => opening.promise;
  await session.refresh();
  const pending = session.start();
  await Promise.resolve();
  const count = views.length;
  const left = session.dispose();
  opening.resolve('sample');
  await Promise.all([pending, left]);
  assert.equal(views.length, count);
  assert.deepEqual(log, ['stop']);
});

test('状态旧回包不会重开协作，关闭失败提示风险并允许重试', async () => {
  const { session, api, views, log } = setup();
  await session.refresh();
  await session.start();
  const read = Promise.withResolvers<MepStatus>();
  api.read = () => read.promise;
  const refresh = session.refresh();
  const stop = api.stop;
  api.stop = async () => { throw new Error('private'); };
  await session.stop();
  assert.equal(views.at(-1)?.message, 'stopError');
  api.stop = stop;
  await session.stop();
  read.resolve({ state: 'open' });
  await refresh;
  assert.equal(views.at(-1)?.status?.state, 'stopped');
  assert.ok(!JSON.stringify(views).includes('private'));
  assert.deepEqual(log, ['start', 'copy', 'stop']);
});

test('协作不可用时阻止开启，后端拒绝时不把原话显示出来', async () => {
  const { session, api, views, log } = setup();
  api.read = async () => ({ state: 'offline' });
  await session.refresh();
  await session.start();
  assert.deepEqual(log, []);
  api.read = async () => ({ state: 'expired' });
  api.start = async () => { throw new Error('private'); };
  await session.refresh();
  await session.start();
  assert.equal(views.at(-1)?.message, 'copyError');
  assert.ok(!JSON.stringify(views).includes('private'));
  assert.deepEqual(log, ['stop']);
});

test('切走后立即重开同一草稿，旧协作停止后才允许新授权，其他草稿不受阻', async () => {
  const old = setup();
  await old.session.refresh();
  await old.session.start();
  const closing = Promise.withResolvers<void>();
  old.api.stop = () => closing.promise;
  const left = old.session.dispose();
  const other = setup('b');
  await other.session.refresh();
  assert.equal(other.views.at(-1)?.status?.state, 'stopped');
  const again = setup();
  const reading = again.session.refresh();
  await new Promise<void>(resolve => setImmediate(resolve));
  await again.session.start();
  assert.deepEqual(again.log, []);
  closing.resolve();
  await Promise.all([left, reading]);
  await again.session.start();
  assert.deepEqual(again.log, ['start', 'copy']);
  assert.equal(again.views.at(-1)?.status?.state, 'open');
  await again.session.dispose();
});

test('开启失败时带上后端给的原因，没给原因就只用通用提示', async () => {
  for (const [error, reason] of [[{ code: 'invalid', message: '请先打开要协作的草稿' }, '请先打开要协作的草稿'], [{ code: 'x' }, undefined]] as const) {
    const { session, api, views } = setup();
    api.start = async () => { throw error; };
    await session.refresh();
    await session.start();
    assert.equal(views.at(-1)?.message, 'copyError');
    assert.equal(views.at(-1)?.reason, reason);
  }
});

test('协作授权只显示整理过的后端原因，过滤未知错误和剪贴板异常', async () => {
  for (const code of ['unknown', '', '  ', ' unknown ']) {
    const { session, api, views } = setup();
    api.start = async () => { throw { code, message: 'private' }; };
    await session.refresh();
    await session.start();
    assert.equal(views.at(-1)?.reason, undefined);
    assert.equal(views.at(-1)?.status?.state, 'stopped');
  }
  const { session, api, views } = setup();
  api.copy = async () => { throw { code: 'invalid', message: 'private' }; };
  await session.refresh();
  await session.start();
  assert.equal(views.at(-1)?.reason, undefined);
  assert.equal(views.at(-1)?.message, 'copyError');
});
