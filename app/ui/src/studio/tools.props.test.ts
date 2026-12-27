import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { EditorStore } from '../editor/store.ts';
import { bindEditor, bindStudioLeave, consumeSeek, jumpTo, leaveStudio, openStudio, STUDIO_JUMP, STUDIO_OPEN, type StudioRequest, type StudioTool } from './tools.ts';

function rng(seed: number) { let x = (seed | 0) || 1; return () => { x ^= x << 13; x ^= x >>> 17; x ^= x << 5; return (x >>> 0) / 4294967296; }; }
const TOOLS: StudioTool[] = ['highlights', 'batch', 'broll', 'brand', 'platforms', 'preflight', 'publish', 'jobs'];
const IDS = ['a', 'p1797018385314', '中文草稿', 'a b', 'a/b', 'a?b#c', '%41', 'x&y=z', ''];

const loc = { hash: '#/home' };
const listeners = new Map<string, Set<(e: Event) => void>>();
const fired: Event[] = [];
for (const [key, value] of Object.entries({
  location: loc,
  addEventListener(type: string, fn: (e: Event) => void) { let s = listeners.get(type); if (!s) listeners.set(type, (s = new Set())); s.add(fn); },
  removeEventListener(type: string, fn: (e: Event) => void) { listeners.get(type)?.delete(fn); },
  dispatchEvent(ev: Event) { fired.push(ev); for (const fn of [...(listeners.get(ev.type) ?? [])]) fn(ev); return !ev.defaultPrevented; },
})) Object.defineProperty(globalThis, key, { configurable: true, value });

const store = (log: string[], name: string) => ({ pause() { log.push(name + ':pause'); }, seek(at: number) { log.push(name + ':seek:' + at); } }) as unknown as EditorStore;
const opens = () => fired.filter((e) => e.type === STUDIO_OPEN) as CustomEvent<StudioRequest>[];

test('离开拦截（随机的登记/注销顺序）：只有最后登记且没被撤的那个守卫说了算；注销别人的旧守卫不影响现在的；没有守卫时直接放行一次', () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed * 7 + 1);
    const calls: number[] = [];
    const guards = Array.from({ length: 4 }, (_, i) => (proceed: () => void) => { calls.push(i); void proceed; return true; });
    const unbinds: (() => void)[] = [];
    let current = -1;
    for (let step = 0; step < 12; step++) {
      const i = Math.floor(r() * 4);
      if (r() < 0.55) { unbinds[i] = bindStudioLeave(guards[i]!); current = i; }
      else if (unbinds[i]) { unbinds[i]!(); if (current === i) current = -1; }
    }
    calls.length = 0;
    let proceeded = 0;
    leaveStudio(() => { proceeded++; });
    if (current === -1) { assert.equal(proceeded, 1, `seed ${seed}`); assert.deepEqual(calls, []); }
    else { assert.deepEqual(calls, [current], `seed ${seed} 该问的是 ${current}`); assert.equal(proceeded, 0, `seed ${seed} 守卫没放行就不能先走`); }
    for (const u of unbinds) u?.();
    leaveStudio(() => { proceeded++; });
    assert.equal(proceeded, current === -1 ? 2 : 1, `seed ${seed} 都注销以后要直接放行`);
  }
});

test('B141：打开面板被守卫拦着时，守卫放行之前一个打开事件都不能发；放行才发，且只发一次，带的是放行当时的草稿和面板', () => {
  for (let seed = 1; seed <= 2000; seed++) {
    const r = rng(seed * 131 + 17);
    const log: string[] = [];
    const un = bindEditor('d1', store(log, 'd1'));
    let release: (() => void) | undefined;
    const off = bindStudioLeave((proceed) => { release = proceed; return true; });
    const before = opens().length;
    const tool = TOOLS[Math.floor(r() * TOOLS.length)]!;
    const instruction = r() < 0.5 ? undefined : '指令' + seed;
    openStudio(tool, { ...(r() < 0.5 ? { draftId: 'd1' } : {}), ...(instruction ? { instruction } : {}), draftIds: ['x', 'y'] });
    assert.equal(opens().length, before, `seed ${seed} 守卫还没放行就发了事件`);
    assert.ok(release);
    release!();
    assert.equal(opens().length, before + 1, `seed ${seed}`);
    const d = opens().at(-1)!.detail;
    assert.equal(d.tool, tool);
    assert.equal(d.draftId, 'd1');
    assert.equal(d.instruction, instruction);
    assert.deepEqual(d.draftIds, ['x', 'y']);
    off();
    un();
  }
});

test('打开面板的草稿和编辑器：没给草稿就用当前打开的；给了别的草稿就不带当前编辑器的 store；编辑器注销后不再带；旧编辑器的注销不影响新的', () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed * 61 + 3);
    const log: string[] = [];
    const a = store(log, 'a'), b = store(log, 'b');
    const id = (): string => IDS[Math.floor(r() * IDS.length)]!;
    const idA = id(), idB = id();
    const unA = bindEditor(idA, a);
    const withB = r() < 0.5;
    const unB = withB ? bindEditor(idB, b) : undefined;
    const dropA = r() < 0.5;
    if (dropA) unA();
    const active = withB ? { id: idB, st: b } : dropA ? undefined : { id: idA, st: a };
    const ask = r() < 0.4 ? undefined : id();
    openStudio(TOOLS[Math.floor(r() * TOOLS.length)]!, ask === undefined ? {} : { draftId: ask });
    const d = opens().at(-1)!.detail;
    const wantDraft = ask ?? active?.id;
    assert.equal(d.draftId, wantDraft, `seed ${seed}`);
    assert.equal(d.store, active && wantDraft === active.id ? active.st : undefined, `seed ${seed} store`);
    unB?.();
    unA();
    openStudio('batch');
    assert.equal(opens().at(-1)!.detail.draftId, undefined, `seed ${seed} 全注销以后没有当前草稿`);
    assert.equal(opens().at(-1)!.detail.store, undefined);
  }
});

