import assert from 'node:assert/strict';
import { test } from 'node:test';
import { keepStudioDraft, readStudioDraft, studioDraftKey } from './studioDraft.ts';
import { hasPrivateValue } from './publicText.ts';
import type { StudioTool } from './tools.ts';

function rng(seed: number) { let x = (seed | 0) || 1; return () => { x ^= x << 13; x ^= x >>> 17; x ^= x << 5; return (x >>> 0) / 4294967296; }; }
const box = () => {
  const m = new Map<string, string>();
  return { m, getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v), removeItem: (k: string) => void m.delete(k) };
};
const KEYS = ['keywords', 'keyframe', 'keyframes', 'token', 'tokens', 'password', 'passwordHint', 'apiKey', 'secret', 'key', '密码', '关键词', 'hotkey', 'a', 'rows', 'media', 'x y'];
const BENIGN = ['', '十台车剪成十条抖音', '关键词：自驾', 'keywords: 家用', 'keyframe 开头给车头', '汉兰达 399元/天', '/素材/1/内饰.mp4', 'say:Tingting', 'token', 'tokens: 3', '😀 emoji', '  spaces  ', '带"引号"和\\反斜杠', 'line1\nline2', '\u2028', 'a'.repeat(500), '029-88886666'];
const NOISE = ['\u200b', '\u200d', '\ufeff', '\u2060', '\u00ad'];

function fillSecret(r: () => number): string {
  const al = 'abcdefghijklmnopqrstuvwxyz0123456789';
  const rand = (n: number) => Array.from({ length: n }, () => al[Math.floor(r() * al.length)]).join('');
  return [
    () => 'sk-' + rand(24), () => 'ghp_' + rand(30), () => 'xoxb-' + rand(12) + '-' + rand(8), () => 'Bearer ' + rand(20), () => 'bearer\t' + rand(10),
    () => '-----BEGIN RSA PRIVATE KEY-----', () => 'password: ' + rand(8), () => 'Password=' + rand(8), () => 'api key: ' + rand(8), () => 'access_token = ' + rand(10),
    () => 'secret ' + rand(6), () => '密码：' + rand(6), () => '口令 ' + rand(6), () => '私钥=' + rand(10), () => '验证码是 ' + Math.floor(r() * 1e6), () => '银行卡号：6222' + rand(10),
  ][Math.floor(r() * 16)]!();
}

function tree(r: () => number, depth: number, leaf: () => string): unknown {
  const k = r();
  if (depth <= 0 || k < 0.35) {
    const t = r();
    return t < 0.6 ? leaf() : t < 0.75 ? Math.floor(r() * 1e6) / (r() < 0.5 ? 1 : 100) : t < 0.85 ? r() < 0.5 : t < 0.9 ? null : (-Math.floor(r() * 5) || 0);
  }
  if (k < 0.6) return Array.from({ length: Math.floor(r() * 4) }, () => tree(r, depth - 1, leaf));
  return Object.fromEntries(Array.from({ length: Math.floor(r() * 4) }, () => [KEYS[Math.floor(r() * KEYS.length)]!, tree(r, depth - 1, leaf)]));
}

function walk(v: unknown, f: (s: string) => void) {
  if (typeof v === 'string') f(v);
  else if (Array.isArray(v)) v.forEach((x) => walk(x, f));
  else if (v && typeof v === 'object') Object.values(v).forEach((x) => walk(x, f));
}

test('B221（随机嵌套内容，字段名用 keywords/keyframe/token/password/apiKey/密码 等）：没有钥匙口令的内容存进去读出来一字不差，不按字段名误丢', () => {
  const benign = BENIGN.filter((s) => !hasPrivateValue(s));
  assert.ok(benign.length >= 12);
  for (let seed = 1; seed <= 8000; seed++) {
    const r = rng(seed * 6151 + 3);
    const value = { ...(tree(r, 4, () => benign[Math.floor(r() * benign.length)]!) as object), keywords: ['省油'], password: '', token: 3 };
    const b = box();
    const key = studioDraftKey('batch', r() < 0.5 ? undefined : 'p' + seed);
    keepStudioDraft(key, value, b);
    assert.deepEqual(readStudioDraft(key, undefined, b), JSON.parse(JSON.stringify(value)), `seed ${seed} ${JSON.stringify(value)}`);
  }
});

test('B221（随机嵌套内容 × 16 种钥匙口令写法）：看着像钥匙口令的字，整条记成空；落盘的原文里一点也找不到；别的字原样、结构（键、数组长度）不变', () => {
  const benign = BENIGN.filter((s) => !hasPrivateValue(s));
  for (let seed = 1; seed <= 8000; seed++) {
    const r = rng(seed * 997 + 41);
    const secrets: string[] = [];
    const sentenceOf = (s: string) => [s, `我的${s}备份`, `${s}\n下一行`, `前面 ${s} 后面`][Math.floor(r() * 4)]!;
    const original = tree(r, 4, () => (r() < 0.3 ? (() => { const s = fillSecret(r); secrets.push(s); return sentenceOf(s); })() : benign[Math.floor(r() * benign.length)]!));
    const b = box();
    keepStudioDraft('k', { top: original }, b);
    const raw = b.m.get('k') ?? '';
    for (const s of secrets) assert.ok(!raw.includes(JSON.stringify(s).slice(1, -1)), `seed ${seed} 落盘里还有 ${s}`);
    const got = readStudioDraft<{ top: unknown }>('k', undefined, b)!.top;
    const same = (a: unknown, c: unknown, path: string): void => {
      if (typeof a === 'string') {
        assert.equal(typeof c, 'string', path);
        assert.equal(c, hasPrivateValue(a) ? '' : a, `seed ${seed} ${path}：${JSON.stringify(a)}`);
      } else if (Array.isArray(a)) {
        assert.ok(Array.isArray(c) && c.length === a.length, `seed ${seed} ${path} 数组长度`);
        a.forEach((x, i) => same(x, (c as unknown[])[i], `${path}[${i}]`));
      } else if (a && typeof a === 'object') {
        assert.deepEqual(Object.keys(c as object), Object.keys(a), `seed ${seed} ${path} 键`);
        for (const k of Object.keys(a)) same((a as Record<string, unknown>)[k], (c as Record<string, unknown>)[k], `${path}.${k}`);
      } else assert.equal(c, a, `seed ${seed} ${path}`);
    };
    same(original, got, 'top');
    walk(got, (s) => assert.ok(!hasPrivateValue(s), `seed ${seed} 读回来的还有钥匙口令 ${s}`));
    keepStudioDraft('k2', { top: got }, b);
    assert.deepEqual(readStudioDraft('k2', undefined, b), { top: got }, '再存再读不变');
    assert.equal(b.m.get('k2'), raw, '再存一遍落盘的字一样');
  }
});

