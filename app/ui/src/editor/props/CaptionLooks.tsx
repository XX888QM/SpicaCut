import * as React from 'react';
import { CaptionBatch } from './CaptionBatch';
import type { Clip, Track } from '../types';
import { Trash2 } from 'lucide-react';
import { useStore, type EditorStore } from '../store';
import type { CoreTextStyle } from './coreStyle';
import { t as tr, useT } from '../../i18n/index.ts';

export interface CaptionLook { id: string; name: string; style: Omit<CoreTextStyle, 'size'> }
const MAX = 50;

export function looksOf(raw: unknown): CaptionLook[] {
  return (Array.isArray(raw) ? raw : []).filter((x): x is CaptionLook => !!x && typeof x.id === 'string' && typeof x.name === 'string' && !!x.style && typeof x.style === 'object').slice(0, MAX);
}

let list: CaptionLook[] | null = null;
let loading = false;
const subs = new Set<() => void>();
const set = (next: CaptionLook[]) => { list = next; subs.forEach((f) => f()); };
async function save(store: EditorStore, next: CaptionLook[]) {
  set(next);
  try { await store.backend.uiSet?.('captionLooks', next); } catch (e) { store.say(tr('editor.cap.lookSaveFailed', { msg: e instanceof Error ? e.message : String(e) })); }
}
const EMPTY: CaptionLook[] = [];
function useLooks(store: EditorStore): CaptionLook[] {
  React.useEffect(() => {
    if (list || loading) return;
    loading = true;
    (store.backend.uiGet?.('captionLooks') ?? Promise.resolve([])).then((raw) => set(looksOf(raw)), () => set([]));
  }, [store]);
  return React.useSyncExternalStore((f) => { subs.add(f); return () => { subs.delete(f); }; }, () => list ?? EMPTY);
}

export function CaptionLookTools({ track, clip, cur, same, onPick }: { track: Track; clip: Clip; cur: Omit<Partial<CoreTextStyle>, 'size'>; same: (a: unknown, b: unknown) => boolean; onPick: (style: Omit<CoreTextStyle, 'size'>) => void }) {
  const t = useT();
  const store = useStore();
  const looks = useLooks(store);
  const add = () => {
    const name = t('editor.cap.lookName', { n: looks.length + 1 });
    void save(store, [...looks, { id: `cl${Date.now().toString(36)}`, name, style: cur as Omit<CoreTextStyle, 'size'> }].slice(-MAX));
    store.say(t('editor.cap.lookSaved', { name }));
  };
  return (
    <div className="ed-feat-row" data-testid="caption-looks-mine">
      <button type="button" className="ed-chip" data-testid="caption-look-save" onClick={add}>{t('editor.cap.lookSave')}</button>
      <CaptionBatch track={track} clip={clip} />
      {looks.map((l) => (
        <span key={l.id} className="ed-voice-tile">
          <button type="button" className="ed-chip" disabled={track.locked} aria-pressed={same(cur, l.style)} onClick={() => onPick(l.style)}>{l.name}</button>
          <button type="button" className="ed-icon-btn" aria-label={t('editor.cap.lookDrop', { name: l.name })} title={t('editor.cap.lookDrop', { name: l.name })} onClick={() => void save(store, looks.filter((x) => x.id !== l.id))}><Trash2 size={12} /></button>
        </span>
      ))}
    </div>
  );
}
