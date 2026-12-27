import { test } from 'node:test';
import assert from 'node:assert/strict';
import { TABLES } from './index.ts';

const CN: Record<string, number> = { 一: 1, 二: 2, 两: 2, 三: 3, 四: 4, 五: 5, 六: 6, 七: 7, 八: 8, 九: 9, 十: 10 };
function numbers(s: string, zh: boolean): Set<string> {
  const plain = s.replace(/\{\w+\}/g, '');
  const out = new Set(plain.match(/\d+(?:\.\d+)?/g) ?? []);
  if (zh) for (const m of plain.matchAll(/([一二两三四五六七八九十])(成)?/g)) out.add(String(CN[m[1]!]! * (m[2] ? 10 : 1)));
  return out;
}
const keys = (s: string) => (s.match(/[⌘⌥⇧⌃]+[A-Z0-9]?/g) ?? []).sort().join(' ');

test('英文里的数中文里都有、快捷键中英一样', () => {
  const zh = TABLES.zh as Record<string, string>, en = TABLES.en as Record<string, string>;
  const bad: string[] = [];
  for (const [k, z] of Object.entries(zh)) {
    const e = en[k];
    if (!e) continue;
    const have = numbers(z, true), extra = [...numbers(e, false)].filter((n) => !have.has(n) && !have.has(String(Number(n))));
    if (extra.length) bad.push(`${k}：英文多了 ${extra.join('、')}（「${z}」/「${e}」）`);
    if (keys(z) !== keys(e)) bad.push(`${k}：快捷键不一样 ${keys(z) || '没有'} / ${keys(e) || '没有'}`);
  }
  assert.ok(Object.keys(zh).length > 1000, '读到的条目太少');
  assert.deepEqual(bad, [], '英文跟中文对不上（数或快捷键），多半是英文写错了');
});

test('关卡自检：数和快捷键写错抓得到，汉字写的数不误报', () => {
  assert.deepEqual([...numbers('最多放大到 5 倍，慢四成', true)].sort(), ['40', '5']);
  assert.ok(![...numbers('Up to 50x', false)].every((n) => numbers('最多放大到 5 倍', true).has(n)));
  assert.notEqual(keys('按 ⌘B 分割'), keys('Press ⌘K to split'));
  assert.equal(keys('⌘ 或 ⌥ 点线'), keys('⌘- or ⌥-click'));
});
