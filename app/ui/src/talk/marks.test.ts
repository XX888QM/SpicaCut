import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { cutLine, cutSummary, hits, keepLine, keepPart, markInput, marksOf, setPause, strikePart, type Mark, type TalkScript } from './marks.ts';

const load = (f: string) => JSON.parse(readFileSync(new URL(`./fixtures/${f}`, import.meta.url), 'utf8')) as { lines: string[]; data: TalkScript };
const marked = load('talk-read-marked.json').data;
const fresh = load('talk-listen.json').data;
const KINDS = ['retake', 'false_start', 'misspeak', 'stutter', 'filler', 'aside', 'pause'];

test('真 engine 的稿子形状：talk-read 回的字段都在', () => {
  for (const s of [marked, fresh]) {
    assert.equal(s.state, 'ready');
    assert.equal(typeof s.src, 'string');
    for (const k of ['head', 'length', 'cut', 'places', 'at'] as const) assert.equal(typeof s[k], 'number', k);
    for (const l of s.lines) {
      assert.ok(l.parts.length && l.parts.every((p) => typeof p.text === 'string' && typeof p.cut === 'boolean'));
      assert.equal(l.parts.map((p) => p.text).join(''), l.text, '各段连起来就是整句');
      assert.ok(Array.isArray(l.why) && Array.isArray(l.clues));
    }
  }
  assert.ok(marked.cuts.every((c) => KINDS.includes(c.kind)), 'kind 是 engine 认的那几个');
  const none = load('talk-read-none.json').data as unknown as { state: string; src: string };
  assert.equal(none.state, 'none', '没听过时 talk-read 不报错，回 state none');
  assert.equal(typeof none.src, 'string');
});

test('没标过的稿子：一刀都没有', () => {
  assert.deepEqual(marksOf(fresh), []);
  assert.deepEqual(markInput(fresh.src, []), { clip: fresh.src, clear: true }, '空的不能发空 cuts（engine 会按规则重标），发 clear');
});

test('规则标过的稿子 → 一份完整标记：整句的、一截的、停顿的都在', () => {
  const m = marksOf(marked);
  const of = (line: number) => m.filter((x) => x.line === line);
  assert.deepEqual(of(2), [{ line: 2, kind: 'retake', reason: '重说，留第3行' }], '整句重说：不带 quote');
  assert.deepEqual(of(4), [{ line: 4, kind: 'filler', reason: '只有语气词「呃」' }]);
  assert.deepEqual(of(6), [
    { line: 6, quote: '我们的', occurrence: 1, kind: 'stutter', reason: '重复「我们的」' },
    { line: 6, kind: 'pause', reason: '停顿太长', keep: 0.7 },
  ]);
  assert.deepEqual(of(7)[0], { line: 7, quote: '花圃共有三十六盆不对', occurrence: 1, kind: 'misspeak', reason: '改口，留「花圃共有三十二盆」' });
  assert.equal(of(8).length, 2);
  assert.equal(m.filter((x) => x.kind !== 'pause').length, 5);
  for (const x of m) assert.ok(KINDS.includes(x.kind));
});

test('点红字留下：只少那一刀，别的原样', () => {
  const m = keepPart(marked, 6, 0);
  assert.equal(m.find((x) => x.line === 6 && x.kind !== 'pause'), undefined);
  assert.ok(m.find((x) => x.line === 6 && x.kind === 'pause'), '后面的停顿还压着');
  assert.equal(m.length, marksOf(marked).length - 1);
});

test('整句划掉 / 整句留下', () => {
  const cut = cutLine(marked, 1);
  assert.deepEqual(cut.find((x) => x.line === 1), { line: 1, kind: 'aside', reason: '手动划掉' });
  const partly = cutLine(marked, 7);
  assert.deepEqual(partly.filter((x) => x.line === 7), [{ line: 7, kind: 'aside', reason: '手动划掉' }], '原来划了一截的，换成整句');
  assert.deepEqual(keepLine(marked, 7).filter((x) => x.line === 7), []);
});

test('停顿压短、不压；0 是开头', () => {
  assert.equal(setPause(marked, 6, null).find((x) => x.line === 6 && x.kind === 'pause'), undefined);
  assert.deepEqual(setPause(fresh, 2, 0.7), [{ line: 2, kind: 'pause', reason: '停顿太长', keep: 0.7 }]);
  assert.deepEqual(setPause(fresh, 0, 0.7), [{ line: 0, kind: 'pause', reason: '开头空着', keep: 0.7 }]);
});

test('同样的字出现几次：跟 engine 的 find_quote 一样不重叠地数', () => {
  assert.deepEqual(hits('我们的我们的花', '我们的'), [0, 3]);
  assert.deepEqual(hits('啊啊啊', '啊啊'), [0]);
  const s: TalkScript = { ...fresh, cuts: [], lines: [{ ...fresh.lines[0]!, line: 1, text: '对对对，好', parts: [{ text: '对', cut: false }, { text: '对', cut: true }, { text: '对，好', cut: false }] }] };
  assert.deepEqual(marksOf(s), [{ line: 1, quote: '对', occurrence: 2, kind: 'aside', reason: '手动划掉' }] satisfies Mark[]);
});

test('剪完的小结', () => {
  assert.equal(cutSummary({ cuts: 6, seconds: 11.58 }), '剪掉 6 处，片子短了 11.6 秒');
});

test('在一句里划几个字（第八波 M5）：找对是第几处，加在原来的标记上', () => {
  const l = fresh.lines[0]!;
  const chars = [...l.text];
  const at = chars.findIndex((c, i) => i > 0 && /\p{Script=Han}/u.test(c) && /\p{Script=Han}/u.test(chars[i + 1] ?? ''));
  const before = chars.slice(0, at).join(''), picked = chars.slice(at, at + 2).join('');
  const m = strikePart(fresh, l.line, before, picked)!;
  assert.equal(m.length, 1);
  assert.equal(m[0]!.quote, picked);
  assert.equal(m[0]!.occurrence, 1);
  assert.deepEqual(markInput(fresh.src, m).cuts, m, '发给 talk-mark 的就是这一刀');
  const s: TalkScript = { ...fresh, cuts: [], lines: [{ ...l, line: 1, text: '我们的，我们的花', parts: [{ text: '我们的，我们的花', cut: false }] }] };
  assert.deepEqual(strikePart(s, 1, '我们的，', '我们的'), [{ line: 1, quote: '我们的', occurrence: 2, kind: 'aside', reason: '手动划掉' }]);
  assert.deepEqual(strikePart(s, 1, '', '我们的，'), [{ line: 1, quote: '我们的', occurrence: 1, kind: 'aside', reason: '手动划掉' }]);
  const more = strikePart(marked, 1, '', [...marked.lines[0]!.text].slice(0, 2).join(''))!;
  assert.equal(more.length, marksOf(marked).length + 1);
  assert.equal(strikePart(s, 1, '', '，'), null);
  assert.equal(strikePart(s, 1, '我', '我们的'), null, '选区对不上时不能错剪前面同样的字');
  assert.equal(strikePart(s, 1, '', '没有的字'), null);
});
