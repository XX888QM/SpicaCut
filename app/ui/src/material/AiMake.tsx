import React from 'react';
import { Captions, Car, FolderOpen, Scissors, WandSparkles } from 'lucide-react';
import { call, type MediaItem } from '../api';
import { useEd, useStore } from '../editor';
import type { EditorStore } from '../editor';
import { addPicks, togglePick } from '../lib/pick';
import { FIELDS, lacking, MOST, oneClickInput, usedLine, type MakeKind } from '../talk/make';
import { brandShopName } from '../studio/brandKit';
import { errLine, hasFeature, haveAsr, runFeature, type Result } from '../talk/run';
import { Running } from '../talk/Running';
import { handled, TalkPanel, type TalkAsk } from '../talk/TalkPanel';
import { Btn, Check2, Dialog, Segmented } from '../ui/kit';
import { useT, type Key } from '../i18n';
import { captionInput, captionTargets, currentCaptionPlan, type CaptionPlan } from './captionPlan';

type Kind = MakeKind | 'car';
const KINDS: Record<Kind, { name: Key; does: Key }> = {
  koubo: { name: 'material.ai.kindKoubo', does: 'material.ai.doesKoubo' },
  product: { name: 'material.ai.kindProduct', does: 'material.ai.doesProduct' },
  car: { name: 'material.ai.kindCar', does: 'material.ai.doesCar' },
  promo: { name: 'material.ai.kindPromo', does: 'material.ai.doesPromo' },
};
const field = 'w-full rounded-md border border-transparent bg-well px-2.5 py-1.5 text-body text-fg outline-none placeholder:text-faint focus:border-accent';
const bare = (n: string) => n.replace(/\.[^./]{1,5}$/, '');

function Go({ icon: Icon, children, disabled, onClick }: { icon: typeof WandSparkles; children: React.ReactNode; disabled?: boolean; onClick: () => void }) {
  return (
    <button type="button" onClick={onClick} disabled={disabled} className="mt-auto flex h-11 w-full shrink-0 items-center justify-center gap-2 rounded-lg bg-primary text-[15px] font-semibold text-on-primary transition-colors hover:bg-primary-hover active:scale-[.99] disabled:opacity-50">
      <Icon size={17} aria-hidden />{children}
    </button>
  );
}

function Said({ lines, tone = 'ok' }: { lines: string[]; tone?: 'ok' | 'err' }) {
  return (
    <div role={tone === 'err' ? 'alert' : 'status'} className={`rounded-md px-3 py-2 text-cap ${tone === 'err' ? 'bg-[color-mix(in_srgb,var(--err)_14%,transparent)] text-err-text' : 'bg-well'}`} data-testid="make-said">
      {lines.map((l, i) => <p key={i} className={`m-0 ${i || tone === 'err' ? '' : 'font-semibold text-fg'} ${i && tone !== 'err' ? 'text-muted' : ''}`}>{l}</p>)}
    </div>
  );
}

export function AiMake({ draftId, start, kind: k, media, onMedia, talk, onCar }: {
  draftId: string; start: 'auto' | 'talk'; kind: string | null; media: MediaItem[]; onMedia: () => void;
  talk: TalkAsk | null; onCar: () => void;
}) {
  const t = useT();
  const [mode, setMode] = React.useState(start);
  React.useEffect(() => { if (talk) setMode('talk'); }, [talk]);
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3 p-3">
      <Segmented label={t('material.ai.mode')} value={mode} onChange={setMode} options={[{ value: 'auto', label: t('material.ai.modeAuto') }, { value: 'talk', label: t('material.ai.modeTalk') }]} className="w-full shrink-0" />
      {mode === 'talk' ? <TalkPanel ask={talk} /> : <OneClick draftId={draftId} kind0={k} media={media} onMedia={onMedia} onCar={onCar} />}
    </div>
  );
}

interface PendingMake {
  kind: MakeKind; vals: Record<string, string>; voice: boolean; music: boolean;
  shape: 'portrait' | 'landscape' | null; mode: '' | 'replace'; files: string[];
}
const pending = new WeakMap<EditorStore, PendingMake>();

