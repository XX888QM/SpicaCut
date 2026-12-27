import type { Commands } from '../commands';
import type { EditorStore } from '../store';
import { onLang, t, type Key } from '../../i18n/index.ts';

export interface KeyHit { code: string; mod?: boolean; ctrl?: boolean; alt?: boolean; shift?: boolean }
export interface Zoomer { zoomIn(): void; zoomOut(): void; fit(): void }
export interface KeyCtx { store: EditorStore; cmd: Commands; zoom: Zoomer; e: KeyboardEvent; slot: number }
export type MenuAction = 'split' | 'zoom_in' | 'zoom_out' | 'zoom_fit';
export interface Action {
  id: string; group: Key; does: Key;
  keys: KeyHit[][];
  note?: Key;
  menu?: (MenuAction | undefined)[];
  run: (c: KeyCtx) => void;
}

const h = (code: string, m = ''): KeyHit => ({
  code, ...(m.includes('⌘') ? { mod: true } : {}), ...(m.includes('⌃') ? { ctrl: true } : {}), ...(m.includes('⌥') ? { alt: true } : {}),
  ...(m.includes('-⇧') ? { shift: false } : m.includes('⇧') ? { shift: true } : {}),
});
export const heldShuttleStep = (held: string, actionId: string) => (!held ? 0 : actionId === 'shuttle-back' ? -1 : actionId === 'shuttle-forward' ? 1 : 0);
const dir = (slot: number) => (slot === 0 ? -1 : 1);

