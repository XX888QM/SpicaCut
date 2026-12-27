import { test } from 'node:test';
import assert from 'node:assert/strict';
import type { EditorStore } from '../editor/store.ts';
import { bindEditor, bindStudioLeave, consumeSeek, jumpTo, openStudio, STUDIO_JUMP, STUDIO_OPEN, type StudioRequest } from './tools.ts';

test('早先的检查结果定位回原草稿，不能操控另一个已打开的编辑器', (ctx) => {
  const loc = { hash: '#/edit/a?tab=media' };
  const history: string[] = [];
  const store = (name: string) => ({
    pause() { history.push(name + ':pause'); },
    seek(at: number) { history.push(name + ':' + at); },
  }) as EditorStore;
  for (const [key, value] of Object.entries({ location: loc, dispatchEvent: () => true })) {
    const old = Object.getOwnPropertyDescriptor(globalThis, key);
    Object.defineProperty(globalThis, key, { configurable: true, value });
    ctx.after(() => { if (old) Object.defineProperty(globalThis, key, old); else Reflect.deleteProperty(globalThis, key); });
  }
  const detachA = bindEditor('a', store('a'));
  jumpTo('a', 345.7);
  assert.deepEqual(history, ['a:pause', 'a:346']);
  loc.hash = '#/edit/b';
  const detachB = bindEditor('b', store('b'));
  detachA();
  jumpTo('a', 0);
  assert.equal(loc.hash, '#/edit/a');
  assert.equal(consumeSeek('b'), undefined);
  assert.equal(consumeSeek('a'), 0);
  assert.equal(consumeSeek('a'), undefined);
  assert.equal(history.length, 2);
  detachB();
  jumpTo('other', Number.NaN);
  assert.equal(loc.hash, '#/edit/a');
});

test('批量成片部分失败处于未保存态时，点单条打开或去导出都必须走防丢确认，取消不跳转、确认才放行', (ctx) => {
  const loc = { hash: '#/home' };
  const listeners = new Map<string, Set<(e: Event) => void>>();
  const globals = {
    location: loc,
    addEventListener(type: string, fn: (e: Event) => void) {
      let set = listeners.get(type);
      if (!set) { set = new Set(); listeners.set(type, set); }
      set.add(fn);
    },
    removeEventListener(type: string, fn: (e: Event) => void) {
      listeners.get(type)?.delete(fn);
    },
    dispatchEvent(ev: Event) {
      for (const fn of [...(listeners.get(ev.type) ?? [])]) fn(ev);
      return !ev.defaultPrevented;
    },
  };
  for (const [key, value] of Object.entries(globals)) {
    const old = Object.getOwnPropertyDescriptor(globalThis, key);
    Object.defineProperty(globalThis, key, { configurable: true, value });
    ctx.after(() => { if (old) Object.defineProperty(globalThis, key, old); else Reflect.deleteProperty(globalThis, key); });
  }

  let currentTool: string | undefined = 'batch';
  let currentDraftIds: string[] = [];
  let busy = false;
  let dirty = true;
  let blocked = false;
  let confirmExit = false;
  let pendingLeave: (() => void) | null = null;

  globals.addEventListener(STUDIO_OPEN, (e: Event) => {
    const req = (e as CustomEvent<StudioRequest>).detail;
    currentTool = req.tool;
    currentDraftIds = req.draftIds ?? [];
  });
  globals.addEventListener(STUDIO_JUMP, () => {
    currentTool = undefined;
  });

  const unbind = bindStudioLeave((proceed) => {
    if (busy) { blocked = true; return false; }
    if (dirty) { pendingLeave = proceed; confirmExit = true; return false; }
    pendingLeave = null;
    proceed();
    return true;
  });
  ctx.after(unbind);

  jumpTo('draft-ok', 120_000);
  assert.equal(confirmExit, true, '点打开应弹出防丢确认');
  assert.equal(currentTool, 'batch', '确认前不能卸载批量面板');
  assert.equal(loc.hash, '#/home', '确认前不能把底层路由切走');
  assert.equal(consumeSeek('draft-ok'), undefined, '确认前不能写入待跳转播放头');

  pendingLeave = null;
  confirmExit = false;
  assert.equal(currentTool, 'batch');
  assert.equal(loc.hash, '#/home');

  openStudio('jobs', { draftIds: ['draft-ok'] });
  assert.equal(confirmExit, true, '点去导出也应弹出防丢确认');
  assert.equal(currentTool, 'batch', '确认前不能切去导出面板');
  pendingLeave = null;
  confirmExit = false;

  openStudio('jobs', { draftIds: ['draft-ok'] });
  assert.equal(confirmExit, true);
  const goJobs = pendingLeave!;
  pendingLeave = null;
  confirmExit = false;
  goJobs();
  assert.equal(currentTool, 'jobs', '确认放弃后应进入导出面板');
  assert.deepEqual(currentDraftIds, ['draft-ok']);

  currentTool = 'batch';
  jumpTo('draft-ok', 120_000);
  assert.equal(confirmExit, true);
  const goJump = pendingLeave!;
  pendingLeave = null;
  confirmExit = false;
  goJump();
  assert.equal(currentTool, undefined, '确认放弃后应关闭工作室弹窗');
  assert.equal(loc.hash, '#/edit/draft-ok', '确认放弃后应跳进选中的草稿');
  assert.equal(consumeSeek('draft-ok'), 120_000);

  currentTool = 'batch';
  busy = true;
  openStudio('jobs', { draftIds: ['draft-ok'] });
  assert.equal(blocked, true);
  assert.equal(currentTool, 'batch');
});
