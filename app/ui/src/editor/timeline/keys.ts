import * as React from 'react';
import { invoke } from '@tauri-apps/api/core';
import type { Commands } from '../commands';
import type { EditorStore } from '../store';
import { editingBlocked } from './Floating';
import { ZOOM_MAX, ZOOM_MIN } from './Toolbar';
import { actionFor, forMenu, heldShuttleStep, keysVersion, menuKeys, prefsOf, setKeyPrefs, subscribeKeys, type KeyPrefs, type Zoomer } from './keymap';
import { t } from '../../i18n/index.ts';

export { SHORTCUTS, checkShortcuts, type KeyHit, type Zoomer } from './keymap';

if (typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window) {
  const v0 = keysVersion();
  void invoke<{ ui?: Record<string, unknown> } | null>('settings_get').then((s) => { if (keysVersion() === v0 && s?.ui?.keys) setKeyPrefs(prefsOf(s.ui.keys)); }, () => {});
}

const typing = (target: EventTarget | null) => target instanceof HTMLElement &&
  (target.isContentEditable || target.matches('input:not([type=range]), textarea, select, [role=textbox]'));

export const zoomBy = (store: EditorStore, f: number) => store.set({ zoom: Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, store.state.zoom * f)) });

const msg = (e: unknown) => (typeof e === 'object' && e && 'message' in e ? String((e as { message: unknown }).message) : String(e));
async function syncMenu(store: EditorStore) {
  try { await store.backend.menuKeys?.(menuKeys()); } catch (e) { store.say(t('editor.keys.menuFailed', { msg: msg(e) })); }
}
export async function loadKeys(store: EditorStore) {
  if (store.backend.uiGet) setKeyPrefs(prefsOf(await store.backend.uiGet('keys').catch(() => null)));
  await syncMenu(store);
}
export async function saveKeys(store: EditorStore, p: KeyPrefs) {
  setKeyPrefs(p);
  await syncMenu(store);
  try { await store.backend.uiSet?.('keys', p); } catch (e) { store.say(t('editor.keys.saveFailed', { msg: msg(e) })); }
}
export const useKeymap = () => React.useSyncExternalStore(subscribeKeys, keysVersion);

let grab: ((e: KeyboardEvent) => void) | null = null;
export function grabNextKey(f: ((e: KeyboardEvent) => void) | null) { grab = f; }

export function useTimelineKeys(store: EditorStore, cmd: Commands, zoom: Zoomer) {
  const z = React.useRef(zoom);
  z.current = zoom;
  React.useEffect(() => { void loadKeys(store); }, [store]);
  React.useEffect(() => {
    const menu = !!store.backend.onMenu;
    let held = '';
    const onKey = (e: KeyboardEvent) => {
      if (e.isComposing) return;
      if (grab) { if (!/^(Meta|Shift|Alt|Control)/.test(e.code)) { e.preventDefault(); e.stopPropagation(); grab(e); } return; }
      if (typing(e.target) || e.defaultPrevented || editingBlocked()) return;
      if (e.target instanceof HTMLElement) {
        if (e.target.matches('input[type=range], [role=slider]') && /^(Arrow|Home|End|Page|Backspace|Delete)/.test(e.key)) return;
        if (e.code === 'Space' && e.target.closest('button, [role=button], [role=tab], [role=checkbox]')) return;
      }
      const hit = actionFor(e);
      if (!hit) return;
      if (menu && forMenu(hit.action, hit.slot, e)) return;
      e.preventDefault();
      if (hit.action.id === 'shuttle-stop') held = e.code;
      const frame = heldShuttleStep(held, hit.action.id);
      if (frame) { store.pause(); store.step(frame); return; }
      hit.action.run({ store, cmd, zoom: z.current, e, slot: hit.slot });
    };
    const stop = (event?: Event) => { if (!(event instanceof KeyboardEvent) || event.code === held) held = ''; if (store.state.comparing) void cmd.compare(false); };
    window.addEventListener('keydown', onKey);
    window.addEventListener('keyup', stop);
    window.addEventListener('blur', stop);
    return () => { window.removeEventListener('keydown', onKey); window.removeEventListener('keyup', stop); window.removeEventListener('blur', stop); stop(); };
  }, [store, cmd]);

  React.useEffect(() => store.backend.onMenu?.((action) => {
    if (editingBlocked() || typing(document.activeElement)) return;
    if (action === 'split') cmd.splitAt();
    else if (action === 'zoom_in') z.current.zoomIn();
    else if (action === 'zoom_out') z.current.zoomOut();
    else if (action === 'zoom_fit') z.current.fit();
  }), [store, cmd]);
}
