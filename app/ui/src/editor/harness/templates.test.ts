import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';
import { recording } from './sources.ts';
import { opsToAdd } from '../../lib/ops.ts';
import { checkOp } from './contract.ts';
import { TEMPLATE_ITEMS, TEXT_ITEMS, WORD_ART_ITEMS } from './template-items.gen.ts';

const DIALOG = recording('template-dialog.json');

test('对话框拼的 fill：opsToAdd 写成的操作合 core 的写法，录下来给真 core + 模板模块套', () => {
  const rec = JSON.parse(readFileSync(DIALOG, 'utf8')) as { sources: unknown; normal: { template: string; picks: string[]; fill: never }[] };
  assert.ok(rec.normal.length >= 3, '对话框录到的模板太少：先跑 npx playwright test template-dialog（recheck.sh 第 ③ 步）');
  const project = { version: 1, stage: { width: 1080, height: 1920 }, settings: { magnet: true, linkage: true }, tracks: [{ id: 'tM', kind: 'video', main: true, clips: [] }] } as never;
  const records: { template: string; picks?: string[]; fill: unknown; ops: unknown[] }[] = rec.normal.map(({ template, picks, fill }, i) => {
    const item = TEMPLATE_ITEMS.find((x) => x.ref === template);
    assert.ok(item, `模板表里没有 ${template}`);
    const ops = opsToAdd(project, { from: 'library', item: item as never }, i * 20_000_000, () => `new${i}`, fill);
    for (const op of ops) assert.equal(checkOp(project, op), null, JSON.stringify(op));
    return { template, picks, fill, ops };
  });
  const text = TEXT_ITEMS[0]!;
  const ops = opsToAdd(project, { from: 'library', item: text as never }, 200_000_000, () => 'newText');
  for (const op of ops) assert.equal(checkOp(project, op), null, JSON.stringify(op));
  records.push({ template: text.ref, fill: null, ops });
  const wordArt = WORD_ART_ITEMS.map((it, i) => {
    const o = opsToAdd(project, { from: 'library', item: it as never }, 300_000_000 + i * 10_000_000, () => `newArt${i}`);
    for (const op of o) assert.equal(checkOp(project, op), null, JSON.stringify(op));
    return { ref: it.ref, ops: o };
  });
  assert.ok(wordArt.length >= 8, `花字只有 ${wordArt.length} 个`);
  writeFileSync(recording('templates.json'), JSON.stringify({ note: '「使用模板」对话框点出来的 fill 走 opsToAdd（templates.test.ts 生成）；contract 的 tests/templates.rs 在真 core 上放、用模板模块套；word_art：文本页每个花字走 opsToAdd，在真 core 放好、真画', sources: rec.sources, project, records, word_art: wordArt }, null, 1));
});
