import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { describeTool } from './toolCard.ts';

const tools = [...readFileSync(new URL('../../../../crates/mcp/src/tools.rs', import.meta.url), 'utf8').matchAll(/tool\("(jianji_[a-z_]+)"/g)].map((m) => m[1]!);

test('真工具表里每一个都有自己的卡片，没有一个落到「改片子」', () => {
  assert.ok(tools.length >= 15, `读到 ${tools.length} 个工具`);
  for (const t of tools) assert.notEqual(describeTool(t, {}).title, '改片子', t);
});

test('改时间线：数操作、带上理由', () => {
  const c = describeTool('jianji_timeline', { ops: [{ op: 'cut_range' }, { op: 'cut_range' }, { op: 'split' }], notes: ['口误', '重说', '口误'] });
  assert.equal(c.title, '改时间线：剪掉一段 ×2、分割');
  assert.equal(c.detail, '口误、重说');
});

test('同一个工具参数不同，卡片不同', () => {
  assert.equal(describeTool('jianji_cut_talk', { apply: true }).title, '剪掉口误和停顿');
  assert.match(describeTool('jianji_cut_talk', {}).title, /先不剪/);
  assert.equal(describeTool('jianji_undo', { what: 'one_click' }).title, '把整个一键成片撤回');
  assert.equal(describeTool('jianji_one_click', { kind: 'promo' }).title, '一键成片：活动促销');
  assert.equal(describeTool('jianji_run', { name: 'yunxin.pic-mask' }, (id) => (id === 'yunxin.pic-mask' ? '打码' : undefined)).title, '跑功能「打码」');
});

test('参数没写完（null）也不崩', () => {
  assert.equal(describeTool('jianji_timeline', null).title, '改时间线');
  assert.equal(describeTool('不认识的', undefined).title, '改片子');
});
