import { test } from 'node:test';
import assert from 'node:assert/strict';
import { fontMenu, latest, matchScore, pushRecent, RECENT_MAX, usedFonts, type FontRow } from './fontMenu.ts';
import type { Font } from './fonts.ts';

function rng(seed: number) { let x = (seed | 0) || 1; return () => { x ^= x << 13; x ^= x >>> 17; x ^= x << 5; return (x >>> 0) / 4294967296; }; }
const NAMES = ['Noto Sans SC', 'Alibaba PuHuiTi', '思源宋体', 'Source Han Serif', 'HarmonyOS Sans', 'zcool kuaile', '站酷快乐体', 'Inter', 'Helvetica Neue', 'Arial-Bold', 'my_font v2', '手写 体', 'ABC', 'abc', 'Abc Def', 'A', '字'];
const QUERIES = ['', ' ', 'a', 'A', 'abc', 'ABC', 'sans', 'han', '思源', '体', 'neue', 'bold', 'v2', 'zzz', '  inter  ', '字', 'harmony os'];

function randomFonts(r: () => number): Font[] {
  const n = Math.floor(r() * 10);
  const fam = new Set<string>();
  const out: Font[] = [];
  for (let i = 0; i < n; i++) {
    const family = NAMES[Math.floor(r() * NAMES.length)]! + (r() < 0.4 ? ' ' + i : '');
    if (fam.has(family)) continue;
    fam.add(family);
    out.push({ family, name: r() < 0.5 ? family : NAMES[Math.floor(r() * NAMES.length)]!, ...(r() < 0.4 ? { cjk: false } : r() < 0.3 ? { cjk: true } : {}) });
  }
  return out;
}

test('字体搜索的像度（穷举 17 个名字 × 17 个搜索词）：0 到 4；整个一样 4、开头一样至少 3、含着至少 1、完全不沾边 0；大小写和前后空格不影响；空搜索词都是 1', () => {
  for (const name of NAMES) {
    for (const q of QUERIES) {
      const s = matchScore({ family: name, name }, q);
      const t = q.trim().toLowerCase(), n = name.toLowerCase();
      assert.ok([0, 1, 2, 3, 4].includes(s), `${name}/${q}`);
      if (!t) assert.equal(s, 1);
      else {
        if (n === t) assert.equal(s, 4, `${name}/${q}`);
        else if (n.startsWith(t)) assert.equal(s, 3, `${name}/${q}`);
        else if (n.includes(t)) assert.ok(s >= 1 && s <= 2, `${name}/${q}`);
        else if (s === 0) assert.ok(!n.includes(t));
        assert.equal(s === 0, !n.includes(t) && !n.split(/[\s\-_]+/).some((w) => w.startsWith(t)), `${name}/${q}`);
        assert.equal(matchScore({ family: name.toUpperCase(), name: name.toUpperCase() }, q.toUpperCase()), s);
        assert.equal(matchScore({ family: name, name }, ' ' + q + ' '), s);
      }
      const other = 'zzzz';
      assert.equal(matchScore({ family: other, name }, q), matchScore({ family: name, name: other }, q), '中文名英文名取像的那个，跟谁在哪个字段无关');
      assert.equal(matchScore({ family: name, name: other }, q), Math.max(matchScore({ family: name, name }, q), matchScore({ family: other, name: other }, q)));
    }
  }
});