export const ACTIONS: Action[] = [
  { id: 'play-pause', group: 'editor.keyGroup.play', does: 'editor.keyDoes.playPause', keys: [[h('Space', '-⇧')]], run: ({ store }) => store.toggle() },
  { id: 'frame', group: 'editor.keyGroup.play', does: 'editor.keyDoes.frame', keys: [[h('ArrowLeft', '-⇧')], [h('ArrowRight', '-⇧')]], run: ({ store, slot }) => { store.pause(); store.step(dir(slot)); } },
  { id: 'jump', group: 'editor.keyGroup.play', does: 'editor.keyDoes.jump', keys: [[h('ArrowLeft', '⇧')], [h('ArrowRight', '⇧')]], run: ({ store, slot }) => { store.pause(); store.step(30 * dir(slot)); } },
  { id: 'cut', group: 'editor.keyGroup.play', does: 'editor.keyDoes.cut', keys: [[h('ArrowUp')], [h('ArrowDown')]], run: ({ cmd, slot }) => cmd.jump(dir(slot) as 1 | -1) },
  { id: 'edge', group: 'editor.keyGroup.play', does: 'editor.keyDoes.edge', keys: [[h('Home')], [h('End')]], run: ({ cmd, slot }) => cmd.toEdge(slot === 1) },
  { id: 'shuttle-back', group: 'editor.keyGroup.play', does: 'editor.keyDoes.shuttleBack', keys: [[h('KeyJ')]], run: ({ store }) => { const s = store.state; store.play(s.playing && s.rate < 0 ? Math.max(store.backend.preview ? -2 : -8, s.rate * 2) : -1); } },
  { id: 'shuttle-stop', group: 'editor.keyGroup.play', does: 'editor.keyDoes.shuttleStop', note: 'editor.keys.holdK', keys: [[h('KeyK')]], run: ({ store }) => store.pause() },
  { id: 'shuttle-forward', group: 'editor.keyGroup.play', does: 'editor.keyDoes.shuttleForward', keys: [[h('KeyL', '-⇧')]], run: ({ store }) => { const s = store.state; store.play(s.playing && s.rate > 0 ? Math.min(store.backend.preview ? 2 : 8, s.rate * 2) : 1); } },
  { id: 'mark-in', group: 'editor.keyGroup.play', does: 'editor.keyDoes.markIn', keys: [[h('KeyI', '-⇧')]], run: ({ store }) => store.setIn() },
  { id: 'mark-out', group: 'editor.keyGroup.play', does: 'editor.keyDoes.markOut', keys: [[h('KeyO', '-⇧')]], run: ({ store }) => store.setOut() },
  { id: 'clear-range', group: 'editor.keyGroup.play', does: 'editor.keyDoes.clearRange', keys: [[h('KeyX', '⌥')]], run: ({ store }) => store.clearRange() },
  { id: 'play-range', group: 'editor.keyGroup.play', does: 'editor.keyDoes.playRange', keys: [[h('Space', '⇧'), h('Slash')]], run: ({ store }) => store.playRange() },
  { id: 'loop', group: 'editor.keyGroup.play', does: 'editor.keyDoes.loop', keys: [[h('KeyL', '⇧'), h('KeyL', '⌘')]], run: ({ store }) => store.toggleLoop() },
  { id: 'compare', group: 'editor.keyGroup.play', does: 'editor.keyDoes.compare', note: 'editor.keys.hold', keys: [[h('KeyD', '⇧')]], run: ({ cmd, e }) => { if (!e.repeat) void cmd.compare(true); } },
  { id: 'split', group: 'editor.keyGroup.edit', does: 'editor.keyDoes.split', keys: [[h('KeyB', '⌘-⇧')]], menu: ['split'], run: ({ cmd }) => cmd.splitAt() },
  { id: 'trim-start', group: 'editor.keyGroup.edit', does: 'editor.keyDoes.trimStart', keys: [[h('KeyQ')]], run: ({ cmd }) => cmd.trimTo('start') },
  { id: 'trim-end', group: 'editor.keyGroup.edit', does: 'editor.keyDoes.trimEnd', keys: [[h('KeyW')]], run: ({ cmd }) => cmd.trimTo('end') },
  { id: 'remove', group: 'editor.keyGroup.edit', does: 'editor.keyDoes.remove', keys: [[h('Delete', '-⇧'), h('Backspace', '-⇧')]], run: ({ cmd }) => cmd.remove() },
  { id: 'ripple-delete', group: 'editor.keyGroup.edit', does: 'editor.keyDoes.rippleDelete', keys: [[h('Delete', '⇧'), h('Backspace', '⇧')]], run: ({ cmd }) => cmd.remove(true) },
  { id: 'copy', group: 'editor.keyGroup.edit', does: 'editor.keyDoes.copy', keys: [[h('KeyC', '⌘')]], run: ({ cmd }) => cmd.copy() },
  { id: 'paste', group: 'editor.keyGroup.edit', does: 'editor.keyDoes.paste', keys: [[h('KeyV', '⌘')]], run: ({ cmd }) => void cmd.paste() },
  { id: 'duplicate', group: 'editor.keyGroup.edit', does: 'editor.keyDoes.duplicate', keys: [[h('KeyD', '⌘')]], run: ({ cmd }) => void cmd.duplicate() },
  { id: 'nudge', group: 'editor.keyGroup.edit', does: 'editor.keyDoes.nudge', keys: [[h('ArrowLeft', '⌥')], [h('ArrowRight', '⌥')]], run: ({ cmd, slot }) => cmd.nudge(dir(slot) as 1 | -1) },
  { id: 'to-track', group: 'editor.keyGroup.edit', does: 'editor.keyDoes.toTrack', keys: [[h('ArrowUp', '⌥')], [h('ArrowDown', '⌥')]], run: ({ cmd, slot }) => cmd.toTrack(dir(slot) as 1 | -1) },
  { id: 'copy-look', group: 'editor.keyGroup.edit', does: 'editor.keyDoes.copyLook', keys: [[h('KeyC', '⌥⌘')]], run: ({ cmd }) => cmd.copyLook() },
  { id: 'paste-look', group: 'editor.keyGroup.edit', does: 'editor.keyDoes.pasteLook', keys: [[h('KeyV', '⌥⌘')]], run: ({ cmd }) => cmd.openLook() },
  { id: 'marker', group: 'editor.keyGroup.edit', does: 'editor.keyDoes.marker', keys: [[h('KeyM', '-⇧')]], run: ({ cmd }) => cmd.marker() },
  { id: 'to-marker', group: 'editor.keyGroup.play', does: 'editor.keyDoes.toMarker', keys: [[h('KeyM', '⌥'), h('Semicolon')], [h('KeyM', '⇧'), h('Quote')]], run: ({ cmd, slot }) => cmd.toMarker(dir(slot) as 1 | -1) },
  { id: 'undo-redo', group: 'editor.keyGroup.edit', does: 'editor.keyDoes.undoRedo', keys: [[h('KeyZ', '⌘-⇧')], [h('KeyZ', '⌘⇧')]], run: ({ store, slot }) => void (slot ? store.redo() : store.undo()) },
  { id: 'selection-range', group: 'editor.keyGroup.play', does: 'editor.keyDoes.selectionRange', keys: [[h('KeyX', '⇧')]], run: ({ cmd }) => cmd.rangeOfSelection() },
  { id: 'fullscreen', group: 'editor.keyGroup.play', does: 'editor.keyDoes.fullscreen', keys: [[h('Backquote')]], run: () => window.dispatchEvent(new Event('yx-player-fullscreen')) },
  { id: 'open-speed', group: 'editor.keyGroup.edit', does: 'editor.keyDoes.speed', keys: [[h('KeyR', '⌘')]], run: ({ store }) => store.set({ focus: 'speed' }) },
  { id: 'cut-clips', group: 'editor.keyGroup.edit', does: 'editor.keyDoes.cutClips', keys: [[h('KeyX', '⌘')]], run: ({ cmd }) => void cmd.cutClips() },
  { id: 'split-all', group: 'editor.keyGroup.edit', does: 'editor.keyDoes.splitAll', keys: [[h('KeyB', '⇧⌘')]], run: ({ cmd }) => void cmd.splitAll() },
  { id: 'toggle-clip', group: 'editor.keyGroup.edit', does: 'editor.keyDoes.toggleClip', keys: [[h('KeyE', '⇧')]], run: ({ cmd }) => void cmd.toggleDisabled() },
  { id: 'compound', group: 'editor.keyGroup.edit', does: 'editor.keyDoes.compound', keys: [[h('KeyG', '⌥-⇧')], [h('KeyG', '⌥⇧')]], run: ({ cmd, slot }) => void (slot ? cmd.breakCompound() : cmd.canCompound() && cmd.compound()) },
  { id: 'go-in-out', group: 'editor.keyGroup.play', does: 'editor.keyDoes.goInOut', keys: [[h('KeyI', '⇧')], [h('KeyO', '⇧')]], run: ({ store, slot }) => { const r = store.state.range; if (r) store.seek(r[slot]!); } },
  { id: 'magnet', group: 'editor.keyGroup.select', does: 'editor.keyDoes.magnet', keys: [[h('KeyP'), h('KeyN', '⇧')]], run: ({ store, cmd }) => void cmd.setting('magnet', !store.state.project?.settings.magnet) },
  { id: 'select-tool', group: 'editor.keyGroup.select', does: 'editor.keyDoes.selectTool', keys: [[h('KeyA')]], run: ({ store }) => store.set({ tool: 'select' }) },
  { id: 'split-tool', group: 'editor.keyGroup.select', does: 'editor.keyDoes.splitTool', keys: [[h('KeyB')]], run: ({ store }) => store.set({ tool: store.state.tool === 'split' ? 'select' : 'split' }) },
  { id: 'select-all', group: 'editor.keyGroup.select', does: 'editor.keyDoes.selectAll', keys: [[h('KeyA', '⌘')]], run: ({ cmd }) => cmd.selectAll() },
  { id: 'select-side', group: 'editor.keyGroup.select', does: 'editor.keyDoes.selectSide', keys: [[h('BracketLeft')], [h('BracketRight')]], run: ({ cmd, slot }) => cmd.selectSide(slot === 1) },
  { id: 'deselect', group: 'editor.keyGroup.select', does: 'editor.keyDoes.deselect', keys: [[h('Escape')]], run: ({ store }) => store.set({ selection: [], gap: null, tool: 'select' }) },
  { id: 'snap', group: 'editor.keyGroup.select', does: 'editor.keyDoes.snap', keys: [[h('KeyN', '-⇧')]], run: ({ store }) => store.set({ snap: !store.state.snap }) },
  { id: 'axis', group: 'editor.keyGroup.select', does: 'editor.keyDoes.axis', keys: [[h('KeyS')]], run: ({ store }) => store.set({ previewAxis: !store.state.previewAxis, skim: null }) },
  { id: 'zoom', group: 'editor.keyGroup.timeline', does: 'editor.keyDoes.zoom', keys: [[h('Equal', '⌘')], [h('Minus', '⌘')]], menu: ['zoom_in', 'zoom_out'], run: ({ zoom, slot }) => (slot === 0 ? zoom.zoomIn() : zoom.zoomOut()) },
  { id: 'fit', group: 'editor.keyGroup.timeline', does: 'editor.keyDoes.fit', keys: [[h('Digit0', '⌘'), h('KeyZ', '⇧')]], menu: ['zoom_fit'], run: ({ zoom }) => zoom.fit() },
];