function OneClick({ draftId, kind0, media, onMedia, onCar }: { draftId: string; kind0: string | null; media: MediaItem[]; onMedia: () => void; onCar: () => void }) {
  const t = useT();
  const store = useStore();
  const project = useEd((s) => s.project);
  const running = useEd((s) => s.running);
  const retry = pending.get(store);
  const [resuming, setResuming] = React.useState(!!retry);
  const [kind, setKind] = React.useState<Kind>(retry?.kind ?? (kind0 === 'product' || kind0 === 'promo' || kind0 === 'car' ? kind0 : 'koubo'));
  const [vals, setVals] = React.useState<Record<string, string>>(retry?.vals ?? {});
  const [voice, setVoice] = React.useState(retry?.voice ?? true);
  const [music, setMusic] = React.useState(retry?.music ?? true);
  const [shape, setShape] = React.useState<'portrait' | 'landscape' | null>(retry?.shape ?? null);
  const [mode, setMode] = React.useState<'' | 'replace'>(retry?.mode ?? '');
  const [picked, setPicked] = React.useState<string[] | null>(retry?.files ?? null);
  const [done, setDone] = React.useState<{ lines: string[]; voice: boolean } | null>(null);
  const [trouble, setTrouble] = React.useState('');
  const [can, setCan] = React.useState({ undo: false, clean: false });
  const [sure, setSure] = React.useState(false);
  React.useEffect(() => {
    void Promise.all([hasFeature(store, 'yunxin.auto-undo'), hasFeature(store, 'yunxin.auto-clean')]).then(([undo, clean]) => setCan({ undo, clean }));
  }, [store]);
  React.useEffect(() => { void call('settings_get').then((s) => { const shop = brandShopName() || s.shop?.name?.trim(); if (shop) setVals((v) => (v.brand ? v : { ...v, brand: shop })); }, () => {}); }, []);

  const onTimeline = !!project?.tracks.some((t) => t.clips.some((c) => c.source.type === 'video'));
  const pictures = !!project?.tracks.some((t) => t.kind !== 'caption' && t.kind !== 'audio' && t.clips.length > 0);
  const tall = !project || project.stage.height >= project.stage.width;
  const pool = media.filter((m) => (kind === 'koubo' ? m.kind === 'video' : m.kind !== 'audio'));
  const files = (picked ?? (kind === 'koubo' ? (onTimeline ? [] : pool.map((m) => m.path)) : pool.slice(0, MOST[kind as MakeKind] ?? 9).map((m) => m.path))).filter((p) => pool.some((m) => m.path === p));
  const need = kind === 'car' ? '' : lacking(kind, vals) ? t('material.ai.needFill', { what: lacking(kind, vals) }) : kind === 'koubo' && !onTimeline && !files.length ? t('material.ai.needVideo') : '';

  const fromDisk = async () => {
    try {
      const paths = await call('dialog_pick_media');
      if (!paths.length) return;
      const got = await call('media_import', { id: draftId, paths });
      onMedia();
      setPicked((v) => addPicks(v ?? files, got.map((m) => m.path), true));
    } catch (e) { setTrouble(errLine(e)); }
  };

  const go = async () => {
    if (kind === 'car') return onCar();
    setTrouble(''); setDone(null);
    if (kind === 'koubo' && !(await haveAsr())) return;
    let r: Result;
    try {
      r = await runFeature(store, 'yunxin.one-click', oneClickInput(kind, vals, files, { voice, music, shape, mode: pictures ? mode || 'append' : '' }), t('material.ai.runLabel', { name: t(KINDS[kind].name) }));
    } catch (e) {
      pending.set(store, { kind, vals, voice, music, shape, mode, files });
      setResuming(true); setTrouble(errLine(e)); return;
    }
    pending.delete(store); setResuming(false);
    const isVideo = (p: string) => media.find((m) => m.path === p)?.kind === 'video';
    const used = usedLine(kind, files, r.data, isVideo);
    setDone({ lines: [...r.lines, ...(used ? [used] : [])], voice: !!r.data?.voice });
  };
  const undo = async () => {
    setSure(false);
    try { const r = await runFeature(store, 'yunxin.auto-undo', {}, t('material.ai.undoLabel')); setDone(null); setTrouble(''); store.say(r.lines[0] ?? t('material.ai.undone')); } catch (e) { setTrouble(errLine(e)); }
  };
  const dropVoice = async () => {
    try { const r = await runFeature(store, 'yunxin.auto-clean', { what: 'voice' }, t('material.ai.dropVoice')); setDone((d) => (d ? { lines: [...d.lines, ...r.lines], voice: false } : d)); } catch (e) { setTrouble(errLine(e)); }
  };

  const spec = FIELDS[kind as MakeKind] ?? [];
  return (
    <form className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto" onSubmit={(e) => { e.preventDefault(); void go(); }}>
      <Segmented label={t('material.ai.kindLabel')} value={kind} onChange={(v) => { pending.delete(store); setResuming(false); setKind(v); setPicked(null); setDone(null); setTrouble(''); }} options={(Object.keys(KINDS) as Kind[]).map((v) => ({ value: v, label: t(KINDS[v].name) }))} className="w-full" />
      <p className="m-0 text-cap text-muted">{t(KINDS[kind].does)}</p>
      {kind === 'car' ? <p className="m-0 text-cap text-muted">{t('material.ai.carHint')}</p> : (
        <>
          <fieldset className="m-0 flex flex-col gap-1.5 border-0 p-0">
            <legend className="mb-1 text-cap text-muted">
              {kind === 'koubo' ? (onTimeline && !files.length ? t('material.ai.legendTimeline') : t('material.ai.legendKoubo')) : t('material.ai.legendOthers', { n: MOST[kind] })}
            </legend>
            <div className="flex flex-wrap gap-1.5">
              {pool.map((m) => (
                <button key={m.path} type="button" aria-pressed={files.includes(m.path)} onClick={() => setPicked(togglePick(files, m.path, true))}
                  className={`h-7 max-w-40 truncate rounded-md px-2.5 text-cap ${files.includes(m.path) ? 'bg-selected font-semibold text-accent' : 'bg-field text-muted hover:text-fg'}`}>
                  {files.includes(m.path) ? `${files.indexOf(m.path) + 1}. ` : ''}{bare(m.name)}
                </button>
              ))}
              <Btn className="h-7" onClick={() => void fromDisk()}><FolderOpen size={13} aria-hidden />{t('material.ai.fromDisk')}</Btn>
            </div>
          </fieldset>
          {spec.map((f) => (
            <label key={f.id} className="flex flex-col gap-1 text-cap text-muted">
              {f.name}{f.must ? t('material.ai.must') : ''}
              {f.lines ? <textarea rows={3} value={vals[f.id] ?? ''} placeholder={f.hint} onChange={(e) => setVals((v) => ({ ...v, [f.id]: e.target.value }))} className={`${field} resize-none`} />
                : <input value={vals[f.id] ?? ''} placeholder={f.hint} onChange={(e) => setVals((v) => ({ ...v, [f.id]: e.target.value }))} className={field} />}
            </label>
          ))}
          {kind !== 'koubo' ? (
            <>
              <label className="flex flex-col gap-1 text-cap text-muted">{t('material.ai.shape')}
                <Segmented label={t('material.ai.shape')} value={shape ?? (tall ? 'portrait' : 'landscape')} onChange={setShape} className="w-full"
                  options={[{ value: 'portrait', label: t('material.ai.portrait') }, { value: 'landscape', label: t('material.ai.landscape') }]} />
              </label>
              {pictures ? (
                <label className="flex flex-col gap-1 text-cap text-muted">{t('material.ai.havePictures')}
                  <Segmented label={t('material.ai.havePictures')} value={mode} onChange={setMode} className="w-full"
                    options={[{ value: '', label: t('material.ai.keepAppend') }, { value: 'replace', label: t('material.ai.replacePictures') }]} />
                </label>
              ) : null}
            </>
          ) : null}
          <div className="flex flex-wrap gap-x-4 gap-y-2">
            {kind !== 'koubo' ? <Check2 on={voice} onChange={setVoice}>{t('material.ai.voice')}</Check2> : null}
            <Check2 on={music} onChange={setMusic}>{t('material.ai.music')}</Check2>
          </div>
        </>
      )}
      {trouble ? <Said lines={[trouble]} tone="err" /> : null}
      {done ? (
        <>
          <Said lines={done.lines} />
          <div className="flex flex-wrap gap-2">
            {can.undo ? <Btn onClick={() => setSure(true)} disabled={!!running} data-testid="make-undo">{t('material.ai.undoAll')}</Btn> : null}
            {can.clean && done.voice ? <Btn onClick={() => void dropVoice()} disabled={!!running} data-testid="make-novoice">{t('material.ai.dropVoice')}</Btn> : null}
          </div>
        </>
      ) : null}
      {running ? <Running /> : <Go icon={kind === 'car' ? Car : WandSparkles} disabled={!!need} onClick={() => void go()}>{need || (kind === 'car' ? t('material.ai.goCar') : resuming ? t('material.ai.resume') : done ? t('material.ai.goAgain') : t('material.ai.goStart'))}</Go>}
      {sure ? (
        <Dialog title={t('material.ai.undoTitle')} onClose={() => setSure(false)} className="w-[400px]">
          <p className="m-0 p-4 text-muted">{t('material.ai.undoBody')}</p>
          <div className="flex justify-end gap-2 px-4 pb-4">
            <Btn onClick={() => setSure(false)}>{t('material.ai.never')}</Btn>
            <Btn tone="primary" onClick={() => void undo()} data-testid="make-undo-yes">{t('material.ai.undo')}</Btn>
          </div>
        </Dialog>
      ) : null}
    </form>
  );
}

