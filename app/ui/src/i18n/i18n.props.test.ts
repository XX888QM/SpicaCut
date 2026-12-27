import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { applyLang, currentLang, EN_PARTS, fmtDate, fmtNum, isLangChoice, langFor, LOCALE, resolveLang, t, TABLES, ZH_PARTS, type Key, type Lang } from './index.ts';

function rng(seed: number) { let x = (seed | 0) || 1; return () => { x ^= x << 13; x ^= x >>> 17; x ^= x << 5; return (x >>> 0) / 4294967296; }; }
const int = (r: () => number, lo: number, hi: number) => lo + Math.floor(r() * (hi - lo + 1));
const pick = <T,>(r: () => number, xs: readonly T[]): T => xs[Math.floor(r() * xs.length)]!;
const zh = TABLES.zh as Record<string, string>;
const en = TABLES.en as Record<string, string | undefined>;
const KEYS = Object.keys(zh) as Key[];
const slots = (s: string) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]!);

test('字典：英文的键都在中文里（没有孤儿）、每条中文有英文、值不是空白（除了专门的分隔符）、没有落单的花括号', () => {
  assert.ok(KEYS.length > 3000, `只读到 ${KEYS.length} 条`);
  const orphan = Object.keys(en).filter((k) => !(k in zh));
  assert.deepEqual(orphan, [], '英文里有中文没有的键');
  const stray = (s: string) => /[{}]/.test(s.replace(/\{\w+\}/g, ''));
  for (const k of KEYS) {
    const z = zh[k]!, e = en[k];
    assert.ok(typeof e === 'string' && e.length > 0, `${k} 缺英文`);
    if (!/(^|\.)sep$|Sep$/.test(k) && !/^editor\.(readout|notes)\./.test(k) && !/^settings\.about\.customer$/.test(k) && !/Unit$|\.(copy|insert)$/.test(k)) assert.ok(z.trim() !== '' && e!.trim() !== '', `${k} 是空白`);
    assert.ok(!stray(z), `${k} 中文有落单的花括号：${z}`);
    assert.ok(!stray(e!), `${k} 英文有落单的花括号：${e}`);
  }
});

test('字典：同一个键中英的 {占位} 个数和名字一样；英文里除了品牌名和语言名，不剩中文', () => {
  const cjk = /[\u3400-\u9fff\u3000-\u303f]/;
  for (const k of KEYS) {
    assert.deepEqual(slots(zh[k]!).sort(), slots(en[k]!).sort(), `${k}：占位对不上`);
    const rest = en[k]!.replace(/中文|素材/g, '');
    assert.ok(!cjk.test(rest), `${k}：英文里剩中文：${en[k]}`);
  }
});

test('字典分块：每块的键以块名开头、块之间不重名、英文块的键集合跟中文块一模一样', () => {
  const seen = new Set<string>();
  for (const part of Object.keys(ZH_PARTS) as (keyof typeof ZH_PARTS)[]) {
    const a = Object.keys(ZH_PARTS[part]), b = Object.keys(EN_PARTS[part]);
    assert.deepEqual([...a].sort(), [...b].sort(), `${part} 中英键不一样`);
    for (const k of a) { assert.ok(k.startsWith(`${part}.`), k); assert.ok(!seen.has(k), `重名 ${k}`); seen.add(k); }
  }
  assert.equal(seen.size, KEYS.length);
});

test('t() 换字：给全了就一个 {x} 都不剩；值里带 $& $1 {n} 等怪字符原样放进去不二次替换；没给的原样留着；多余的参数被忽略', () => {
  const r = rng(2024);
  const NASTY = ['$&', '$1', '$$', '{n}', '{', '}', '\\', '', '0', '中文', 'a b', '<b>', "'", '%s', '$`', "$'"];
  const withSlots = KEYS.filter((k) => slots(zh[k]!).length);
  assert.ok(withSlots.length > 300);
  for (const lang of ['zh', 'en'] as const) {
    applyLang(lang);
    for (let i = 0; i < 20000; i++) {
      const k = pick(r, withSlots), names = [...new Set(slots(zh[k]!))];
      const params: Record<string, string | number> = {};
      const sentinels: Record<string, string> = {};
      for (const n of names) { const v = r() < 0.3 ? int(r, -5, 99999) : pick(r, NASTY); params[n] = v; sentinels[n] = String(v); }
      if (r() < 0.3) params.extra_unused = 'zzz';
      const out = t(k, params);
      const tpl = (lang === 'en' ? en[k] : zh[k])!;
      let want = '', last = 0;
      for (const m of tpl.matchAll(/\{(\w+)\}/g)) { want += tpl.slice(last, m.index) + sentinels[m[1]!]; last = m.index! + m[0].length; }
      want += tpl.slice(last);
      assert.equal(out, want, `${lang} ${k} params=${JSON.stringify(params)}`);
      if (names.length >= 1) {
        const miss = names[0]!, rest = { ...params }; delete rest[miss];
        assert.ok(t(k, rest).includes(`{${miss}}`), `${k} 少给 ${miss} 该原样留着`);
      }
    }
    for (const k of withSlots.slice(0, 200)) assert.equal(t(k), lang === 'en' ? en[k] : zh[k]);
  }
  applyLang('zh');
});

