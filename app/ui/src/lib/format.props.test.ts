import test from 'node:test';
import assert from 'node:assert/strict';
import { applyLang, t } from '../i18n/index.ts';
import { bytes, duration, eta, exportBytes, exportSizeOf, pickDrafts, RESOLUTIONS, usDuration, when, type Resolution } from './format.ts';
import { addPicks, packQueries, togglePick } from './pick.ts';
import type { ProjectInfo } from '../api/types.ts';

function rng(seed: number) { let x = (seed | 0) || 1; return () => { x ^= x << 13; x ^= x >>> 17; x ^= x << 5; return (x >>> 0) / 4294967296; }; }
const int = (r: () => number, lo: number, hi: number) => lo + Math.floor(r() * (hi - lo + 1));
const pick = <T,>(r: () => number, xs: readonly T[]): T => xs[Math.floor(r() * xs.length)]!;

function readBack(s: string): number {
  const p = s.split(':');
  assert.ok(p.length === 2 || p.length === 3, `格式不对 ${s}`);
  assert.ok(p.every((x, i) => (i === 0 ? /^\d+$/.test(x) : /^\d\d$/.test(x))), `格式不对 ${s}`);
  return p.reduce((a, x) => a * 60 + Number(x), 0);
}

test('时长：0 到 7 小时每一秒都能读回原样；负数收成 0:00；小数四舍五入', () => {
  applyLang('zh');
  for (let s = 0; s <= 25_200; s++) assert.equal(readBack(duration(s)), s, `秒数 ${s} -> ${duration(s)}`);
  const r = rng(11);
  for (let i = 0; i < 20000; i++) {
    const x = (r() - 0.2) * 100_000;
    const got = duration(x);
    assert.equal(readBack(got), Math.max(0, Math.round(x)), `秒 ${x} -> ${got}`);
    assert.equal(usDuration(x * 1e6), duration(x * 1e6 / 1e6), `usDuration 与 duration 不一致 ${x}`);
  }
  assert.equal(usDuration(), '0:00');
  assert.equal(duration(3725), '1:02:05');
});

test('大小：KB/MB/GB 档位随字节数单调不降；任何大小都不显示 0；档位边界不出现 1024', () => {
  const unitRank = (s: string) => ['KB', 'MB', 'GB'].indexOf(s.split(' ')[1]!);
  const r = rng(23);
  let prev = -1, prevRank = 0;
  const samples: number[] = [0, 1, 1023, 1024, 1536, 1024 * 1024 - 1, 1024 * 1024, 1024 ** 3 - 1, 1024 ** 3, 1024 ** 3 * 5.55, 1024 ** 4];
  for (let i = 0; i < 20000; i++) samples.push(Math.floor(Math.exp(r() * 31)));
  samples.sort((a, b) => a - b);
  for (const n of samples) {
    const s = bytes(n);
    assert.match(s, /^\d+(\.\d)? (KB|MB|GB)$/, `bytes(${n}) = ${s}`);
    assert.ok(parseFloat(s) > 0, `bytes(${n}) = ${s} 不该显示 0`);
    assert.ok(unitRank(s) >= prevRank, `bytes(${n}) = ${s}：档位倒退了（上一个 ${prev}）`);
    prev = n; prevRank = unitRank(s);
  }
  assert.equal(bytes(5 * 1024 ** 3), '5.0 GB');
});

test('大小：显示的数字不超过 1023（临界处应进位到下一档）', () => {
  for (let k = 1; k < 4000; k++) {
    for (const base of [1024 * 1024, 1024 ** 3]) {
      const n = base - k;
      const s = bytes(n);
      assert.ok(parseFloat(s) <= 1023, `bytes(${n}) = ${s}`);
    }
  }
});

