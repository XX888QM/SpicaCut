import { test } from 'node:test';
import assert from 'node:assert/strict';
import { applyLang, EN_PARTS, langFor, t, TABLES, ZH_PARTS, type Key } from './index.ts';

test('每条中文都有英文', () => {
  const missing = (Object.keys(TABLES.zh) as Key[]).filter((k) => !TABLES.en[k]?.trim());
  assert.deepEqual(missing, [], `这些键缺英文（界面上会显示中文）：在 i18n/en/<块>.ts 补上`);
});

test('键以所在那块的名字开头，两块之间不重名', () => {
  const seen = new Map<string, string>();
  const bad: string[] = [];
  for (const [part, words] of Object.entries(ZH_PARTS)) {
    for (const k of Object.keys(words)) {
      if (!k.startsWith(`${part}.`)) bad.push(`zh/${part}.ts 的「${k}」要以 ${part}. 开头`);
      if (seen.has(k)) bad.push(`「${k}」在 ${seen.get(k)} 和 ${part} 里都有`);
      seen.set(k, part);
    }
  }
  assert.deepEqual(bad, []);
});

test('{占位} 中英文一样', () => {
  const slots = (s: string) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort().join(',');
  const bad: string[] = [];
  for (const [part, words] of Object.entries(ZH_PARTS)) {
    const en = EN_PARTS[part as keyof typeof ZH_PARTS];
    for (const [k, zh] of Object.entries(words) as [string, string][]) {
      if (en[k] !== undefined && slots(zh) !== slots(en[k]!)) bad.push(`${k}：中文 {${slots(zh)}}，英文 {${slots(en[k]!)}}`);
    }
  }
  assert.deepEqual(bad, []);
});

test('t()：按语言取、换占位、缺英文回中文、不认的键原样', () => {
  applyLang('zh');
  assert.equal(t('common.when.minutesAgo', { n: 5 }), '5分钟前');
  applyLang('en');
  assert.equal(t('common.when.minutesAgo', { n: 5 }), '5 min ago');
  const en = TABLES.en as Record<string, string | undefined>;
  const keep = en['common.ok'];
  delete en['common.ok'];
  assert.equal(t('common.ok'), '好');
  en['common.ok'] = keep;
  assert.equal(t('nope.key' as Key), 'nope.key');
  assert.equal(t('common.when.today', {}), 'Today {time}');
  applyLang('zh');
});

test('跟随系统：zh 开头是中文，en 开头或别的是英文，取第一个认得的', () => {
  assert.equal(langFor(['zh-Hans-CN', 'en-US']), 'zh');
  assert.equal(langFor(['en-GB', 'zh-CN']), 'en');
  assert.equal(langFor(['ja-JP', 'zh-TW']), 'zh');
  assert.equal(langFor(['fr-FR']), 'en');
  assert.equal(langFor([]), 'en');
});