test('t()：英文缺了回中文、中文也没有回键本身（不带参数和带参数都一样）；换语言后立刻生效', () => {
  const r = rng(6);
  const saved: [string, string | undefined][] = [];
  try {
    applyLang('en');
    for (let i = 0; i < 300; i++) {
      const k = pick(r, KEYS);
      saved.push([k, en[k]]);
      delete en[k];
      assert.equal(t(k), zh[k], `${k} 英文缺了该回中文`);
      en[k] = saved.pop()![1];
    }
    for (const bad of ['nope.key', '', 'common', 'common.ok.extra', 'a.b {n}']) { assert.equal(t(bad as Key), bad); assert.equal(t(bad as Key, { n: 1 }), bad.replace(/\{n\}/g, '1')); }
    for (const k of KEYS.slice(0, 500)) { applyLang('zh'); const a = t(k); applyLang('en'); const b = t(k); assert.equal(a, zh[k]); assert.equal(b, en[k]); }
  } finally { for (const [k, v] of saved) en[k] = v; applyLang('zh'); }
});

test('B078 英文重名：同一处（键去掉最后一段）两个键英文不能一样；中文不同的键英文也不能一样；例外只能是白名单里写了理由的', () => {
  const allow = new Map(readFileSync(join(import.meta.dirname, 'english-same-allow.txt'), 'utf8').split('\n').filter((l) => l.trim() && !l.startsWith('#')).map((l) => l.split('|').map((x) => x.trim())).map(([label, keys, why]) => [`${label!.toLowerCase()} | ${keys!.split(/\s+/).sort().join(' ')}`, why ?? ''] as const));
  for (const [id, why] of allow) assert.ok(why.length >= 2, `白名单这条没写理由：${id}`);
  const norm = (s: string) => s.trim().toLowerCase();
  const byText = new Map<string, string[]>();
  for (const k of KEYS) { const e = norm(en[k]!); if (e) byText.set(e, [...(byText.get(e) ?? []), k]); }
  const bad: string[] = [];
  for (const [e, ks] of byText) {
    if (ks.length < 2) continue;
    const group = (k: string) => k.split('.').slice(0, -1).join('.');
    const sameGroup = new Set(ks.map(group)).size < ks.length;
    const diffZh = new Set(ks.map((k) => zh[k])).size > 1;
    const sets: string[][] = [];
    if (sameGroup) { const g = new Map<string, string[]>(); for (const k of ks) g.set(group(k), [...(g.get(group(k)) ?? []), k]); for (const v of g.values()) if (v.length > 1) sets.push(v); }
    if (diffZh) sets.push(ks);
    for (const s of sets) if (!allow.has(`${e} | ${[...s].sort().join(' ')}`)) bad.push(`"${e}" ← ${s.join(' / ')}`);
  }
  assert.deepEqual(bad, [], '英文重名且不在白名单');
});

test('跟随系统：取第一个认得的；zh 开头是中文、en 开头是英文、别的跳过，都不认是英文；大小写不敏感', () => {
  const r = rng(8);
  const TAGS = ['zh-CN', 'zh-Hans', 'ZH', 'zh_TW', 'en-US', 'EN', 'en-GB', 'ja-JP', 'fr', 'de-DE', 'xx', '', 'z', 'e'];
  for (let i = 0; i < 20000; i++) {
    const asked = Array.from({ length: int(r, 0, 5) }, () => pick(r, TAGS));
    const first = asked.find((t) => /^(zh|en)/i.test(t));
    const want: Lang = !first ? 'en' : first.toLowerCase().startsWith('zh') ? 'zh' : 'en';
    assert.equal(langFor(asked), want, JSON.stringify(asked));
  }
  for (const c of ['zh', 'en', 'system']) assert.ok(isLangChoice(c));
  for (const c of ['', 'ZH', null, undefined, 1, 'fr', {}]) assert.ok(!isLangChoice(c));
  applyLang('zh'); assert.equal(resolveLang('zh'), 'zh'); assert.equal(resolveLang('en'), 'en');
});

test('数字和日期：任何语言下不抛、不出现 NaN/Invalid/undefined；时间永远是两位:两位；千位分隔一致', () => {
  const r = rng(9);
  for (const lang of ['zh', 'en'] as const) {
    applyLang(lang);
    assert.equal(currentLang(), lang);
    for (let i = 0; i < 5000; i++) {
      const ms = int(r, 0, 4_000_000_000_000);
      for (const style of ['day', 'month-day', 'time', 'full'] as const) {
        const s = fmtDate(ms, style);
        assert.ok(s.length > 0 && !/NaN|Invalid|undefined/.test(s), `${lang} ${style} ${ms} -> ${s}`);
        if (style === 'time') assert.match(s, /^\d\d:\d\d$/, `${lang} ${ms} -> ${s}`);
      }
      const n = (r() - 0.3) * 1e9;
      assert.equal(fmtNum(n, { maximumFractionDigits: 0 }).replace(/[^\d-]/g, '').replace(/^-0$/, '0'), String(Math.round(n)).replace(/^-0$/, '0'), `${n}`);
    }
    assert.equal(LOCALE[lang].startsWith(lang), true);
  }
  applyLang('zh');
});
