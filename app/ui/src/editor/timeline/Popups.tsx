import * as React from 'react';
import { Floating } from './Floating';
import { MASK_RISK, maskRisk, type Commands } from '../commands';
import { findClip, humanName, timecode } from '../geom';
import { useEd, useStore, type EditorStore, type Popup } from '../store';
import type { FeatureInfo } from '../types';
import { grabNextKey, saveKeys, useKeymap } from './keys';
import { ACTIONS, DEFAULT_PREFS, SCHEMES, conflictOf, hitOf, keyLabel, keyPrefs, keysOf, schemeName, withKey } from './keymap';
import { t, useT, type Key } from '../../i18n/index.ts';
import { enumLabel } from '../props/libName';
import { ReselectDialog } from './Reselect';
import { rateOf } from './bits';

type Val = string | number | null;
type Opt = [value: Val, label: string];
interface Pick { key: string; title: Key; options: Opt[]; def: Val }

function optionsOf(f: FeatureInfo, key: string): Opt[] {
  const p = f.input?.properties?.[key];
  return (p?.enum ?? []).map((v): Opt => [v, enumLabel(p, String(v))]);
}

export const TL_FEATURES: Record<string, { label: Key; about: Key; picks: (f: FeatureInfo, clips?: string[]) => Pick[] }> = {
  'yunxin.speed-all': {
    label: 'editor.feat.speedAll', about: 'editor.feat.speedAllAbout', picks: (f) => {
      const p = f.input?.properties?.rate ?? {};
      const opts = [0.5, 0.8, 1.25, 1.5, 2].filter((r) => r >= (p.minimum ?? 0) && r <= (p.maximum ?? Infinity)).map((r): Opt => [r, t('editor.feat.times', { n: r })]);
      return [{ key: 'rate', title: 'editor.feat.rate', def: 2, options: opts }];
    },
  },
  'yunxin.pic-shots': { label: 'editor.feat.shots', about: 'editor.feat.shotsAbout', picks: () => [] },
  'yunxin.beat-arrange': {
    label: 'editor.feat.beatArrange', about: 'editor.feat.beatArrangeAbout', picks: (f) => [
      { key: 'every', title: 'editor.feat.every', def: null, options: [[null, t('editor.feat.auto')], ...optionsOf(f, 'every')] },
    ],
  },
  'yunxin.beat-fx': {
    label: 'editor.feat.beatFx', about: 'editor.feat.beatFxAbout', picks: (f) => [
      { key: 'fx', title: 'editor.feat.fx', def: optionsOf(f, 'fx')[0]?.[0] ?? null, options: [...optionsOf(f, 'fx'), ...(f.input?.properties?.off ? [['off', t('editor.feat.fxOff')] as Opt] : [])] },
      { key: 'every', title: 'editor.feat.everyHit', def: null, options: [[null, t('editor.feat.eachBeat')], ...optionsOf(f, 'every').filter(([v]) => v !== 1)] },
    ],
  },
  'yunxin.pic-split': {
    label: 'editor.feat.split', about: 'editor.feat.splitAbout', picks: (f, clips) => {
      const need = f.input?.properties?.kind?.counts ?? {};
      const opts = optionsOf(f, 'kind').filter(([v]) => v !== 'off' && (need[String(v)] === undefined || need[String(v)] === clips?.length));
      return [{ key: 'kind', title: 'editor.feat.layout', def: opts[0]?.[0] ?? null, options: opts }];
    },
  },
};

const lists = new WeakMap<EditorStore, Promise<Map<string, FeatureInfo>>>();
export function useFeatures(): Map<string, FeatureInfo> {
  const store = useStore();
  const [got, setGot] = React.useState<Map<string, FeatureInfo>>(() => new Map());
  React.useEffect(() => {
    const f = store.backend.feature;
    if (!f) return;
    let p = lists.get(store);
    if (!p) { p = f.list().then((l) => new Map(l.map((x) => [x.id, x])), () => new Map<string, FeatureInfo>()); lists.set(store, p); }
    let live = true;
    void p.then((m) => { if (live) setGot(m); });
    return () => { live = false; };
  }, [store]);
  return got;
}

