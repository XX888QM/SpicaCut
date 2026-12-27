import React from 'react';
import { Pencil, RotateCcw, Scissors, Square, SquareCheck, SquareMinus } from 'lucide-react';
import { useEd, useStore } from '../editor';
import type { EditorStore } from '../editor';
import { Btn } from '../ui/kit';
import { clock, cutLine, cutSummary, keepLine, keepPart, LONG, markInput, setPause, SQUEEZE, strikePart, type Mark, type TalkLine, type TalkScript, type TalkView } from './marks';
import { errLine, haveAsr, peek, runFeature } from './run';
import { Audition } from './Audition';
import { Running } from './Running';
import { useT } from '../i18n/index.ts';

export interface TalkAsk { n: number }
export const handled = { talk: 0, captions: 0 };

const SEC = 1_000_000;

export function pickedSpeech(store: EditorStore): string | undefined {
  const p = store.state.project;
  return store.state.selection.find((id) => p?.tracks.some((t) => t.clips.some((c) => c.id === id && (c.source.type === 'video' || c.source.type === 'audio'))));
}

export function TalkPanel({ ask }: { ask: TalkAsk | null }) {
  const store = useStore();
  const t = useT();
  const project = useEd((s) => s.project);
  const running = useEd((s) => s.running);
  const selected = useEd(() => pickedSpeech(store));
  const stop = React.useRef<(() => void) | null>(null);
  const [loaded, setLoaded] = React.useState<{ view: TalkView; project: typeof project; selected?: string } | null>(null);
  const view = loaded?.project === project && loaded?.selected === selected ? loaded?.view : null;
  const setView = (view: TalkView) => {
    if (store.state.project === project && pickedSpeech(store) === selected) setLoaded({ view, project, selected });
  };
  const [trouble, setTrouble] = React.useState('');
  const [done, setDone] = React.useState<string[] | null>(null);
  const script = view?.state === 'ready' ? view : null;
  const src = view?.src;
  React.useEffect(() => {
    if (script?.wordTicks) store.set({ wordTicks: { ...store.state.wordTicks, [script.src]: script.wordTicks } });
  }, [store, script]);
  const mine = running?.name.startsWith('yunxin.talk-');

  const [starting, setStarting] = React.useState(false);
  const busy = !!running || starting;
  const epoch = React.useRef(0);
  React.useEffect(() => {
    if (!project || busy) return;
    const id = ++epoch.current;
    void peek(store, 'yunxin.talk-read', selected ? { clip: selected } : {}).then((r) => {
      if (id === epoch.current && r) setView(r.data as TalkView);
    });
    return () => { epoch.current++; };
  }, [store, selected, project, busy]);

  const act = async (name: string, input: Record<string, unknown>, label: string) => {
    stop.current?.();
    epoch.current++;
    setTrouble('');
    try { const r = await runFeature(store, name, input, label); return r; } catch (e) { setTrouble(errLine(e)); return null; }
  };

  const start = React.useCallback(async (clip?: string, again = false) => {
    stop.current?.();
    setDone(null); setTrouble(''); setStarting(true);
    try {
      if (!(await haveAsr()) || store.state.project !== project || pickedSpeech(store) !== selected) return;
      const heard = await act('yunxin.talk-listen', { ...(clip ? { clip } : {}), ...(again ? { again: true } : {}) }, t('talk.panel.listen'));
      if (!heard || store.state.project !== project || pickedSpeech(store) !== selected) { setLoaded(null); return; }
      let v = heard.data as TalkView;
      if (v.state === 'ready' && !v.cuts.length) {
        const m = await act('yunxin.talk-mark', { clip: v.src }, t('talk.panel.mark'));
        if (m) v = m.data as TalkView;
      }
      setView(v);
    } finally { setStarting(false); }
  }, [store, project, selected, t]);
  React.useEffect(() => {
    if (ask && project && ask.n !== handled.talk) {
      handled.talk = ask.n;
      void start(pickedSpeech(store));
    }
  }, [ask, project, start, store]);

  const save = async (marks: Mark[]) => {
    if (!script) return;
    const r = await act('yunxin.talk-mark', markInput(script.src, marks), t('talk.panel.save'));
    if (r) setView(r.data as TalkView);
  };
  const fix = async (l: TalkLine, text: string) => {
    if (!script) return;
    const r = await act('yunxin.talk-fix', { clip: script.src, line: l.line, text, remember: true }, t('talk.panel.fix'));
    if (!r) return;
    setView(r.data as TalkView);
    const pairs = (r.data.remembered ?? []) as [string, string][];
    setDone(pairs.length ? [t('talk.panel.remembered', { pairs: pairs.map(([a, b]) => `${a} → ${b}`).join(t('talk.make.sep')) })] : null);
  };
  const cut = async () => {
    if (!script?.planId || script.locked || !script.places || store.state.project !== project || pickedSpeech(store) !== selected) return;
    if (store.state.playing) store.pause();
    const r = await act('yunxin.talk-cut', { clip: script.src, planId: script.planId }, t('talk.panel.cut'));
    if (!r) return;
    setDone([t('talk.panel.cutDone', { summary: cutSummary(r.data) }), ...r.lines.slice(1)]);

  };
  const captions = async () => {
    const r = await act('yunxin.talk-captions', {}, t('talk.panel.captions'));
    if (r) setDone(r.lines);
  };
  const seek = (s: number) => { stop.current?.(); store.seek(Math.round(s * SEC)); };

  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-y-auto" data-testid="talk-panel">
      <div className="flex shrink-0 flex-col gap-2 pb-2">
        {running || starting ? (mine || !running ? <Running label={t('talk.panel.listen')} /> : <p className="m-0 text-cap text-muted">{t('talk.panel.busy', { label: running.label })}</p>) : (
          <div className="flex flex-wrap items-center gap-2">
            <Btn tone={script ? 'plain' : 'primary'} onClick={() => void start(pickedSpeech(store) ?? src)} data-testid="talk-start">
              <Scissors size={14} aria-hidden />{t(script ? 'talk.panel.again' : 'talk.panel.start')}
            </Btn>
            {script ? <Btn tone="quiet" onClick={() => void start(script.src, true)} data-testid="talk-again"><RotateCcw size={14} aria-hidden />{t('talk.panel.relisten')}</Btn> : null}
          </div>
        )}
        {!script ? <p className="m-0 text-cap text-muted">{t('talk.panel.intro')}</p>
          : <p className="m-0 line-clamp-2 text-cap text-muted" title={script.name}>{t('talk.panel.howTo', { name: script.name })}</p>}
        {trouble ? <p role="alert" className="m-0 text-cap text-err-text">{trouble}</p> : null}
        {done ? <div role="status" className="rounded-md bg-well px-3 py-2 text-cap" data-testid="talk-done">{done.map((l, i) => <p key={i} className={`m-0 ${i ? 'text-muted' : 'font-semibold text-fg'}`}>{l}</p>)}</div> : null}
      </div>

      {script ? (
        <>
          <ol inert={busy} className={`m-0 min-h-24 flex-1 list-none overflow-y-auto p-0 ${busy ? 'pointer-events-none opacity-60' : ''}`} aria-label={t('talk.panel.script')} data-testid="talk-lines">
            {script.head > LONG ? <li><Pause seconds={script.head} to={script.headTo ?? undefined} noisy={script.headNoisy} head onClick={() => void save(setPause(script, 0, script.headTo == null ? SQUEEZE : null))} /></li> : null}
            {script.lines.map((l) => (
              <Sentence key={l.line} l={l} onSeek={() => seek(l.at)}
                onKeep={(i) => void save(keepPart(script, l.line, i))}
                onWhole={(cut) => void save(cut ? cutLine(script, l.line) : keepLine(script, l.line))}
                onFix={(t) => void fix(l, t)}
                onStrike={(before, picked) => { const m = strikePart(script, l.line, before, picked); if (m) void save(m); else setTrouble(t('talk.line.strikeMiss')); }}
                onPause={() => void save(setPause(script, l.line, l.pauseTo == null ? SQUEEZE : null))} />
            ))}
          </ol>
          <Footer script={script} stop={stop} busy={busy} onSeek={seek} onCut={() => void cut()} onCaptions={() => void captions()} />
        </>
      ) : null}
    </div>
  );
}

