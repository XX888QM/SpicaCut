import { test } from 'node:test';
import assert from 'node:assert/strict';
import { FRAME0, frameOf, hiddenOf, mediaAt, paramsOf, setParams, startMax, startOf, stretches, textOf, tplById, tplOf, varOf, withFrame, withHidden, withMedia, withStart, withText, withTheme, withVar, type Params, type MediaIn } from './templateFill.ts';
import { TEMPLATES } from './templates.gen.ts';
import type { Clip } from '../types';

function rng(seed: number) { let x = (seed | 0) || 1; return () => { x ^= x << 13; x ^= x >>> 17; x ^= x << 5; return (x >>> 0) / 4294967296; }; }
const ids = Object.keys(TEMPLATES);
const clone = <T>(v: T): T => JSON.parse(JSON.stringify(v));
const WORDS = ['', ' ', '  ', '新店开业', '标题写在这里', '一', 'abc', '😀😀😀', '带 空格 的', '\n', '字'.repeat(40), '中文and English混合', '𠮷野家', 'a'.repeat(300)];

function assertTidy(p: Params, where: string) {
  if (p.fill === undefined) return;
  assert.ok(Object.keys(p.fill).length > 0, `${where}：留了空的 fill`);
  for (const k of ['texts', 'vars', 'frames', 'starts'] as const) if (k in p.fill) assert.ok(Object.keys(p.fill[k]!).length > 0, `${where}：留了空的 ${k}`);
  for (const k of ['media', 'hide'] as const) if (k in p.fill) assert.ok(p.fill[k]!.length > 0, `${where}：留了空的 ${k}`);
}

test('B089（穷举 46 套模板）：每套模板的每一句字都有非空默认字、默认字不超最多几个字、编号不重复；按编号、按 templates/yx- 前缀都找得到', () => {
  assert.equal(ids.length, 46);
  for (const id of ids) {
    const tpl = TEMPLATES[id]!;
    assert.ok(tpl.fields.length > 0 || tpl.slots.length > 0, `${id} 没有任何能改的`);
    const seen = new Set<string>();
    for (const f of tpl.fields) {
      assert.ok(f.default.trim().length > 0, `${id}/${f.id} 默认字是空的：放上去改不了字也看不到示例字`);
      assert.ok([...f.default].length <= f.max && f.max > 0, `${id}/${f.id} 默认字超过最多字数`);
      assert.ok(!seen.has(f.id), `${id} 字段编号重复 ${f.id}`);
      seen.add(f.id);
    }
    assert.equal(tplById(id), tpl);
    assert.equal(tplById('templates/' + id), tpl);
    assert.equal(tplById('templates/yx-' + id), tpl);
    assert.equal(tplById('yx-' + id), tpl);
    for (const k of tpl.edit) assert.ok(k in tpl.vars, `${id} 能改的颜色 ${k} 不在默认配色里`);
    for (const [i, th] of (tpl.themes ?? []).entries()) for (const k of tpl.edit) assert.ok(k in th, `${id} 第 ${i} 套配色缺 ${k}`);
    for (const l of tpl.layers ?? []) assert.ok(l.from < l.to, `${id} 层 ${l.name} 起止不对`);
  }
  for (const bad of ['', 'nope', '__proto__', 'constructor', 'toString', 'text:', 'hasOwnProperty']) assert.equal(tplById(bad), undefined, bad);
});

test('B089：tplOf 只认模板片段；一键成片那几套（params.make）、别的类型、没有片段都回 undefined', () => {
  const mk = (source: Record<string, unknown>) => ({ id: 'c', start: 0, src_out: 1, source }) as unknown as Clip;
  for (const id of ids) {
    assert.equal(tplOf(mk({ type: 'template', template: id })), TEMPLATES[id]);
    assert.equal(tplOf(mk({ type: 'template', template: id, params: { make: 'x' } })), undefined);
    assert.equal(tplOf(mk({ type: 'text', template: id })), undefined);
  }
  assert.equal(tplOf(undefined), undefined);
});

