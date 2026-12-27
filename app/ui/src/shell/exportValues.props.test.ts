import test from 'node:test';
import assert from 'node:assert/strict';
import { badRange, draftRes, everySeconds, filmShare, FRAMES, fpsOf, outSize, parseTime, ratioOf, RANGES_MAX, showTime } from './exportValues.ts';
import { frameMatches, PRESETS, presetFps } from './presets.ts';
import { RESOLUTIONS, type Resolution } from '../lib/format.ts';
import { TABLES } from '../i18n/index.ts';

function rng(seed: number) { let x = (seed | 0) || 1; return () => { x ^= x << 13; x ^= x >>> 17; x ^= x << 5; return (x >>> 0) / 4294967296; }; }
const int = (r: () => number, lo: number, hi: number) => lo + Math.floor(r() * (hi - lo + 1));
const pick = <T,>(r: () => number, xs: readonly T[]): T => xs[Math.floor(r() * xs.length)]!;
const FPS = [23.976, 24, 25, 29.97, 30, 48, 50, 59.94, 60, 120] as const;
const RES = Object.keys(RESOLUTIONS) as Resolution[];

test('B088 帧率跟草稿走：每一档的整数、分数写法（含 1001 分母）都落回那一档，不会变成 30', () => {
  let hit = 0;
  for (const s of FPS) for (let den = 1; den <= 3003; den++) {
    const num = Math.round(s * den);
    if (Math.abs(num / den - s) >= 0.01) continue;
    hit++;
    assert.equal(fpsOf(num, den, FPS), s, `${num}/${den}`);
  }
  assert.ok(hit > 10000);
  for (const [n, d, s] of [[24000, 1001, 23.976], [30000, 1001, 29.97], [60000, 1001, 59.94], [25, 1, 25], [60, 1, 60], [50, 1, 50]] as const) {
    assert.equal(fpsOf(n, d, FPS), s);
    assert.notEqual(fpsOf(n, d, FPS), 30, '不是 30 帧的草稿不许被导成 30');
  }
});

test('帧率换算：对不上档就给小数（三位）；分母 0 当 1；结果跟原值差不到 0.01', () => {
  const r = rng(3);
  for (let i = 0; i < 30000; i++) {
    const num = int(r, 1, 240000), den = pick(r, [0, 1, 1, 1001, 1000, 7, 100]);
    const f = num / (den || 1);
    const got = fpsOf(num, den, FPS);
    assert.ok(Math.abs(got - f) < 0.01 + 1e-9, `${num}/${den} -> ${got}`);
    const isStep = (FPS as readonly number[]).includes(got);
    const near = FPS.filter((s) => Math.abs(s - f) < 0.01);
    assert.ok(near.length <= 1, '档位间距不够，会二义');
    if (near.length) assert.equal(got, near[0]); else { assert.ok(!isStep || Math.abs(got - f) < 0.0005 + 1e-9, `${num}/${den}`); assert.equal(got, Math.round(f * 1000) / 1000); }
  }
});

test('平台预设帧率：不超过片子自己的帧率（不白插帧）也不超过平台上限，落在档上，且是满足条件里最大的', () => {
  const all = [0, -1, 10, 15, 23.976, 24, 25, 29.97, 30, 48, 50, 59.94, 60, 90, 120, 144];
  for (const p of PRESETS) for (const film of all) {
    const got = presetFps(p, film, FPS);
    const want = film > 0 ? Math.min(p.fps, film) : p.fps;
    assert.ok((FPS as readonly number[]).includes(got), `${p.id} film=${film} -> ${got} 不在档上`);
    if (want >= FPS[0] - 0.01) {
      assert.ok(got <= want + 0.01, `${p.id} film=${film} -> ${got} 超过 ${want}`);
      assert.ok(FPS.every((s) => s > want + 0.01 || s <= got), `${p.id} film=${film} -> ${got} 不是最大的可用档`);
    } else assert.equal(got, FPS[0]);
  }
});

test('平台预设表：编号不重复、名字在中英字典里都有、比例写得对、帧率在档上、短边在档上', () => {
  const ids = new Set<string>();
  for (const p of PRESETS) {
    assert.ok(!ids.has(p.id), `重复 ${p.id}`); ids.add(p.id);
    assert.ok((TABLES.zh as Record<string, string>)[p.nameKey], `${p.id} 缺中文名`);
    assert.ok((TABLES.en as Record<string, string | undefined>)[p.nameKey]?.trim(), `${p.id} 缺英文名`);
    assert.ok(ratioOf(p.frame), `${p.id} 比例 ${p.frame}`);
    assert.ok((FRAMES as readonly string[]).includes(p.frame), `${p.id} 比例不在导出框的档里`);
    assert.ok((FPS as readonly number[]).includes(p.fps), `${p.id} 帧率`);
    assert.ok(p.res in RESOLUTIONS);
    assert.ok(p.maxDurationSec === undefined || p.maxDurationSec > 0);
    const out = outSize(1080, 1920, p.res, p.frame);
    assert.ok(frameMatches(p.frame, out.width, out.height), `${p.id}：按推荐比例导出算出来的宽高 ${out.width}x${out.height} 对不上 ${p.frame}`);
  }
  for (const w of [1, 2, 3, 9, 16, 1080, 1921]) for (const h of [1, 2, 4, 16, 1080, 1920]) assert.ok(frameMatches(`${w}:${h}`, w, h), `${w}:${h}`);
});

