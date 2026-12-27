import React from 'react';
import { call, on } from '../api';

export type ThemeChoice = 'dark' | 'light' | 'system';
export type Theme = 'dark' | 'light';

const KEY = 'yx.theme';
const isChoice = (v: unknown): v is ThemeChoice => v === 'dark' || v === 'light' || v === 'system';
const media = () => (typeof matchMedia === 'function' ? matchMedia('(prefers-color-scheme: dark)') : null);

let choice: ThemeChoice = (() => {
  try { const v = localStorage.getItem(KEY); return isChoice(v) ? v : 'dark'; } catch { return 'dark'; }
})();

export const resolveTheme = (c: ThemeChoice, systemDark = media()?.matches ?? true): Theme =>
  c === 'system' ? (systemDark ? 'dark' : 'light') : c;

const listeners = new Set<() => void>();
function apply() {
  const root = typeof document === 'undefined' ? null : document.documentElement;
  const theme = resolveTheme(choice);
  if (root && root.dataset.theme !== theme) {
    root.dataset.switchingTheme = '';
    root.dataset.theme = theme;
    void root.offsetWidth;
    delete root.dataset.switchingTheme;
  }
  for (const fn of listeners) fn();
}
function adopt(c: ThemeChoice) {
  choice = c;
  try { localStorage.setItem(KEY, c); } catch {  }
  apply();
}

export const themeChoice = (): ThemeChoice => choice;
export const currentTheme = (): Theme => resolveTheme(choice);

export async function setTheme(c: ThemeChoice): Promise<void> {
  adopt(c);
  await call('settings_set', { patch: { ui: { theme: c } } });
}

let started = false;
export function initTheme(): void {
  if (started) return;
  started = true;
  apply();
  media()?.addEventListener('change', () => { if (choice === 'system') apply(); });
  const fromSettings = (ui: Record<string, unknown> | undefined) => { const v = isChoice(ui?.theme) ? ui.theme : 'dark'; if (v !== choice) adopt(v); };
  void call('settings_get').then((s) => fromSettings(s.ui), () => {});
  on('settings:changed', (s) => fromSettings(s.ui));
}

const subscribe = (fn: () => void) => { listeners.add(fn); return () => { listeners.delete(fn); }; };

export function useTheme(): { choice: ThemeChoice; theme: Theme; set: (c: ThemeChoice) => Promise<void> } {
  const key = React.useSyncExternalStore(subscribe, () => `${choice}:${currentTheme()}`, () => 'dark:dark');
  const [c, t] = key.split(':') as [ThemeChoice, Theme];
  return { choice: c, theme: t, set: setTheme };
}