test('B089：对每套模板每一句字，任意输入改字，结果要么没有这一句（用默认），要么是不空、不等于默认、不超最多字数的原话；textOf 总有字可显示', () => {
  for (const id of ids) {
    const tpl = TEMPLATES[id]!;
    for (const f of tpl.fields) {
      assert.equal(textOf({}, tpl, f.id), f.default);
      for (const [wi, w] of WORDS.entries()) {
        for (const extra of [{}, { secs: 4 }, { fill: { texts: { [f.id]: '旧' } } }, { fill: { vars: { accent: '#fff' } } }] as Params[]) {
          const before = clone(extra);
          const p = withText(extra, tpl, f.id, w);
          assert.deepEqual(extra, before, `${id}/${f.id} 输入被改了`);
          assertTidy(p, `${id}/${f.id} 词${wi}`);
          const cut = [...w].slice(0, f.max).join('');
          const got = p.fill?.texts?.[f.id];
          if (!cut.trim() || cut === f.default) assert.equal(got, undefined, `${id}/${f.id} ${JSON.stringify(w)} 应当去掉`);
          else assert.equal(got, cut, `${id}/${f.id} ${JSON.stringify(w)}`);
          assert.ok([...textOf(p, tpl, f.id)].length <= f.max && textOf(p, tpl, f.id).trim().length > 0);
          assert.deepEqual(withText(p, tpl, f.id, w), p, '同一句话改两次跟一次一样');
          assert.equal(p.secs, (extra as { secs?: number }).secs, '别的参数不动');
          if ((extra as Params).fill?.vars) assert.deepEqual(p.fill?.vars, (extra as Params).fill!.vars, '改字不动颜色');
        }
      }
    }
    assert.equal(withText({ secs: 1 }, tpl, 'no-such-field', '字').fill, undefined);
  }
});

test('B089：多句字互不串，随机改几句、改回默认、再改，每句的现值只看自己最后一次改的', () => {
  for (let seed = 1; seed <= 600; seed++) {
    const r = rng(seed), id = ids[Math.floor(r() * ids.length)]!, tpl = TEMPLATES[id]!;
    if (!tpl.fields.length) continue;
    let p: Params = { secs: 4 };
    const want = new Map<string, string>();
    for (let i = 0; i < 12; i++) {
      const f = tpl.fields[Math.floor(r() * tpl.fields.length)]!;
      const w = r() < 0.25 ? f.default : WORDS[Math.floor(r() * WORDS.length)]!;
      p = withText(p, tpl, f.id, w);
      const cut = [...w].slice(0, f.max).join('');
      want.set(f.id, !cut.trim() ? f.default : cut);
    }
    for (const f of tpl.fields) assert.equal(textOf(p, tpl, f.id), want.get(f.id) ?? f.default, `seed ${seed} ${id}/${f.id}`);
    assertTidy(p, `seed ${seed}`);
  }
});

test('颜色（穷举 46 套 × 每个能改的颜色）：改成别的色就存、改成默认色（大小写不论）就去掉；换整套配色只清能改的颜色、保留字体和字', () => {
  for (const id of ids) {
    const tpl = TEMPLATES[id]!;
    for (const key of tpl.edit) {
      const def = varOf({}, tpl, key);
      const other = def.toLowerCase() === '#123456' ? '#654321' : '#123456';
      const a = withVar({ secs: 1 }, tpl, key, other);
      assert.equal(a.fill?.vars?.[key], other, `${id}/${key}`);
      assert.equal(varOf(a, tpl, key), other);
      for (const d of [def, def.toUpperCase(), def.toLowerCase()]) assert.deepEqual(withVar(a, tpl, key, d), { secs: 1 }, `${id}/${key} 改回默认 ${d}`);
      assert.deepEqual(withVar(a, tpl, key, null), { secs: 1 });
      assertTidy(a, id);
    }
    for (let th = 0; th < (tpl.themes?.length ?? 0); th++) {
      let p: Params = withText({ secs: 2 }, tpl, tpl.fields[0]?.id ?? 'x', '改过的字');
      for (const key of tpl.edit) p = withVar(p, tpl, key, '#010203');
      p = { ...p, fill: { ...p.fill, vars: { ...p.fill?.vars, font: 'kai' } } };
      const q = withTheme(p, tpl, th);
      assert.equal(q.fill?.theme, th);
      for (const key of tpl.edit) assert.equal(varOf(q, tpl, key), tpl.themes![th]![key] ?? '#000000', `${id} 配色 ${th}/${key} 应回到这套配色的颜色`);
      assert.equal(q.fill?.vars?.font, 'kai', '字体保留');
      assert.deepEqual(q.fill?.texts, p.fill?.texts, '字保留');
    }
    assert.equal(withTheme({ secs: 3 }, tpl, 999).fill, undefined);
    assert.equal(withTheme({ secs: 3 }, tpl, -1).fill, undefined);
  }
});