type CaptionInput = NonNullable<ReturnType<typeof captionInput>>;

interface Matched { ratio: number; cues: number; missed: string[]; extra: string[]; clips: CaptionInput; plan: CaptionPlan; planId: string }

export function CaptionMake({ ask }: { ask: TalkAsk | null }) {
  const t = useT();
  const store = useStore();
  const project = useEd(s => s.project);
  const selection = useEd(s => s.selection);
  const live = useEd(s => s.live);
  const ready = !!project && !live;
  const running = useEd((s) => s.running);
  const [lang, setLang] = React.useState<'zh' | 'zh-en'>('zh');
  const [script, setScript] = React.useState('');
  const [can, setCan] = React.useState({ two: false, script: false });
  const [said, setSaid] = React.useState<{ lines: string[]; tone: 'ok' | 'err' } | null>(null);
  const [matched, setMatched] = React.useState<Matched | null>(null);
  const [two, setTwo] = React.useState<string[] | null>(null);
  const plan = React.useMemo(() => ({ project, selection, script, lang, draft: store.backend.draftId?.() }), [store, project, selection, script, lang]);
  const active = React.useRef<CaptionPlan | null>(plan);
  React.useLayoutEffect(() => {
    active.current = live ? null : plan;
    setMatched(null);
    return () => { active.current = null; };
  }, [plan, live]);
  React.useEffect(() => {
    void Promise.all([hasFeature(store, 'yunxin.talk-two'), hasFeature(store, 'yunxin.talk-script')]).then(([t, sc]) => setCan({ two: t, script: sc }));
  }, [store]);

  const finish = React.useCallback(async (out: string[], cueIds: string[]) => {
    if (can.two && lang === 'zh-en') {
      if (!cueIds?.length) throw new Error(t('material.ai.capChanged'));
      out.push(...(await runFeature(store, 'yunxin.talk-two', { cueIds }, t('material.ai.runEnglish'))).lines);
      setTwo(cueIds);
    }
    setSaid({ lines: out, tone: 'ok' });
  }, [store, can, lang, t]);

  const go = React.useCallback(async () => {
    setSaid(null); setMatched(null); setTwo(null);
    if (!plan.project || !currentCaptionPlan(store, plan, active.current)) return;
    const targets = captionTargets(plan.project, plan.selection);
    const out: string[] = [];
    try {
      if (!targets.length) throw new Error(t('material.ai.capSelection'));
      if (!(await haveAsr())) return;
      const clips: string[] = [];
      for (const target of targets) {
        if (!currentCaptionPlan(store, plan, active.current)) return;
        const clip = target.listen;
        try {
          await runFeature(store, 'yunxin.talk-listen', clip ? { clip } : {}, t('material.ai.runListen'));
          clips.push(...target.clips);
        } catch (e) {
          if (targets.length > 1 && /没有声音|没听到说话/.test(errLine(e))) out.push(errLine(e)); else throw e;
        }
      }
      if (!currentCaptionPlan(store, plan, active.current)) return;
      const text = can.script ? plan.script.trim() : '';
      const which = captionInput(plan.selection, clips);
      if (!which || out.length === targets.length) throw new Error(t('material.ai.capSelection'));
      if (text) {
        const d = (await runFeature(store, 'yunxin.talk-script', { text, dry: true, ...which }, t('material.ai.runMatch'))).data;
        if (!currentCaptionPlan(store, plan, active.current)) return;
        if (!d.planId) throw new Error(t('material.ai.capChanged'));
        setMatched({ plan, planId: d.planId, clips: which, ratio: d.ratio, cues: d.cues, missed: d.missed ?? [], extra: d.extra ?? [] });
        if (out.length) setSaid({ lines: out, tone: 'ok' });
        return;
      }
      const result = await runFeature(store, 'yunxin.talk-captions', which, t('material.ai.runCaptions'));
      out.unshift(...result.lines);
      await finish(out, result.data.cueIds);
    } catch (e) { setSaid({ lines: [...out, errLine(e)], tone: 'err' }); }
  }, [store, can, plan, finish, t]);
  const apply = async (m: Matched) => {
    setMatched(null);
    const out: string[] = [];
    try {
      if (!currentCaptionPlan(store, m.plan, active.current)) throw new Error(t('material.ai.capChanged'));
      const result = await runFeature(store, 'yunxin.talk-script', { text: m.plan.script.trim(), ...m.clips, planId: m.planId }, t('material.ai.capByScript'));
      out.push(...result.lines.slice(0, 1));
      await finish(out, result.data.cueIds);
    } catch (e) { setSaid({ lines: [...out, errLine(e)], tone: 'err' }); }
  };
  const noTwo = async () => {
    if (!two?.length) return;
    try { const r = await runFeature(store, 'yunxin.talk-two', { off: true, cueIds: two }, t('material.ai.runNoEnglish')); setTwo(null); setSaid({ lines: r.lines, tone: 'ok' }); } catch (e) { setSaid({ lines: [errLine(e)], tone: 'err' }); }
  };
  React.useEffect(() => { if (ready && ask && ask.n !== handled.captions) { handled.captions = ask.n; void go(); } }, [ask, go, ready]);

  return (
    <form className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto p-3" onSubmit={(e) => { e.preventDefault(); void go(); }}>
      <div className="flex items-center gap-2"><Captions size={18} aria-hidden className="text-accent" /><strong className="text-sub font-semibold">{t('material.ai.capTitle')}</strong></div>
      <p className="m-0 text-cap text-muted">{t('material.ai.capHint')}</p>
      {can.two ? (
        <label className="flex flex-col gap-1 text-cap text-muted">
          {t('material.ai.capLang')}
          <Segmented label={t('material.ai.capLang')} value={lang} onChange={setLang} options={[{ value: 'zh', label: t('material.ai.capZh') }, { value: 'zh-en', label: t('material.ai.capZhEn') }]} className="w-full" />
        </label>
      ) : null}
      {can.two && lang === 'zh-en' ? <p className="m-0 text-cap text-muted">{t('material.ai.capTwoNote')}</p> : null}
      {can.script ? (
        <label className="flex flex-col gap-1 text-cap text-muted">
          {t('material.ai.capScript')}
          <textarea rows={4} value={script} placeholder={t('material.ai.capScriptHint')} onChange={(e) => setScript(e.target.value)} className={`${field} resize-none`} />
        </label>
      ) : null}
      {said ? <Said lines={said.lines} tone={said.tone} /> : null}
      {matched && matched.plan === plan && ready && !running ? <ScriptCheck m={matched} onApply={() => void apply(matched)} onCancel={() => setMatched(null)} /> : null}
      {two && !running ? <Btn tone="quiet" className="self-start" onClick={() => void noTwo()}>{t('material.ai.capNoEn')}</Btn> : null}
      {running ? <Running /> : <Go icon={script.trim() && can.script ? Scissors : Captions} onClick={() => void go()}>{script.trim() && can.script ? t('material.ai.capByScript') : t('material.ai.capStart')}</Go>}
    </form>
  );
}

