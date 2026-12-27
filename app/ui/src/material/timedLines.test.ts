import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { parseTime, parseTimed } from './timedLines.ts';

test('时间的几种写法', () => {
  for (const [s, v] of [['0:12', 12], ['00:12', 12], ['1:02', 62], ['1:02:03', 3723], ['12s', 12], ['12S', 12], ['12秒', 12], ['1.5秒', 1.5], ['12', 12]] as const) assert.equal(parseTime(s), v, s);
  for (const s of ['0:75', 'abc', '1:2', '']) assert.equal(parseTime(s), null, s);
});

test('重点词：时间 字 | 小字', () => {
  const r = parseTimed('0:12 押金全退\n\n00:30 免费取消 | 提前一天\n45秒  车况透明｜每车一检', true);
  assert.deepEqual(r.errors, []);
  assert.deepEqual(r.items, [{ at: 12, text: '押金全退' }, { at: 30, text: '免费取消', sub: '提前一天' }, { at: 45, text: '车况透明', sub: '每车一检' }]);
});

test('章节没有小字；看不懂的行一行一条说，不发', () => {
  const r = parseTimed('0:00 开场\nabc 乱写\n0:20\n0:30 价格|小字', false);
  assert.deepEqual(r.items, [{ at: 0, text: '开场' }]);
  assert.deepEqual(r.errors.map((e) => e.line), [2, 3, 4]);
  assert.match(r.errors[0]!.why, /看不懂时间「abc」/);
  assert.match(r.errors[1]!.why, /要写字/);
  assert.match(r.errors[2]!.why, /章节没有小字/);
});

test('时间超出视频长度：报错不发', () => {
  const r = parseTimed('0:02 开场\n0:08 押金全退', true, 6);
  assert.deepEqual(r.items.map((x) => x.at), [2]);
  assert.match(r.errors[0]!.why, /8 秒超出了视频的长度（0–6 秒）/);
});

test('发出去的字段形状跟 engine 的 inputs.json 一致', () => {
  const inputs = JSON.parse(readFileSync(new URL('../../../../crates/engine/inputs.json', import.meta.url), 'utf8'));
  const find = (o: unknown, key: string): { items: { properties: Record<string, unknown>; required: string[] } } | undefined => {
    if (!o || typeof o !== 'object') return undefined;
    if (key in (o as object) && (o as Record<string, { type?: string }>)[key]?.type === 'array') return (o as Record<string, never>)[key];
    for (const v of Object.values(o)) { const f = find(v, key); if (f) return f; }
    return undefined;
  };
  const kw = find(inputs, 'keywords')!, ch = find(inputs, 'chapters')!;
  assert.deepEqual(Object.keys(kw.items.properties).sort(), ['at', 'sub', 'text']);
  assert.deepEqual(Object.keys(ch.items.properties).sort(), ['at', 'text']);
  const sent = parseTimed('1:00 a|b', true).items[0]!;
  assert.ok(Object.keys(sent).every((k) => k in kw.items.properties) && kw.items.required.every((k) => k in sent));
});