function Footer({ script, busy, stop, onSeek, onCut, onCaptions }: { script: TalkScript; stop: React.RefObject<(() => void) | null>; busy: boolean; onSeek: (s: number) => void; onCut: () => void; onCaptions: () => void }) {
  const t = useT();
  return (
    <div className="flex shrink-0 flex-col gap-2 border-t border-line pt-2.5">
      <p className="m-0 text-cap tabular-nums" data-testid="talk-summary">{script.places ? t('talk.panel.summary', { n: script.places, s: script.cut.toFixed(1), length: clock(script.length) }) : t('talk.panel.nothing')}</p>
      {script.unsure.length ? (
        <p className="m-0 max-h-16 overflow-y-auto text-cap text-warn">{t('talk.panel.unsure', { n: script.unsure.length })}
          {script.unsure.map((u) => <button key={u.start} type="button" onClick={() => onSeek(u.start)} className="mr-2 underline underline-offset-2">{clock(u.start)} {u.reason}</button>)}
        </p>
      ) : null}
      {script.locked && <p className="m-0 text-cap text-warn">{t('talk.preview.locked')}</p>}
      {!busy && script.places > 0 && script.planId && <Audition key={script.planId} script={script} stop={stop} />}
      <div className="flex flex-wrap gap-2">
        <Btn tone="primary" className="flex-1" disabled={busy || !script.places || !script.planId || script.locked} onClick={onCut} data-testid="talk-cut">{t('talk.panel.confirm')}</Btn>
        <Btn disabled={busy} onClick={onCaptions} data-testid="talk-captions">{t('talk.panel.captions')}</Btn>
      </div>
    </div>
  );
}