function ScriptCheck({ m, onApply, onCancel }: { m: Matched; onApply: () => void; onCancel: () => void }) {
  const t = useT();
  const few = (l: string[]) => l.slice(0, 5).map((x) => t('material.ai.scriptQuote', { text: x.length > 24 ? `${x.slice(0, 24)}…` : x })).join('') + (l.length > 5 ? t('material.ai.scriptMore', { n: l.length }) : '');
  return (
    <div className="flex flex-col gap-1.5 rounded-md bg-well px-3 py-2 text-cap" data-testid="script-check">
      <p className="m-0 font-semibold text-fg">{t('material.ai.scriptMatch', { pct: Math.round(m.ratio * 100), cues: m.cues })}</p>
      {m.missed.length ? <p className="m-0 text-warn">{t('material.ai.scriptMissed', { list: few(m.missed) })}</p> : null}
      {m.extra.length ? <p className="m-0 text-muted">{t('material.ai.scriptExtra', { list: few(m.extra) })}</p> : null}
      <div className="flex gap-2 pt-1">
        <Btn tone="primary" onClick={onApply} data-testid="script-apply">{t('material.ai.scriptApply')}</Btn>
        <Btn onClick={onCancel}>{t('material.ai.never')}</Btn>
      </div>
    </div>
  );
}
