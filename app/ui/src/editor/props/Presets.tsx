import * as React from 'react';
import { Check, Pencil, Trash2 } from 'lucide-react';
import { findClip } from '../geom';
import { LOOK_GROUPS, lookFits, lookOf, lookOps, type Look } from '../commands';
import { useEd, useStore, type EditorStore } from '../store';
import type { Clip } from '../types';
import { t as tr, useT } from '../../i18n/index.ts';

export interface Preset {
  id: string;
  name: string;
  from: string;
  groups: string[];
  values: Record<string, unknown>;
}
const MAX = 100;
const NOT_KEPT = ['/visual/lut'];

export function presetsOf(raw: unknown): Preset[] {
  const out: Preset[] = [];
  for (const p of Array.isArray(raw) ? raw.slice(0, MAX) : []) {
    if (!p || typeof p !== 'object' || typeof p.id !== 'string' || typeof p.name !== 'string' || typeof p.from !== 'string' || !Array.isArray(p.groups)) continue;
    const groups = LOOK_GROUPS.filter((g) => p.groups.includes(g.id));
    const paths = groups.flatMap((g) => g.paths).filter((x) => !NOT_KEPT.includes(x));
    const values = Object.fromEntries(Object.entries((p.values ?? {}) as Record<string, unknown>).filter(([k]) => paths.includes(k)));
    if (groups.length && !out.some((x) => x.id === p.id)) out.push({ id: p.id, name: p.name.slice(0, 40), from: p.from, groups: groups.map((g) => g.id), values });
  }
  return out;
}

let list: Preset[] | null = null;
let loading: Promise<void> | null = null;
const subs = new Set<() => void>();
const set = (next: Preset[]) => { list = next; subs.forEach((f) => f()); };
async function save(store: EditorStore, next: Preset[]) {
  set(next);
  try { await store.backend.uiSet?.('presets', next); } catch (e) { store.say(tr('editor.preset.saveFailed', { msg: typeof e === 'object' && e && 'message' in e ? String((e as { message: unknown }).message) : String(e) })); }
}

export function usePresets(store: EditorStore): Preset[] {
  React.useEffect(() => {
    if (list || loading) return;
    loading = (store.backend.uiGet?.('presets') ?? Promise.resolve([])).then((raw) => set(presetsOf(raw)), () => set([]));
  }, [store]);
  return React.useSyncExternalStore((f) => { subs.add(f); return () => { subs.delete(f); }; }, () => list ?? EMPTY);
}
const EMPTY: Preset[] = [];

export const groupsFor = (c: Clip) => LOOK_GROUPS.filter((g) => lookFits(g, c.source.type, c));

export function savePreset(store: EditorStore, c: Clip, name: string, groups: string[]) {
  const look = lookOf(c);
  const keep = groupsFor(c).filter((g) => groups.includes(g.id));
  if (!keep.length) return store.say(tr('editor.preset.pickOne'));
  const values = Object.fromEntries(keep.flatMap((g) => g.paths).filter((p) => !NOT_KEPT.includes(p)).map((p) => [p, look.get(p) ?? null]));
  const p: Preset = { id: `p${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`, name: name.trim().slice(0, 40) || tr('editor.preset.defaultName'), from: c.source.type, groups: keep.map((g) => g.id), values };
  void save(store, [...(list ?? []), p].slice(-MAX));
  store.say(tr('editor.preset.saved', { name: p.name }));
}

const lookOfPreset = (p: Preset): Look => ({ type: p.from, has: (path) => path in p.values, get: (path) => p.values[path] });

export function presetTargets(store: EditorStore, p: Preset): Clip[] {
  const pr = store.state.project;
  if (!pr) return [];
  return store.state.selection.map((id) => findClip(pr, id)).filter((h) => !!h && !h.track.locked).map((h) => h!.clip)
    .filter((c) => LOOK_GROUPS.some((g) => p.groups.includes(g.id) && lookFits(g, p.from, c)));
}

export function applyPreset(store: EditorStore, p: Preset) {
  const to = presetTargets(store, p);
  if (!to.length) return store.say(p.groups.join() === 'text' ? tr('editor.preset.textOnly') : tr('editor.preset.pickTargets'));
  const ops = lookOps(lookOfPreset(p), p.groups, to);
  if (!ops.length) return store.say(tr('editor.cmd.sameLook'));
  return store.apply(ops);
}