test('换素材（随机）：换第 i 格后第 i 格是新的；别的格看起来跟原来一样（轮着用的展开成每格一项）；起点只清这一格；长度不小于格数', () => {
  const withSlots = ids.filter((k) => TEMPLATES[k]!.slots.length);
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed * 7919), id = withSlots[Math.floor(r() * withSlots.length)]!, tpl = TEMPLATES[id]!;
    const have = Math.floor(r() * (tpl.slots.length + 3));
    const media: MediaIn[] = Array.from({ length: have }, (_, k) => ({ path: `/素材 ${k}/中文.mp4`, video: r() < 0.5, secs: 1 + Math.floor(r() * 30) }));
    const starts: Record<string, number> = {};
    for (let k = 0; k < tpl.slots.length; k++) if (r() < 0.5) starts[k] = Math.round(r() * 50) / 10 + 0.1;
    const p: Params = { secs: 3, fill: { ...(have ? { media } : {}), ...(Object.keys(starts).length ? { starts } : {}) } };
    const i = Math.floor(r() * (tpl.slots.length + 2));
    const nm: MediaIn = { path: '/新/换.jpg', video: false };
    const before = clone(p);
    const q = withMedia(p, tpl, i, nm);
    assert.deepEqual(p, before, `seed ${seed} 输入被改了`);
    assertTidy(q, `seed ${seed}`);
    assert.deepEqual(mediaAt(q, i), nm, `seed ${seed}`);
    const n = Math.max(tpl.slots.length, have, i + 1);
    assert.ok(q.fill!.media!.length >= n);
    for (let j = 0; j < n; j++) if (j !== i) assert.deepEqual(mediaAt(q, j), mediaAt(p, j) ?? nm, `seed ${seed} id=${id} have=${have} i=${i} 第 ${j} 格变了`);
    assert.equal(startOf(q, i), 0, '换了素材起点回到从头');
    for (const [k, v] of Object.entries(starts)) if (Number(k) !== i) assert.equal(q.fill?.starts?.[k], v, `别的格起点不动 ${k}`);
  }
});

