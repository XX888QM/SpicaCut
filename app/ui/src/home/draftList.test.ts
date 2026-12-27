import assert from 'node:assert/strict';
import { test } from 'node:test';
import { moveIds, readPins, toggleDraft, visibleDrafts } from './draftList.ts';

const list = ['a', 'b', 'c', 'd'].map((id, i) => ({ id, name: 'Video ' + id, modifiedAt: i, createdAt: 4 - i, dir: id }));
const fs = { folders: [{ id: 'f', name: '集锦', createdAt: 10 }], placed: { a: 'f', b: 'missing' } };

test('置顶遵守目录和搜索范围，其余草稿按当前排序，失效目录回到顶层', () => {
  const pins = readPins(['a', 'c', null, '', 42, 'a']);
  assert.deepEqual([...pins], ['a', 'c']);
  const top = visibleDrafts(list, fs, null, '', 'updated', pins);
  assert.deepEqual(top.shown.map((d) => d.id), ['c', 'd', 'b']);
  assert.equal(top.counts.get('f'), 1);
  assert.deepEqual(visibleDrafts(list, fs, 'f', ' ', 'updated', pins).shown, [list[0]]);
  assert.deepEqual(visibleDrafts(list, fs, 'gone', '', 'updated', pins).shown, top.shown);
  assert.deepEqual(visibleDrafts(list, fs, 'f', ' viDEo ', 'created', pins).shown.map((d) => d.id), ['a', 'c', 'b', 'd']);
  assert.deepEqual(visibleDrafts(list, fs, 'f', 'video b', 'created', pins).shown, [list[1]]);
  assert.deepEqual(readPins('a'), new Set());
});

test('范围从可见锚点向前或向后选择，过滤已隐藏项，取消最后一项后恢复单击', () => {
  const ids = ['d', 'a', 'c', 'b'];
  assert.deepEqual(toggleDraft(ids, ['b', 'gone'], 'a', 'b'), ['a', 'c', 'b']);
  assert.deepEqual(toggleDraft(ids, ['a'], 'b', 'a'), ['a', 'c', 'b']);
  assert.deepEqual(toggleDraft(ids, [], 'a', 'gone'), ['a']);
  assert.deepEqual(toggleDraft(ids, ['a'], 'a'), []);
});

test('混合目录批量移动只提交实际改变的项', () => {
  assert.deepEqual(moveIds(['a', 'b', 'c'], fs, 'f'), ['b', 'c']);
  assert.deepEqual(moveIds(['a', 'b', 'c'], fs, null), ['a']);
  assert.deepEqual(moveIds(['a'], fs, 'f'), []);
});