test('画面比例：数字都不小于 1 时，接受的写法算出来的比例在 1:4 到 4:1 之内（容差 1%，两位小数取整的误差）', () => {
  const r = rng(8);
  const num = () => pick(r, ['1', '1.004', '1.5', '2.39', '4', '4.016', '9', '16', '21', '100', '42949672.95', '0', '-1', 'x', '']);
  let accepted = 0;
  for (let i = 0; i < 40000; i++) {
    const s = `${pick(r, ['', ' '])}${num()}${pick(r, ['', ' '])}:${pick(r, ['', ' '])}${num()}${pick(r, ['', ' '])}`;
    const got = ratioOf(s);
    if (!got) continue;
    accepted++;
    assert.ok(got[0] >= 0.01 && got[1] >= 0.01, `${JSON.stringify(s)} -> ${got}`);
    assert.ok(got[0] / got[1] >= 0.25 * 0.99 && got[0] / got[1] <= 4 * 1.01, `${JSON.stringify(s)} -> ${got} 比例出了 1:4–4:1`);
  }
  assert.ok(accepted > 100);
});

test('画面比例：任何接受的写法取两位小数后比例都不出 1:4–4:1（含很小的小数）', () => {
  const r = rng(8);
  assert.equal(ratioOf('0.05:0.014'), null);
  assert.equal(ratioOf('0.014:0.05'), null);
  assert.deepEqual(ratioOf('0.04:0.01'), [0.04, 0.01]);
  const num = () => pick(r, ['0.01', '0.014', '0.05', '0.056', '1', '4', '0.0149']);
  for (let i = 0; i < 20000; i++) {
    const s = `${num()}:${num()}`;
    const got = ratioOf(s);
    if (got) assert.ok(got[0] / got[1] >= 0.25 - 1e-9 && got[0] / got[1] <= 4 + 1e-9, `${s} -> ${got}`);
  }
});

test('成片宽高：偶数且不小于 2；指定短边时短边正好是那一档；比例按所选比例；不指定就跟草稿', () => {
  const r = rng(21);
  for (let i = 0; i < 40000; i++) {
    const sw = int(r, 2, 8192), sh = int(r, 2, 8192);
    const res = pick(r, ['', ...RES] as const), frame = pick(r, ['', ...FRAMES, '2.39:1', 'bad', '5:1']);
    const out = outSize(sw, sh, res, frame);
    const ctx = `stage ${sw}x${sh} res=${res} frame=${frame} -> ${out.width}x${out.height}`;
    assert.ok(out.width >= 2 && out.height >= 2 && out.width % 2 === 0 && out.height % 2 === 0, ctx);
    const rt = frame ? ratioOf(frame) : null;
    if (res) assert.equal(Math.min(out.width, out.height), RESOLUTIONS[res], ctx);
    else if (!rt) { assert.equal(out.width, sw & ~1, ctx); assert.equal(out.height, sh & ~1, ctx); }
    if (rt) {
      const want = rt[0] / rt[1], got = out.width / out.height;
      const small = Math.min(out.width, out.height);
      assert.ok(Math.abs(got - want) <= 2.2 / small * Math.max(want, 1 / want) + 1e-9, `${ctx} 比例 ${got} 对不上 ${want}`);
    }
  }
});

test('片子占成片的比例：在 (0,1]，盖满或没指定比例是 1，比例跟草稿一样是 1，两个比例互换结果一样', () => {
  const r = rng(9);
  for (let i = 0; i < 30000; i++) {
    const sw = int(r, 2, 6000), sh = int(r, 2, 6000), frame = pick(r, ['', ...FRAMES]), fill = pick(r, ['contain', 'cover'] as const);
    const k = filmShare(sw, sh, frame, fill);
    assert.ok(k > 0 && k <= 1 + 1e-12, `${sw}x${sh} ${frame} ${fill} -> ${k}`);
    if (fill === 'cover' || !frame) assert.equal(k, 1);
    assert.ok(Math.abs(filmShare(sw, sh, frame, 'contain') - filmShare(sh, sw, frame.split(':').reverse().join(':'), 'contain')) < 1e-9 || !frame);
  }
  assert.equal(filmShare(1080, 1920, '9:16', 'contain'), 1);
});