function Frame({ at, label, testid, children, className = '', onEscape }: { at: Popup; onEscape?: () => void; label: string; testid: string; children: React.ReactNode; className?: string }) {
  const store = useStore();
  return (
    <Floating at={at} onClose={() => store.set({ popup: null })} onEscape={onEscape} className={`ed-coverbox ed-popup ${className}`} role="dialog" aria-label={label} data-testid={testid}>
      {children}
    </Floating>
  );
}

let lastOff: string[] = [];
function LookPanel({ at, cmd }: { at: Popup; cmd: Commands }) {
  const store = useStore();
  const t = useT();
  const n = useEd((s) => s.selection.length);
  const choices = cmd.lookChoices();
  const [on, setOn] = React.useState<string[]>(() => choices.map((g) => g.id).filter((id) => !lastOff.includes(id)));
  const go = () => { lastOff = choices.map((g) => g.id).filter((id) => !on.includes(id)); store.set({ popup: null }); void cmd.pasteLook(on); };
  return (
    <Frame at={at} label={t('editor.look.title')} testid="look-panel">
      <b>{t('editor.look.title')}</b>
      <p>{t('editor.look.about', { n })}</p>
      {choices.map((g) => (
        <label key={g.id} className="ed-check">
          <input type="checkbox" checked={on.includes(g.id)} onChange={(e) => setOn(e.target.checked ? [...on, g.id] : on.filter((x) => x !== g.id))} data-look={g.id} />{t(g.label)}
        </label>
      ))}
      <div className="ed-coverbox-row">
        <button type="button" onClick={() => store.set({ popup: null })}>{t('common.cancel')}</button>
        <button type="button" className="ed-coverbox-go" disabled={!on.length} onClick={go} data-testid="look-go">{t('editor.look.go')}</button>
      </div>
    </Frame>
  );
}

function FeaturePanel({ at, cmd }: { at: Extract<Popup, { kind: 'feature' }>; cmd: Commands }) {
  const store = useStore();
  const t = useT();
  const f = TL_FEATURES[at.name]!;
  const info = useFeatures().get(at.name);
  const picks = info ? f.picks(info, at.clips) : [];
  const [val, setVal] = React.useState<Record<string, Val>>({});
  const [start, setStart] = React.useState(1);
  const arrange = at.name === 'yunxin.beat-arrange';
  const cur = (p: Pick) => (p.key in val ? val[p.key]! : p.def);
  const go = () => {
    store.set({ popup: null });
    const input: Record<string, unknown> = { ...(at.clips ? { clips: at.clips } : {}) };
    for (const p of picks) { const v = cur(p); if (p.key === 'fx' && v === 'off') input.off = true; else if (v !== null) input[p.key] = v; }
    if (input.off) delete input.every;
    if (arrange && start > 1) input.start = start;
    void cmd.feature(at.name, input, t(f.label));
  };
  return (
    <Frame at={at} label={t(f.label)} testid="feature-panel">
      <b>{at.clips ? t('editor.feat.onSel', { label: t(f.label), n: at.clips.length }) : t(f.label)}</b>
      <p>{t(f.about)}</p>
      {arrange && <label className="ed-pick">{t('editor.feat.beatStart')}
        <input type="number" min={1} max={1e6} step={1} defaultValue={1} data-testid="beat-start" onChange={(e) => setStart(e.currentTarget.valueAsNumber)} />
      </label>}
      {picks.map((p) => (
        <div key={p.key} className="ed-pick" role="radiogroup" aria-label={t(p.title)}>
          <span>{t(p.title)}</span>
          <div>
            {p.options.map(([v, label]) => (
              <button key={String(v)} type="button" role="radio" aria-checked={cur(p) === v} data-on={cur(p) === v ? '' : undefined} data-value={String(v)} onClick={() => setVal({ ...val, [p.key]: v })}>{label}</button>
            ))}
          </div>
          {at.name === 'yunxin.speed-all' && p.key === 'rate' && (
            <input type="text" inputMode="decimal" placeholder={t('editor.feat.rateAny')} aria-label={t('editor.feat.rateAny')} data-testid="rate-any"
              onChange={(e) => { const r = rateOf(e.target.value), lim = info?.input?.properties?.rate ?? {}; setVal({ ...val, rate: r !== null && r >= (lim.minimum ?? 0.01) && r <= (lim.maximum ?? 100) ? r : e.target.value.trim() ? NaN : p.def }); }} />
          )}
        </div>
      ))}
      <div className="ed-coverbox-row">
        <button type="button" onClick={() => store.set({ popup: null })}>{t('common.cancel')}</button>
        <button type="button" className="ed-coverbox-go" onClick={go} disabled={!info || (arrange && (!Number.isInteger(start) || start < 1 || start > 1e6)) || picks.some((p) => !p.options.length || Number.isNaN(cur(p)))} data-testid="feature-go">{t('editor.feat.start')}</button>
      </div>
    </Frame>
  );
}

