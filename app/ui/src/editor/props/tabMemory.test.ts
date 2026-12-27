import { test } from 'node:test';
import assert from 'node:assert/strict';
import { forcedTab, recall, remember } from './tabMemory.ts';

test('换另一条字幕时保留当前页签', () => {
  assert.equal(forcedTab('caption', 'caption', 'style'), null);
  assert.equal(forcedTab('text', 'text', 'anim'), null);
});

test('从没选文字到选了文字、文字和字幕互换时切到编辑页', () => {
  assert.equal(forcedTab(undefined, 'caption', 'style'), 'text');
  assert.equal(forcedTab('caption', 'text', 'style'), 'text');
  assert.equal(forcedTab(undefined, 'caption', 'cues'), null);
  assert.equal(forcedTab('text', undefined, 'anim'), null);
});

test('面板卸载再挂载时读得回每种片段的页签和子页', () => {
  remember('a', 'video', { tab: 'speed' });
  remember('a', 'video', { sub: { speed: 'curve' } });
  remember('a', 'audio', { tab: 'audio' });
  assert.deepEqual(recall('a', 'video'), { tab: 'speed', sub: { speed: 'curve' } });
  assert.deepEqual(recall('a', 'image'), { tab: '', sub: {} });
});

test('不同草稿各自保留字幕页签和样式子页', () => {
  remember('a', 'caption', { tab: 'style', sub: { style: 'motion' } });
  assert.deepEqual(recall('b', 'caption'), { tab: '', sub: {} });
  remember('b', 'caption', { tab: 'cues' });
  assert.deepEqual(recall('a', 'caption'), { tab: 'style', sub: { style: 'motion' } });
  assert.deepEqual(recall('b', 'caption'), { tab: 'cues', sub: {} });
});
