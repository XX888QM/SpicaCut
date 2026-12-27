import { test } from 'node:test';
import assert from 'node:assert/strict';
import { parseTime, parseTimed } from './timedLines.ts';

function rng(seed: number) { let x = (seed | 0) || 1; return () => { x ^= x << 13; x ^= x >>> 17; x ^= x << 5; return (x >>> 0) / 4294967296; }; }
const WORDS = ['限时优惠', 'Hello', '第一章 开场', '价格 399', 'a b c', '😀', '重点', '汉兰达', '50% off', '1:2', '12', 'https://x.cn/a'];

test('B053（穷举 时 0 到 2 × 分 0 到 59 × 秒 0 到 59 的所有写法）：0:12、00:12、1:02:03 都读成对的秒数；分或秒到 60 以上拒绝', () => {
  let n = 0;
  for (let h = 0; h <= 2; h++) for (let m = 0; m < 100; m++) for (let s = 0; s < 100; s++) {
    const pad = (v: number) => String(v).padStart(2, '0');
    const withHour = parseTime(`${h}:${pad(m)}:${pad(s)}`);
    n++;
    if (m < 60 && s < 60) assert.equal(withHour, h * 3600 + m * 60 + s, `${h}:${pad(m)}:${pad(s)}`);
    else assert.equal(withHour, null, `${h}:${pad(m)}:${pad(s)} 应拒绝`);
    if (h === 0) {
      const noHour = parseTime(`${m}:${pad(s)}`);
      if (m < 60 && s < 60) assert.equal(noHour, m * 60 + s, `${m}:${pad(s)}`);
      else assert.equal(noHour, null, `${m}:${pad(s)} 应拒绝`);
    }
  }
  assert.equal(n, 30_000);
});

test('B053：光写数字、12s、12秒、12 秒、12.5S 都当秒；各种写错一律 null', () => {
  for (let sec = 0; sec <= 5000; sec += 7) {
    for (const form of [`${sec}`, `${sec}s`, `${sec}S`, `${sec}秒`, `${sec} 秒`, `${sec}.5s`]) {
      assert.equal(parseTime(form), sec + (form.includes('.5') ? 0.5 : 0), form);
    }
  }
  for (const bad of ['', 's', '秒', '-3', '+3', '3m', '1:2', '1:002', '1::02', '1:02:3', '1.5:02', '١٢', '1e2', '0x1', ' 12', '12ss', '12秒秒', '1:02:03:04', ':12', '12:']) assert.equal(parseTime(bad), null, JSON.stringify(bad));
});

function format(at: number, r: () => number) {
  const whole = Number.isInteger(at);
  const pick = Math.floor(r() * 4);
  const pad = (v: number) => String(v).padStart(2, '0');
  if (whole && pick === 0) return `${at}`;
  if (whole && pick === 1) return `${at}s`;
  if (whole && pick === 2) return `${at}秒`;
  if (whole) return at >= 3600 ? `${Math.floor(at / 3600)}:${pad(Math.floor(at / 60) % 60)}:${pad(at % 60)}` : `${Math.floor(at / 60)}:${pad(at % 60)}`;
  return `${at}s`;
}

test('B053：整段文字一行一条，写成什么样的时间都读回对的秒数；重点词能带 | 小字；空行不占条数；错行报的是原文的第几行', () => {
  for (let seed = 1; seed <= 5000; seed++) {
    const r = rng(seed * 4231 + 5);
    const count = Math.floor(r() * 8);
    const lines: string[] = [];
    const want: { at: number; text: string; sub?: string }[] = [];
    const wantErr: number[] = [];
    for (let i = 0; i < count; i++) {
      while (r() < 0.25) lines.push(r() < 0.5 ? '' : '   ');
      const kind = r();
      if (kind < 0.2) { lines.push(['看不懂 词', '1:2 词', '0:99 词', '词 0:12'][Math.floor(r() * 4)]!); wantErr.push(lines.length); continue; }
      const at = r() < 0.3 ? Math.floor(r() * 200) + 0.5 : Math.floor(r() * (r() < 0.3 ? 20000 : 300));
      const text = WORDS[Math.floor(r() * WORDS.length)]!;
      const sub = r() < 0.3 ? WORDS[Math.floor(r() * WORDS.length)]! : undefined;
      const sep = ['|', '｜', ' | ', ' ｜'][Math.floor(r() * 4)]!;
      lines.push(' '.repeat(Math.floor(r() * 3)) + format(at, r) + ' '.repeat(1 + Math.floor(r() * 3)) + text + (sub ? sep + sub : '') + ' '.repeat(Math.floor(r() * 3)));
      want.push({ at, text, ...(sub ? { sub } : {}) });
    }
    const eol = r() < 0.3 ? '\r\n' : '\n';
    const out = parseTimed(lines.join(eol), true);
    assert.deepEqual(out.items, want, `seed ${seed}\n${lines.join('\n')}`);
    assert.deepEqual(out.errors.map((e) => e.line), wantErr, `seed ${seed} 错行号`);
    const noSub = parseTimed(lines.join(eol), false);
    assert.deepEqual(noSub.items.map((x) => x.text), want.filter((w) => !w.sub).map((w) => w.text), `seed ${seed} 章节不带小字`);
    assert.equal(noSub.errors.length, wantErr.length + want.filter((w) => w.sub).length);
    assert.ok(noSub.items.every((x) => !('sub' in x)));
  }
});

