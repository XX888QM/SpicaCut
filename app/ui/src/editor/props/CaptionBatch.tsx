import React from 'react';
import { BookOpen, Paintbrush, Replace, Trash2, Undo2 } from 'lucide-react';
import { useEd, useStore } from '../store';
import type { Clip, Project, Track } from '../types';
import { useT } from '../../i18n';
import { Btn, Dialog, IconBtn, Segmented } from '../../ui/kit';
import { GLOSSARY_LIMIT, readGlossary, saveGlossary, TERM_LIMIT, type GlossaryEntry } from '../../talk/glossary';
import { replacementPlan, scopeOf, stylePlan, type Line, type Scope } from './captionPlan';

type Mode = 'replace' | 'terms' | 'style';
type Props = { track: Track; clip?: Clip; query?: string };
const field = 'h-8 min-w-0 rounded-md border border-line bg-field px-2 text-body text-fg placeholder:text-muted focus:border-accent';

export function CaptionBatch(props: Props) {
  const t = useT();
  const [mode, setMode] = React.useState<Mode | null>(null);
  const button = (id: Mode, Icon: typeof BookOpen) => <button type="button" className="ed-chip" data-testid={`caption-${id}`}
    onClick={() => setMode(id)}><Icon size={14} aria-hidden />{t(`talk.batch.${id}`)}</button>;
  return <>
    {props.clip ? button('style', Paintbrush) : <>{button('replace', Replace)}{button('terms', BookOpen)}</>}
    {mode && <BatchDialog {...props} initial={mode} close={() => setMode(null)} />}
  </>;
}