export type SchemeId = 'default' | 'premiere' | 'fcp';
export const SCHEMES: { id: SchemeId; name: string }[] = [
  { id: 'default', name: 'editor.keys.schemeDefault' }, { id: 'premiere', name: 'Premiere' }, { id: 'fcp', name: 'Final Cut' },
];
export const schemeName = (s: { id: SchemeId; name: string }) => (s.id === 'default' ? t('editor.keys.schemeDefault') : s.name);
const SCHEME_KEYS: Record<SchemeId, Record<string, KeyHit[][]>> = {
  default: {},
  premiere: {
    split: [[h('KeyK', '⌘-⇧')]],
    'split-all': [[h('KeyK', '⇧⌘')]],
    'select-tool': [[h('KeyV')]],
    'split-tool': [[h('KeyC')]],
    nudge: [[h('ArrowLeft', '⌘')], [h('ArrowRight', '⌘')]],
    snap: [[h('KeyS', '-⇧')]],
    zoom: [[h('Equal')], [h('Minus')]],
    fit: [[h('Digit0', '⌘'), h('Backslash')]],
    'to-marker': [[h('KeyM', '⇧⌘')], [h('KeyM', '⇧')]],
    'play-range': [[h('KeyK', '⌥')]],
    duplicate: [[h('Slash', '⇧⌘')]],
    'ripple-delete': [[h('Delete', '⇧'), h('Backspace', '⌥')]],
  },
  fcp: {
    'play-range': [[h('Slash')]],
    loop: [[h('KeyL', '⌘')]],
    'trim-start': [[h('BracketLeft', '⌥')]],
    'trim-end': [[h('BracketRight', '⌥')]],
    nudge: [[h('Comma')], [h('Period')]],
    cut: [[h('ArrowUp'), h('Semicolon')], [h('ArrowDown'), h('Quote')]],
    'to-marker': [[h('Semicolon', '⌃')], [h('Quote', '⌃')]],
    zoom: [[h('Equal', '⌘'), h('Equal')], [h('Minus', '⌘'), h('Minus')]],
    remove: [[h('Delete', '⇧'), h('Backspace', '⇧')]],
    'ripple-delete': [[h('Delete', '-⇧'), h('Backspace', '-⇧')]],
    'paste-look': [[h('KeyV', '⇧⌘')]],
  },
};

