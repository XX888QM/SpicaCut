import * as React from 'react';
import { Plus, Trash2 } from 'lucide-react';
import { clipEnd, findClip, frameUs } from '../geom';
import { useEd, useStore } from '../store';
import type { Clip, Op, Track } from '../types';
import { useT } from '../../i18n';
import { CaptionBatch } from './CaptionBatch';
import { splitWords } from './captionText';

export function CueWords({ clip, track, list, reveal }: { clip: Clip; track: Track; list?: boolean; reveal?: () => void }) {
  const store = useStore(), t = useT();
  const value = clip.source.type === 'cue' ? clip.source.text : '';
  const [draft, setDraft] = React.useState(value);
  const cutting = React.useRef(false);
  React.useEffect(() => setDraft(value), [value]);
  const split = async (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key !== 'Enter' || e.shiftKey || e.ctrlKey || e.altKey || e.metaKey || e.nativeEvent.isComposing || e.keyCode === 229) return;
    e.preventDefault();
    const box = e.currentTarget, project = store.state.project;
    if (!project || cutting.current) return;
    const id = 'cue-' + crypto.randomUUID();
    const ops = splitWords(clip, track.id, box.value, box.selectionStart, frameUs(project), id);
    if (!ops.length) { box.blur(); return; }
    cutting.current = true;
    try {
      await store.apply(ops);
      const p = store.state.project, next = p && findClip(p, id);
      if (!next || !box.isConnected) return;
      reveal?.();
      store.select(id); store.seek(next.clip.start);
      requestAnimationFrame(() => {
        const input = document.querySelector<HTMLTextAreaElement>(`textarea[data-cue-id="${id}"]`);
        input?.focus(); input?.setSelectionRange(0, 0);
      });
    } finally { cutting.current = false; }
  };
  return <textarea className="ed-textarea min-w-0" value={draft} rows={list ? 1 : 3} data-cue-id={clip.id} aria-label={t('editor.text.body')}
    disabled={track.locked} onKeyDown={split} onChange={(e) => setDraft(e.target.value)}
    onBlur={() => {
      if (cutting.current) return;
      if (draft.trim() && draft !== value) void store.apply([{ op: 'edit_cue', clip: clip.id, text: draft, words: [] }]);
      else setDraft(value);
    }} />;
}

export function CueRows({ track }: { track: Track }) {
  const store = useStore(), t = useT(), now = useEd((s) => s.playhead);
  const [query, setQuery] = React.useState('');
  const q = query.trim().toLowerCase();
  const rows = track.clips.filter((c) => c.source.type === 'cue' && (!q || [c.source.text, c.source.second].some((s) => s?.toLowerCase().includes(q))));
  const add = async (at: number) => {
    const p = store.state.project;
    if (!p) return;
    const end = Math.min(at + 2e6, ...track.clips.filter((c) => clipEnd(c) > at).map((c) => c.start));
    if (end - at < frameUs(p)) return store.say(t('editor.cmd.cueHere'));
    const id = 'cue-' + crypto.randomUUID();
    const op: Op = { op: 'add_cue', track: track.id, id, cue: { start: at, end, text: t('editor.cmd.newCue') } };
    await store.apply([op]);
    if (store.state.project && findClip(store.state.project, id)) {
      setQuery(''); store.select(id); store.seek(at);
      requestAnimationFrame(() => document.querySelector<HTMLTextAreaElement>(`textarea[data-cue-id="${id}"]`)?.select());
    }
  };
  return <>
    <div className="ed-feat-row">
      <input type="search" className="ed-textarea min-w-0 flex-1" value={query} placeholder={t('editor.cap.search')} aria-label={t('editor.cap.search')} onChange={(e) => setQuery(e.target.value)} />
      <button type="button" className="ed-chip" disabled={track.locked} onClick={() => void add(now)}>{t('editor.cap.addHere')}</button>
    </div>
    <div className="ed-feat-row"><CaptionBatch track={track} query={query} /></div>
    <p className="ed-hint">{t(rows.length ? 'editor.cap.enter' : 'editor.cap.empty')}</p>
    <ol className="ed-cues">
      {rows.map((c) => <li key={c.id} data-on={c.start <= now && clipEnd(c) > now ? '' : undefined}>
        <button type="button" className="ed-cue-time" onClick={() => { store.select(c.id); store.seek(c.start); }}>{(c.start / 1e6).toFixed(1)}s</button>
        <div className="flex min-w-0 items-center gap-1">
          <CueWords clip={c} track={track} list reveal={() => setQuery('')} />
          <button type="button" className="ed-chip shrink-0" data-caption-add-after="" disabled={track.locked} title={t('editor.cap.after')} aria-label={t('editor.cap.after')} onClick={() => void add(clipEnd(c))}><Plus size={13} /></button>
          <button type="button" className="ed-chip shrink-0" data-caption-remove="" disabled={track.locked || !!c.link} title={t('editor.cap.remove')} aria-label={t('editor.cap.remove')} onClick={() => void store.apply([{ op: 'delete', clips: [c.id], ripple: false }])}><Trash2 size={13} /></button>
        </div>
      </li>)}
    </ol>
  </>;
}