test('字体菜单（随机）：没有空组、组的顺序固定、每个字体不丢不重、搜索只留像的并按像度从高到低', () => {
  const ORDER = ['inDraft', 'recent', 'cjk', 'latin'];
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed * 6007 + 11);
    const fonts = randomFonts(r);
    const fams = fonts.map((f) => f.family);
    const own = Array.from({ length: Math.floor(r() * 3) }, () => ({ family: r() < 0.6 && fams.length ? fams[Math.floor(r() * fams.length)]! : '自带字体 ' + Math.floor(r() * 3), ...(r() < 0.5 ? { file: 'fonts/x.ttf' } : {}) }));
    const used = Array.from({ length: Math.floor(r() * 4) }, () => (r() < 0.5 && fams.length ? fams[Math.floor(r() * fams.length)]! : r() < 0.2 ? '' : '没装的字 ' + Math.floor(r() * 3)));
    const recent = Array.from({ length: Math.floor(r() * 5) }, () => (r() < 0.6 && fams.length ? fams[Math.floor(r() * fams.length)]! : '随便 ' + Math.floor(r() * 3)));
    const query = QUERIES[Math.floor(r() * QUERIES.length)]!;
    const info = `seed ${seed} q=${JSON.stringify(query)} fonts=${JSON.stringify(fams)} own=${JSON.stringify(own)} used=${JSON.stringify(used)} recent=${JSON.stringify(recent)}`;
    const menu = fontMenu({ fonts, own, used, recent, query });
    const byId = new Map(menu.map((g) => [g.id, g.rows]));
    assert.ok(menu.every((g) => g.rows.length > 0), info + ' 有空组');
    const idx = menu.map((g) => ORDER.indexOf(g.id));
    assert.ok(idx.every((v, i) => v >= 0 && (i === 0 || v > idx[i - 1]!)), info + ' 组的顺序不对');
    assert.equal(menu.length, new Set(menu.map((g) => g.id)).size);
    const searching = !!query.trim();
    if (searching) assert.ok(!byId.has('recent'), info + ' 搜的时候不列最近用的');

    const full = new Map(fontMenu({ fonts, own, used, recent, query: '' }).map((g) => [g.id, g.rows]));
    const cjkWant = fonts.filter((f) => f.cjk !== false).map((f) => f.family), latinWant = fonts.filter((f) => f.cjk === false).map((f) => f.family);
    assert.deepEqual((full.get('cjk') ?? []).map((x) => x.family), cjkWant, info);
    assert.deepEqual((full.get('latin') ?? []).map((x) => x.family), latinWant, info);
    const draftWant = [...new Set([...own.map((o) => o.family), ...used])].filter(Boolean);
    assert.deepEqual((full.get('inDraft') ?? []).map((x) => x.family), draftWant, info);
    const recentWant = recent.filter((f) => fams.includes(f) || own.some((o) => o.family === f));
    assert.deepEqual((full.get('recent') ?? []).map((x) => x.family), recentWant, info);
    for (const row of full.get('inDraft') ?? []) {
      const known = fams.includes(row.family) || own.some((o) => o.family === row.family);
      assert.equal(!!row.gone, !known, `${info} ${row.family} gone 标错`);
      const o = own.find((x) => x.family === row.family);
      assert.equal(row.draftFile, o?.file, `${info} ${row.family} 草稿字体文件`);
    }

    if (searching) {
      for (const g of menu) {
        const want = (full.get(g.id) as FontRow[]).map((row, i) => ({ row, i, s: matchScore(row, query) })).filter((x) => x.s > 0);
        assert.deepEqual(g.rows, want.sort((a, b) => b.s - a.s || a.i - b.i).map((x) => x.row), `${info} 组 ${g.id}`);
        assert.ok(g.rows.every((row) => matchScore(row, query) > 0));
      }
      for (const id of ['inDraft', 'cjk', 'latin'] as const) {
        const kept = (full.get(id) ?? []).filter((row) => matchScore(row, query) > 0).length;
        assert.equal(byId.get(id)?.length ?? 0, kept, `${info} 组 ${id} 搜索漏了`);
      }
    } else assert.deepEqual(menu, fontMenu({ fonts, own, used, recent }), info);
  }
});

test('最近用的（随机的列表 × 10 个字体名 × 空）：新的在最前、不重复、最多 8 个、空名不记；记两次跟一次一样；其余相对顺序不变', () => {
  const pool = ['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j'];
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed * 313);
    const list = [...pool].sort(() => r() - 0.5).slice(0, Math.floor(r() * 11)).slice(0, RECENT_MAX);
    for (const f of [...pool, '']) {
      const before = [...list];
      const got = pushRecent(list, f);
      assert.deepEqual(list, before, '输入被改了');
      assert.notEqual(got, list, '要返回新数组');
      if (!f) { assert.deepEqual(got, list); continue; }
      assert.equal(got[0], f);
      assert.ok(got.length <= RECENT_MAX && new Set(got).size === got.length, `seed ${seed} ${JSON.stringify(got)}`);
      assert.deepEqual(got.slice(1), list.filter((x) => x !== f).slice(0, RECENT_MAX - 1));
      assert.deepEqual(pushRecent(got, f), got);
    }
  }
  assert.ok(pushRecent(['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h'], 'z').length === RECENT_MAX);
});

