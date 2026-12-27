import React from 'react';
import { Eye, Plus } from 'lucide-react';
import { call, toError, type Commands, type MediaItem, type Project } from '../api';
import { useApp } from '../App';
import { useStore } from '../editor';
import { useT } from '../i18n';
import { showTime } from '../shell/exportValues';
import { Btn, IconBtn } from '../ui/kit';
import { MediaPreview } from './MediaPreview';
import { pickShot, shotKey, type Shot } from './shotPlan';
import { sourceOps } from './sourceRange';

function ShotRow({ shot, index, used, busy, preview, insert }: {
  shot: Shot; index: number; used: boolean; busy: boolean; preview: () => void; insert: () => void;
}) {
  const t = useT();
  const { m, detail, light, fit, marked, range } = shot;
  const thumb = shot.sample.thumb;
  const description = React.useId();
  const why = [t('material.shots.metrics', { detail, light }), fit && t('material.shots.fit'),
    marked && t('material.shots.marked'), used && t('material.cards.added')].filter(Boolean).join(' · ');
  return (
    <li className="flex items-center gap-1 border-b border-line py-1.5">
      <button type="button" className="flex min-w-0 flex-1 items-center gap-2 rounded-md p-1 text-left text-cap hover:bg-hover"
        aria-label={t('material.cards.previewAria', { name: m.name })} aria-describedby={description} onClick={preview}>
        <span className="relative grid h-12 w-16 shrink-0 place-items-center overflow-hidden rounded bg-well">
          {thumb?.startsWith('data:image/png;base64,') ? <img className="size-full object-cover" src={thumb} alt="" /> : <Eye size={15} aria-hidden />}
          <span className="absolute bottom-0 left-0 rounded-tr bg-scrim/75 px-1 text-on-scrim tabular-nums">{index + 1}</span>
        </span>
        <span className="min-w-0" id={description}>
          <strong className="block truncate font-semibold" title={m.name}>{m.name}</strong>
          <span className="block break-words text-muted tabular-nums">{range.map(showTime).join(' – ')}</span>
          <span className="block text-muted">{why}</span>
        </span>
      </button>
      <IconBtn icon={Plus} disabled={busy} label={t('material.cards.addAria', { name: m.name, label: t('material.cards.addDefault') })} onClick={e => { if (e.detail < 2) insert(); }} />
    </li>
  );
}

export function ShotPicker({ draftId, items, stage, used }: {
  draftId: string; items: MediaItem[]; stage: Project['stage']; used: Set<string>;
}) {
  const t = useT();
  const store = useStore();
  const { toast } = useApp();
  const [samples, setSamples] = React.useState(new Map<string, Commands['media_shots'][1]>());
  const [paused, setPaused] = React.useState(false);
  const [preview, setPreview] = React.useState<{ shot: Shot; project: typeof store.state.project }>();
  const [busy, setBusy] = React.useState(false);
  const writing = React.useRef(false);
  const panel = React.useRef<HTMLDivElement>(null);
  const available = React.useMemo(() => items.filter(m => m.kind !== 'audio' && !m.missing).map(m => ({ m, key: shotKey(m) })), [items]);
  const pending = available.filter(item => !samples.has(item.key));
  const next = paused ? undefined : pending[0];
  React.useEffect(() => {
    if (!next) return;
    let live = true;
    void call('media_shots', { id: draftId, path: next.m.path }).catch(() => []).then(value => {
      if (!live) return;
      const shot = pickShot(next.m, value, stage);
      setSamples(old => new Map(old).set(next.key, shot ? [shot.sample] : []));
    });
    return () => { live = false; };
  }, [draftId, next?.key]);
  const ranked = next ? [] : available.flatMap(({ m, key }) => {
    const shot = pickShot(m, samples.get(key) ?? [], stage);
    return shot ? [shot] : [];
  }).sort((a, b) => b.score - a.score);
  const failed = available.length - pending.length - ranked.length;
  const retry = () => {
    const successful = new Set(ranked.map(shot => shotKey(shot.m)));
    setSamples(new Map([...samples].filter(([key]) => successful.has(key))));
    setPaused(false);
  };
  const insert = async (shot: Shot, overwrite = false) => {
    const { project, playhead } = store.state;
    if (!project || writing.current) return false;
    writing.current = true;
    setBusy(true);
    try {
      const list = await call('media_list', { id: draftId });
      if (!panel.current) return false;
      if (preview && project !== preview.project) {
        setPreview(undefined);
        throw new Error(t('material.preview.changed'));
      }
      const key = shotKey(shot.m);
      if (!list.some(m => !m.missing && shotKey(m) === key)) {
        setPreview(undefined);
        dispatchEvent(new Event('yx-media-changed'));
        throw new Error(t('material.shots.changed'));
      }
      const ops = sourceOps(project as unknown as Project, shot.m, shot.range, playhead, overwrite, () => crypto.randomUUID());
      if (await store.applyChecked(ops as never, project) === null) throw new Error(t('material.shots.check'));
      return true;
    } catch (e) {
      toast(toError(e).message, true);
      return false;
    } finally {
      writing.current = false;
      setBusy(false);
    }
  };
  return (
    <div ref={panel} className="text-cap">
      <p className="m-0 py-1 leading-5 text-muted">{t(available.length ? 'material.shots.hint' : 'material.shots.empty')}</p>
      {pending.length > 0 && <div className="flex flex-wrap items-center justify-between gap-2 py-2">
        <span role="status" className="tabular-nums">{t('material.shots.progress', { n: available.length - pending.length, total: available.length })}</span>
        <Btn onClick={() => setPaused(!paused)}>{t(paused ? 'material.shots.resume' : 'material.shots.pause')}</Btn>
      </div>}
      {!next && failed > 0 && <div className="flex flex-wrap items-center justify-between gap-2 py-2 text-warn">
        <span role="status">{t('material.shots.failed', { n: failed })}</span>
        <Btn onClick={retry}>{t('common.retry')}</Btn>
      </div>}
      {!next && <ol className="m-0 list-none p-0">
        {ranked.map((shot, index) => <ShotRow key={shotKey(shot.m)} shot={shot} index={index} used={used.has(shot.m.path)} busy={busy}
          preview={() => setPreview({ shot, project: store.state.project })} insert={() => void insert(shot)} />)}
      </ol>}
      {preview && <MediaPreview m={preview.shot.m} suggestion={preview.shot.range} onClose={() => setPreview(undefined)}
        onInsert={(_, __, overwrite) => insert(preview.shot, overwrite)} />}
    </div>
  );
}