function KeysPanel({ at }: { at: Popup }) {
  const store = useStore();
  const t = useT();
  useKeymap();
  const p = keyPrefs();
  const [wait, setWait] = React.useState<{ id: string; slot: number } | null>(null);
  const [said, setSaid] = React.useState('');
  React.useEffect(() => {
    if (!wait) return;
    grabNextKey((e) => {
      if (e.code === 'Escape') { setWait(null); setSaid(''); return; }
      const k = hitOf(e);
      if (!k) return;
      const bad = conflictOf(k, wait.id, wait.slot);
      setWait(null);
      if (bad) { setSaid(bad); return; }
      setSaid(t('editor.keys.changed', { key: keyLabel(k) }));
      void saveKeys(store, withKey(keyPrefs(), wait.id, wait.slot, k));
    });
    return () => grabNextKey(null);
  }, [wait, store]);
  const groups = [...new Set(ACTIONS.map((a) => a.group))];
  return (
    <Frame at={at} label={t('editor.keys.title')} testid="keys-panel" className="ed-keys" onEscape={wait ? () => { setWait(null); setSaid(''); } : undefined}>
      <b>{t('editor.keys.title')}</b>
      <div className="ed-pick" role="radiogroup" aria-label={t('editor.keys.scheme')}>
        <span>{t('editor.keys.schemeAbout')}</span>
        <div>
          {SCHEMES.map((s) => (
            <button key={s.id} type="button" role="radio" aria-checked={p.scheme === s.id} data-on={p.scheme === s.id ? '' : undefined} data-scheme={s.id}
              onClick={() => { setSaid(''); void saveKeys(store, { ...p, scheme: s.id }); }}>{schemeName(s)}</button>
          ))}
        </div>
      </div>
      <p>{t('editor.keys.howTo')}</p>
      <p className="ed-keys-said" role="status" data-testid="keys-said">{said}</p>
      <div className="ed-keys-list">
        {groups.map((g) => (
          <section key={g}>
            <h4>{t(g)}</h4>
            {ACTIONS.filter((a) => a.group === g).map((a) => (
              <div key={a.id} className="ed-keys-row" data-action={a.id}>
                <span>{t(a.does)}</span>
                {keysOf(a.id).map((hits, slot) => {
                  const on = wait?.id === a.id && wait.slot === slot;
                  return (
                    <button key={slot} type="button" className="ed-keycap" data-slot={slot} aria-pressed={on} aria-label={t('editor.keys.capLabel', { does: t(a.does), slot: keysOf(a.id).length > 1 ? t('editor.keys.slot', { n: slot + 1 }) : '', keys: hits.map(keyLabel).join(t('editor.preset.listSep')) || t('editor.keys.noKey') })}
                      onClick={() => { setSaid(''); setWait(on ? null : { id: a.id, slot }); }}>
                      {on ? t('editor.keys.pressNew') : hits.map(keyLabel).join(' ') || '—'}
                    </button>
                  );
                })}
              </div>
            ))}
          </section>
        ))}
      </div>
      <div className="ed-coverbox-row">
        <button type="button" disabled={!p.own.length} data-testid="keys-reset" onClick={() => { setSaid(''); void saveKeys(store, { ...DEFAULT_PREFS, scheme: p.scheme }); }}>{t('editor.keys.reset')}</button>
        <button type="button" className="ed-coverbox-go" onClick={() => store.set({ popup: null })}>{t('common.ok')}</button>
      </div>
    </Frame>
  );
}