export interface Own { id: string; slot: number; hit: KeyHit }
export interface KeyPrefs { scheme: SchemeId; own: Own[] }
export const DEFAULT_PREFS: KeyPrefs = { scheme: 'default', own: [] };

const RESERVED: [KeyHit, Key][] = [
  [h('KeyQ', '⌘-⇧'), 'editor.keyMenu.quit'], [h('KeyW', '⌘-⇧'), 'editor.keyMenu.close'], [h('KeyH', '⌘-⇧'), 'editor.keyMenu.hide'], [h('KeyH', '⌥⌘-⇧'), 'editor.keyMenu.hideOthers'], [h('KeyM', '⌘-⇧'), 'editor.keyMenu.minimize'],
  [h('KeyN', '⌘-⇧'), 'editor.keyMenu.newDraft'], [h('KeyH', '⇧⌘'), 'editor.keyMenu.home'], [h('KeyI', '⌘-⇧'), 'editor.keyMenu.import'], [h('KeyE', '⌘-⇧'), 'editor.keyMenu.export'], [h('Comma', '⌘-⇧'), 'editor.keyMenu.settings'], [h('KeyF', '⌃⌘-⇧'), 'editor.keyMenu.fullscreen'],
];

const base = (a: KeyHit, b: KeyHit) => a.code === b.code && !!a.mod === !!b.mod && !!a.ctrl === !!b.ctrl && !!a.alt === !!b.alt;
export const overlap = (a: KeyHit, b: KeyHit) => base(a, b) && (a.shift === undefined || b.shift === undefined || a.shift === b.shift);

