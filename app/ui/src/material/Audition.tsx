import React from 'react';
import { Pause, Play, VolumeX } from 'lucide-react';
import { call, toError, type LibraryItem, type Project } from '../api';
import { reducedMotion, useEd, useStore } from '../editor/store';
import { useT } from '../i18n';
import { Btn, Dialog } from '../ui/kit';
import { applyAudition, auditionPlan } from './auditionPlan';

type Result = { plan: ReturnType<typeof auditionPlan>; frames: string[] };

export function Audition({ item, name, close }: { item: LibraryItem; name: string; close?: () => void }) {
  const store = useStore();
  const t = useT();
  const small = !close;
  const [start] = React.useState(() => ({
    project: store.state.project, at: store.state.playhead, id: store.backend.draftId?.(), item,
  }));
  const changed = useEd((s) => s.project !== start.project || (small && (s.playing || s.playhead !== start.at)));
  const [result, setResult] = React.useState<Result>();
  const [error, setError] = React.useState('');
  const [playing, setPlaying] = React.useState(() => !reducedMotion());
  const [ready, setReady] = React.useState(false);
  const [tick, setTick] = React.useState(0);
  const [pending, setPending] = React.useState(false);
  const applying = React.useRef(false);
  React.useEffect(() => {
    if (!close) return;
    window.addEventListener('yx-material-hidden', close);
    return () => window.removeEventListener('yx-material-hidden', close);
  }, [close]);
  React.useEffect(() => {
    if (changed || (small && reducedMotion())) return;
    let live = true;
    let token: string | undefined;
    const load = async () => {
      const { id, project, at, item } = start;
      try {
        if (!project || !id) throw new Error(t('audition.noVideo'));
        const plan = auditionPlan(project as unknown as Project, item, at, small);
        let frames: string[];
        if (plan.dynamic) {
          token = crypto.randomUUID();
          frames = await call('media_audition', { id, token, ops: plan.ops, times: plan.times, small });
          token = undefined;
        } else {
          frames = [await call('media_trial', { id, ops: plan.ops, at: plan.times[0]! })];
        }
        if (!frames.length) throw new Error(t('audition.unavailable'));
        if (live) setResult({ plan, frames });
      } catch (e) {
        if (live) setError(toError(e).message || t('audition.unavailable'));
      }
    };
    const delay = window.setTimeout(() => void load(), small ? 280 : 0);
    return () => {
      live = false;
      clearTimeout(delay);
      if (token) void call('media_audition_cancel', { token }).catch(() => {});
    };
  }, [changed, start, small, t]);

  const count = result?.frames.length ?? 0;
  const limit = count * 3;
  React.useEffect(() => {
    if (!playing || !ready || !result || count < 2 || changed || error) return;
    const timer = window.setTimeout(() => {
      if (tick + 1 >= limit) setPlaying(false);
      else setTick(tick + 1);
    }, result.plan.step);
    return () => clearTimeout(timer);
  }, [changed, count, error, limit, playing, ready, result, tick]);

  const frame = result && !changed && !error ? (
    <img data-testid={small ? 'material-hover-trial' : 'material-trial'} data-frame={tick % count}
      className={small ? 'absolute inset-0 size-full bg-scrim object-contain' : 'max-h-[56vh] w-full object-contain'}
      src={result.frames[tick % count]} alt={name} draggable={false} onLoad={() => setReady(true)} onError={() => setError(t('audition.unavailable'))} />
  ) : null;
  if (small) return frame;
  const apply = async () => {
    if (applying.current || !ready || !result || error) return;
    applying.current = true;
    setPending(true);
    setPlaying(false);
    try {
      const reason = await applyAudition(store, start, result.plan);
      if (reason) setError(reason);
      else close();
    } finally {
      applying.current = false;
      setPending(false);
    }
  };
  return (
    <Dialog title={name} onClose={() => { if (!applying.current) close(); }} className="w-[min(680px,94vw)]">
      <div className="grid min-h-40 place-items-center overflow-hidden bg-scrim text-on-scrim">
        {frame ?? <p role="status" className="max-w-full break-words p-4">{pending ? t('audition.applying') : changed ? t('material.preview.changed') : error || t('material.cards.previewing')}</p>}
      </div>
      <div className="flex flex-wrap items-center gap-2 p-4">
        {frame && count > 1 ? <>
          <Btn disabled={pending} onClick={() => { if (tick + 1 >= limit) setTick(0); setPlaying(!playing); }}>
            {playing ? <Pause size={14} aria-hidden /> : <Play size={14} aria-hidden />}
            {t(playing ? 'audition.pause' : 'audition.play')}
          </Btn>
          <span title={t('audition.muted')}><VolumeX size={15} className="text-muted" aria-label={t('audition.muted')} /></span>
        </> : frame && result?.plan.dynamic ? <span className="text-cap text-muted">{t('audition.still')}</span> : null}
        <p className="m-0 min-w-32 flex-1 text-cap text-muted">{t('material.cards.tryHint')}</p>
        <Btn disabled={pending} onClick={close}>{t('common.cancel')}</Btn>
        <Btn tone="primary" disabled={pending || !frame || !ready} onClick={apply}>{t(pending ? 'audition.applying' : 'material.cards.use')}</Btn>
      </div>
    </Dialog>
  );
}