function MarkerPanel({ at, cmd }: { at: Extract<Popup, { kind: 'marker' }>; cmd: Commands }) {
  const store = useStore();
  const t = useT();
  const m = useEd((s) => s.project?.markers?.find((x) => x.id === at.id));
  const fps = useEd((s) => (s.project ? s.project.stage.fps.num / s.project.stage.fps.den : 30));
  const [name, setName] = React.useState(m?.label ?? '');
  const [color, setColor] = React.useState(() => m?.color?.slice(0, 7) ?? getComputedStyle(document.querySelector('.ed-tl') ?? document.documentElement).getPropertyValue('--tl-marker').trim());
  if (!m) return null;
  const save = () => {
    store.set({ popup: null });
    const ops: import('../types').Op[] = [];
    if (name.trim() !== (m.label ?? '')) ops.push({ op: 'rename_marker', marker: m.id, label: name.trim() });
    const base = m.color?.slice(0, 7) ?? getComputedStyle(document.querySelector('.ed-tl') ?? document.documentElement).getPropertyValue('--tl-marker').trim();
    if (base.toLowerCase() !== color.toLowerCase()) ops.push({ op: 'set_marker', marker: m.id, color });
    void store.apply(ops);
  };
  return (
    <Frame at={at} label={t('editor.marker.title')} testid="marker-panel">
      <b>{t('editor.marker.title')} <span className="ed-coverbox-tc">{timecode(m.at, fps)}</span></b>
      <label>{t('editor.marker.name')}
        <input type="text" value={name} maxLength={40} placeholder={t('editor.marker.placeholder')} onChange={(e) => setName(e.target.value)}
          onKeyDown={(e) => { if (e.key === 'Enter' && !e.nativeEvent.isComposing) save(); }} data-testid="marker-name" />
      </label>
      <label>{t('editor.marker.color')}<input type="color" data-testid="marker-color" value={color} onChange={(e) => setColor(e.target.value)} /></label>
      <div className="ed-coverbox-row">
        <button type="button" onClick={() => { store.set({ popup: null }); void cmd.removeMarker(m.id); }} data-testid="marker-delete">{t('editor.marker.delete')}</button>
        <button type="button" onClick={() => { store.set({ popup: null }); store.seek(m.at); }}>{t('editor.marker.jump')}</button>
        <button type="button" className="ed-coverbox-go" onClick={save} data-testid="marker-save">{t('editor.marker.save')}</button>
      </div>
    </Frame>
  );
}

function ReplacePanel({ at, cmd }: { at: Extract<Popup, { kind: 'replace' }>; cmd: Commands }) {
  const store = useStore();
  const t = useT();
  const c = useEd((s) => (s.project ? findClip(s.project, at.clip)?.clip : undefined));
  if (!c) return null;
  const risk = maskRisk(c, at.source);
  const to = 'path' in at.source ? at.source.path.split(/[\\/]/).pop()! : '';
  const go = () => void cmd.confirmReplace(at);
  return (
    <Frame at={at} label={t('editor.replace.title')} testid="replace-panel">
      <b>{t('editor.replace.title')}</b>
      {risk !== 'blocked' && <p>{t('editor.replace.about', { from: humanName(c), to })}</p>}
      {risk && <p data-testid="replace-masked" data-risk={risk} role={risk === 'blocked' ? 'alert' : undefined}>{t(MASK_RISK[risk])}</p>}
      <div className="ed-coverbox-row">
        <button type="button" onClick={() => store.set({ popup: null })} data-testid="replace-cancel">{t(risk === 'blocked' ? 'common.ok' : 'common.cancel')}</button>
        {risk !== 'blocked' && <button type="button" className="ed-coverbox-go" onClick={go} data-testid="replace-go">{t('editor.replace.go')}</button>}
      </div>
    </Frame>
  );
}

