import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { TABLES } from './index.ts';

const KNOWN: Record<string, string> = {};

const zh = TABLES.zh as Record<string, string>;
const en = TABLES.en as Record<string, string | undefined>;
const allow = new Map(
  readFileSync(join(import.meta.dirname, 'english-same-allow.txt'), 'utf8')
    .split('\n')
    .filter((l) => l.trim() && !l.startsWith('#'))
    .map((l) => l.split('|').map((x) => x.trim()))
    .map(([label, keys, why]) => [`${label!.toLowerCase()} | ${keys!.split(/\s+/).sort().join(' ')}`, why ?? ''] as const),
);

function same(keys: string[]): Map<string, string[]> {
  const by = new Map<string, string[]>();
  for (const k of keys) {
    const e = en[k]?.trim().toLowerCase();
    if (e) by.set(e, [...(by.get(e) ?? []), k]);
  }
  return new Map([...by].filter(([, ks]) => ks.length > 1));
}

function judge(found: [label: string, keys: string[]][]) {
  const bad: string[] = [];
  const known: string[] = [];
  for (const [label, keys] of found) {
    const id = `${label} | ${[...keys].sort().join(' ')}`;
    const show = `"${en[keys[0]!]}" ← ${keys.map((k) => `${k}「${zh[k]}」`).join(' / ')}`;
    if (KNOWN[id]) known.push(`${show}：${KNOWN[id]}`);
    else if (!allow.has(id)) bad.push(show);
  }
  known.forEach((k) => console.log(`已知没过 英文重名 ${k}`));
  return bad;
}

test('同一处（同一个菜单、工具条、面板）两个键英文不重名', () => {
  const groups = new Map<string, string[]>();
  for (const k of Object.keys(zh)) groups.set(k.split('.').slice(0, -1).join('.'), [...(groups.get(k.split('.').slice(0, -1).join('.')) ?? []), k]);
  const found = [...groups.values()].flatMap((ks) => [...same(ks)]);
  assert.deepEqual(judge(found), [], '同一处英文重名：真不对就改英文；查过没问题写进 english-same-allow.txt');
});

test('中文不一样的，英文不重名', () => {
  const found = [...same(Object.keys(zh))].filter(([, ks]) => new Set(ks.map((k) => zh[k])).size > 1);
  assert.deepEqual(judge(found), [], '中文不同、英文一样：真不对就改英文；查过没问题写进 english-same-allow.txt');
});

test('KNOWN 和 allow 里的都还在（改好了、键没了要拿掉）', () => {
  const all = [...same(Object.keys(zh))].map(([label, ks]) => [label, ks] as const);
  const groups = new Map<string, string[]>();
  for (const k of Object.keys(zh)) groups.set(k.split('.').slice(0, -1).join('.'), [...(groups.get(k.split('.').slice(0, -1).join('.')) ?? []), k]);
  const local = [...groups.values()].flatMap((ks) => [...same(ks)]);
  const ids = new Set([...all, ...local].map(([label, ks]) => `${label} | ${[...ks].sort().join(' ')}`));
  const stale = [...Object.keys(KNOWN), ...allow.keys()].filter((id) => !ids.has(id));
  assert.deepEqual(stale, [], '这几条已经不重名了（或者键变了），从 KNOWN / english-same-allow.txt 拿掉');
});
