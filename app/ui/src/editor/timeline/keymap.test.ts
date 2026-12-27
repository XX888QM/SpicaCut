import { test } from 'node:test';
import assert from 'node:assert/strict';
import { ACTIONS, heldShuttleStep, SHORTCUTS, actionFor, checkShortcuts, conflictOf, keymapOf, menuKeys, prefsOf, setKeyPrefs, withKey, DEFAULT_PREFS, type KeyPrefs } from './keymap.ts';

const press = (code: string, m = '') => ({ code, metaKey: m.includes('⌘'), ctrlKey: m.includes('⌃'), altKey: m.includes('⌥'), shiftKey: m.includes('⇧') });
const who = (p: KeyPrefs, code: string, m = '') => { const r = actionFor(press(code, m), keymapOf(p)); return r && `${r.action.id}#${r.slot}`; };
const pr: KeyPrefs = { scheme: 'premiere', own: [] }, fcp: KeyPrefs = { scheme: 'fcp', own: [] };

test('每个方案：每个键只归一行一位、方案自己写的键不互相抢、不占软件菜单的键、帮助页每行键不重样', () => {
  assert.deepEqual(checkShortcuts(), []);
});

test('换方案，同一个键干的事跟着换（照现版 Premiere / Final Cut 的键位）', () => {
  assert.equal(who(DEFAULT_PREFS, 'KeyB', '⌘'), 'split#0');
  assert.equal(who(pr, 'KeyB', '⌘'), undefined);
  assert.equal(who(pr, 'KeyK', '⌘'), 'split#0');
  assert.equal(who(pr, 'KeyC'), 'split-tool#0');
  assert.equal(who(pr, 'KeyV'), 'select-tool#0');
  assert.equal(who(pr, 'KeyS'), 'snap#0');
  assert.equal(who(pr, 'KeyS', '⇧'), 'axis#0');
  assert.equal(who(pr, 'KeyM'), 'marker#0');
  assert.equal(who(pr, 'KeyM', '⇧'), 'to-marker#1');
  assert.equal(who(pr, 'Equal'), 'zoom#0');
  assert.equal(who(fcp, 'Comma'), 'nudge#0');
  assert.equal(who(fcp, 'Period'), 'nudge#1');
  assert.equal(who(fcp, 'Semicolon'), 'cut#0');
  assert.equal(who(fcp, 'Semicolon', '⌃'), 'to-marker#0');
  assert.equal(who(fcp, 'Delete'), 'ripple-delete#0');
  assert.equal(who(fcp, 'Delete', '⇧'), 'remove#0');
  assert.equal(who(fcp, 'KeyV', '⌘'), 'paste#0');
  assert.equal(who(fcp, 'KeyV', '⇧⌘'), 'paste-look#0');
  assert.equal(who(DEFAULT_PREFS, 'KeyM', '⌥'), 'to-marker#0');
  assert.equal(who(DEFAULT_PREFS, 'KeyM', '⇧'), 'to-marker#1');
  assert.equal(who(DEFAULT_PREFS, 'KeyM'), 'marker#0');
  assert.equal(who(DEFAULT_PREFS, 'Space', '⇧'), 'play-range#0');
  assert.equal(who(DEFAULT_PREFS, 'Space'), 'play-pause#0');
  assert.equal(who(DEFAULT_PREFS, 'KeyL', '⇧'), 'loop#0');
  assert.equal(who(DEFAULT_PREFS, 'KeyL', '⌘'), 'loop#0', '新版原来的键留作第二个');
  assert.equal(who(DEFAULT_PREFS, 'Slash'), 'play-range#0');
  assert.equal(who(DEFAULT_PREFS, 'Semicolon'), 'to-marker#0');
  assert.equal(who(fcp, 'KeyL', '⌘'), 'loop#0');
  assert.equal(who(fcp, 'Slash'), 'play-range#0');
  assert.equal(who(DEFAULT_PREFS, 'KeyX', '⇧'), 'selection-range#0');
  assert.equal(who(DEFAULT_PREFS, 'KeyR', '⌘'), 'open-speed#0');
  assert.equal(who(DEFAULT_PREFS, 'Backquote'), 'fullscreen#0');
  assert.equal(who(DEFAULT_PREFS, 'KeyX', '⌘'), 'cut-clips#0');
  assert.equal(who(DEFAULT_PREFS, 'KeyB', '⇧⌘'), 'split-all#0');
  assert.equal(who(pr, 'KeyK', '⇧⌘'), 'split-all#0');
  assert.equal(who(DEFAULT_PREFS, 'KeyE', '⇧'), 'toggle-clip#0');
  assert.equal(who(DEFAULT_PREFS, 'KeyG', '⌥'), 'compound#0');
  assert.equal(who(DEFAULT_PREFS, 'KeyG', '⌥⇧'), 'compound#1');
  assert.equal(who(DEFAULT_PREFS, 'KeyP'), 'magnet#0');
  assert.equal(who(DEFAULT_PREFS, 'KeyN', '⇧'), 'magnet#0');
  assert.equal(who(DEFAULT_PREFS, 'KeyN'), 'snap#0');
  assert.equal(who(DEFAULT_PREFS, 'KeyI', '⇧'), 'go-in-out#0');
  assert.equal(who(DEFAULT_PREFS, 'KeyI'), 'mark-in#0');
});