test('估时间 eta：一分钟以上走「分+秒」，读回来等于四舍五入后的秒数', () => {
  applyLang('en');
  for (const [x, m, sec] of [[60, 1, 0], [59.5, 1, 0], [119.5, 2, 0], [60.4, 1, 0], [61, 1, 1]] as const) assert.equal(eta(x), t('common.eta.minSec', { m, s: sec }), `eta(${x})`);
  assert.equal(eta(59.4), t('common.eta.sec', { s: 59 }));
  const r = rng(5);
  for (let i = 0; i < 5000; i++) {
    const x = r() * 100_000 - 10;
    const s = Math.max(0, Math.round(x));
    const got = eta(x);
    if (s >= 60) assert.equal(got, t('common.eta.minSec', { m: Math.floor(s / 60), s: s % 60 }), `eta(${x})`);
    else assert.equal(got, t('common.eta.sec', { s }), `eta(${x})`);
  }
  applyLang('zh');
});

test('几分钟前 / 今天 / 昨天：按本地日历天数，分钟档 1..59，跨午夜、跨年都对', () => {
  applyLang('zh');
  const r = rng(77);
  const dayNo = (d: Date) => Math.round(Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()) / 86400_000);
  const cases: [number, number][] = [];
  const now0 = new Date(2026, 0, 1, 0, 5).getTime();
  cases.push([new Date(2025, 11, 31, 23, 58).getTime(), now0], [new Date(2025, 11, 31, 23, 0).getTime(), now0], [now0 - 59_999, now0], [now0 - 60_000, now0], [now0 - 3_599_999, now0], [now0 - 3_600_000, now0], [now0 + 5000, now0]);
  for (let i = 0; i < 20000; i++) {
    const now = new Date(2000, 0, 1).getTime() + Math.floor(r() * 40 * 365 * 86400_000);
    const gap = pick(r, [r() * 120_000, r() * 7200_000, r() * 3 * 86400_000, r() * 400 * 86400_000, -r() * 100_000]);
    cases.push([Math.round(now - gap), now]);
  }
  for (const [ms, now] of cases) {
    const diff = now - ms, got = when(ms, now), d = new Date(ms), n = new Date(now);
    const ctx = `when(${ms}, ${now}) = ${got}`;
    if (diff < 60_000) assert.equal(got, t('common.when.justNow'), ctx);
    else if (diff < 3_600_000) assert.equal(got, t('common.when.minutesAgo', { n: Math.floor(diff / 60_000) }), ctx);
    else {
      const days = dayNo(n) - dayNo(d);
      const hhmm = `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
      if (days === 0) assert.equal(got, t('common.when.today', { time: hhmm }), ctx);
      else if (days === 1) assert.equal(got, t('common.when.yesterday'), ctx);
      else assert.ok(!/\{|undefined|NaN|Invalid/.test(got) && got.length > 0, ctx);
    }
  }
});

function mkDraft(i: number, name: string, c: number, m: number): ProjectInfo { return { id: `d${i}`, name, dir: `/p/${i}`, createdAt: c, modifiedAt: m }; }
const NAMES = ['春季上新', 'Spring', 'spring sale', '  空格  ', 'Ａ全角', '店铺 vlog', 'ÄÖ', 'abc', 'ABC', '', '100%', 'a.b', '租车*', '😀笑', '春季上新'];

test('首页草稿搜索排序：结果是原列表的子集、不改原列表、排序对、搜索不分大小写且只看名字', () => {
  for (const lang of ['zh', 'en'] as const) {
    applyLang(lang);
    for (let seed = 1; seed <= 1500; seed++) {
      const r = rng(seed * 7919);
      const list = Array.from({ length: int(r, 0, 12) }, (_, i) => mkDraft(i, pick(r, NAMES) + (r() < 0.3 ? String(int(r, 0, 9)) : ''), int(r, 0, 20), int(r, 0, 20)));
      const before = JSON.stringify(list);
      const search = pick(r, ['', ' ', 'spring', 'SPRING', '  春 ', '上新', 'zzz', ' a', '%', '.', '*', list[0]?.name ?? 'x']);
      const sort = pick(r, ['updated', 'created', 'name'] as const);
      const got = pickDrafts(list, search, sort);
      const ctx = `seed ${seed} ${lang} search=${JSON.stringify(search)} sort=${sort}`;
      assert.equal(JSON.stringify(list), before, `${ctx}：改动了传进去的列表`);
      const q = search.trim().toLowerCase();
      const want = list.filter((d) => !q || d.name.toLowerCase().includes(q));
      assert.deepEqual([...got.map((d) => d.id)].sort(), want.map((d) => d.id).sort(), `${ctx}：留下的不对`);
      for (let i = 1; i < got.length; i++) {
        const a = got[i - 1]!, b = got[i]!;
        if (sort === 'name') assert.ok(a.name.localeCompare(b.name, lang === 'en' ? 'en-US' : 'zh-CN') <= 0, `${ctx}：名字没排好 ${a.name} / ${b.name}`);
        else assert.ok((sort === 'created' ? a.createdAt >= b.createdAt : a.modifiedAt >= b.modifiedAt), `${ctx}：时间没排好`);
      }
      assert.deepEqual(pickDrafts(got, search, sort).map((d) => d.id), got.map((d) => d.id), `${ctx}：再来一遍结果变了`);
    }
  }
  applyLang('zh');
});

test('导出宽高：偶数、不小于 2、短边正好是那一档、长边按比例差不到 1 像素', () => {
  const res = Object.keys(RESOLUTIONS) as Resolution[];
  const r = rng(31);
  for (let i = 0; i < 30000; i++) {
    const w = int(r, 16, 8192), h = int(r, 16, 8192), k = pick(r, res);
    const out = exportSizeOf(w, h, k);
    const ctx = `canvas ${w}x${h} ${k} -> ${out.width}x${out.height}`;
    assert.ok(out.width >= 2 && out.height >= 2 && out.width % 2 === 0 && out.height % 2 === 0, ctx);
    assert.equal(Math.min(out.width, out.height), RESOLUTIONS[k], ctx);
    const long = RESOLUTIONS[k] * Math.max(w, h) / Math.min(w, h);
    assert.ok(Math.abs(Math.max(out.width, out.height) - long) <= 1 + 1e-9, ctx);
    if (w > h) assert.ok(out.width >= out.height, ctx);
    if (w < h) assert.ok(out.width <= out.height, ctx);
  }
  assert.deepEqual(exportSizeOf(1080, 1920, '1080p'), { width: 1080, height: 1920 });
});

type Q = Parameters<typeof exportBytes>[0];
const CODECS = ['h264', 'hevc', 'prores422hq'] as const, QUALITIES = ['normal', 'high', 'master'] as const;
const ALPHAS = [undefined, 'prores4444', 'hevc_alpha', 'vp9', 'png'] as const;

test('导出估大小：正数、跟时长成正比、质量越高越大、分辨率帧率越高越大、关声音更小', () => {
  const r = rng(99);
  for (let i = 0; i < 30000; i++) {
    const o: Q = { width: 2 * int(r, 1, 2000), height: 2 * int(r, 1, 2000), fps: pick(r, [10, 23.976, 24, 25, 29.97, 30, 48, 50, 59.94, 60, 120]), codec: pick(r, CODECS), quality: pick(r, QUALITIES), audio: pick(r, [true, false, undefined]), alpha: pick(r, ALPHAS) };
    const s = r() * 3600 + 0.1;
    const ctx = JSON.stringify(o) + ` s=${s}`;
    const a = exportBytes(o, s);
    assert.ok(Number.isFinite(a) && a >= 0, `${ctx}：${a}`);
    assert.ok(Math.abs(exportBytes(o, 2 * s) - 2 * a) <= 2, `${ctx}：时长翻倍不是两倍`);
    assert.ok(exportBytes({ ...o, width: o.width + 200 }, s) >= a, `${ctx}：变宽反而小了`);
    assert.ok(exportBytes({ ...o, fps: o.fps * 2 }, s) >= a, `${ctx}：帧率翻倍反而小了`);
    const plain = !o.alpha && o.codec !== 'prores422hq';
    if (plain) {
      const q = QUALITIES.map((qq) => exportBytes({ ...o, quality: qq }, s));
      assert.ok(q[0]! <= q[1]! && q[1]! <= q[2]!, `${ctx}：质量档不单调 ${q}`);
      assert.ok(exportBytes({ ...o, audio: false }, s) <= exportBytes({ ...o, audio: true }, s), `${ctx}：关声音反而更大`);
    }
  }
  const base: Q = { width: 1080, height: 1920, fps: 30, codec: 'h264', quality: 'normal' };
  assert.ok(exportBytes({ ...base, codec: 'hevc' }, 60) < exportBytes(base, 60));
  assert.equal(exportBytes(base, 0), 0);
});

const FRAG: [string, string][] = [['语音识别程序', 'asr'], ['人脸检测', 'face-detect'], ['人脸关键点', 'face-mesh'], ['人声分离的模型', 'vocal-split'], ['人声分离模型', 'vocal-split'], ['人像抠图', 'cutout']];
const NOISE = ['还没装', '，', ' ', '请先到设置里下载', 'abc', '。', '\n'];

test('缺什么包的问法：对着独立的模型逐条对拍；同一功能只问一次；只有识别程序本身带 onlyRuntime', () => {
  const r = rng(404);
  for (let i = 0; i < 20000; i++) {
    const parts: string[] = [];
    const used = new Set<string>();
    for (let k = int(r, 0, 6); k > 0; k--) {
      if (r() < 0.6) { const [text, feat] = pick(r, FRAG); parts.push(text); used.add(feat); } else parts.push(pick(r, NOISE.concat(['语音识别', '字幕', '口播'])));
    }
    const msg = parts.join('');
    const got = packQueries(msg);
    const feats = got.map((q) => q.feature);
    const ctx = `${JSON.stringify(msg)} -> ${JSON.stringify(got)}`;
    assert.equal(new Set(feats).size, feats.length, `${ctx}：同一功能问了两次`);
    const direct = new Set<string>();
    if (/语音识别程序/.test(msg)) direct.add('asr');
    if (/人脸检测/.test(msg)) direct.add('face-detect');
    if (/人脸关键点/.test(msg)) direct.add('face-mesh');
    if (/人声分离的模型|人声分离模型/.test(msg)) direct.add('vocal-split');
    if (/人像抠图/.test(msg)) direct.add('cutout');
    const want = direct.size ? direct : /语音识别|字幕|口播/.test(msg) ? new Set(['asr']) : new Set<string>();
    assert.deepEqual(new Set(feats), want, ctx);
    for (const q of got) assert.equal(!!q.onlyRuntime, q.feature === 'asr' && /语音识别程序/.test(msg), ctx);
  }
  assert.deepEqual(packQueries('还没装语音识别程序包'), [{ feature: 'asr', onlyRuntime: true }]);
  assert.deepEqual(packQueries('完全无关的话'), []);
});

test('挑素材：多选没有重复、再点取消；单选永远至多一个；从电脑选来的接在后面且去重', () => {
  const r = rng(1234);
  const P = ['/a.mp4', '/b.mp4', '/c.mp4', '/d.mp4', '/空 格/e.mp4'];
  for (let i = 0; i < 20000; i++) {
    const list = P.filter(() => r() < 0.4).sort(() => r() - 0.5);
    const many = r() < 0.6, p = pick(r, P);
    const ctx = `list=${JSON.stringify(list)} p=${p} many=${many}`;
    const tg = togglePick(list, p, many);
    assert.equal(new Set(tg).size, tg.length, ctx);
    if (!many) assert.ok(tg.length <= 1, ctx);
    if (many) {
      assert.equal(tg.includes(p), !list.includes(p), `${ctx}：点一下该翻转`);
      assert.deepEqual(tg.filter((x) => x !== p), list.filter((x) => x !== p), `${ctx}：别的不该动`);
      if (!list.includes(p)) assert.deepEqual(togglePick(tg, p, true), list, `${ctx}：点两下没回原样`);
    } else if (!list.length) assert.deepEqual(togglePick(togglePick(list, p, false), p, false), [], ctx);
    const more = Array.from({ length: int(r, 0, 5) }, () => pick(r, P));
    const add = addPicks(list, more, many);
    const ctx2 = `${ctx} more=${JSON.stringify(more)} -> ${JSON.stringify(add)}`;
    if (many) {
      assert.deepEqual(add.slice(0, list.length), list, ctx2);
      assert.deepEqual(new Set(add), new Set([...list, ...more]), ctx2);
      assert.equal(new Set(add).size, add.length, ctx2);
    } else assert.ok(add.length <= 1 || add.length === list.length, ctx2);
  }
});