test('B053：每一非空行恰好变成一条或一条错误；错误行号从小到大不重复；有 max 时没有超出的条目，等于 max 的收，超出一点点的报错', () => {
  for (let seed = 1; seed <= 6000; seed++) {
    const r = rng(seed * 811 + 9);
    const n = Math.floor(r() * 10);
    const lines = Array.from({ length: n }, () => {
      const k = r();
      if (k < 0.15) return '';
      if (k < 0.25) return '随便写一行字没有时间';
      if (k < 0.3) return String(Math.floor(r() * 99)) + ' ';
      return `${Math.floor(r() * 100)}${['', 's', '秒'][Math.floor(r() * 3)]} ${WORDS[Math.floor(r() * WORDS.length)]}${r() < 0.2 ? '|小' : ''}`;
    });
    const nonBlank = lines.filter((l) => l.trim()).length;
    const max = r() < 0.5 ? undefined : Math.floor(r() * 80) + r();
    const sub = r() < 0.5;
    const info = `seed ${seed} max=${max} sub=${sub}\n${lines.join('\n')}`;
    const out = parseTimed(lines.join('\n'), sub, max);
    assert.equal(out.items.length + out.errors.length, nonBlank, info);
    const nums = out.errors.map((e) => e.line);
    assert.deepEqual(nums, [...new Set(nums)].sort((a, b) => a - b), info);
    for (const e of out.errors) assert.ok(e.why.length > 0 && e.line >= 1 && e.line <= lines.length && lines[e.line - 1]!.trim() !== '', info);
    for (const it of out.items) {
      assert.ok(Number.isFinite(it.at) && it.at >= 0, info);
      assert.ok(it.text.length > 0 && it.text === it.text.trim(), info);
      if (max !== undefined) assert.ok(it.at <= max, info + ` 条目 ${it.at} 超过 ${max}`);
      if ('sub' in it) assert.ok(sub && it.sub!.length > 0 && it.sub === it.sub!.trim(), info);
    }
  }
  assert.equal(parseTimed('10 词', true, 10).items.length, 1);
  assert.equal(parseTimed('10.5 词', true, 10).errors.length, 1);
});

test('B053：任意文字（含 \\r、\\u2028、\\u2029、\\u0085、零宽字符、全角空格、制表符）解析都不能抛错', () => {
  const result = parseTimed('1 甲\r\n2 乙\r坏行\u2028x\u20293 丙', false);
  assert.deepEqual(result.items, [{ at: 1, text: '甲' }, { at: 2, text: '乙' }, { at: 3, text: '丙' }]);
  assert.deepEqual(result.errors.map((e) => e.line), [3, 4]);
  const pieces = ['12', '0:12', ' ', '\t', '\u3000', '词', '|', '｜', '\u2028', '\u2029', '\r', '\n', '\u0085', '\u200b', '\ufeff', 'a', '秒', 's'];
  for (let seed = 1; seed <= 20000; seed++) {
    const r = rng(seed * 59 + 1);
    const text = Array.from({ length: Math.floor(r() * 14) }, () => pieces[Math.floor(r() * pieces.length)]!).join('');
    for (const sub of [true, false]) {
      assert.doesNotThrow(() => parseTimed(text, sub, r() < 0.5 ? 60 : undefined), `seed ${seed} 文字 ${JSON.stringify(text)}`);
    }
  }
});

test('B053：排除 \\r、\\u2028、\\u2029 以后，任意文字解析不抛错、条数对得上', () => {
  const pieces = ['12', '0:12', ' ', '\t', '\u3000', '词', '|', '｜', '\n', '\u0085', '\u200b', '\ufeff', 'a', '秒', 's', '1:60'];
  for (let seed = 1; seed <= 20000; seed++) {
    const r = rng(seed * 59 + 1);
    const text = Array.from({ length: Math.floor(r() * 14) }, () => pieces[Math.floor(r() * pieces.length)]!).join('');
    const out = parseTimed(text, r() < 0.5, r() < 0.5 ? 60 : undefined);
    assert.equal(out.items.length + out.errors.length, text.split('\n').filter((l) => l.trim()).length, `seed ${seed} ${JSON.stringify(text)}`);
  }
});
