import * as React from 'react';
import { RotateCcw } from 'lucide-react';
import { findClip } from '../geom';
import { useStore } from '../store';
import type { Clip, Op } from '../types';
import { Row, Section, Seg, SliderRow, Toggle } from './controls';
import { frameOf, hiddenOf, mediaAt, paramsOf, setParams, startMax, startOf, stretches, textOf, tplOf, varOf, withFrame, withHidden, withMedia, withStart, withText, withTheme, withVar, type Frame, type Params } from './templateFill';
import { useLang, useT, type Key } from '../../i18n/index.ts';
import './more.css';

const VAR_LABEL: Record<string, Key> = { accent: 'editor.tplVar.main', a: 'editor.tplVar.main', onaccent: 'editor.tplVar.onMain', b: 'editor.tplVar.second', bg: 'editor.tplVar.bg', ink: 'editor.tplVar.ink' };

function WordBox({ id, label, max, value, def, multi, onCommit, first }: { id: string; label: string; max: number; value: string; def: string; multi: boolean; onCommit: (v: string) => void; first: boolean }) {
  const tx = useT();
  const [v, setV] = React.useState<string | null>(null);
  const cancelled = React.useRef(false);
  const cur = v ?? (value === def ? '' : value);
  const props = {
    id: `tpl-${id}`, className: 'ed-textarea ed-tpl-word', value: cur, placeholder: def, 'aria-label': label, 'data-field': id, 'data-first': first ? '' : undefined,
    onChange: (e: React.ChangeEvent<HTMLInputElement | HTMLTextAreaElement>) => setV([...e.target.value].slice(0, max).join('')),
    onBlur: () => { if (cancelled.current) { cancelled.current = false; return; } if (v !== null) { setV(null); if ((v || def) !== value) onCommit(v); } },
    onKeyDown: (e: React.KeyboardEvent<HTMLInputElement | HTMLTextAreaElement>) => {
      if (e.nativeEvent.isComposing) return;
      if (e.key === 'Escape') { cancelled.current = true; setV(null); (e.target as HTMLElement).blur(); }
      if (e.key === 'Enter' && (!multi || e.metaKey)) { e.preventDefault(); (e.target as HTMLElement).blur(); }
    },
  };
  return (
    <div className="ed-tpl-field">
      <label htmlFor={`tpl-${id}`} className="ed-tpl-label"><span>{label}</span><span className="ed-tpl-count" data-over={[...cur].length > max ? '' : undefined}>{tx('editor.tpl.count', { n: [...(cur || def)].length, max })}</span></label>
      {multi ? <textarea rows={2} {...props} /> : <input {...props} />}
    </div>
  );
}