export function keymapOf(p: KeyPrefs): Map<string, KeyHit[][]> {
  const taken: KeyHit[] = [];
  const take = (k: KeyHit): KeyHit | null => {
    let c = k;
    for (const t of taken) {
      if (!base(t, c)) continue;
      if (t.shift === undefined || c.shift === t.shift) return null;
      if (c.shift === undefined) c = { ...c, shift: !t.shift };
    }
    taken.push(c);
    return c;
  };
  const out = new Map(ACTIONS.map((a) => [a.id, a.keys.map((): KeyHit[] | null => null)]));
  const fill = (id: string, slot: number, hs: KeyHit[]) => {
    const row = out.get(id);
    if (row && slot < row.length && row[slot] === null) row[slot] = hs.map(take).filter((x): x is KeyHit => !!x);
  };
  for (const o of p.own) fill(o.id, o.slot, [o.hit]);
  for (const a of ACTIONS) SCHEME_KEYS[p.scheme][a.id]?.forEach((hs, i) => fill(a.id, i, hs));
  for (const a of ACTIONS) a.keys.forEach((hs, i) => fill(a.id, i, hs));
  return new Map([...out].map(([id, slots]) => [id, slots.map((s) => s ?? [])]));
}

export function prefsOf(raw: unknown): KeyPrefs {
  const r = (raw && typeof raw === 'object' ? raw : {}) as { scheme?: unknown; own?: unknown };
  const scheme = SCHEMES.some((s) => s.id === r.scheme) ? (r.scheme as SchemeId) : 'default';
  const own: Own[] = [];
  for (const o of Array.isArray(r.own) ? r.own.slice(0, 200) : []) {
    const a = ACTIONS.find((x) => x.id === o?.id);
    const k = o?.hit as KeyHit | undefined;
    if (!a || !Number.isInteger(o.slot) || o.slot < 0 || o.slot >= a.keys.length || typeof k?.code !== 'string' || !/^[A-Za-z0-9]{1,20}$/.test(k.code)) continue;
    const hit = h(k.code, `${k.mod ? '⌘' : ''}${k.ctrl ? '⌃' : ''}${k.alt ? '⌥' : ''}${k.shift === true ? '⇧' : k.shift === false ? '-⇧' : ''}`);
    if (own.some((x) => (x.id === a.id && x.slot === o.slot) || overlap(x.hit, hit))) continue;
    own.push({ id: a.id, slot: o.slot, hit });
  }
  return { scheme, own };
}


