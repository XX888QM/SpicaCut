import { test } from 'node:test';
import assert from 'node:assert/strict';
import { addPicks, packQueries, togglePick } from './pick.ts';

test('多选：一个个点，2 个、3 个都留着，按点的先后', () => {
  let v: string[] = [];
  for (const p of ['/a.png', '/b.png']) v = togglePick(v, p, true);
  assert.deepEqual(v, ['/a.png', '/b.png']);
  v = togglePick(v, '/c.mp4', true);
  assert.deepEqual(v, ['/a.png', '/b.png', '/c.mp4']);
  assert.deepEqual(togglePick(v, '/b.png', true), ['/a.png', '/c.mp4'], '再点一次是取消');
});

test('多选：从电脑一次选 2 个、3 个，全接上', () => {
  assert.deepEqual(addPicks([], ['/a.png', '/b.png'], true), ['/a.png', '/b.png']);
  assert.deepEqual(addPicks(['/a.png'], ['/b.png', '/c.png', '/a.png'], true), ['/a.png', '/b.png', '/c.png'], '重复的不加');
});

test('单选只留一个', () => {
  assert.deepEqual(togglePick(['/a.png'], '/b.png', false), ['/b.png']);
  assert.deepEqual(togglePick(['/a.png'], '/a.png', false), []);
  assert.deepEqual(addPicks([], ['/a.png', '/b.png'], false), ['/a.png']);
});

test('缺模型的说法 → 去问哪几个包', () => {
  assert.deepEqual(packQueries('这台电脑还没装语音识别程序包，人声分离、人脸打码都要用它，先到模型管理里下载'), [{ feature: 'asr', onlyRuntime: true }]);
  assert.deepEqual(packQueries('这台电脑上还没装人脸检测模型，先到模型管理里下载'), [{ feature: 'face-detect' }]);
  assert.deepEqual(packQueries('这台电脑上还没装人脸关键点模型（478 点），先到模型管理里下载'), [{ feature: 'face-mesh' }]);
  assert.deepEqual(packQueries('这台电脑上还没装人声分离的模型，先到模型管理里下载'), [{ feature: 'vocal-split' }]);
  assert.deepEqual(packQueries('这台电脑上还没装人像抠图模型，先到模型管理里下载'), [{ feature: 'cutout' }]);
  assert.deepEqual(packQueries('识别字幕要先装语音识别，先到模型管理里下载'), [{ feature: 'asr' }]);
  assert.deepEqual(packQueries('没见过的说法'), [], '认不出就交给「设置 → 模型下载」');
});