function BatchDialog({ track, clip, query, initial, close }: Props & { initial: Mode; close: () => void }) {
  const t = useT(), store = useStore();
  const project = useEd((s) => s.project), selection = useEd((s) => s.selection);
  const busy = useEd((s) => !!s.running || !!s.live);
  const [mode, setMode] = React.useState(initial);
  const [scope, setScope] = React.useState<Scope>('track');
  const [line, setLine] = React.useState<Line>('main');
  const [from, setFrom] = React.useState(query ?? ''), [to, setTo] = React.useState('');
  const [terms, setTerms] = React.useState<GlossaryEntry[] | null>(() => {
    try { return readGlossary(); } catch { return null; }
  });
  const [message, setMessage] = React.useState('');
  const [pending, setPending] = React.useState(false);
  const [applied, setApplied] = React.useState<{ project: Project; revision: number; count: number } | null>(null);
  const tracks = scopeOf(project?.tracks ?? [], track.id, selection, scope);
  const locked = tracks.filter((x) => x.locked).length;
  const style = clip?.caption_style ?? track.caption_style;
  const styles = stylePlan(tracks, clip && style, scope);
  const entries = mode === 'terms' ? terms ?? [] : [{ from, to }];
  const { rows, reset, blank } = replacementPlan(tracks, clip ? [] : entries, line);
  const count = clip ? styles.count : rows.length;
  const previous = terms?.find((e) => e.from === from);
  const full = !previous && (terms?.length ?? 0) >= GLOSSARY_LIMIT;
  const save = (next: GlossaryEntry[]) => {
    if (!terms) return;
    try {
      saveGlossary(terms, next);
      setTerms(next);
      setMessage(t('talk.batch.saved', { n: next.length }));
    } catch { setMessage(t('talk.batch.storage')); }
  };
  const apply = async () => {
    if (pending || busy || !count || !project || store.state.selection !== selection) return;
    setPending(true);
    setMessage('');
    try {
      const revision = await store.applyChecked(clip ? styles.ops : rows.map((r) => r.op), project);
      const after = store.state.project;
      if (revision !== null && after && after !== project) setApplied({ project: after, revision, count });
      else setMessage(t('talk.batch.failed'));
    } finally { setPending(false); }
  };
  const undo = async () => {
    if (pending || !applied) return;
    setPending(true);
    try {
      const result = store.state.project === applied.project ? await store.undoChecked(applied.revision) : 'stale';
      if (result !== 'failed') setApplied(null);
      setMessage(t(`talk.batch.${result}`));
    } finally { setPending(false); }
  };
  const done = applied && applied.project === project;
  return <Dialog title={t(clip ? 'talk.batch.style' : 'talk.batch.title')} className="w-[680px] max-w-full" onClose={() => { if (!pending) close(); }}>
    <div className="flex min-h-0 flex-col gap-3 overflow-y-auto p-4 text-body text-fg">
      <div className="flex flex-wrap items-center gap-2">
        {!clip && <Segmented label={t('talk.batch.title')} value={mode} onChange={(m) => { setMode(m); setMessage(''); }} options={[
          { value: 'replace', label: t('talk.batch.replace') }, { value: 'terms', label: t('talk.batch.terms') },
        ]} />}
        <select className={field} value={scope} aria-label={t('talk.batch.scope')} onChange={(e) => setScope(e.target.value as Scope)}>
          {(['track', 'selected', 'all'] as const).map((s) => <option key={s} value={s}>{t(`talk.batch.${s}`)}</option>)}
        </select>
        {!clip && <select className={field} value={line} aria-label={t('talk.batch.line')} onChange={(e) => setLine(e.target.value as Line)}>
          {(['main', 'second', 'both'] as const).map((s) => <option key={s} value={s}>{t(`talk.batch.${s}`)}</option>)}
        </select>}
      </div>
      {clip ? <p className="m-0 text-muted">{t('talk.batch.styleHint')}</p> : <>
        <div className="flex flex-wrap items-center gap-2">
          <input data-autofocus className={field + ' flex-1'} value={from} maxLength={TERM_LIMIT} aria-label={t('talk.batch.from')} placeholder={t('talk.batch.from')} onChange={(e) => { setFrom(e.target.value); setMessage(''); }} />
          <input className={field + ' flex-1'} value={to} maxLength={TERM_LIMIT} aria-label={t('talk.batch.to')} placeholder={t(mode === 'terms' ? 'talk.batch.to' : 'talk.batch.optional')} onChange={(e) => { setTo(e.target.value); setMessage(''); }} />
          <Btn disabled={!terms || !from.trim() || !to.trim() || from === to || previous?.to === to || full || from.length > TERM_LIMIT}
            onClick={() => save([{ from, to }, ...(terms ?? []).filter((e) => e.from !== from)])}>{t(previous ? 'talk.batch.update' : 'talk.batch.save')}</Btn>
        </div>
        {!terms || full ? <p className="m-0 text-warn">{t(!terms ? 'talk.batch.storage' : 'talk.batch.full', { n: GLOSSARY_LIMIT })}</p> : null}
        {mode === 'terms' && terms && <>
          <p className="m-0 text-cap text-muted">{t(terms.length ? 'talk.batch.termsHint' : 'talk.batch.emptyTerms')}</p>
          {terms.length > 0 && <ul className="m-0 max-h-36 shrink-0 list-none overflow-y-auto rounded-md bg-well px-2">
            {terms.map((e) => <li key={e.from} className="flex items-center gap-2 border-b border-line last:border-0">
              <button type="button" className="grid min-h-8 min-w-0 flex-1 grid-cols-2 items-center gap-3 text-left break-all hover:text-accent"
                onClick={() => { setFrom(e.from); setTo(e.to); setMessage(''); }}><span>{e.from}</span><span>{e.to}</span></button>
              <IconBtn icon={Trash2} label={t('talk.batch.drop', { from: e.from })} onClick={() => save(terms.filter((item) => item !== e))} />
            </li>)}
          </ul>}
        </>}
      </>}
      <div className="flex flex-wrap items-center gap-2">
        <strong>{t('talk.batch.preview', { n: count })}</strong>
        {locked > 0 && <span className="text-warn">{t('talk.batch.locked', { n: locked })}</span>}
        {blank > 0 && <span className="text-warn">{t('talk.batch.blank', { n: blank })}</span>}
        {reset > 0 && <span className="text-warn">{t('talk.batch.timing', { n: reset })}</span>}
      </div>
      {clip ? <div className="max-h-52 overflow-y-auto">
        {tracks.filter((x) => !x.locked).map((x) => <div key={x.id} className="flex justify-between gap-2 border-b border-line py-2">
          <span className="truncate">{x.name || x.id}</span><span className="shrink-0 text-muted">{t('talk.batch.preview', { n: stylePlan([x], style, scope).count })}</span>
        </div>)}
      </div> : rows.length > 0 ? <div className="max-h-[32vh] min-h-20 overflow-y-auto">
        <table className="w-full table-fixed border-collapse text-left" data-testid="caption-preview">
          <thead className="sticky top-0 bg-raised text-cap text-muted"><tr>
            <th className="w-28 py-1">{t('talk.batch.where')}</th><th>{t('talk.batch.before')}</th><th>{t('talk.batch.after')}</th>
          </tr></thead>
          <tbody>{rows.map((r) => <tr key={r.id} className="border-t border-line align-top">
            <td className="py-2 pr-2 text-cap text-muted"><div className="truncate" title={r.track}>{r.track}</div>{(r.start / 1e6).toFixed(2)}s</td>
            <td className="py-2 pr-3 break-all whitespace-pre-wrap">{r.before}</td>
            <td className="py-2 break-all whitespace-pre-wrap text-accent">{r.after || t('talk.batch.cleared')}</td>
          </tr>)}</tbody>
        </table>
      </div> : <p className="m-0 text-muted">{t(mode === 'replace' && !from ? 'talk.batch.findHint' : 'talk.batch.noMatch')}</p>}
      {message && <p role="status" className="m-0">{message}</p>}
      {applied && !done && !pending && <p role="status" className="m-0 text-warn">{t('talk.batch.stale')}</p>}
    </div>
    <div className="flex shrink-0 flex-wrap items-center justify-end gap-2 border-t border-line p-3">
      {done && <span role="status" className="mr-auto text-cap">{t('talk.batch.done', { n: applied.count })}</span>}
      {done && <Btn disabled={pending || busy || !store.canUndo} onClick={() => void undo()}><Undo2 size={14} aria-hidden />{t('talk.batch.undo')}</Btn>}
      <Btn tone="quiet" disabled={pending} onClick={close}>{t('common.close')}</Btn>
      <Btn tone="primary" data-testid="caption-batch-apply" disabled={pending || busy || !count}
        onClick={() => void apply()}>{t(clip ? 'talk.batch.applyStyle' : 'talk.batch.apply', { n: count })}</Btn>
    </div>
  </Dialog>;
}