let prefs: KeyPrefs = DEFAULT_PREFS;
let map = keymapOf(prefs);
let version = 0;
const subs = new Set<() => void>();

const NAMES: Record<string, string> = {
  ArrowLeft: '←', ArrowRight: '→', ArrowUp: '↑', ArrowDown: '↓', Equal: '=', Minus: '−', Slash: '/', Backslash: '\\',
  Semicolon: ';', Quote: "'", BracketLeft: '[', BracketRight: ']', Comma: ',', Period: '.', Backquote: '`', Escape: 'Esc', Backspace: '⌫',
};
export const keyLabel = (k: KeyHit) => `${k.ctrl ? '⌃' : ''}${k.alt ? '⌥' : ''}${k.shift ? '⇧' : ''}${k.mod ? '⌘' : ''}${k.code === 'Space' ? t('editor.keys.space') : NAMES[k.code] ?? k.code.replace(/^(Key|Digit)/, '')}`;
const rowKeys = (slots: KeyHit[][]) => slots.map((s) => s.map(keyLabel).join(' / ')).filter(Boolean).join(' / ');

export const SHORTCUTS: { keys: string; does: string; group: string }[] = [];
const fillRows = () => SHORTCUTS.splice(0, SHORTCUTS.length, ...ACTIONS.flatMap((a) => {
  const keys = rowKeys(map.get(a.id)!);
  return keys ? [{ keys: keys + (a.note ? t(a.note) : ''), does: t(a.does), group: t(a.group) }] : [];
}));
fillRows();

export const keyPrefs = () => prefs;
export const keysOf = (id: string): KeyHit[][] => map.get(id) ?? [];
onLang(fillRows);
export function setKeyPrefs(p: KeyPrefs) {
  prefs = p;
  map = keymapOf(p);
  fillRows();
  version++;
  subs.forEach((f) => f());
}
export const subscribeKeys = (f: () => void) => { subs.add(f); return () => { subs.delete(f); }; };
export const keysVersion = () => version;
export const hint = (id: string, slot = 0) => { const k = map.get(id)?.[slot]?.[0]; return k ? keyLabel(k) : ''; };

const MAC = typeof navigator === 'undefined' || /Mac|iP(hone|ad)/.test(navigator.platform);
type Press = Pick<KeyboardEvent, 'code' | 'metaKey' | 'ctrlKey' | 'altKey' | 'shiftKey'>;
function pressed(k: KeyHit, e: Press): boolean {
  const mod = e.metaKey || (!MAC && e.ctrlKey), ctrl = MAC && e.ctrlKey;
  return k.code === e.code && (!!k.mod || (!MAC && !!k.ctrl)) === mod && (MAC && !!k.ctrl) === ctrl && !!k.alt === e.altKey && (k.shift === undefined || k.shift === e.shiftKey);
}
export function actionFor(e: Press, m = map): { action: Action; slot: number } | undefined {
  for (const action of ACTIONS) {
    const slot = m.get(action.id)!.findIndex((s) => s.some((k) => pressed(k, e)));
    if (slot >= 0) return { action, slot };
  }
  return undefined;
}

const menuHit = (a: Action, slot: number, m = map) => (a.menu?.[slot] ? m.get(a.id)![slot]!.find((k) => k.mod && !k.ctrl) : undefined);
export function forMenu(a: Action, slot: number, e: Press): boolean {
  const k = menuHit(a, slot);
  return !!k && e.code === k.code && e.metaKey && !e.ctrlKey && e.altKey === !!k.alt && e.shiftKey === !!k.shift;
}
export function menuKeys(m = map): Record<MenuAction, string | null> {
  const out = {} as Record<MenuAction, string | null>;
  for (const a of ACTIONS) a.menu?.forEach((name, slot) => {
    if (!name) return;
    const k = menuHit(a, slot, m);
    out[name] = k ? ['CmdOrCtrl', k.alt && 'Alt', k.shift && 'Shift', k.code].filter(Boolean).join('+') : null;
  });
  return out;
}