test('起点（穷举 每套模板每个空位 × 素材时长 0.1~60.0 秒每 0.1 一档）：startMax 是「剩下的刚好放完这一格」的最大 0.1 档；放不了就回 null', () => {
  let n = 0;
  for (const id of ids) {
    const tpl = TEMPLATES[id]!;
    for (const [i, slot] of tpl.slots.entries()) {
      for (let tenth = 1; tenth <= 600; tenth++) {
        const secs = tenth / 10;
        const p: Params = { fill: { media: [{ path: '/a.mp4', video: true, secs }] } };
        const m = startMax(p, tpl, i);
        n++;
        if (stretches(tpl)) { assert.equal(m, null, `${id} 口播包装不给设起点`); continue; }
        if (m === null) { assert.ok(secs - slot.secs < 0.1 - 1e-6, `${id} 第 ${i} 格 素材 ${secs}s 格 ${slot.secs}s 明明能设却回了 null`); continue; }
        assert.ok(Math.abs(m * 10 - Math.round(m * 10)) < 1e-9 && m >= 0.1, `${id} ${secs}: ${m} 不是 0.1 一档`);
        assert.ok(secs - m >= slot.secs - 1e-6, `${id} 第 ${i} 格 素材 ${secs}s 从 ${m} 开始放不满 ${slot.secs}s`);
        assert.ok(secs - (m + 0.1) < slot.secs + 1e-6, `${id} 第 ${i} 格 素材 ${secs}s：${m} 还能再往后一档`);
      }
    }
  }
  assert.ok(n > 10_000);
  const tpl = TEMPLATES.burn!;
  assert.equal(startMax({ fill: { media: [{ path: '/a.jpg', video: false, secs: 99 }] } }, tpl, 0), null, '图片没有起点');
  assert.equal(startMax({ fill: { media: [{ path: '/a.mp4', video: true }] } }, tpl, 0), null, '不知道多长');
  assert.equal(startMax({}, tpl, 0), null);
  assert.equal(startMax({ fill: { media: [{ path: '/a.mp4', video: true, secs: 99 }] } }, tpl, 99), null, '没有这一格');
});

test('起点：任意输入（含负数、NaN、无穷、超大）设起点，要么去掉，要么落在 (0, startMax] 的 0.1 档上；设两次跟一次一样', () => {
  const vals = [null, 0, -5, -0.04, 0.04, 0.05, 0.1, 0.15, 1.234, 7, 59.99, 1e9, -1e9, Infinity, -Infinity, NaN, Number.MAX_VALUE, 1e-12];
  const tpl = TEMPLATES.burn!;
  for (const secs of [0, 0.5, 1, 2.3, 3.04, 9, 30, 61.7]) {
    for (let i = 0; i < tpl.slots.length; i++) {
      const p: Params = { fill: { media: [{ path: '/a.mp4', video: true, secs }] } };
      const max = startMax(p, tpl, i);
      for (const v of vals) {
        const q = withStart(p, tpl, i, v);
        assertTidy(q, `${secs}/${i}/${v}`);
        const got = startOf(q, i);
        if (max === null) assert.equal(got, 0, `${secs}/${i}/${v} 设不了的不留`);
        else {
          assert.ok(got === 0 || (got >= 0.1 - 1e-9 && got <= max + 1e-9), `${secs}/${i}/${v} → ${got} 超出 (0, ${max}]`);
          assert.ok(Math.abs(got * 10 - Math.round(got * 10)) < 1e-9 && Number.isFinite(got), `${secs}/${i}/${v} → ${got}`);
          if (v !== null && Number.isFinite(v) && v >= 0.05 && v <= max) assert.ok(Math.abs(got - v) <= 0.05 + 1e-9, `${v} 取档偏了 ${got}`);
        }
        assert.deepEqual(withStart(q, tpl, i, v), q);
      }
    }
  }
});

test('取景（随机，含越界、NaN、无穷）：存下来的取景永远在 x/y 属于 [0,1]、zoom 属于 [1,3]、三位小数；调回默认就去掉；调两次跟一次一样', () => {
  const vals = [0, 1, 0.5, -3, 7, 0.1234567, Infinity, -Infinity, NaN, 1e9, 2.9999, 3.0004, 0.9996];
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed * 31 + 7), pick = () => vals[Math.floor(r() * vals.length)]!;
    const change: Partial<{ fit: 'cover' | 'contain'; x: number; y: number; zoom: number }> = {};
    if (r() < 0.6) change.x = pick();
    if (r() < 0.6) change.y = pick();
    if (r() < 0.6) change.zoom = pick();
    if (r() < 0.5) change.fit = r() < 0.5 ? 'contain' : 'cover';
    const i = Math.floor(r() * 9);
    const start: Params = r() < 0.5 ? {} : { fill: { frames: { [i]: { fit: 'contain', x: 0.2, y: 0.9, zoom: 2 } } } };
    const q = withFrame(start, i, change);
    const f = frameOf(q, i);
    const info = `seed ${seed} change=${JSON.stringify(change)}`;
    assert.ok(f.x >= 0 && f.x <= 1 && f.y >= 0 && f.y <= 1 && f.zoom >= 1 && f.zoom <= 3, `${info} → ${JSON.stringify(f)}`);
    assert.ok(f.fit === 'cover' || f.fit === 'contain');
    for (const v of [f.x, f.y, f.zoom]) assert.ok(Math.abs(v * 1000 - Math.round(v * 1000)) < 1e-6, info);
    assert.deepEqual(withFrame(q, i, change), q, info + ' 不幂等');
    assertTidy(q, info);
  }
});

