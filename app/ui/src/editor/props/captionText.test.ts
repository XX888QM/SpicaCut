import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { charAt, count, heightOfY, LANGS, MIXED, placeAt, placeOf, runValue, shiftRuns, styleRuns, splitWords, spokenLines, yOfHeight } from './captionText.ts';

test('挑几个字单独改：改、并、去掉、读出来', () => {
  let r = styleRuns([], 7, 4, 7, { color: '#FF0000' });
  assert.deepEqual(r, [{ from: 4, to: 7, color: '#FF0000' }]);
  r = styleRuns(r, 7, 5, 6, { size: 1.5 });
  assert.deepEqual(r, [{ from: 4, to: 5, color: '#FF0000' }, { from: 5, to: 6, color: '#FF0000', size: 1.5 }, { from: 6, to: 7, color: '#FF0000' }]);
  assert.equal(runValue(r, 7, 4, 7, 'color'), '#FF0000');
  assert.equal(runValue(r, 7, 4, 7, 'size'), MIXED);
  assert.equal(runValue(r, 7, 0, 2, 'color'), undefined, '没改过的跟整段');
  r = styleRuns(r, 7, 0, 7, { size: null });
  assert.deepEqual(r, [{ from: 4, to: 7, color: '#FF0000' }]);
  assert.deepEqual(styleRuns(r, 7, 0, 7, { color: null }), []);
  assert.deepEqual(styleRuns([], 3, 1, 9, { weight: 700 }), [{ from: 1, to: 3, weight: 700 }]);
});

test('改了字：前后没动的跟着挪', () => {
  const r = [{ from: 0, to: 2, color: '#FF0000' }, { from: 4, to: 7, size: 1.5 }];
  assert.deepEqual(shiftRuns(r, '新店开业大酬宾', '新店今天开业大酬宾'), [{ from: 0, to: 2, color: '#FF0000' }, { from: 6, to: 9, size: 1.5 }]);
  assert.deepEqual(shiftRuns(r, '新店开业大酬宾', '店开业大酬宾'), [{ from: 0, to: 1, color: '#FF0000' }, { from: 3, to: 6, size: 1.5 }]);
  assert.equal(count('好😀好'), 3);
  assert.equal(charAt('好😀好', 3), 2);
});

test('字幕上中下：跟文字引擎 Place::center_y 一样', () => {
  const rs = readFileSync(new URL('../../../../../crates/render-text/src/caption.rs', import.meta.url), 'utf8');
  const at = (place: string, tall: boolean) => Number(new RegExp(`\\(Place::${place}, ${tall}\\) => ([0-9.]+)`).exec(rs)?.[1]);
  for (const tall of [true, false]) {
    const [w, h] = tall ? [1080, 1920] : [1920, 1080];
    assert.equal(placeAt('top', w, h), at('Top', tall), `上（${tall ? '竖' : '横'}屏）`);
    assert.equal(placeAt('bottom', w, h), at('Bottom', tall), `下（${tall ? '竖' : '横'}屏）`);
  }
  assert.ok(/\(Place::Middle, _\) => 0\.5/.test(rs));
  assert.equal(placeAt('middle', 1080, 1920), 0.5);
  assert.equal(yOfHeight(50, 1920), 0);
  assert.equal(yOfHeight(72, 1920), Math.round(0.22 * 1920));
  assert.equal(heightOfY(yOfHeight(18, 1920), 1920), 18);
  assert.equal(placeOf(yOfHeight(72, 1920), 1080, 1920), 'bottom');
  assert.equal(placeOf(0.3 * 1920, 1080, 1920), null, '新字幕轨默认在 80%，不是三个里的哪个');
});

test('翻译的 16 种语言跟 engine（talk 的 LANGS）一样', () => {
  const rs = readFileSync(new URL('../../../../../crates/talk/src/two.rs', import.meta.url), 'utf8');
  const rows = [...rs.matchAll(/\("([a-zA-Z-]+)", "[^"]+", "[^"]+", "([^"]+)"\)/g)].map((m) => [m[1], m[2]]);
  assert.equal(rows.length, 16);
  assert.deepEqual(LANGS, rows);
});

test('光标拆行保留两侧逐字时间、第二行和偏移，一次提交且不动旁边片段', () => {
  const words = [{ text: '你好', start: 80, end: 200 }, { text: '云鑫', start: 280, end: 410 }];
  const clip = { id: 'a', start: 1000, src_in: 80, src_out: 450, source: { type: 'cue' as const, text: '你好云鑫', words, second: 'HIYX' } };
  assert.deepEqual(splitWords(clip, 't', clip.source.text, 2, 30, 'b'), [
    { op: 'trim', clip: 'a', edge: 'end', to: 1200, ripple: false },
    { op: 'edit_cue', clip: 'a', text: '你好', words: words.slice(0, 1), second: 'HI' },
    { op: 'add_clip', track: 't', clip: { ...clip, id: 'b', start: 1200, src_in: 280, source: { type: 'cue', text: '云鑫', words: words.slice(1), second: 'YX' } } },
  ]);
  assert.deepEqual(splitWords(clip, 't', '你好', 2, 30, 'b'), []);
  assert.deepEqual(splitWords({ ...clip, link: 'group' }, 't', '你好', 1, 30, 'b'), []);
  assert.deepEqual(splitWords(clip, 't', '😀好', 2, 30, 'b')[0], { op: 'trim', clip: 'a', edge: 'end', to: 1185, ripple: false });
});

test('多选朗读按片头顺序，从第一条开始，不念空字和视频名', () => {
  const base = { id: 'c', start: 30, src_in: 0, src_out: 100 };
  assert.deepEqual(spokenLines([
    { ...base, source: { type: 'cue', text: '第二句' } },
    { ...base, start: 10, source: { type: 'text', text: '第一句' } },
    { ...base, start: 0, source: { type: 'video', path: 'a' } },
    { ...base, start: 1, source: { type: 'cue', text: '  ' } },
  ]), { at: 10, text: '第一句\n第二句' });
});