export function hitOf(e: Press): KeyHit | null {
  if (/^(Meta|Shift|Alt|Control|OS|CapsLock|Fn|Tab)/.test(e.code) || !e.code) return null;
  return h(e.code, `${e.metaKey ? '⌘' : ''}${e.ctrlKey ? '⌃' : ''}${e.altKey ? '⌥' : ''}${e.shiftKey ? '⇧' : '-⇧'}`);
}
export function conflictOf(k: KeyHit, id: string, slot: number, m = map): string | null {
  const menu = RESERVED.find(([r]) => overlap(r, k));
  if (menu) return t('editor.keys.isMenu', { key: keyLabel(k), name: t(menu[1]) });
  for (const a of ACTIONS) {
    const i = m.get(a.id)!.findIndex((s, j) => (a.id !== id || j !== slot) && s.some((x) => overlap(x, k)));
    if (i >= 0) return t('editor.keys.taken', { key: keyLabel(k), does: t(a.does) });
  }
  return null;
}
export const withKey = (p: KeyPrefs, id: string, slot: number, hit: KeyHit): KeyPrefs => ({ ...p, own: [...p.own.filter((o) => !(o.id === id && o.slot === slot)), { id, slot, hit }] });

export function checkShortcuts(): string[] {
  const bad: string[] = [];
  for (const a of ACTIONS) if (!a.id || !a.does || !a.group || !a.keys.length || a.keys.some((s) => !s.length)) bad.push(`${a.id || '?'}: incomplete`);
  if (new Set(ACTIONS.map((a) => a.id)).size !== ACTIONS.length) bad.push('duplicate action id');
  for (const s of SCHEMES) {
    const own = Object.entries(SCHEME_KEYS[s.id]).flatMap(([id, slots]) => {
      if (!ACTIONS.some((a) => a.id === id && a.keys.length === slots.length)) bad.push(`${s.id}: ${id} is not an action or has the wrong slot count`);
      return slots.flatMap((hs, slot) => hs.map((k) => ({ id, slot, k })));
    });
    for (const [i, x] of own.entries()) {
      for (const y of own.slice(i + 1)) if ((x.id !== y.id || x.slot !== y.slot) && overlap(x.k, y.k)) bad.push(`${s.id}: ${keyLabel(x.k)} given to both ${x.id} and ${y.id}`);
    }
    const m = keymapOf({ scheme: s.id, own: [] });
    const labels: string[] = [];
    for (const a of ACTIONS) {
      m.get(a.id)!.forEach((hs, slot) => {
        for (const k of hs) {
          const e = { code: k.code, metaKey: !!k.mod, ctrlKey: !!k.ctrl, altKey: !!k.alt, shiftKey: !!k.shift };
          const got = actionFor(e, m);
          if (got?.action !== a || got.slot !== slot) bad.push(`${s.id}: ${keyLabel(k)} of ${a.id} is taken by ${got?.action.id}`);
          if (k.shift === undefined) { const g2 = actionFor({ ...e, shiftKey: true }, m); if (g2?.action !== a) bad.push(`${s.id}: ${a.id} with ⇧ is taken by ${g2?.action.id}`); }
          const r = RESERVED.find(([x]) => overlap(x, k));
          if (r) bad.push(`${s.id}: ${keyLabel(k)} is the menu's ${r[1]}`);
        }
      });
      const keys = rowKeys(m.get(a.id)!);
      if (keys) labels.push(keys);
    }
    if (new Set(labels).size !== labels.length) bad.push(`${s.id}: two help rows have the same keys`);
  }
  return bad;
}