test('钥匙口令的认法（16 种写法 × 5 种夹杂的看不见的字符 × 全角）：夹进零宽字符、软连字符、转成全角也照样认出来', () => {
  for (let seed = 1; seed <= 6000; seed++) {
    const r = rng(seed * 2711 + 9);
    const s = fillSecret(r);
    assert.ok(hasPrivateValue(s), `plain ${s}`);
    let noisy = '';
    const chars = [...s];
    chars.forEach((c, i) => { noisy += c; if (i < chars.length - 1 && r() < 0.15) noisy += NOISE[Math.floor(r() * NOISE.length)]; });
    assert.ok(hasPrivateValue(noisy), `夹杂看不见的字符 ${JSON.stringify(noisy)}`);
    const wide = s.replace(/[!-~]/g, (c) => String.fromCharCode(c.charCodeAt(0) + 0xfee0));
    assert.ok(hasPrivateValue(wide), `全角 ${wide}`);
    assert.ok(hasPrivateValue(' 前缀 ' + s + ' 后缀'));
  }
  for (const ok of ['keywords: 家用', 'keyframe 开头', '关键词：自驾', 'token', 'tokens: 3', 'bearer', '密码', 'sk-short', '汉兰达 399元/天', '']) assert.equal(hasPrivateValue(ok), false, ok);
});

test('读写本机存储（随机的坏法）：存不下、读不出、删不掉、存的是坏 JSON、读出来不合用，都不抛错，只当没有；null 是删掉', () => {
  const modes = ['ok', 'getThrows', 'setThrows', 'removeThrows', 'garbage', 'nullBox'] as const;
  for (const mode of modes) for (let seed = 1; seed <= 300; seed++) {
    const r = rng(seed * 31 + 1);
    const inner = box();
    const b = mode === 'nullBox' ? null : {
      getItem: (k: string) => { if (mode === 'getThrows') throw new Error('x'); return mode === 'garbage' ? ['{', 'null', '[', '"s"', '', '0', 'undefined'][seed % 7]! : inner.getItem(k); },
      setItem: (k: string, v: string) => { if (mode === 'setThrows') throw new Error('x'); inner.setItem(k, v); },
      removeItem: (k: string) => { if (mode === 'removeThrows') throw new Error('x'); inner.removeItem(k); },
    };
    const value = { a: Math.floor(r() * 9), s: '汉兰达' };
    assert.doesNotThrow(() => keepStudioDraft('k', value, b), mode);
    assert.doesNotThrow(() => keepStudioDraft('k', null, b), mode);
    const got = readStudioDraft('k', undefined, b);
    assert.ok(got === null || typeof got === 'object' || typeof got === 'string' || typeof got === 'number', mode);
    if (mode === 'ok') {
      assert.equal(got, null);
      keepStudioDraft('k', value, b);
      assert.deepEqual(readStudioDraft('k', undefined, b), value);
      assert.equal(readStudioDraft('k', () => false, b), null, '不合用就当没有');
      assert.deepEqual(readStudioDraft<{ a: number }>('k', (v) => v.a === value.a, b), value);
      keepStudioDraft('k', null, b);
      assert.equal(inner.m.size, 0, '空值要删掉存着的');
      assert.equal(readStudioDraft('k', undefined, b), null);
    }
  }
});

test('草稿存储键（穷举 8 个功能 × 草稿编号 {无,空,字母数字下划线横线的各种编号}）：键以 yx.studio. 开头；不同的功能和编号一定不同键；不跟草稿走的用 -', () => {
  const tools: StudioTool[] = ['highlights', 'batch', 'broll', 'brand', 'platforms', 'preflight', 'publish', 'jobs'];
  const ids: (string | undefined)[] = [undefined, '', 'p1', 'p179701838', 'P1', 'a_b', 'a-b', 'draft1', 'd'.repeat(40), '中文草稿', 'a b'];
  const seen = new Map<string, string>();
  for (const t of tools) for (const id of ids) {
    const k = studioDraftKey(t, id);
    assert.ok(k.startsWith('yx.studio.'), k);
    assert.equal(k.endsWith('.' + (id || '-')), true, k);
    const who = `${t}/${id || '-'}`;
    assert.ok(!seen.has(k) || seen.get(k) === who, `${k} 被 ${seen.get(k)} 和 ${who} 共用`);
    seen.set(k, who);
  }
  assert.equal(studioDraftKey('batch'), studioDraftKey('batch', ''));
  assert.equal(seen.size, tools.length * (ids.length - 1));
});
