import * as React from 'react';
import { Plus, StarOff } from 'lucide-react';
import { call, on, toError } from '../../api';
import { t, useT } from '../../i18n';
import { clipName } from '../commands';
import { savedClip } from './bits';
import { findClip } from '../geom';
import { activeTimeline, useStore, type EditorStore } from '../store';
import type { Clip } from '../types';

type Saved = { id: string; name: string; clip: Clip };
const KEY = 'savedClips';

function portable(c: Clip) {
  if (!c?.source || typeof c.source !== 'object' || !['audio', 'video', 'image', 'freeze', 'solid', 'text', 'sticker', 'effect', 'cue'].includes(c.source.type)) return false;
  if ('path' in c.source && (typeof c.source.path !== 'string' || !c.source.path.startsWith('/') || c.source.path.endsWith('/'))) return false;
  const v = c as Clip & { matte?: unknown[]; face_points?: string; visual?: { lut?: string } };
  return !v.matte?.length && !v.face_points && !v.visual?.lut;
}

export async function saveClip(store: EditorStore, c: Clip) {
  if (!store.backend.uiSet || !portable(c)) return store.say(t('editor.saved.projectOnly'));
  const project = store.state.project;
  const hit = project && findClip(project, c.id);
  if (!hit) return;
  const entry: Saved = { id: crypto.randomUUID(), name: clipName(c), clip: savedClip(c, hit.track) };
  try {
    await store.backend.uiSet(KEY, { [entry.id]: entry });
    store.say(t('editor.saved.done'));
  } catch (e) { store.say(toError(e).message); }
}

export function useSavedClips() {
  const [clips, set] = React.useState<Saved[]>([]);
  React.useEffect(() => {
    let changed = false;
    const read = (raw: unknown) => set(raw && typeof raw === 'object' ? Object.values(raw).filter((v): v is Saved =>
      typeof v?.id === 'string' && typeof v?.name === 'string' && portable(v.clip)) : []);
    const off = on('settings:changed', (s) => { changed = true; read(s.ui?.[KEY]); });
    void call('settings_get').then((s) => { if (!changed) read(s.ui?.[KEY]); }, () => {});
    return () => { changed = true; off(); };
  }, []);
  return clips;
}

export function SavedClips({ clips }: { clips: Saved[] }) {
  const store = useStore(), tx = useT();
  const [busy, setBusy] = React.useState(false);
  const insert = async (entry: Saved) => {
    const draft = store.backend.draftId?.(), project = store.state.project, at = store.state.playhead;
    if (!draft || !project || busy) return;
    const track = project.tracks.find((tr) => tr.main && !tr.locked) ?? project.tracks.find((tr) => !tr.locked);
    if (!track) return store.say(tx('common.ops.locked'));
    const clip = structuredClone(entry.clip);
    setBusy(true);
    try {
      if ('path' in clip.source) {
        const [m] = await call('media_import', { id: draft, paths: [clip.source.path] });
        if (!m) return store.say(tx('editor.tl.missing'));
        clip.source.path = m.path;
        window.dispatchEvent(new Event('yx-media-changed'));
      }
      if (activeTimeline(project) !== activeTimeline(store.state.project)) return store.say(tx('editor.saved.switched'));
      await store.apply([{ op: 'paste', at, track: track.id, clips: [clip] }]);
    } catch (e) { store.say(toError(e).message); } finally { setBusy(false); }
  };
  if (!clips.length) return null;
  return <section aria-label={tx('editor.saved.title')} className="mb-3">
    <h3 className="m-0 mb-1.5 text-cap font-semibold text-muted">{tx('editor.saved.title')}</h3>
    {clips.map((s) => <div className="flex items-center gap-1" key={s.id}>
      <button type="button" className="flex h-8 min-w-0 flex-1 items-center gap-2 rounded px-2 hover:bg-hover" data-testid="saved-insert"
        aria-label={tx('editor.saved.insert', { name: s.name })} disabled={busy} onClick={() => void insert(s)}>
        <Plus size={14} className="shrink-0" /><span className="truncate">{s.name}</span>
      </button>
      <button type="button" className="rounded p-2 text-muted hover:bg-hover" aria-label={tx('editor.saved.remove', { name: s.name })}
        onClick={() => void store.backend.uiSet?.(KEY, { [s.id]: null }).catch((e) => store.say(toError(e).message))}><StarOff size={14} /></button>
    </div>)}
  </section>;
}