test('草稿短边落在哪一档：正好相等才算，横竖都一样，别的是空', () => {
  const want = (short: number) => RES.find((k) => RESOLUTIONS[k] === short) ?? '';
  for (let short = 0; short <= 2400; short++) for (const long of [short, short + 1, short * 2, 4000]) {
    assert.equal(draftRes(short, long), want(Math.min(short, long)));
    assert.equal(draftRes(long, short), want(Math.min(short, long)));
  }
  for (const k of RES) assert.equal(draftRes(RESOLUTIONS[k], RESOLUTIONS[k] * 2), k);
});

test('入出点时间：微秒写出来再读回原样（含 0、零头、超过一小时）；读出来永远是安全整数或 null', () => {
  const r = rng(61);
  const specials = [0, 1, 999_999, 1_000_000, 59_999_999, 60_000_000, 3_599_999_999, 3_600_000_000, 33_367, 2_997_000, 86_400_000_000, 1e13];
  for (let i = 0; i < 40000; i++) {
    const us = i < specials.length ? specials[i]! : pick(r, [() => int(r, 0, 1e7), () => int(r, 0, 1e10), () => int(r, 0, 1e13), () => Math.round(r() * 100) * 1_000_000])();
    const s = showTime(us);
    assert.equal(parseTime(s), us, `${us} -> ${s}`);
    assert.doesNotMatch(s, /\.\d*0$/, `${s} 末尾有多余的 0`);
    assert.match(s, /^\d+:\d\d(\.\d{1,6})?$/);
  }
  for (let i = 0; i < 20000; i++) {
    const bits = Array.from({ length: int(r, 0, 4) }, () => pick(r, ['0', '1', '05', '65.5', '1.', '.5', '-1', 'x', ' 7 ', '99999999999999999999', '1e3', '']));
    const got = parseTime(bits.join(':'));
    assert.ok(got === null || Number.isSafeInteger(got), `${JSON.stringify(bits)} -> ${got}`);
  }
});

test('检查几段：跟逐条写的规则对拍；对的回 null；错的回第几段（从 1 数）；空或超 100 段回 0', () => {
  const r = rng(77);
  for (let i = 0; i < 30000; i++) {
    const total = int(r, 0, 20);
    const n = pick(r, [0, 1, 2, 3, 5, 100, 101]);
    const ranges: [number, number][] = Array.from({ length: n }, () => { const a = int(r, -2, 22); return [a, a + int(r, -2, 8)] as [number, number]; });
    if (r() < 0.5) for (const g of ranges) { g[0] = int(r, 0, Math.max(0, total - 1)); g[1] = Math.min(total, g[0] + int(r, 1, 5)); }
    const got = badRange(ranges, total);
    let want: number | null = null;
    if (!ranges.length || ranges.length > RANGES_MAX) want = 0;
    else for (let k = 0; k < ranges.length; k++) { const [a, b] = ranges[k]!; if (!(a >= 0 && b > a && b <= total)) { want = k + 1; break; } }
    assert.equal(got, want, `${JSON.stringify(ranges)} total=${total}`);
  }
});

test('每 N 秒一张：从 0 起、严格递增、间隔不小于 N（至少半秒）、都在片内、最多 201 张；没截断就一直盖到片尾', () => {
  const r = rng(5);
  for (let i = 0; i < 30000; i++) {
    const total = pick(r, [0, 1, 500_000, 1e6, 1.5e6, int(r, 0, 1e8), int(r, 0, 1e11)]);
    const n = pick(r, [0.5, 0.1, 1, 2, 2.5, 10, int(r, 1, 600), r() * 30]);
    const got = everySeconds(total, n);
    const step = Math.max(0.5, n) * 1e6;
    const ctx = `total=${total} n=${n} -> ${got.length} 张`;
    assert.ok(got.length <= 201, ctx);
    if (total <= 0) { assert.deepEqual(got, [], ctx); continue; }
    assert.equal(got[0], 0, ctx);
    for (let k = 0; k < got.length; k++) {
      assert.ok(got[k]! < total, `${ctx}：第 ${k} 张 ${got[k]} 超出片长`);
      if (k) assert.ok(got[k]! - got[k - 1]! >= step - 1 && got[k]! > got[k - 1]!, ctx);
    }
    if (got.length <= 200) assert.ok(got.at(-1)! + step >= total - 1, `${ctx}：没截断但没盖到片尾`);
  }
});

test('成片宽高：草稿本身是 0、1 这种极小尺寸时，按比例或短边出来的宽高也不小于 2、是偶数', () => {
  for (const sw of [0, 1, 2, 3]) for (const sh of [0, 1, 2, 3]) for (const frame of ['9:16', '16:9', '1:1', '4:5', '3:4']) {
    const out = outSize(sw, sh, '', frame);
    assert.ok(out.width >= 2 && out.height >= 2 && out.width % 2 === 0 && out.height % 2 === 0, `stage ${sw}x${sh} frame=${frame} -> ${out.width}x${out.height}`);
  }
});