export function TemplateWords({ clip, apply }: { clip: Clip; apply: (ops: Op[]) => void }) {
  const tx = useT();
  const { lang } = useLang();
  const store = useStore();
  const writes = React.useRef(Promise.resolve());
  const [framing, setFraming] = React.useState<number | null>(null);
  const tpl = tplOf(clip);
  if (!tpl) return <p className="ed-hint" data-testid="tpl-none">{tx('editor.tpl.none')}</p>;
  const p = paramsOf(clip);
  const put = (update: (current: Params) => Params) => {
    writes.current = writes.current.then(async () => {
      const project = store.state.project;
      const hit = project && findClip(project, clip.id);
      if (!hit || tplOf(hit.clip) !== tpl) return;
      if (hit.track.locked) return store.say(tx('editor.store.locked'));
      await apply([setParams(hit.clip, update(paramsOf(hit.clip)))]);
    });
  };
  const pick = store.backend.pickMedia;
  const name = (path: string) => path.split('/').pop() ?? path;
  return (
    <div data-testid="tpl-words">
      <Section title={tx('editor.tpl.words')} id="tpl_words">
        <p className="ed-hint">{tx('editor.tpl.wordsHint')}</p>
        {tpl.fields.map((f, i) => (
          <WordBox key={`${clip.id}-${f.id}`} id={f.id} first={i === 0} label={lang === 'en' && f.label_en ? f.label_en : f.label} max={f.max} def={f.default} multi={f.default.includes('\n')}
            value={textOf(p, tpl, f.id)} onCommit={(v) => put((cur) => withText(cur, tpl, f.id, v))} />
        ))}
      </Section>
      {tpl.edit.length > 0 && (
        <Section title={tx('editor.tpl.colors')} id="tpl_colors">
          {tpl.themes && tpl.themes.length > 1 && <Row label={tx('material.tpl.theme')}>
            {tpl.themes.map((vars, i) => (
              <button type="button" className="ed-chip" data-theme-index={i} key={i} aria-pressed={(p.fill?.theme ?? 0) === i && !tpl.edit.some((k) => p.fill?.vars?.[k])}
                onClick={() => put((cur) => withTheme(cur, tpl, i))}>
                <i className="ed-tpl-swatch" style={{ backgroundColor: vars.a ?? vars.bg }} />{tx('editor.tpl.theme', { n: i + 1 })}
              </button>
            ))}
          </Row>}
          {tpl.edit.map((k) => {
            const label = tx(VAR_LABEL[k] ?? 'editor.tplVar.main');
            const v = varOf(p, tpl, k), changed = !!p.fill?.vars?.[k];
            return (
              <Row key={k} label={label}>
                <input type="color" className="ed-color" aria-label={label} data-var={k} value={v.slice(0, 7).toLowerCase()} onChange={(e) => { const value = e.target.value; put((cur) => withVar(cur, tpl, k, value)); }} />
                <code className="ed-color-hex">{v.toUpperCase()}</code>
                {changed && <button type="button" className="ed-icon-btn" aria-label={tx('editor.tpl.colorReset', { name: label })} title={tx('editor.tpl.colorReset', { name: label })} onClick={() => put((cur) => withVar(cur, tpl, k, null))}><RotateCcw size={12} /></button>}
              </Row>
            );
          })}
        </Section>
      )}
      {tpl.slots.length > 0 && (
        <Section title={tx('editor.tpl.media')} id="tpl_media">
          {tpl.slots.map((s, i) => {
            const m = mediaAt(p, i), own = !!p.fill?.media && i < p.fill.media.length;
            return (
              <React.Fragment key={i}>
                <Row label={tx('editor.tpl.slot', { n: i + 1, secs: s.secs })}>
                  <span className="ed-hint ed-tpl-media" title={m?.path} data-slot={i}>{m ? name(m.path) + (own ? '' : tx('editor.tpl.repeat')) + (startOf(p, i) ? tx('editor.tpl.startAt', { s: startOf(p, i) }) : '') : tx('editor.tpl.empty')}</span>
                  {pick && <button type="button" className="ed-chip" data-slot-pick={i} onClick={() => pick().then((x) => {
                    if (!x) return;
                    if (x.kind === 'audio') return store.say(tx('editor.tpl.noAudio'));
                    put((cur) => withMedia(cur, tpl, i, { path: x.path, video: x.kind === 'video', ...(x.duration ? { secs: +(x.duration / 1e6).toFixed(3) } : {}) }));
                  }, (e) => store.say(String((e as { message?: string }).message ?? e)))}>{tx('editor.tpl.replace')}</button>}
                  {m && <button type="button" className="ed-chip" data-slot-frame={i} aria-expanded={framing === i} aria-pressed={!!p.fill?.frames?.[i]}
                    aria-label={tx('editor.tpl.frameOf', { n: i + 1 })} onClick={() => setFraming(framing === i ? null : i)}>{tx('editor.tpl.frame')}</button>}
                </Row>
                {m && framing === i && <FrameBox n={i} frame={frameOf(p, i)} onChange={(f) => put((cur) => withFrame(cur, i, f))}
                  start={m.video && !stretches(tpl) ? { at: startOf(p, i), max: startMax(p, tpl, i), set: (v) => put((cur) => withStart(cur, tpl, i, v)) } : undefined} />}
              </React.Fragment>
            );
          })}
        </Section>
      )}
      {tpl.layers && tpl.layers.length > 1 && (
        <Section title={tx('editor.tpl.layers')} id="tpl_layers" defaultOpen={false}>
          <p className="ed-hint">{tx('editor.tpl.layersHint')}</p>
          {tpl.layers.map((l, i) => {
            const label = lang === 'en' && l.name_en ? l.name_en : l.name, on = !hiddenOf(p, i);
            return (
              <div key={i} className="ed-tpl-layer" data-layer={i} data-off={on ? undefined : ''}>
                <Toggle on={on} label={tx('editor.tpl.layerShow', { name: label })} onChange={(v) => put((cur) => withHidden(cur, i, !v))} />
                <span className="ed-tpl-layer-name" title={label}>{label}</span>
                <span className="ed-tpl-layer-time">{tx('editor.tpl.layerTime', { from: l.from, to: l.to })}</span>
              </div>
            );
          })}
        </Section>
      )}
    </div>
  );
}

export function StartRow({ n, at, max, set }: { n: number; at: number; max: number | null; set: (v: number) => void }) {
  const tx = useT();
  return max === null
    ? <p className="ed-hint" data-start-none={n}>{tx('editor.tpl.startNone')}</p>
    : <SliderRow label={tx('editor.tpl.start')} value={Math.min(at, max)} min={0} max={max} step={0.1} unit="s" reset={0} testid={`tpl-start-${n}`} onCommit={set} />;
}

function FrameBox({ n, frame, onChange, start }: { n: number; frame: Frame; onChange: (f: Partial<Frame> | null) => void;
   start?: { at: number; max: number | null; set: (v: number) => void } }) {
  const tx = useT();
  const pct = (v: number) => Math.round(v * 100);
  return (
    <div className="ed-tpl-frame" data-frame={n}>
      <Row label={tx('editor.tpl.frameFit')}>
        <Seg small label={tx('editor.tpl.frameFit')} value={frame.fit} options={[['cover', tx('editor.tpl.frameCover')], ['contain', tx('editor.tpl.frameContain')]] as const} onChange={(fit) => onChange({ fit })} />
      </Row>
      <SliderRow label={tx('editor.tpl.frameZoom')} value={pct(frame.zoom)} min={100} max={300} unit="%" reset={100} onCommit={(v) => onChange({ zoom: v / 100 })} />
      <SliderRow label={tx('editor.tpl.frameX')} value={pct(frame.x)} min={0} max={100} unit="%" reset={50} onCommit={(v) => onChange({ x: v / 100 })} />
      <SliderRow label={tx('editor.tpl.frameY')} value={pct(frame.y)} min={0} max={100} unit="%" reset={50} onCommit={(v) => onChange({ y: v / 100 })} />
      <p className="ed-hint">{tx('editor.tpl.frameHint')}</p>
      {start && <StartRow n={n} {...start} />}
      <button type="button" className="ed-chip" data-frame-reset={n} onClick={() => onChange(null)}><RotateCcw size={12} />{tx('editor.tpl.frameReset')}</button>
    </div>
  );
}