test('改一个键：撞了别的（或软件菜单的）说出来；改好的盖过方案，方案里原来管这个键的就不管了', () => {
  setKeyPrefs(DEFAULT_PREFS);
  assert.match(conflictOf({ code: 'KeyI', shift: false }, 'marker', 0)!, /设入点/);
  assert.match(conflictOf({ code: 'KeyE', mod: true, shift: false }, 'marker', 0)!, /菜单的「导出」/);
  assert.equal(conflictOf({ code: 'KeyU', shift: false }, 'marker', 0), null);
  assert.equal(conflictOf({ code: 'KeyM', shift: false }, 'marker', 0), null);
  const mine = withKey(pr, 'marker', 0, { code: 'KeyU', shift: false });
  assert.equal(who(mine, 'KeyU'), 'marker#0');
  assert.equal(who(mine, 'KeyM'), undefined);
  const over = withKey(pr, 'marker', 0, { code: 'KeyC', shift: false });
  assert.equal(who(over, 'KeyC'), 'marker#0');
  assert.equal(who(over, 'KeyC', '⇧'), 'split-tool#0');
});

test('菜单挂的键跟着方案：只挂带 ⌘ 的，没有就不挂', () => {
  assert.deepEqual(menuKeys(keymapOf(DEFAULT_PREFS)), { split: 'CmdOrCtrl+KeyB', zoom_in: 'CmdOrCtrl+Equal', zoom_out: 'CmdOrCtrl+Minus', zoom_fit: 'CmdOrCtrl+Digit0' });
  assert.deepEqual(menuKeys(keymapOf(pr)), { split: 'CmdOrCtrl+KeyK', zoom_in: null, zoom_out: null, zoom_fit: 'CmdOrCtrl+Digit0' });
  assert.deepEqual(menuKeys(keymapOf(withKey(DEFAULT_PREFS, 'split', 0, { code: 'KeyK', mod: true, alt: true, shift: true }))).split, 'CmdOrCtrl+Alt+Shift+KeyK');
});

test('设置里存的读回来：认不得的扔掉，撞车的后一个扔掉；帮助页跟着现在的方案', () => {
  const p = prefsOf({ scheme: 'fcp', own: [{ id: 'marker', slot: 0, hit: { code: 'KeyU', shift: false } }, { id: 'nope', slot: 0, hit: { code: 'KeyY' } }, { id: 'snap', slot: 0, hit: { code: 'KeyU', shift: false } }, { id: 'zoom', slot: 5, hit: { code: 'KeyY' } }, { id: 'loop', slot: 0, hit: { code: 'Key<script>' } }] });
  assert.deepEqual(p, { scheme: 'fcp', own: [{ id: 'marker', slot: 0, hit: { code: 'KeyU', shift: false } }] });
  assert.deepEqual(prefsOf('坏的'), DEFAULT_PREFS);
  assert.deepEqual(prefsOf({ scheme: 'avid' }), DEFAULT_PREFS);
  setKeyPrefs(pr);
  assert.ok(SHORTCUTS.some((r) => r.keys === '⌘K' && r.does === '在播放头分割'));
  assert.ok(!SHORTCUTS.some((r) => r.keys === '⌘B'));
  setKeyPrefs(DEFAULT_PREFS);
  assert.ok(SHORTCUTS.some((r) => r.keys === '⌘Z / ⇧⌘Z' && r.does === '撤销 / 重做'));
  assert.ok(SHORTCUTS.some((r) => r.keys === '⇧D（按住）'));
});

test('换语言：帮助页的表跟着换字，但不算换了方案（开软件时读设置里的方案照样生效）', async () => {
  const { applyLang } = await import('../../i18n/index.ts');
  const { keysVersion } = await import('./keymap.ts');
  setKeyPrefs(DEFAULT_PREFS);
  const v0 = keysVersion();
  applyLang('en');
  assert.equal(keysVersion(), v0, '换语言不能动 version（keys.ts 开软件读方案时靠它判断有没有人先改过）');
  assert.ok(SHORTCUTS.some((r) => r.keys === '⌘B' && r.does === 'Split at playhead' && r.group === 'Editing'));
  assert.ok(SHORTCUTS.some((r) => r.keys === '⇧D (hold)'));
  applyLang('zh');
  assert.ok(SHORTCUTS.some((r) => r.keys === '⌘B' && r.does === '在播放头分割'));
});

test('按住 K 再按 J / L 走一帧；没按住 K 时 J / L 照旧', () => {
  assert.equal(heldShuttleStep('KeyK', 'shuttle-back'), -1);
  assert.equal(heldShuttleStep('KeyK', 'shuttle-forward'), 1);
  assert.equal(heldShuttleStep('', 'shuttle-back'), 0);
  assert.equal(heldShuttleStep('', 'shuttle-forward'), 0);
  assert.equal(heldShuttleStep('KeyK', 'shuttle-stop'), 0);
  const stop = ACTIONS.find((a) => a.id === 'shuttle-stop')!;
  assert.ok(stop.note, '帮助页要写出这个组合键');
});
