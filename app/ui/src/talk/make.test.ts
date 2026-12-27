import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { FIELDS, lacking, oneClickInput, usedLine } from './make.ts';

const features = JSON.parse(readFileSync(new URL('./fixtures/feature-list.json', import.meta.url), 'utf8')) as { id: string; title: string; description: string; input: unknown; effects: string }[];
const about = (id: string) => features.find((f) => f.id === id)?.description ?? '';

test('真 feature_list 的形状：id、title、description、input、effects', () => {
  assert.ok(features.length > 10);
  for (const f of features) {
    assert.match(f.id, /^yunxin\.[a-z-]+$/);
    assert.equal(typeof f.title, 'string');
    assert.equal(typeof f.description, 'string');
    assert.ok(['read', 'write', 'spend', 'send'].includes(f.effects), f.id);
  }
});

test('界面调的功能名，真 feature_list 里都有（talk、material 两个目录里写的都算）', () => {
  const dirs = ['./', '../material/'];
  const called = new Set<string>();
  for (const d of dirs) {
    for (const f of readdirSync(new URL(d, import.meta.url))) {
      if (!/\.tsx?$/.test(f) || f.endsWith('.test.ts')) continue;
      for (const m of readFileSync(new URL(d + f, import.meta.url), 'utf8').matchAll(/'(yunxin\.[a-z]+(?:-[a-z]+)*)'/g)) called.add(m[1]!);
    }
  }
  assert.ok(called.size >= 8, [...called].join(' '));
  for (const id of called) assert.ok(about(id) || features.some((f) => f.id === id), `feature_list 里没有 ${id}`);
});

test('一键成片：发的字段名 engine 的说明里都写着', () => {
  const doc = about('yunxin.one-click') + about('yunxin.make-film');
  for (const kind of ['koubo', 'product', 'promo'] as const) {
    const vals = Object.fromEntries(FIELDS[kind].map((f) => [f.id, f.lines ? '第一条\n第二条' : '填了']));
    const input = oneClickInput(kind, vals, ['/a.jpg'], { voice: false, music: false });
    assert.equal(input.kind, kind);
    assert.ok(doc.includes(kind));
    for (const k of Object.keys(input.fields as object)) assert.ok(doc.includes(k), `${kind} 的 ${k} 说明里没有`);
    for (const f of FIELDS[kind].filter((x) => x.lines)) assert.deepEqual((input.fields as Record<string, unknown>)[f.id], ['第一条', '第二条'], '一行一条发成数组');
  }
  assert.deepEqual(oneClickInput('koubo', { title: ' ' }, [], { voice: true, music: true }), { kind: 'koubo', files: [], fields: {}, ask: false }, '空的格子不发；口播没有配音开关');
  assert.equal((oneClickInput('promo', {}, [], { voice: false, music: true }).fields as Record<string, unknown>).voice, false);
  const pick = oneClickInput('product', { name: 'x' }, [], { voice: true, music: true, shape: 'landscape', mode: 'replace' }).fields as Record<string, unknown>;
  assert.deepEqual([pick.shape, pick.mode], ['landscape', 'replace']);
  assert.match(about('yunxin.one-click'), /shape: landscape\|portrait/);
  assert.match(about('yunxin.one-click') + about('yunxin.make-film'), /replace/);
  const koubo = oneClickInput('koubo', {}, [], { voice: true, music: true, shape: 'landscape', mode: 'replace' }).fields as Record<string, unknown>;
  assert.equal(koubo.shape ?? koubo.mode, undefined);
  assert.equal((oneClickInput('promo', { title: 'x' }, [], { voice: true, music: true, shape: null, mode: '' }).fields as Record<string, unknown>).shape, undefined, '没点过横竖：不发，跟着草稿');
});

test('engine 说明里写着界面用的几个开关：one-click 的 ask:false、talk-mark 的 clear、talk-fix 的 remember、talk-script 的 dry', () => {
  assert.match(about('yunxin.one-click'), /ask: false/);
  assert.match(about('yunxin.talk-mark'), /clear: true/);
  assert.match(about('yunxin.talk-fix'), /remember: true/);
  assert.match(about('yunxin.talk-script'), /dry/);
});

test('必填：产品要产品名、促销要活动标题（engine 说明里写的必填）', () => {
  assert.equal(lacking('product', {}), '产品名');
  assert.match(about('yunxin.one-click'), /fields\.name 必填/);
  assert.equal(lacking('promo', { title: '双十二' }), '');
  assert.match(about('yunxin.one-click'), /fields\.title 必填/);
  assert.equal(lacking('koubo', {}), '');
});

test('用了哪几个、没用上哪几个', () => {
  const files = ['/x/a.jpg', '/x/b.mp4', '/x/c.png', '/x/d.jpg', '/x/e.jpg'];
  assert.equal(usedLine('promo', files, { film: { photos: files.slice(0, 4) } }, () => false), '用了 4 个：a、b、c、d；没用上 1 个：e');
  assert.equal(usedLine('product', files.slice(0, 2), null, () => false), '用了 2 个：a、b');
  assert.equal(usedLine('koubo', ['/v/口播.mp4', '/v/封面.jpg'], null, (p) => p.endsWith('.mp4')), '用了 1 个：口播；没用上 1 个：封面');
  assert.equal(usedLine('koubo', [], null, () => true), '', '时间线上的不用说');
});