test('草稿里用到的字体：只认 style.font 和 runs[].font，模板参数里的 font 不算；多条时间线、嵌套都算；去重、空白不算', () => {
  for (let seed = 1; seed <= 1500; seed++) {
    const r = rng(seed * 59 + 9);
    const want = new Set<string>();
    const mkClip = (i: number) => {
      const f = () => ['宋体 A', 'Kai', '', '  ', 'Hei ' + (i % 3)][Math.floor(r() * 5)]!;
      const style = r() < 0.6 ? { font: f(), size: 40 } : {};
      const runs = r() < 0.5 ? [{ text: 'x', font: f() }, { text: 'y' }] : [];
      const params = r() < 0.5 ? { fill: { vars: { font: 'TEMPLATE-ONLY' } }, font: 'TEMPLATE-ONLY', style: { font: 'TEMPLATE-ONLY' }, runs: [{ font: 'TEMPLATE-ONLY' }] } : {};
      for (const v of [(style as { font?: string }).font, ...runs.map((x) => (x as { font?: string }).font)]) if (typeof v === 'string' && v.trim()) want.add(v);
      return { id: 'c' + i, source: { type: 'text', text: 't', params }, style, runs, font: 'IGNORED-TOP' };
    };
    const tracks = Array.from({ length: Math.floor(r() * 3) }, (_, t) => ({ id: 't' + t, clips: Array.from({ length: Math.floor(r() * 4) }, (_, i) => mkClip(t * 10 + i)) }));
    const timelines = r() < 0.5 ? [{ tracks: [{ clips: [mkClip(99)] }] }] : [];
    const got = usedFonts({ tracks, timelines });
    assert.deepEqual(new Set(got), want, `seed ${seed}`);
    assert.equal(got.length, new Set(got).size);
    assert.ok(!got.includes('TEMPLATE-ONLY') && !got.includes('IGNORED-TOP'));
  }
  assert.deepEqual(usedFonts(null), []);
  assert.deepEqual(usedFonts({}), []);
});

async function settle() { for (let i = 0; i < 6; i++) await new Promise<void>((ok) => setImmediate(ok)); }

test('试看发给播放器（随机的调用和完成顺序，含出错）：任何时刻最多一个在途；不连发重复值；只发被指过的值；全部做完后播放器停在最后指的那款；出错不卡死', async () => {
  for (let seed = 1; seed <= 400; seed++) {
    const r = rng(seed * 2741 + 5);
    const first: string | null = r() < 0.5 ? null : 'first';
    const pending: { value: string | null; done: (fail: boolean) => void }[] = [];
    const sent: (string | null)[] = [];
    let inflight = 0, maxInflight = 0;
    const send = (v: string | null) => {
      sent.push(v);
      inflight++;
      maxInflight = Math.max(maxInflight, inflight);
      return new Promise<void>((resolve, reject) => {
        pending.push({ value: v, done: (fail) => { inflight--; if (fail) reject(new Error('boom')); else resolve(); } });
      });
    };
    const go = latest(send, first);
    const called: (string | null)[] = [];
    const steps = 3 + Math.floor(r() * 14);
    for (let s = 0; s < steps; s++) {
      if (r() < 0.65 || !pending.length) {
        const v = r() < 0.15 ? null : 'f' + Math.floor(r() * 4);
        called.push(v);
        go(v);
      } else {
        pending.shift()!.done(r() < 0.2);
        await settle();
      }
      assert.ok(maxInflight <= 1, `seed ${seed} 同时在途 ${maxInflight} 个`);
    }
    while (pending.length) { pending.shift()!.done(false); await settle(); }
    await settle();
    const info = `seed ${seed} first=${first} 调用 ${JSON.stringify(called)} 发出 ${JSON.stringify(sent)}`;
    assert.ok(maxInflight <= 1, info);
    for (let i = 0; i < sent.length; i++) {
      assert.ok(called.includes(sent[i]!), info + ' 发了没指过的');
      assert.notEqual(sent[i], i ? sent[i - 1] : first, info + ' 连发了重复的');
    }
    if (called.length) {
      const lastCalled = called.at(-1)!;
      const lastSent = sent.length ? sent.at(-1)! : first;
      assert.equal(lastSent, lastCalled, info + ' 最后发出去的不是最后指的');
    }
  }
});