function RenamePanel({ at }: { at: Extract<Popup, { kind: 'rename' }> }) {
  const store = useStore();
  const t = useT();
  const c = useEd((s) => (s.project ? findClip(s.project, at.clip)?.clip : undefined));
  const [name, setName] = React.useState(c?.name ?? '');
  if (!c) return null;
  const save = () => { store.set({ popup: null }); const n = name.trim(); if (n !== (c.name ?? '')) void store.apply([{ op: 'set', clip: c.id, path: '/name', value: n }]); };
  return (
    <Frame at={at} label={t('editor.rename.title')} testid="rename-panel">
      <b>{t('editor.rename.title')}</b>
      <label>{t('editor.rename.name')}
        <input type="text" value={name} maxLength={60} placeholder={humanName({ ...c, name: '' })} onChange={(e) => setName(e.target.value)}
          onKeyDown={(e) => { if (e.key === 'Enter' && !e.nativeEvent.isComposing) save(); }} data-testid="rename-input" />
      </label>
      <div className="ed-coverbox-row">
        <button type="button" onClick={() => store.set({ popup: null })}>{t('common.cancel')}</button>
        <button type="button" className="ed-coverbox-go" onClick={save} data-testid="rename-save">{t('editor.marker.save')}</button>
      </div>
    </Frame>
  );
}

const NOTE_LABEL: Record<string, Key> = { 'yunxin.docs-import': 'editor.notes.docs' };
const noteName = (k: string) => { const key = TL_FEATURES[k]?.label ?? NOTE_LABEL[k]; return key ? t(key) : k; };
export function FeatureNotes() {
  const store = useStore();
  const t = useT();
  const notes = useEd((s) => s.notes);
  const list = Object.values(notes).filter((n) => n.key.startsWith('tl:'));
  if (!list.length) return null;
  return (
    <div className="ed-tl-notes" role="status">
      {list.map((n) => (
        <p key={n.key} data-tone={n.tone} data-testid={`note-${n.key.slice(3)}`}>
          <b>{t('editor.notes.label', { name: noteName(n.key.slice(3)) })}</b>
          {n.warn && <strong>{n.warn}</strong>}
          <span>{n.lines.join(t('editor.notes.sep'))}</span>
          <button type="button" aria-label={t('editor.notes.close')} onClick={() => store.dropNote(n.key)}>×</button>
        </p>
      ))}
    </div>
  );
}

export function Popups({ cmd }: { cmd: Commands }) {
  const store = useStore();
  const p = useEd((s) => s.popup);
  if (!p) return null;
  if (p.kind === 'look') return <LookPanel key="look" at={p} cmd={cmd} />;
  if (p.kind === 'keys') return <KeysPanel key="keys" at={p} />;
  if (p.kind === 'feature') return <FeaturePanel key={p.name} at={p} cmd={cmd} />;
  if (p.kind === 'reselect') return <ReselectDialog key={p.clip} clip={p.clip} onClose={() => store.set({ popup: null })} />;
  if (p.kind === 'replace') return <ReplacePanel key={`r${p.clip}`} at={p} cmd={cmd} />;
  if (p.kind === 'rename') return <RenamePanel key={`n${p.clip}`} at={p} />;
  return <MarkerPanel key={p.id} at={p} cmd={cmd} />;
}
