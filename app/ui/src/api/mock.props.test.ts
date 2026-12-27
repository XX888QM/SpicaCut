import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { mock } from './mock.ts';
import type { Commands, Folders, ProjectInfo, Settings } from './types.ts';

function rng(seed: number) { let x = (seed | 0) || 1; return () => { x ^= x << 13; x ^= x >>> 17; x ^= x << 5; return (x >>> 0) / 4294967296; }; }
const int = (r: () => number, lo: number, hi: number) => lo + Math.floor(r() * (hi - lo + 1));
const pick = <T,>(r: () => number, xs: readonly T[]): T => xs[Math.floor(r() * xs.length)]!;
const realSetTimeout = globalThis.setTimeout;
globalThis.setTimeout = ((fn: () => void, ms?: number, ...a: unknown[]) => realSetTimeout(fn, ms !== undefined && ms <= 50 ? 0 : ms, ...a)) as typeof setTimeout;
const call = mock.call as <K extends keyof Commands>(cmd: K, args: Commands[K][0]) => Promise<Commands[K][1]>;

function contractCommands(): string[] {
  const src = readFileSync(join(import.meta.dirname, 'types.ts'), 'utf8');
  const start = src.indexOf('export interface Commands {');
  assert.ok(start > 0);
  let depth = 0, end = start;
  for (let i = src.indexOf('{', start); i < src.length; i++) { if (src[i] === '{') depth++; if (src[i] === '}' && --depth === 0) { end = i; break; } }
  return [...src.slice(start, end).matchAll(/^  ([a-z][a-z0-9_]*): \[/gm)].map((m) => m[1]!);
}

test('假命令表跟合同一一对上：合同里每个命令假外壳都认得（不会冒「不是函数」）；没有重名', async () => {
  const names = contractCommands();
  assert.ok(names.length > 100, `合同命令只读到 ${names.length} 条`);
  assert.equal(new Set(names).size, names.length, '合同里有重名命令');
  const missing: string[] = [];
  for (const n of names) {
    try { await Promise.race([(mock.call as (c: string, a: unknown) => Promise<unknown>)(n, undefined), new Promise((ok) => setTimeout(ok, 1500))]); } catch (e) {
      if (e instanceof TypeError && /is not a function/.test(e.message)) missing.push(n);
    }
  }
  assert.deepEqual(missing, [], '合同里有、假外壳没有');
});

test('假草稿：随机建、改名、复制、删除，跟一个简单模型对拍；列表按修改时间新到旧；返回的都是拷贝（改了不影响里面）', async () => {
  for (let seed = 1; seed <= 30; seed++) {
    const r = rng(seed * 977);
    const model = new Map<string, string>();
    for (const p of await call('project_list', {})) model.set(p.id, p.name);
    const trashed = new Set<string>();
    for (let step = 0; step < 40; step++) {
      const ids = [...model.keys()];
      const op = pick(r, ['create', 'rename', 'dup', 'delete', 'list'] as const);
      const ctx = `seed ${seed} step ${step} ${op}`;
      if (op === 'create') {
        const name = pick(r, ['', '新片', '中文 名字', '  ']);
        const p = await call('project_create', { name });
        assert.ok(!model.has(p.id), `${ctx}：id 重复`);
        assert.ok(p.name.length > 0, ctx);
        model.set(p.id, p.name);
      } else if (op === 'rename' && ids.length) {
        const id = pick(r, ids), name = pick(r, ['改名', 'abc', '甲乙']);
        const p = await call('project_rename', { id, name });
        assert.equal(p.name, name, ctx); model.set(id, name);
      } else if (op === 'dup' && ids.length) {
        const id = pick(r, ids);
        const c = await call('project_duplicate', { id });
        assert.ok(!model.has(c.id) && c.id !== id, `${ctx}：副本 id 重复`);
        assert.ok(c.name.startsWith(model.get(id)!), ctx);
        model.set(c.id, c.name);
      } else if (op === 'delete' && ids.length) {
        const id = pick(r, ids);
        await call('project_delete', { id });
        model.delete(id); trashed.add(id);
      } else if (op === 'list') {
        const list = await call('project_list', {});
        assert.deepEqual(new Set(list.map((p) => p.id)), new Set(model.keys()), ctx);
        for (let i = 1; i < list.length; i++) assert.ok(list[i - 1]!.modifiedAt >= list[i]!.modifiedAt, `${ctx}：没按修改时间排`);
        list.forEach((p: ProjectInfo) => { p.name = '被改了'; });
        const again = await call('project_list', {});
        assert.ok(again.every((p) => p.name !== '被改了'), `${ctx}：列表不是拷贝`);
        const bin = await call('project_trash_list', undefined);
        for (const id of trashed) assert.ok(bin.some((b) => b.id === id), `${ctx}：删了的草稿不在回收站 ${id}`);
        assert.ok(bin.every((b) => !model.has(b.id)), `${ctx}：回收站里的草稿还在列表里`);
      }
    }
  }
});

test('假文件夹：删非空文件夹被拒绝、移动后 placed 跟模型一样、移到最外面就从 placed 里去掉；返回的是拷贝', async () => {
  const r = rng(42);
  const ids = Array.from({ length: 6 }, (_, i) => `x${i}`);
  const model: Record<string, string> = {};
  const fids: string[] = [];
  for (let step = 0; step < 1500; step++) {
    const op = pick(r, ['create', 'move', 'out', 'delete', 'rename'] as const);
    let got: Folders | null = null;
    if (op === 'create') { got = await call('folder_create', { name: pick(r, ['甲', '乙 ', 'c']) }); fids.push(got.folders.at(-1)!.id); }
    else if (op === 'move' && fids.length) { const f = pick(r, fids), some = ids.filter(() => r() < 0.5); got = await call('folder_move', { ids: some, folder: f }); for (const i of some) model[i] = f; }
    else if (op === 'out') { const some = ids.filter(() => r() < 0.5); got = await call('folder_move', { ids: some, folder: null }); for (const i of some) delete model[i]; }
    else if (op === 'delete' && fids.length) {
      const f = pick(r, fids), n = Object.values(model).filter((x) => x === f).length;
      if (n) await assert.rejects(call('folder_delete', { folder: f }), { code: 'invalid' }, `step ${step}：里面有 ${n} 个草稿却删掉了`);
      else {
        got = await call('folder_delete', { folder: f });
        assert.ok(!got.folders.some((x) => x.id === f), `step ${step}：空文件夹没删掉`);
        fids.splice(fids.indexOf(f), 1);
      }
    } else if (op === 'rename' && fids.length) { got = await call('folder_rename', { folder: pick(r, fids), name: '改' }); }
    if (!got) continue;
    const mine = Object.fromEntries(Object.entries(got.placed).filter(([k]) => ids.includes(k)));
    assert.deepEqual(mine, model, `step ${step} ${op}`);
    got.folders.length = 0;
    got.placed.zz = 'q';
    const again = await call('folder_list', undefined);
    assert.equal(again.folders.length, fids.length, `step ${step}：folder_list 不是拷贝`);
    assert.ok(!('zz' in again.placed));
  }
});

test('假设置：读回来的是拷贝；写进去的补丁原样合并（null 是删掉）；密钥读回来永远是打码的，不含明文', async () => {
  const r = rng(77);
  let s0 = await call('settings_get', undefined);
  const provs = [...Object.keys(s0.ai.keys!), 'custom'] as ('custom')[];
  const first = provs[0]!;
  const keyCharset = 'abcdefghijklmnopqrstuvwxyz0123456789-_ABC';
  for (let i = 0; i < 600; i++) {
    s0 = await call('settings_get', undefined);
    s0.ui.zzz = 'mutated'; (s0.ai.keys as Record<string, string>)[first] = 'mutated';
    const s1 = await call('settings_get', undefined);
    assert.ok(!('zzz' in s1.ui) && s1.ai.keys![first as 'custom'] !== 'mutated', `第 ${i} 轮：settings_get 不是拷贝`);
    const kind = pick(r, ['key', 'ui', 'shop', 'unset'] as const);
    if (kind === 'key') {
      const key = 'sk-' + Array.from({ length: int(r, 1, 60) }, () => pick(r, [...keyCharset])).join('');
      const prov = pick(r, provs);
      const back = await call('settings_set', { patch: { ai: { keys: { [prov]: key } } } as never });
      const read = (await call('settings_get', undefined)).ai.keys![prov]!;
      assert.equal(read, back.ai.keys![prov], `第 ${i} 轮：写回的和再读的不一样`);
      assert.notEqual(read, key, `第 ${i} 轮：密钥明文原样读回 ${key}`);
      assert.ok(!read.includes(key), `第 ${i} 轮：读回的里面带着整把密钥`);
    } else if (kind === 'ui') {
      const v = pick(r, ['zh', 'en', 'system']);
      const back = await call('settings_set', { patch: { ui: { lang: v } } });
      assert.equal(back.ui.lang, v);
      assert.equal((await call('settings_get', undefined)).ui.lang, v);
    } else if (kind === 'shop') {
      const name = pick(r, ['星河租车', 'Shop', '']);
      assert.equal((await call('settings_set', { patch: { shop: { name } } })).shop?.name, name);
    } else {
      await call('settings_set', { patch: { ui: { tmp: 1 } } });
      const back = await call('settings_set', { patch: { ui: { tmp: null } } as never });
      assert.ok(!('tmp' in back.ui), '补丁里写 null 该把这一项删掉');
    }
  }
  const final: Settings = await call('settings_get', undefined);
  assert.ok(final.ai.keys, '自用版读设置必须带 ai.keys');
});