test('跳到某个时刻（随机草稿和时刻）：不是有限数不动；时刻取整并不小于 0；就在这个草稿的编辑页就直接暂停并定位；不在就改地址、记下来，进去后只能取一次', () => {
  const times = [0, 1, 1.4, 1.5, 345.7, -5, -0.4, 1e12, NaN, Infinity, -Infinity, 2 ** 53];
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed * 4003 + 5);
    const id = IDS[Math.floor(r() * IDS.length)]!;
    const us = times[Math.floor(r() * times.length)]!;
    const tab = r() < 0.4 ? ('caption' as const) : undefined;
    const log: string[] = [];
    const un = bindEditor(id, store(log, 'e'));
    const inside = r() < 0.5;
    loc.hash = inside ? '#/edit/' + encodeURIComponent(id) + (r() < 0.5 ? '?tab=media' : '') : '#/home';
    const before = loc.hash, firedBefore = fired.length;
    jumpTo(id, us, tab);
    const info = `seed ${seed} id=${JSON.stringify(id)} us=${us} inside=${inside}`;
    if (!id || !Number.isFinite(us)) { assert.equal(loc.hash, before, info); assert.deepEqual(log, [], info); assert.equal(fired.length, firedBefore, info); un(); continue; }
    const at = Math.max(0, Math.round(us));
    if (inside) {
      assert.deepEqual(log, ['e:pause', 'e:seek:' + at], info);
      assert.equal(loc.hash, before, info);
      assert.equal(consumeSeek(id), undefined, info + ' 已经定位过就不该再留着');
      assert.equal(fired.slice(firedBefore).some((e) => e.type === 'yx-open-tab'), !!tab, info);
    } else {
      assert.deepEqual(log, [], info);
      assert.equal(loc.hash, '#/edit/' + encodeURIComponent(id) + (tab ? '?tab=' + tab : ''), info);
      assert.equal(consumeSeek('别的草稿'), undefined);
      assert.equal(consumeSeek(id), at, info);
      assert.equal(consumeSeek(id), undefined, info + ' 只能取一次');
    }
    un();
  }
});

test('跳转被取消（有人拦下 yx-studio-jump）时什么都不做；记下的跳转只认最后一次', () => {
  const stop = (e: Event) => e.preventDefault();
  addEventListener(STUDIO_JUMP, stop);
  loc.hash = '#/home';
  jumpTo('only', 5);
  assert.equal(loc.hash, '#/home');
  assert.equal(consumeSeek('only'), undefined);
  removeEventListener(STUDIO_JUMP, stop);
  for (let seed = 1; seed <= 500; seed++) {
    const r = rng(seed * 11 + 1);
    const ids = Array.from({ length: 2 + Math.floor(r() * 3) }, () => 'j' + Math.floor(r() * 4));
    const ats = ids.map(() => Math.floor(r() * 1e8));
    ids.forEach((id, i) => jumpTo(id, ats[i]!));
    const last = ids.length - 1;
    for (const id of new Set(ids)) assert.equal(consumeSeek(id), id === ids[last] ? ats[last] : undefined, `seed ${seed} ${JSON.stringify(ids)}`);
  }
});

test('跳转也先问离开守卫（随机草稿、时刻、在不在编辑页）：守卫放行之前不定位、不改地址、不发任何事件、不记跳转；放行以后的效果跟没有守卫时一样', () => {
  const ids = IDS.filter(Boolean);
  for (let seed = 1; seed <= 2000; seed++) {
    const r = rng(seed * 733 + 9);
    const id = ids[Math.floor(r() * ids.length)]!;
    const us = Math.floor(r() * 1e9);
    const inside = r() < 0.5;
    const log: string[] = [];
    const un = bindEditor(id, store(log, 'e'));
    loc.hash = inside ? '#/edit/' + encodeURIComponent(id) : '#/home';
    let release: (() => void) | undefined;
    const off = bindStudioLeave((proceed) => { release = proceed; return true; });
    const before = loc.hash, firedBefore = fired.length;
    jumpTo(id, us);
    const info = `seed ${seed} id=${JSON.stringify(id)} us=${us} inside=${inside}`;
    assert.deepEqual(log, [], info + ' 守卫没放行就定位了');
    assert.equal(loc.hash, before, info + ' 守卫没放行就改了地址');
    assert.equal(fired.length, firedBefore, info + ' 守卫没放行就发了事件');
    assert.equal(consumeSeek(id), undefined, info + ' 守卫没放行就记了跳转');
    assert.ok(release, info + ' 没问守卫');
    release!();
    if (inside) { assert.deepEqual(log, ['e:pause', 'e:seek:' + us], info); assert.equal(loc.hash, before, info); }
    else { assert.equal(loc.hash, '#/edit/' + encodeURIComponent(id), info); assert.equal(consumeSeek(id), us, info); }
    off();
    un();
  }
});
