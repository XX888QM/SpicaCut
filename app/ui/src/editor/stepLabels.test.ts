import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { stepName } from './timeline/stepNames.ts';
import { applyLang, TABLES } from '../i18n/index.ts';

const RS = fileURLToPath(new URL('../../../../', import.meta.url));
const HAN = /[一-鿿]/;

function both(s: { label: string; op?: string; count: number }): [string, string] {
  applyLang('zh');
  const zh = stepName(s);
  applyLang('en');
  const en = stepName(s);
  applyLang('zh');
  return [zh, en];
}

test('core 的每种操作在操作记录里都有名字，中英都有', () => {
  const m = JSON.parse(readFileSync(RS + 'crates/core/ops.json', 'utf8')) as { ops: Record<string, unknown>; internal: string[] };
  const ops = Object.keys(m.ops).filter((o) => !m.internal.includes(o));
  assert.ok(ops.length >= 40, `ops.json 只读到 ${ops.length} 种操作`);
  const [fallZh, fallEn] = both({ label: 'x', op: '没有这种操作', count: 1 });
  const bad = ops.flatMap((op) => {
    const [zh, en] = both({ label: op, op, count: 1 });
    const [zh3, en3] = both({ label: `${op} 等 3 步`, op, count: 3 });
    const why = [
      (zh === op || zh === fallZh || !HAN.test(zh)) && `中文「${zh}」`,
      (en === op || en === fallEn || en === zh || HAN.test(en)) && `英文「${en}」`,
      (!zh3.includes('3') || !en3.includes('3')) && `几个一批不写个数「${zh3}」「${en3}」`,
    ].filter(Boolean);
    return why.length ? [`${op}：${why.join('、')}`] : [];
  });
  assert.deepEqual(bad, [], '这几种操作在操作记录里没名字：chat/toolCard.ts 的 OPS 加一行，i18n/zh|en 加 chat.tool.op.*（英文不许跟别的重名）');
});

const DYNAMIC: Record<string, string[]> = {
  'film.rs:name': ['产品介绍', '车辆介绍', '活动促销', '口播包装'],
  'reshape.rs:task': ['美型', '识别人脸'],
  'timelines.rs:label': ['新建时间线', '复制时间线', '时间线改名', '删除时间线', '切换时间线', '调时间线顺序', '放进时间线'],
  'session.rs:label': [],
  'docs.rs:label': ['导入PDF', '导入PPT'],
};

test('engine 每个功能写进撤销记录的名字都认得出来、中英都有', () => {
  const dir = RS + 'crates/engine/src/';
  const steps = Object.entries(TABLES.zh).filter(([k]) => k.startsWith('editor.step.')).map(([, v]) => v);
  const shape = (s: string) => s.replace(/\{\w*\}/g, '{}');
  const labels: { at: string; label: string }[] = [];
  const unknown: string[] = [];
  for (const f of readdirSync(dir).filter((n) => n.endsWith('.rs'))) {
    const src = readFileSync(dir + f, 'utf8');
    const consts = Object.fromEntries([...src.matchAll(/const (\w+): &str = "([^"]+)"/g)].map((m) => [m[1]!, m[2]!]));
    for (const m of src.matchAll(/\.(?:apply|apply_noted|squash)\(/g)) {
      let i = m.index! + m[0].length, depth = 1;
      while (depth && i < src.length) { if ('([{'.includes(src[i]!)) depth++; else if (')]}'.includes(src[i]!)) depth--; i++; }
      const call = src.slice(m.index! + m[0].length, i - 1);
      let d = 0, q = false, cut = -1;
      for (let k = call.length - 1; k >= 0; k--) {
        const c = call[k]!;
        if (c === '"' && call[k - 1] !== '\\') q = !q;
        else if (!q && ')]}'.includes(c)) d++;
        else if (!q && '([{'.includes(c)) d--;
        else if (!q && !d && c === ',') { cut = k; break; }
      }
      if (cut < 0) continue;
      const last = call.slice(cut + 1).trim().replace(/^&/, '');
      const line = src.slice(0, m.index!).split('\n').length;
      const at = `${f}:${line}`;
      const lits = [...last.matchAll(/"([^"]*)"/g)].map((x) => x[1]!).filter((x) => HAN.test(x));
      const fmt = /^format!\("([^"]*)"/.exec(last)?.[1];
      if (fmt !== undefined && DYNAMIC[`${f}:${fmt}`]) {
        DYNAMIC[`${f}:${fmt}`]!.forEach((label) => labels.push({ at, label }));
      } else if (fmt !== undefined) {
        if (!steps.some((s) => shape(s) === shape(fmt))) unknown.push(`${at}：format!("${fmt}") 跟哪个 editor.step.* 都不是一个样子`);
        else labels.push({ at, label: fmt.replace(/\{\w*\}/g, '某某') });
      } else if (lits.length) {
        lits.forEach((label) => labels.push({ at, label }));
      } else if (/^\w+$/.test(last) && consts[last]) {
        labels.push({ at, label: consts[last]! });
      } else if (/^\w+$/.test(last) && DYNAMIC[`${f}:${last}`]) {
        DYNAMIC[`${f}:${last}`]!.forEach((label) => labels.push({ at, label }));
      } else {
        unknown.push(`${at}：${last}`);
      }
    }
  }
  assert.ok(labels.length >= 50, `只认出 ${labels.length} 句，扫法坏了？`);
  assert.deepEqual(unknown, [], '这几处撤销记录的名字测试认不出：写成字面量，或在 stepLabels.test.ts 的 DYNAMIC 里登记会是哪几句');
  const bad = labels.filter(({ label }) => { const [zh, en] = both({ label, count: 1 }); return zh !== label || en === label || HAN.test(en.replace(/「[^」]*」|“[^”]*”/g, '')); })
    .map(({ at, label }) => `${at}「${label}」`);
  assert.deepEqual(bad, [], '这几句在操作记录里没有英文（或中文被改了字）：i18n/zh|en/editor.ts 加 editor.step.*，中文照 engine 的原话一个字不改');
});