function Pause({ seconds, to, noisy, head, onClick }: { seconds: number; to?: number; noisy: boolean; head?: boolean; onClick: () => void }) {
  const t = useT();
  const on = to !== undefined;
  return (
    <button type="button" aria-pressed={on} onClick={onClick} title={on ? t('talk.pause.unsqueeze') : t('talk.pause.squeeze', { s: SQUEEZE })}
      className={`mb-1 ml-11 rounded-md px-2 py-0.5 text-left text-cap tabular-nums ${on ? 'bg-[color-mix(in_srgb,var(--err)_14%,transparent)] text-err-text' : 'bg-well text-muted hover:text-fg'}`}>
      {t('talk.pause.length', { what: t(head ? 'talk.pause.head' : 'talk.pause.mid'), s: seconds.toFixed(1) })}{noisy ? t('talk.pause.noisy') : ''}{on ? t('talk.pause.to', { s: to ?? '' }) : ''}
    </button>
  );
}

function Sentence({ l, onSeek, onKeep, onWhole, onFix, onPause, onStrike }: { l: TalkLine; onSeek: () => void; onKeep: (i: number) => void; onWhole: (cut: boolean) => void; onFix: (text: string) => void; onPause: () => void; onStrike: (before: string, picked: string) => void }) {
  const t = useT();
  const [editing, setEditing] = React.useState(false);
  const words = React.useRef<HTMLParagraphElement>(null);
  const struck_ = React.useRef(false);
  const strike = () => {
    const el = words.current, sel = window.getSelection();
    if (!el || !sel || sel.isCollapsed || !sel.rangeCount || !el.contains(sel.anchorNode) || !el.contains(sel.focusNode)) return;
    const range = sel.getRangeAt(0), ahead = document.createRange();
    ahead.setStart(el, 0);
    ahead.setEnd(range.startContainer, range.startOffset);
    const before = ahead.toString(), picked = range.toString();
    sel.removeAllRanges();
    struck_.current = true;
    onStrike(before, picked);
  };
  const struck = l.parts.some((p) => p.cut);
  const all = l.parts.every((p) => p.cut);
  return (
    <li data-line={l.line}>
      <div className="group flex items-start gap-2 rounded-md px-1 py-1 hover:bg-hover">
        <button type="button" onClick={onSeek} title={t('talk.line.jump')} className="w-9 shrink-0 text-left text-cap leading-[22px] text-faint tabular-nums hover:text-fg hover:underline">{clock(l.at)}</button>
        <div className="min-w-0 flex-1">
          {editing ? (
            <>
              <textarea autoFocus defaultValue={l.text} rows={2} maxLength={200} aria-label={t('talk.line.edit', { n: l.line })} onBlur={() => setEditing(false)}
                className="w-full resize-none rounded-md bg-field px-2 py-1 text-body leading-[22px] outline-none ring-1 ring-accent"
                onKeyDown={(e) => {
                  if (e.nativeEvent.isComposing) return;
                  if (e.key === 'Escape') setEditing(false);
                  if (e.key === 'Enter') { e.preventDefault(); if (e.currentTarget.value.trim() !== l.text) onFix(e.currentTarget.value); setEditing(false); }
                }} />
              <p className="m-0 text-cap text-muted">{t('talk.line.editHelp')}</p>
            </>
          ) : (
            <p ref={words} className="m-0 cursor-pointer select-text text-body leading-[22px]" title={t('talk.line.strikeTip')} data-testid="talk-words"
              onMouseUp={(e) => { if (e.button === 0) strike(); }} onClick={() => { if (struck_.current) { struck_.current = false; return; } onSeek(); }}>
              {l.parts.map((p, i) => (p.cut
                ? <button key={i} type="button" onClick={(e) => { e.stopPropagation(); if (struck_.current && e.detail) { struck_.current = false; return; } onKeep(i); }} title={t('talk.line.keepTip')} aria-label={t('talk.line.keepLabel', { text: p.text })}
                  className="text-err-text line-through decoration-2 hover:no-underline">{p.text}</button>
                : <span key={i}>{p.text}</span>))}
            </p>
          )}
          {struck && l.why.length ? <p className="m-0 text-cap text-err-text">{t('talk.line.why', { why: l.why.join(t('talk.line.sep')) })}</p> : null}
          {struck && l.rough ? <p className="m-0 text-cap text-warn">{t('talk.line.rough')}</p> : null}
          {!struck && l.clues.length ? <p className="m-0 text-cap text-warn">{l.clues.join(t('talk.line.sep'))}</p> : null}
          {l.heard ? <p className="m-0 text-cap text-faint">{t('talk.line.heard', { text: l.heard })}</p> : null}
        </div>
        {!editing ? (
          <div className="flex shrink-0 gap-0.5 opacity-60 group-hover:opacity-100 group-focus-within:opacity-100">
            <button type="button" onClick={() => setEditing(true)} aria-label={t('talk.line.fixLabel', { text: l.text })} title={t('talk.line.fixTip')} className="grid size-6 place-items-center rounded-md text-muted hover:bg-pressed hover:text-fg"><Pencil size={12} aria-hidden /></button>
            <button type="button" role="checkbox" aria-checked={all || (struck ? 'mixed' : false)} onClick={() => onWhole(!all)} aria-label={t(all ? 'talk.line.keepAllLabel' : 'talk.line.cutAllLabel', { text: l.text })} title={t(all ? 'talk.line.keepAll' : 'talk.line.cutAll')}
              className={`grid size-7 place-items-center rounded-md hover:bg-pressed ${struck ? 'text-err-text' : 'text-muted hover:text-fg'}`}>{all ? <SquareCheck size={16} aria-hidden /> : struck ? <SquareMinus size={16} aria-hidden /> : <Square size={16} aria-hidden />}</button>
          </div>
        ) : null}
      </div>
      {l.pause > LONG ? <Pause seconds={l.pause} to={l.pauseTo} noisy={l.noisy} onClick={onPause} /> : null}
    </li>
  );
}