test('取景（排除 NaN）：有限数和无穷都夹得住；没动过的格子不受影响；调回默认或 null 就去掉', () => {
  const vals = [0, 1, 0.5, -3, 7, 0.1234567, Infinity, -Infinity, 1e9, 2.9999, 3.0004, 0.9996, 1e-9];
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed * 17 + 3), pick = () => vals[Math.floor(r() * vals.length)]!;
    const i = Math.floor(r() * 9), j = (i + 1 + Math.floor(r() * 8)) % 9;
    const other = { fit: 'contain' as const, x: 0.3, y: 0.7, zoom: 1.5 };
    const start: Params = { fill: { frames: { [j]: other } } };
    const change = { x: pick(), y: pick(), zoom: pick() };
    const q = withFrame(start, i, change);
    const f = frameOf(q, i);
    const info = `seed ${seed} change=${JSON.stringify(change)}`;
    assert.ok(f.x >= 0 && f.x <= 1 && f.y >= 0 && f.y <= 1 && f.zoom >= 1 && f.zoom <= 3, `${info} → ${JSON.stringify(f)}`);
    for (const v of [f.x, f.y, f.zoom]) assert.ok(Math.abs(v * 1000 - Math.round(v * 1000)) < 1e-6, info);
    assert.deepEqual(withFrame(q, i, change), q, info + ' 不幂等');
    assert.deepEqual(frameOf(q, j), other, `${info} 动了别的格`);
    assert.deepEqual(frameOf({}, i), FRAME0);
  }
  assert.deepEqual(withFrame({ secs: 1, fill: { frames: { 2: { fit: 'contain', x: 1, y: 1, zoom: 3 } } } }, 2, null), { secs: 1 });
  assert.deepEqual(withFrame({}, 0, { ...FRAME0 }), {});
});

test('藏层（随机顺序、重复藏）：hide 永远从小到大、不重复；藏了再露出回到原样', () => {
  for (let seed = 1; seed <= 2000; seed++) {
    const r = rng(seed * 13 + 1);
    const ops = Array.from({ length: 1 + Math.floor(r() * 12) }, () => ({ i: Math.floor(r() * 9), on: r() < 0.6 }));
    let p: Params = { secs: 2 };
    for (const o of ops) p = withHidden(p, o.i, o.on);
    const want = new Map<number, boolean>();
    for (const o of ops) want.set(o.i, o.on);
    const shown = [...want].filter(([, on]) => on).map(([i]) => i).sort((a, b) => a - b);
    assert.deepEqual(p.fill?.hide ?? [], shown, `seed ${seed}`);
    for (let i = 0; i < 9; i++) assert.equal(hiddenOf(p, i), shown.includes(i));
    assertTidy(p, `seed ${seed}`);
    const i = Math.floor(r() * 9);
    assert.deepEqual(withHidden(withHidden(p, i, true), i, false).fill?.hide?.filter((x) => x !== i) ?? [], shown.filter((x) => x !== i));
  }
});