export const renamePreset = (store: EditorStore, id: string, name: string) => {
  const n = name.trim().slice(0, 40);
  if (n && list) void save(store, list.map((p) => (p.id === id ? { ...p, name: n } : p)));
};
export const removePreset = (store: EditorStore, id: string) => { if (list) void save(store, list.filter((p) => p.id !== id)); };

export function PresetTools({ clip }: { clip: Clip }) {
  const t = useT();
  const store = useStore();
  const list = usePresets(store);
  useEd((s) => s.selection);
  const can = groupsFor(clip);
  const [form, setForm] = React.useState<{ name: string; groups: string[] } | null>(null);
  const [renaming, setRenaming] = React.useState<string | null>(null);
  const open = () => setForm({
    name: clip.source.type === 'text' ? clipText(clip) : t('editor.preset.numbered', { n: list.length + 1 }),
    groups: clip.source.type === 'text' ? ['text'] : can.map((g) => g.id).filter((id) => id !== 'transform' && id !== 'crop'),
  });
  const done = (id: string, v: string) => { setRenaming(null); renamePreset(store, id, v); };
  return (
    <div className="ed-presets" data-testid="presets">
      {form ? (
        <div className="ed-preset-form">
          <input type="text" className="ed-preset-name" aria-label={t('editor.preset.name')} value={form.name} maxLength={40} data-testid="preset-name" onChange={(e) => setForm({ ...form, name: e.target.value })} />
          {can.map((g) => (
            <label key={g.id} className="ed-check">
              <input type="checkbox" checked={form.groups.includes(g.id)} data-preset-group={g.id} onChange={(e) => setForm({ ...form, groups: e.target.checked ? [...form.groups, g.id] : form.groups.filter((x) => x !== g.id) })} />{t(g.label)}
            </label>
          ))}
          <div className="ed-coverbox-row">
            <button type="button" className="ed-preset-btn" onClick={() => setForm(null)}>{t('editor.preset.cancel')}</button>
            <button type="button" className="ed-preset-btn ed-preset-go" data-testid="preset-save" disabled={!form.groups.length || !form.name.trim()} onClick={() => { savePreset(store, clip, form.name, form.groups); setForm(null); }}>{t('editor.preset.save')}</button>
          </div>
        </div>
      ) : (
        <button type="button" className="ed-preset-btn" data-testid="preset-new" onClick={open}>{t('editor.preset.new')}</button>
      )}
      {list.length ? (
        <ul className="ed-preset-list" aria-label={t('editor.preset.list')}>
          {list.map((p) => (
            <li key={p.id} data-preset={p.id}>
              {renaming === p.id ? (
                <input type="text" className="ed-preset-name" aria-label={t('editor.preset.renameTo', { name: p.name })} defaultValue={p.name} maxLength={40} autoFocus data-testid="preset-rename"
                  onBlur={(e) => done(p.id, e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter' && !e.nativeEvent.isComposing) done(p.id, e.currentTarget.value); if (e.key === 'Escape') setRenaming(null); }} />
              ) : (
                <span className="ed-preset-label"><b>{p.name}</b><small>{p.groups.map((id) => { const g = LOOK_GROUPS.find((x) => x.id === id); return g ? t(g.label).replace(/\uff08.*\uff09|\s*\(.*\)/, '') : ''; }).join(t('editor.preset.listSep'))}</small></span>
              )}
              <button type="button" className="ed-preset-btn ed-preset-go" data-testid="preset-apply" disabled={!presetTargets(store, p).length} onClick={() => void applyPreset(store, p)}
                title={t('editor.preset.applyTip')}><Check size={13} aria-hidden />{t('editor.preset.apply')}</button>
              <button type="button" className="ed-preset-icon" aria-label={t('editor.preset.renameOf', { name: p.name })} onClick={() => setRenaming(p.id)}><Pencil size={13} aria-hidden /></button>
              <button type="button" className="ed-preset-icon" aria-label={t('editor.preset.deleteOf', { name: p.name })} data-testid="preset-delete" onClick={() => removePreset(store, p.id)}><Trash2 size={13} aria-hidden /></button>
            </li>
          ))}
        </ul>
      ) : <p className="ed-hint">{t('editor.preset.none')}</p>}
      <p className="ed-hint">{t('editor.preset.about')}</p>
    </div>
  );
}
const clipText = (c: Clip) => { const t = (c.source as { text?: string }).text?.split('\n')[0]?.trim() ?? ''; return t.length > 12 ? `${t.slice(0, 12)}…` : t || tr('editor.preset.textStyle'); };
