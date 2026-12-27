import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { stepName } from './stepNames.ts';
import { applyLang, TABLES } from '../../i18n/index.ts';

const ENGINE = fileURLToPath(new URL('../../../../../crates/engine/src/', import.meta.url));

function engineLabels(): string[] {
  const out = new Set<string>();
  for (const f of readdirSync(ENGINE).filter((n) => n.endsWith('.rs'))) {
    const src = readFileSync(ENGINE + f, 'utf8');
    for (const m of src.matchAll(/\.(?:apply|apply_noted|squash)\(/g)) {
      let i = m.index! + m[0].length, depth = 1;
      while (depth && i < src.length) { if (src[i] === '(') depth++; else if (src[i] === ')') depth--; i++; }
      const call = src.slice(m.index! + m[0].length, i - 1);
      const last = call.slice(call.lastIndexOf(',') + 1);
      for (const s of last.matchAll(/"([^"]*[一-鿿][^"]*)"/g)) if (!/^format!|\{/.test(s[1]!)) out.add(s[1]!);
    }
    for (const s of src.matchAll(/\}?, "([^"]*[一-鿿][^"]*)"\),?\s*$/gm)) if (f === 'timelines.rs') out.add(s[1]!);
    for (const s of src.matchAll(/const TASK: &str = "([^"]+)"/g)) out.add(s[1]!);
  }
  return [...out];
}

test('engine 写进撤销记录的每句话都起了名、中英都有', () => {
  const labels = engineLabels();
  assert.ok(labels.length >= 40, `只找到 ${labels.length} 句，扫法坏了？${labels.join('、')}`);
  applyLang('en');
  const missing = labels.filter((l) => stepName({ label: l, count: 1 }) === l);
  applyLang('zh');
  assert.deepEqual(missing, [], '这几句没有 editor.step.*（或者没英文）：加到 i18n/zh|en/editor.ts，中文照 engine 的原话一个字不改');
  for (const l of labels) assert.equal(stepName({ label: l, count: 1 }), l, '中文界面上就是 engine 的原话');
  const keys = Object.keys(TABLES.zh).filter((k) => k.startsWith('editor.step.'));
  assert.ok(keys.every((k) => TABLES.en[k as keyof typeof TABLES.en]), '有 editor.step.* 没英文');
});

test('界面发的：按操作名起名，几个操作写 ×N；带名字的、对不上的', () => {
  applyLang('zh');
  assert.equal(stepName({ label: 'split', op: 'split', count: 1 }), '分割');
  assert.equal(stepName({ label: 'edit_cue', op: 'edit_cue', count: 1 }), '改字幕');
  assert.equal(stepName({ label: 'set 等 3 步', op: 'set', count: 3 }), '改属性 ×3');
  assert.equal(stepName({ label: 'slip', op: 'slip', count: 1 }), '重选片段');
  assert.equal(stepName({ label: '一键成片', count: 1 }), '一键成片');
  assert.equal(stepName({ label: '套模板「开业」', count: 1 }), '套模板「开业」');
  assert.equal(stepName({ label: '以后新加的功能', count: 1 }), '以后新加的功能');
  applyLang('en');
  assert.equal(stepName({ label: 'split', op: 'split', count: 1 }), 'Split');
  assert.equal(stepName({ label: 'set 等 3 步', op: 'set', count: 3 }), 'Edit property ×3'.replace('Edit property', stepName({ label: 'set', op: 'set', count: 1 })));
  assert.equal(stepName({ label: '一键成片', count: 1 }), 'Auto video');
  assert.equal(stepName({ label: '套模板「开业」', count: 1 }), 'Apply template “开业”');
  applyLang('zh');
});

test('按真做的事起的名字：每个都有中英文，拖音量点不再是「去关键帧 ×2」', async () => {
  const { DONE } = await import('./stepNames.ts');
  const shell = readFileSync(fileURLToPath(new URL('../../../../src-tauri/src/steps.rs', import.meta.url)), 'utf8');
  const named = [...shell.matchAll(/"([a-z_]+)"\.into\(\)|format!\("\{w\}_(volume_point|keyframe)"\)/g)].length;
  assert.ok(named >= 5, 'steps.rs 的 label_of 扫不到了？');
  for (const op of ['move_keyframe', 'change_keyframe', 'add_volume_point', 'change_volume_point', 'move_volume_point', 'remove_volume_point', 'set_volume', 'mute_clip', 'unmute_clip', 'set_fade', 'rename_clip']) {
    assert.ok(DONE[op], `${op} 没起名`);
    assert.ok(shell.includes(op.replace(/_(volume_point|keyframe)$/, '')), `steps.rs 里没有 ${op}`);
  }
  applyLang('zh');
  assert.equal(stepName({ label: 'move_volume_point', op: 'move_volume_point', count: 1 }), '挪音量点');
  assert.equal(stepName({ label: 'change_volume_point 等 2 步', op: 'change_volume_point', count: 2 }), '改音量点 ×2');
  assert.equal(stepName({ label: 'mute_clip', op: 'mute_clip', count: 1 }), '静音');
  applyLang('en');
  assert.equal(stepName({ label: 'move_volume_point', op: 'move_volume_point', count: 1 }), 'Move volume point');
  applyLang('zh');
});