test('各种改法随机连着做：每一步结果都不留空壳、不丢 secs 这类模板自己的参数；setParams 原样写回 /source/params', () => {
  for (let seed = 1; seed <= 1500; seed++) {
    const r = rng(seed * 101 + 5), id = ids[Math.floor(r() * ids.length)]!, tpl = TEMPLATES[id]!;
    let p: Params = { secs: 4, keep: { deep: [1, 2] } };
    for (let step = 0; step < 14; step++) {
      const k = Math.floor(r() * 6);
      if (k === 0 && tpl.fields.length) p = withText(p, tpl, tpl.fields[Math.floor(r() * tpl.fields.length)]!.id, WORDS[Math.floor(r() * WORDS.length)]!);
      else if (k === 1 && tpl.edit.length) p = withVar(p, tpl, tpl.edit[Math.floor(r() * tpl.edit.length)]!, r() < 0.3 ? null : '#' + Math.floor(r() * 0xffffff).toString(16).padStart(6, '0'));
      else if (k === 2 && tpl.slots.length) p = withMedia(p, tpl, Math.floor(r() * tpl.slots.length), { path: '/m' + step, video: r() < 0.5, secs: 1 + Math.floor(r() * 20) });
      else if (k === 3) p = withHidden(p, Math.floor(r() * 5), r() < 0.5);
      else if (k === 4 && tpl.slots.length) p = withFrame(p, Math.floor(r() * tpl.slots.length), r() < 0.2 ? null : { zoom: 1 + r() * 3, x: r() });
      else if (k === 5 && tpl.slots.length) p = withStart(p, tpl, Math.floor(r() * tpl.slots.length), r() * 10);
      assertTidy(p, `seed ${seed} 步 ${step}`);
      assert.equal(p.secs, 4);
      assert.deepEqual(p.keep, { deep: [1, 2] });
    }
    const clip = { id: 'cc', start: 0, src_out: 1, source: { type: 'template', template: id, params: p } } as unknown as Clip;
    assert.deepEqual(setParams(clip, p), { op: 'set', clip: 'cc', path: '/source/params', value: p });
    assert.deepEqual(paramsOf(clip), p);
  }
});

test('多个颜色互不串（合成一套带 3 组不同配色的模板，随机改色、改回、切配色）：每个颜色的现值只看当前这组配色的默认色和自己最后一次改的；跟当前配色默认一样的不落盘；改一个不丢别的', () => {
  const base = Object.values(TEMPLATES).find((x) => x.edit.length >= 2)!;
  const palette = (n: number) => Object.fromEntries(Object.keys(base.vars).map((k, i) => [k, '#' + ((n * 0x112233 + i * 0x0a0b0c + 0xabcdef) & 0xffffff).toString(16).padStart(6, '0')]));
  const tpl = { ...base, themes: [base.vars, palette(1), palette(2)] };
  for (const k of tpl.edit) assert.equal(new Set(tpl.themes.map((th) => th[k]!.toLowerCase())).size, 3, `合成配色的 ${k} 三组要各不相同`);
  for (let seed = 1; seed <= 2000; seed++) {
    const r = rng(seed * 53 + 11);
    let p: Params = { secs: 4 };
    let theme = 0;
    const own = new Map<string, string>();
    for (let step = 0; step < 14; step++) {
      const key = tpl.edit[Math.floor(r() * tpl.edit.length)]!;
      const def = tpl.themes[theme]![key]!;
      const k = r();
      if (k < 0.2) { theme = Math.floor(r() * 3); p = withTheme(p, tpl, theme); own.clear(); }
      else if (k < 0.35) { p = withVar(p, tpl, key, null); own.delete(key); }
      else if (k < 0.5) { p = withVar(p, tpl, key, r() < 0.5 ? def.toUpperCase() : def); own.delete(key); }
      else { const c = '#' + Math.floor(r() * 0xffffff).toString(16).padStart(6, '0'); p = withVar(p, tpl, key, c); if (c === def.toLowerCase()) own.delete(key); else own.set(key, c); }
      const info = `seed ${seed} 步 ${step} 配色 ${theme}`;
      for (const e of tpl.edit) assert.equal(varOf(p, tpl, e), own.get(e) ?? tpl.themes[theme]![e], `${info} 颜色 ${e}`);
      assert.deepEqual(p.fill?.vars ?? {}, Object.fromEntries(own), `${info} 落盘的颜色`);
      assert.equal(p.fill?.theme ?? 0, theme, info);
      assertTidy(p, info);
    }
  }
});
