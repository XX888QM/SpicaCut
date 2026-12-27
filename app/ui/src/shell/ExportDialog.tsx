import React from 'react';
import { CircleAlert, CircleCheck, ClipboardCheck, FolderOpen, ListVideo, Ratio, TextQuote, TriangleAlert } from 'lucide-react';
import { call, commandExists, on, toError, usingMock, type AlphaFormat, type Commands, type EditorProjectResult, type ExportJob, type VideoCodec, type JianyingResult, type ProjectInfo, type SlidesExported, type SlidesFormat } from '../api';
import { DraftPoster } from '../home/DraftPoster';
import { useLang, useT, type Key } from '../i18n';
import { exportDialogOpened, Warnings } from './ExportNotice';
import { presetFps, PRESETS } from './presets';
import { bytes, eta, exportBytes, RESOLUTIONS, usDuration, type Resolution } from '../lib/format';
import { Btn, Check2, Dialog, Segmented } from '../ui/kit';
import { useEd, useStore } from '../editor';
import { openStudio } from '../studio/tools';
import { mergeJobs } from '../studio/jobsPlan';
import { useApp } from '../App';
import { ratioOf as coverRatio } from '../editor/cover/doc';
import { clipLen, projectEnd } from '../editor/geom';
import { JobList, PlayBtn, RangesEditor, remembered, remember, type Remembered } from './ExportDialogParts';
import { FRAMES, LOUDNESS, GIF_LONG, GIF_FPS, DRAFT_FPS, outSize, ratioOf, fpsOf, everySeconds, badRange, parseTime, showTime } from './exportValues';
import type { Project } from '../editor/types';
import { maskedClips } from './maskedClips';

const FPS = [23.976, 24, 25, 29.97, 30, 48, 50, 59.94, 60, 120] as const;
const RES_NAMES: Record<Resolution, string> = { '480p': '480P', '720p': '720P', '1080p': '1080P', '2k': '2K', '4k': '4K' };
const RES_LIST = Object.keys(RESOLUTIONS) as Resolution[];
const ALPHA_EXT: Record<AlphaFormat, 'mov' | 'webm' | 'zip'> = { prores4444: 'mov', hevc_alpha: 'mov', vp9: 'webm', png: 'zip' };
const NLE_FEATURE = { jianying: 'yunxin.export-jianying', premiere: 'yunxin.export-premiere', fcpxml: 'yunxin.export-fcpxml', otio: 'yunxin.export-otio' } as const;

type Kind = 'video' | 'slides' | 'subs' | 'gif' | 'audio' | 'project';
const KINDS: { value: Kind; label: Key | ''; command?: keyof Commands }[] = [
  { value: 'video', label: 'shell.export.kind.video' }, { value: 'slides', label: 'shell.export.kind.slides', command: 'export_slides' }, { value: 'subs', label: 'shell.export.kind.subs', command: 'export_subtitles' },
  { value: 'gif', label: '', command: 'export_gif' }, { value: 'audio', label: 'shell.export.kind.audio', command: 'export_audio' }, { value: 'project', label: 'shell.export.kind.project', command: 'export_jianying' },
];
type Nle = 'jianying' | 'premiere' | 'fcpxml' | 'otio';
const NLES: { value: Nle; label: Key; command: 'export_jianying' | 'export_premiere' | 'export_fcpxml' | 'export_otio'; ext: string; how: Key }[] = [
  { value: 'jianying', label: 'shell.export.nle.jianying', command: 'export_jianying', ext: '', how: 'shell.export.how.jianying' },
  { value: 'premiere', label: 'shell.export.nle.premiere', command: 'export_premiere', ext: 'xml', how: 'shell.export.how.premiere' },
  { value: 'fcpxml', label: 'shell.export.nle.fcpxml', command: 'export_fcpxml', ext: 'fcpxml', how: 'shell.export.how.fcpxml' },
  { value: 'otio', label: 'shell.export.nle.otio', command: 'export_otio', ext: 'otio', how: 'shell.export.how.otio' },
];
const SLIDE_NAMES: Record<SlidesFormat, Key> = { pdf: 'shell.export.slide.pdf', pptx: 'shell.export.slide.pptx', png: 'shell.export.slide.png', jpg: 'shell.export.slide.jpg', zip: 'shell.export.slide.zip' };
const GIF_MOST = 300e6;
type Extra = { state: 'running'; done?: number; total?: number; task?: string; stop?: boolean } | { state: 'done'; output: string; files?: string[] } | { state: 'jianying'; got: JianyingResult }
  | { state: 'editor'; got: EditorProjectResult; nle: Nle; collect: boolean } | { state: 'slides'; got: SlidesExported } | { state: 'failed'; error: string; stopped?: boolean }
  | { state: 'masks'; names: string[]; collect: boolean };
type Tl = { id: string; name: string; body?: { stage: Project['stage']; tracks: Project['tracks'] } };

function Row({ label, children, id }: { label: string; children: React.ReactNode; id?: string }) {
  return (
    <div className="grid grid-cols-[86px_minmax(0,1fr)] items-center gap-3">
      <label htmlFor={id} className="text-body text-muted">{label}</label>
      {children}
    </div>
  );
}
const select = 'h-8 w-full rounded-md border border-transparent bg-well px-2.5 text-body text-fg outline-none focus-visible:border-accent';
const Hint = ({ children }: { children: React.ReactNode }) => <p className="m-0 text-cap text-muted">{children}</p>;

function Report({ left, changed }: { left: string[]; changed: string[] }) {
  const t = useT();
  const mask = left.some((x) => x.includes('打码'));
  return (
    <>
      {mask ? (
        <p role="alert" data-testid="mask-warning" className="m-0 flex items-start gap-2 rounded-md bg-[color-mix(in_srgb,var(--warn)_16%,transparent)] px-2.5 py-2 font-semibold text-warn">
          <TriangleAlert size={16} aria-hidden className="mt-0.5 shrink-0" />{t('shell.export.maskWarn')}
        </p>
      ) : null}
      {left.length ? (
        <div><p className="m-0 mb-1 font-semibold">{t('shell.export.leftOut')}</p>
          <ul className="m-0 list-disc pl-5" aria-label={t('shell.export.leftOut')}>{left.map((x, i) => <li key={i} className={x.includes('打码') ? 'font-semibold text-warn' : 'text-muted'}>{x.includes('打码') ? t('shell.export.attention', { text: x }) : x}</li>)}</ul></div>
      ) : null}
      {changed.length ? (
        <div><p className="m-0 mb-1 font-semibold">{t('shell.export.changed')}</p>
          <ul className="m-0 list-disc pl-5 text-muted" aria-label={t('shell.export.changed')}>{changed.map((x, i) => <li key={i}>{x}</li>)}</ul></div>
      ) : null}
    </>
  );
}

export function ExportDialog({ info, onClose }: { info: ProjectInfo; onClose: () => void }) {
  const t = useT();
  const sp = useLang().lang === 'en' ? ' ' : '';
  const { toast } = useApp();
  const store = useStore();
  const [unavailable, setUnavailable] = React.useState(false);
  const [name, setName] = React.useState(info.name);
  const [dir, setDir] = React.useState('');
  const [picked, setPicked] = React.useState<string | null>(null);
  const [res, setRes] = React.useState<Resolution>('1080p');
  const [quality, setQuality] = React.useState<'normal' | 'high' | 'master'>('normal');
  const [codec, setCodec] = React.useState<VideoCodec>('h264');
  const [alpha, setAlpha] = React.useState<AlphaFormat | ''>('');
  const [fixedFps, setFps] = React.useState<number>();
  const [keepFps, setKeepFps] = React.useState(false);
  const [opts, setOpts] = React.useState<Remembered>({});
  const patch = (v: Remembered) => setOpts((old) => ({ ...old, ...v }));
  const [customRatio, setCustomRatio] = React.useState(false);
  const [coverIndices, setCoverIndices] = React.useState<number[]>();
  const [coverFirst, setCoverFirst] = React.useState(false);
  const [many, setMany] = React.useState<string[]>([]);
  const [pieces, setPieces] = React.useState<[number, number][] | null>(null);
  const [separate, setSeparate] = React.useState(false);
  const [template, setTemplate] = React.useState('');
  const [scale, setScale] = React.useState(1);
  const [interval, setIntervalSec] = React.useState(5);
  const [times, setTimes] = React.useState('');
  const [jobs, setJobs] = React.useState<ExportJob[]>([]);
  const [showJobs, setShowJobs] = React.useState(false);
  const [busy, setBusy] = React.useState(false);
  const [problems, setProblems] = React.useState<string[]>([]);
  const job = showJobs && jobs.length === 1 ? jobs[0] : null;
  const clearJobs = () => { setShowJobs(false); setProblems([]); setJobs((list) => list.filter((j) => j.state === 'running')); };
  const [preset, setPreset] = React.useState('');
  const [trouble, setTrouble] = React.useState('');
  const [kind, setKind] = React.useState<Kind>('video');
  const [subFmt, setSubFmt] = React.useState<'srt' | 'vtt' | 'txt'>('srt');
  const [audioFmt, setAudioFmt] = React.useState<'m4a' | 'mp3' | 'wav'>('m4a');
  const [nle, setNle] = React.useState<Nle>('jianying');
  const [render, setRender] = React.useState(true);
  const [collect, setCollect] = React.useState(true);
  const [slideFmt, setSlideFmt] = React.useState<SlidesFormat>('pdf');
  const [slideSize, setSlideSize] = React.useState(0);
  const [slideAt, setSlideAt] = React.useState('each');
  const [extra, setExtra] = React.useState<Extra | null>(null);
  const [loaded, setLoaded] = React.useState(false);
  const [have, setHave] = React.useState<Record<string, boolean>>({});
  React.useEffect(() => {
    let alive = true;
    call('settings_get').then((s) => {
      if (!alive) return;
      setCodec(s.export.codec); setQuality(s.export.quality); if (s.export.dir) setDir(s.export.dir);
      const o = remembered(s);
      setOpts(o);
      if (o.res && o.res !== 'draft' && RES_LIST.includes(o.res)) setRes(o.res);
      if (typeof o.fps === 'number' && FPS.some((f) => f === o.fps)) { setFps(o.fps); setKeepFps(true); }
      if (o.frame && !FRAMES.some((f) => f === o.frame)) setCustomRatio(true);
      if (o.subFmt) setSubFmt(o.subFmt);
      if (o.audioFmt) setAudioFmt(o.audioFmt);
      setRender(o.render ?? true); setCollect(o.collect ?? true);
    }, () => {}).finally(() => { if (alive) setLoaded(true); });
    call('app_info').then((a) => {
      if (!alive) return;
      setDir((d) => d || a.exportsDir);
      setUnavailable(!usingMock && a.modules.export !== 'ready');
    }, (e) => { if (alive) setTrouble(toError(e).message); });
    const closed = exportDialogOpened(info.id);
    const upd = (j: ExportJob, snapshot = false) => {
      if (j.id !== info.id) return;
      setJobs((list) => {
        const prev = list.find((x) => x.job === j.job);
        if (!prev) return j.state === 'running' ? [...list, j] : list;
        return prev.state === 'running' ? mergeJobs(list, [j], snapshot) : list;
      });
    };
    call('export_jobs').then((all) => {
      if (!alive) return;
      const activeJobs = all.filter((x) => x.id === info.id && x.state === 'running');
      if (activeJobs.length) { activeJobs.forEach(j => upd(j, true)); setShowJobs(true); }
    }, () => {});
    const mine2 = (n: string) => n === 'yunxin.export-slides' || (Object.values(NLE_FEATURE) as string[]).includes(n);
    const prog = on('feature:progress', (p) => { if (p.id === info.id && mine2(p.name)) setExtra((x) => (x?.state === 'running' ? { ...x, done: p.done, total: p.total, task: p.task } : x)); });
    const offs = [on('export:progress', upd), on('export:finished', upd), prog];
    for (const c of [...KINDS.map((k) => k.command), ...NLES.map((n) => n.command)]) if (c) void commandExists(c).then((ok) => setHave((h) => ({ ...h, [c]: ok })));
    return () => { alive = false; offs.forEach((f) => f()); closed(); };
  }, [info.id]);

  const project = useEd((s) => s.project);
  const playhead = useEd((s) => s.playhead) as number;
  const tls = ((project as { timelines?: Tl[] } | null)?.timelines ?? []);
  const active = tls.find((t) => !t.body)?.id ?? '';
  const [tlPick, setTlPick] = React.useState('');
  const canPick = kind !== 'project' && kind !== 'slides' && tls.length > 1;
  const multi = canPick && many.length > 0;
  const tl = canPick ? tls.find((x) => x.id === (multi ? many[0] : tlPick || active)) : undefined;
  const other = !!tl?.body;
  const stage = tl?.body?.stage ?? project?.stage;
  const filmFps = stage ? fpsOf(stage.fps.num, stage.fps.den, FPS) : 30;
  const fps = fixedFps ?? filmFps;
  const platform = PRESETS.find((x) => x.id === preset);
  const pickPreset = (id: string) => {
    setPreset(id);
    const p = PRESETS.find((x) => x.id === id);
    if (!p) return;
    setRes(p.res); setFps(presetFps(p, filmFps, FPS)); setQuality(p.quality);
    setCustomRatio(false); patch({ frame: p.frame, rate: 'level' });
  };
  const range = useEd((s) => s.range) as [number, number] | null;
  const [onlyRange, setOnlyRange] = React.useState(true);
  const hasRange = !!range && range[1] > range[0];
  const clip = kind === 'video' && alpha && !other && !multi ? project?.tracks.flatMap((track) => track.clips).find((c) => c.id === template && c.source.type === 'template') : undefined;
  const designs = !other && !multi && !clip ? project?.cover?.designs ?? [] : [];
  const checkedCovers = designs.length ? coverIndices ?? [project?.cover?.main ?? 0] : [];
  const canRange = !other && !multi && !clip && !['project', 'slides'].includes(kind);
  const ranges = canRange ? pieces ?? (hasRange && onlyRange ? [range!] : undefined) : undefined;
  const split = !!ranges && ranges.length > 1 && (separate || kind === 'gif');
  const durationOf = (x?: Tl) => project ? projectEnd({ ...project, tracks: (x?.body?.tracks ?? project.tracks).filter((track) => track.kind !== 'caption') }) : info.duration || 0;
  const dur = durationOf(tl);
  const w = stage?.width ?? info.width ?? 1080, h = stage?.height ?? info.height ?? 1920;
  const frame = !clip && ['video', 'slides', 'gif'].includes(kind) ? opts.frame ?? '' : '';
  const fill = opts.fill ?? 'contain';
  const shape = frame ? { frame, fill } : {};
  const size = clip ? { width: Math.round(w * scale / 2) * 2, height: Math.round(h * scale / 2) * 2 } : outSize(w, h, res, frame);
  const secs = (clip ? clipLen(clip) : ranges ? ranges.reduce((sum, [a, b]) => sum + b - a, 0) : dur) / 1e6;
  const nleOf = NLES.find((n) => n.value === nle)!;
  const editorKind = kind === 'project' && nle !== 'jianying';
  const ext = kind === 'video' ? (alpha ? ALPHA_EXT[alpha] : codec === 'prores422hq' ? 'mov' : 'mp4') : kind === 'subs' ? subFmt : kind === 'gif' ? 'gif' : kind === 'audio' ? audioFmt : kind === 'slides' ? slideFmt : nleOf.ext;
  const base = (name.trim() || info.name).replace(/[/\\:]/g, '_');
  const fileStem = (x?: Tl) => base + (x && (x.body || multi) ? ' ' + x.name.replace(/[/\\:]/g, '_') : '');
  const stem = fileStem(tl);
  const output = picked ?? `${dir}/${stem}.${ext}`;
  const pickKind = (k: Kind) => { setKind(k); setPicked(null); setTrouble(''); };
  const huge = alpha === 'prores4444' || alpha === 'png' || (!alpha && codec === 'prores422hq');
  const rate = huge || (alpha && opts.rate === 'size') ? 'level' : opts.rate ?? 'level';
  const audio = !clip && alpha !== 'png' && opts.audio !== false;
  const estimate = rate === 'size' ? (opts.mb ?? 50) * 1e6 : rate === 'bitrate' ? ((opts.mbps ?? 10) + (audio ? 0.192 : 0)) * secs * 125000 : exportBytes({ ...size, fps, codec, quality, audio, ...(alpha ? { alpha } : {}) }, secs);
  const at = slideAt === 'each' ? undefined : slideAt === 'here' ? [Math.max(0, Math.min(playhead, dur - 1))] : slideAt === 'interval' ? everySeconds(dur, interval) : slideAt === 'markers' ? (project?.markers ?? []).map((m) => m.at) : times.split(/[,\uFF0C\n]/).map((x) => parseTime(x) ?? -1);
  const targets = multi ? tls.filter((x) => many.includes(x.id)) : [tl];
  const stems = kind === 'audio' && opts.stems;
  const folder = multi || split || stems;
  const invalid = kind === 'video' && unavailable ? t('jobs.unavailable')
    : !base || base === '.' || base === '..' ? t('shell.export.badName')
    : canRange && pieces && badRange(pieces, dur) !== null ? t('shell.export.rangeError')
    : kind === 'gif' && (ranges ? ranges.some(([a,b]) => b - a > GIF_MOST) : targets.some((x) => durationOf(x) > GIF_MOST)) ? t('shell.export.gifTooLong')
    : kind === 'slides' && at && (!at.length || at.length > 200 || at.some((x) => x < 0 || x >= dur)) ? t('shell.export.momentsError')
    : ['video', 'gif', 'slides'].includes(kind) && !clip && (frame || customRatio) && !ratioOf(frame) ? t('shell.export.frameError') : '';
  const start = async (masksOk = false) => {
    if (busy || !loaded || invalid || (!dir && !picked)) return;
    setBusy(true); setTrouble(''); setProblems([]);
    const outputs: string[] = [], errors: string[] = [];
    const id = info.id;
    remember({ ...opts, res, fps: keepFps && fixedFps ? fixedFps : 'draft', subFmt, audioFmt, render, collect });
    try {
      if (kind === 'video') void call('settings_set', { patch: { export: codec === 'prores422hq' ? { quality } : { codec, quality } } }).catch(() => {});
      if (kind === 'project' || kind === 'slides') {
        const allTl = nle !== 'otio' && tls.length > 1 && !!opts.draftTimelines;
        const masked = kind === 'project' && !masksOk ? maskedClips(project?.tracks ?? [], allTl ? tls.flatMap((x) => (x.body ? [x.body.tracks] : [])) : []) : [];
        if (masked.length) { setExtra({ state: 'masks', names: masked, collect }); return; }
        setExtra({ state: 'running' });
        if (kind === 'project') {
          const input = { path: editorKind ? output : picked ?? undefined, render, collect, stems: !!opts.draftStems, ...(nle !== 'otio' && tls.length > 1 ? { timelines: !!opts.draftTimelines } : {}), ...(opts.draftFps ? { fps: opts.draftFps } : {}), ...(nle === 'premiere' || nle === 'otio' ? { png: !!opts.png } : {}), ...(masksOk ? { masks_ok: true } : {}) };
          const r = await call('feature_run', { id, name: NLE_FEATURE[nle], input });
          setExtra(nle === 'jianying' ? { state: 'jianying', got: r.data } : { state: 'editor', nle, got: r.data, collect });
        } else {
          const got = await call('export_slides', { id, format: slideFmt, path: picked ?? undefined, ...(slideSize ? { size: slideSize } : {}), ...(at ? { at_us: at } : {}), ...shape });
          setExtra({ state: 'slides', got });
        }
        return;
      }
      for (const x of targets) {
        const timeline = x?.id;
        const scope = split ? ranges!.map((r) => [r]) : [ranges];
        for (const [i, rs] of scope.entries()) {
          const label = fileStem(x) + (split ? ` - ${i + 1}` : '');
          const path = folder ? `${picked ?? dir}/${label}.${ext}` : output;
          try {
            if (kind === 'subs') {
              outputs.push(await call('export_subtitles', { id, format: subFmt, path, timeline, ranges: rs }));
            } else if (kind === 'gif') {
              const [from_us, to_us] = rs?.[0] ?? [0, durationOf(x)];
              outputs.push(await call('export_gif', { id, from_us, to_us, path, timeline, more: { ...shape, long: opts.gifLong || 480, fps: opts.gifFps ?? 12 } }));
            } else if (kind === 'audio') {
              const sound = { id, format: audioFmt, timeline, ranges: rs, loudness: opts.loudness ?? undefined };
              if (stems) outputs.push(...await call('export_audio_stems', { ...sound, folder: picked ?? dir, name: label }));
              else outputs.push(await call('export_audio', { ...sound, path }));
            } else {
              const source = x?.body?.stage ?? project?.stage;
              const dimensions = clip ? { templateClip: clip.id, templateScale: scale } : outSize(source?.width ?? w, source?.height ?? h, res, frame);
              const speed = platform && source ? presetFps(platform, source.fps.num / source.fps.den, FPS) : fixedFps;
              const j = await call('export_start', { id, options: {
                output: path, ...dimensions, ...shape, timeline, fps: speed, workers: opts.workers ?? 0,
                ...(alpha ? { alpha } : { codec }), ...(huge ? {} : rate === 'size' ? { sizeMb: opts.mb ?? 50 } : rate === 'bitrate' ? { bitrate: opts.mbps ?? 10 } : { quality }),
                audio, loudness: audio ? opts.loudness ?? undefined : undefined, sidecar: clip ? undefined : opts.sidecar || undefined, cover: !clip && !designs.length && !!opts.cover, coverIndices: checkedCovers.length ? checkedCovers : undefined, coverFirst: !alpha && !huge && coverFirst,
                ...(rs?.length === 1 ? { range: rs[0] } : rs ? { ranges: rs } : {}),
              } });
              outputs.push(j.output);
            }
          } catch (e) { errors.push(label + ' · ' + toError(e).message); }
        }
      }
      if (outputs.length && kind === 'subs') setExtra({ state: 'done', output: outputs[0]!, files: outputs.slice(1) });
      else if (outputs.length) {
        const all = await call('export_jobs');
        const found = new Map(all.filter((j) => !j.restored && j.id === id && outputs.includes(j.output)).map((j) => [j.output, j]));
        if (!found.size) throw new Error(t('shell.export.queueMissing'));
        setJobs((list) => mergeJobs(list, [...found.values()], true));
        setShowJobs(true);
      }
      if (outputs.length) setProblems(errors);
      else setTrouble(errors.join(' · '));
    } catch (e) { const err = toError(e); setExtra({ state: 'failed', error: err.message, stopped: err.code === 'cancelled' }); }
    finally { setBusy(false); }
  };
  const pickPlace = async () => {
    try {
      if (folder || (kind === 'slides' && (slideFmt === 'png' || slideFmt === 'jpg')) || (kind === 'project' && nle === 'jianying')) {
        const d = await call('dialog_pick_folder');
        if (d) setPicked(kind === 'project' ? `${d}/${stem}` : d);
        return;
      }
      const p = await call('dialog_pick_save', { name: `${stem}.${ext}` });
      if (p) setPicked(p);
    } catch (e) { setTrouble(toError(e).message); }
  };

  const extraRunning = extra?.state === 'running';
  const goTo = (tool: 'preflight' | 'platforms' | 'publish' | 'jobs') => {
    if (busy || extraRunning) return;
    onClose();
    if (tool === 'jobs') openStudio('jobs');
    else openStudio(tool, { draftId: info.id, store });
  };
  const report = (e: unknown) => toast(toError(e).message, true);

  const close = () => { if (extraRunning || busy) return; onClose(); };

  const doneView = (output: string, again: () => void, warnings?: string[], title = t('shell.export.done'), more?: React.ReactNode) => (
    <>
      <p className="m-0 flex items-center gap-2 text-sub font-semibold"><CircleCheck size={20} aria-hidden className="text-ok" />{title}</p>
      <p className="m-0 break-all text-cap text-muted">{output}</p>
      <Warnings lines={warnings} />
      {more}
      <div className="flex flex-wrap gap-2">
        <PlayBtn path={output} job={job?.output === output ? job.job : undefined} />
        <Btn tone="primary" onClick={() => void call('app_reveal', { path: output }).catch(report)}><FolderOpen size={14} aria-hidden />{t('shell.export.reveal')}</Btn>
        <Btn onClick={again}>{t('shell.export.again')}</Btn>
        <Btn onClick={onClose}>{t('shell.export.close')}</Btn>
      </div>
    </>
  );
  const jianyingView = (got: JianyingResult) => doneView(got.folder, () => setExtra(null), undefined, t('shell.export.jianyingDone'), <Report left={got.left_out} changed={got.changed} />);
  const editorView = (got: EditorProjectResult, which: Nle, copied: boolean) => {
    const n = NLES.find((x) => x.value === which)!;
    return doneView(got.file, () => setExtra(null), undefined, t('shell.export.nleDone', { name: t(n.label) }), (
      <>
        {got.subtitles ? <p className="m-0 text-cap text-muted">{t('shell.export.subsBeside', { name: got.subtitles.split('/').pop() ?? '' })}</p> : null}
        {got.media ? (
          <div className="flex items-center gap-2" data-testid="nle-media">
            <p className="m-0 min-w-0 flex-1 text-cap text-muted">{t('shell.export.mediaBeside', { name: got.media.split('/').pop() ?? '' })}</p>
            <Btn className="h-7 shrink-0 px-2.5" onClick={() => void call('app_reveal', { path: got.media! }).catch(report)}><FolderOpen size={14} aria-hidden />{t('shell.export.revealMedia')}</Btn>
          </div>
        ) : null}
        <Report left={got.left_out} changed={got.changed} />
        <p className="m-0 text-cap text-muted" data-testid="nle-how">{t(n.how)}{copied ? '' : sp + t('shell.export.relink')}</p>
      </>
    ));
  };
  const masksView = (x: { names: string[]; collect: boolean }) => (
    <>
      <p role="alert" data-testid="mask-ask" className="m-0 flex items-start gap-2 rounded-md bg-[color-mix(in_srgb,var(--warn)_16%,transparent)] px-2.5 py-2 font-semibold text-warn">
        <TriangleAlert size={16} aria-hidden className="mt-0.5 shrink-0" />{t('shell.export.maskAsk', { names: x.names.join(t('shell.export.maskSep')) })}
      </p>
      {x.collect ? <p className="m-0 text-warn">{t('shell.export.maskAskCopy')}</p> : null}
      <div className="flex flex-wrap gap-2"><Btn tone="primary" onClick={() => { setExtra(null); void start(true); }}>{t('shell.export.maskGo')}</Btn><Btn onClick={() => setExtra(null)}>{t('shell.export.maskBack')}</Btn></div>
    </>
  );
  const slidesView = (got: SlidesExported) => doneView(got.path, () => setExtra(null), undefined, t('shell.export.slidesDone', { n: got.pages }), got.lines.length ? <ul className="m-0 list-disc pl-5 text-cap text-muted">{got.lines.map((l, i) => <li key={i}>{l}</li>)}</ul> : null);
  const failedView = (text: string, error: string | undefined, retry: () => void, isErr = false) => (
    <>
      <p className="m-0 flex items-center gap-2 text-sub font-semibold"><CircleAlert size={20} aria-hidden className={isErr ? 'text-err' : 'text-muted'} />{text}</p>
      {error ? <p className="m-0 text-muted">{error}</p> : null}
      <div className="flex gap-2"><Btn tone="primary" onClick={retry}>{t('shell.export.retry')}</Btn><Btn onClick={onClose}>{t('shell.export.close')}</Btn></div>
    </>
  );
  const runningView = (x: Extra & { state: 'running' }) => (
    <>
      <p className="m-0 text-sub font-semibold">{x.total ? (x.task && editorKind ? t('shell.export.runningTask', { task: x.task, done: x.done ?? 0, total: x.total }) : t('shell.export.runningCount', { done: x.done ?? 0, total: x.total })) : t('shell.export.running')}</p>
      {kind === 'slides' || kind === 'project' ? (
        <>
          <div className="yx-blade" data-part="" style={{ '--yx-part': x.total ? (x.done ?? 0) / x.total : 0, height: 4 } as React.CSSProperties} role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={x.total ? Math.round(((x.done ?? 0) / x.total) * 100) : 0} aria-label={t('shell.export.progress')} />
          <div className="flex gap-2"><Btn disabled={x.stop} onClick={() => { setExtra({ ...x, stop: true }); void call('feature_cancel', { id: info.id }).catch(() => {}); }}>{x.stop ? t('shell.export.stopping') : t('shell.export.stop')}</Btn></div>
        </>
      ) : null}
    </>
  );

  const frameFields = !clip && (
    <>
      <Row label={t('shell.export.frame')} id="ex-frame">
        <div className="flex min-w-0 gap-2">
          <select id="ex-frame" className={select} value={customRatio ? 'custom' : frame} onChange={(e) => {
            const v = e.target.value;
            setPreset(''); setCustomRatio(v === 'custom'); patch({ frame: v === 'custom' ? frame || '16:9' : v });
          }}>
            <option value="">{t('shell.export.follow')}</option>
            {FRAMES.map((v) => <option key={v}>{v}</option>)}
            <option value="custom">{t('shell.export.custom')}</option>
          </select>
          {customRatio && <input className={select} aria-label={t('shell.export.frameCustom')} value={frame} maxLength={20} onChange={(e) => patch({ frame: e.target.value })} />}
        </div>
      </Row>
      {frame && <Row label={t('shell.export.layout')} id="ex-fill"><select className={select} id="ex-fill" value={fill} onChange={(e) => patch({ fill: e.target.value as 'contain' | 'cover' })}>
        <option value="contain">{t('shell.export.contain')}</option><option value="cover">{t('shell.export.fill')}</option>
      </select></Row>}
    </>
  );
  const loudnessField = <Row label={t('shell.export.loud')} id="ex-loud"><select id="ex-loud" className={select} value={opts.loudness ?? ''} onChange={(e) => patch({ loudness: e.target.value ? Number(e.target.value) : null })}>
    <option value="">{t('shell.export.asIs')}</option>{LOUDNESS.map((v) => <option key={v} value={v}>{v} LUFS</option>)}
  </select></Row>;
  const subFormats = <><option value="srt">{t('shell.export.sub.srt')}</option><option value="vtt">{t('shell.export.sub.vtt')}</option><option value="txt">{t('shell.export.sub.txt')}</option></>;
  const templates = project?.tracks.flatMap((track) => track.clips.filter((c) => c.source.type === 'template' && !c.disabled)) ?? [];
  const dest = folder ? picked ?? dir : editorKind || !['slides','project'].includes(kind) ? output : picked ?? t('shell.export.destDefaultLong');
  const files = (paths?: string[]) => paths?.length ? <div className="flex flex-col items-start gap-1"><Hint>{t('shell.export.outputFiles')}</Hint>{paths.map((path) => <Btn key={path} className="max-w-full" onClick={() => void call('app_reveal', { path }).catch(report)}><FolderOpen size={14} aria-hidden /><span className="truncate">{path.split('/').pop()}</span></Btn>)}</div> : null;
  const nles = NLES.filter((n) => have[n.command] !== false);
  return (
    <Dialog title={t('shell.export.title')} onClose={close} className="w-[min(840px,94vw)]">
      <nav data-testid="export-tools" aria-label={t('jobs.tools')} className="flex shrink-0 flex-wrap items-center gap-1 border-b border-line px-4 py-2">
        <Btn tone="quiet" disabled={busy || extraRunning} onClick={() => goTo('preflight')}><ClipboardCheck size={15} aria-hidden />{t('studio.preflight')}</Btn>
        <Btn tone="quiet" disabled={busy || extraRunning} onClick={() => goTo('platforms')}><Ratio size={15} aria-hidden />{t('jobs.platforms')}</Btn>
        <Btn tone="quiet" disabled={busy || extraRunning} onClick={() => goTo('publish')}><TextQuote size={15} aria-hidden />{t('studio.publish')}</Btn>
        <Btn className="ml-auto" disabled={busy || extraRunning} onClick={() => goTo('jobs')}><ListVideo size={15} aria-hidden />{t('jobs.center')}</Btn>
      </nav>
      <div className="grid min-h-0 grid-cols-[minmax(0,220px)_minmax(0,1fr)] items-start gap-6 overflow-y-auto p-6 max-md:grid-cols-1">
        <div className="sticky top-0 flex flex-col gap-2 max-md:hidden">
          <div data-testid="export-poster" className="relative grid aspect-[3/4] max-h-[42vh] w-full place-items-center overflow-hidden rounded-lg bg-well">
            <DraftPoster draft={{ id: info.id }} size={28} alt={t('shell.export.cover')} />
          </div>
          <p className="m-0 text-cap text-faint">{t('shell.export.info', { dur: usDuration(dur), w, h })}</p>
        </div>

        <div className="flex min-w-0 flex-col gap-3">
        {job?.persistenceError && <p role="alert" className="m-0 break-all text-warn">{t('jobs.storage', { reason: job.persistenceError })}</p>}
        {problems.length > 0 && <p role="alert" className="m-0 text-err-text">{problems.join(' · ')}</p>}
        {showJobs && jobs.length > 1 ? <JobList jobs={jobs} onClose={close} onAgain={clearJobs} /> : job ? (
          <div className="flex flex-col justify-center gap-4" role="status" aria-live="polite">
            {job.state === 'done' ? doneView(job.output, () => clearJobs(), job.warnings, undefined, files(job.files))
              : job.state === 'failed' || job.state === 'cancelled' ? failedView(job.state === 'failed' ? t('shell.export.failed') : t('shell.export.cancelled'), job.error, () => clearJobs(), job.state === 'failed')
                : (
                  <>
                    <p className="m-0 text-sub font-semibold">{job.queued ? t('shell.export.queued') : t('shell.export.runningPct', { pct: Math.round(job.progress * 100) })}</p>
                    <div className="yx-blade" data-part="" style={{ '--yx-part': job.progress, height: 4 } as React.CSSProperties} role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(job.progress * 100)} aria-label={t('shell.export.progress')} />
                    <p className="m-0 truncate text-cap text-muted" title={job.output}>{job.output}</p>
                    {!job.queued && <p className="m-0 text-cap text-muted">{job.etaSec != null ? t('shell.export.etaHint', { eta: eta(job.etaSec) }) : t('shell.export.etaUnknown')}</p>}
                    <div className="flex flex-wrap gap-2"><Btn tone="primary" onClick={close}>{t('shell.export.minimize')}</Btn><Btn onClick={clearJobs}>{t('shell.export.again')}</Btn><Btn onClick={() => void call('export_cancel', { job: job.job }).catch(report)}>{t('shell.export.cancelJob')}</Btn></div>
                  </>
                )}
          </div>
        ) : extra ? (
          <div className="flex flex-col justify-center gap-4" role="status" aria-live="polite">
            {extra.state === 'running' ? runningView(extra)
              : extra.state === 'done' ? doneView(extra.output, () => { setExtra(null); setProblems([]); }, undefined, undefined, files(extra.files))
                : extra.state === 'jianying' ? jianyingView(extra.got)
                  : extra.state === 'editor' ? editorView(extra.got, extra.nle, extra.collect)
                    : extra.state === 'slides' ? slidesView(extra.got)
                    : extra.state === 'masks' ? masksView(extra)
                      : failedView(extra.stopped ? t('shell.export.stopped') : t('shell.export.failed'), extra.stopped ? t('shell.export.stoppedNote') : extra.error, () => setExtra(null), !extra.stopped)}
          </div>
        ) : (
          <form inert={busy || !loaded} className="flex flex-col gap-3" onSubmit={(e) => { e.preventDefault(); void start(); }}>
            {jobs.length > 0 && <Btn onClick={() => setShowJobs(true)}>{t('shell.export.ongoing', { n: jobs.length })}</Btn>}
            <Segmented label={t('shell.export.kindLabel')} value={kind} options={KINDS.filter((k) => !k.command || have[k.command]).map((k) => ({ value: k.value, label: k.label ? t(k.label) : 'GIF' }))} onChange={pickKind} />
            <Row label={t('shell.export.fieldTitle')} id="ex-name">
              <input id="ex-name" value={name} onChange={(e) => { setName(e.target.value); setPicked(null); }} maxLength={80} className={select} />
            </Row>
            <Row label={t('shell.export.fieldDest')}>
              <div className="flex min-w-0 gap-2">
                <p className="m-0 flex h-8 min-w-0 flex-1 items-center truncate rounded-md bg-well px-2.5 text-cap text-muted" title={dest}>{dest}</p>
                <Btn onClick={() => void pickPlace()} aria-label={t('shell.export.changePlaceAria')}><FolderOpen size={14} aria-hidden />{t('shell.export.changePlace')}</Btn>
              </div>
            </Row>
            {canPick && <Row label={t('shell.export.fieldTimeline')} id="ex-tl">
              <div className="flex min-w-0 flex-col gap-2">
                {!multi && <select id="ex-tl" value={tl?.id ?? ''} onChange={(e) => { setTlPick(e.target.value); setPicked(null); }} className={select}>
                  {tls.map((x) => <option key={x.id} value={x.id}>{x.body ? x.name : t('shell.export.tlCurrent', { name: x.name })}</option>)}
                </select>}
                <Check2 on={multi} onChange={(v) => { setMany(v ? tls.map((x) => x.id) : []); setPicked(null); }}>{t('shell.export.multi')}</Check2>
                {multi && tls.map((x) => <Check2 key={x.id} on={many.includes(x.id)} onChange={(v) => { setPicked(null); setMany(v ? [...many, x.id] : many.filter((id) => id !== x.id)); }}>{x.name}</Check2>)}
              </div>
            </Row>}
            {canRange && <Row label={t('shell.export.fieldRange')}>
              <div className="flex flex-wrap gap-2">
                {hasRange && !pieces && <Check2 on={onlyRange} onChange={setOnlyRange}><span className="font-normal">{t('shell.export.onlyRange', { from: usDuration(range![0]), to: usDuration(range![1]), len: usDuration(range![1] - range![0]) })}</span></Check2>}
                <Check2 on={!!pieces} onChange={(on) => { setPicked(null); setPieces(on ? [hasRange ? range! : [0, Math.min(dur, 5e6)]] : null); }}>{t('shell.export.ranges')}</Check2>
              </div>
            </Row>}
            {canRange && pieces && <>
              <RangesEditor ranges={pieces} onChange={(v) => { setPicked(null); setPieces(v); }} inOut={range} total={dur} />
              {pieces.length > 1 && kind !== 'gif' && <Check2 on={separate} onChange={(v) => { setPicked(null); setSeparate(v); }}>{t('shell.export.separate')}</Check2>}
            </>}
            {kind === 'video' ? (
              <>
                <h3 className="m-0 mt-2 border-t border-line pt-4 text-body font-semibold">{t('shell.export.videoHead')}</h3>
                <Row label={t('shell.export.fieldPlatform')} id="ex-preset">
                  <select id="ex-preset" value={preset} onChange={(e) => pickPreset(e.target.value)} className={select}>
                    <option value="">{t('shell.export.custom')}</option>
                    {PRESETS.map((p) => <option key={p.id} value={p.id}>{t(p.nameKey)}</option>)}
                  </select>
                </Row>
                {platform?.maxDurationSec && secs > platform.maxDurationSec && <p className="m-0 text-cap text-warn">{t('shell.export.limit', { name: t(platform.nameKey), n: platform.maxDurationSec })}</p>}
                {frameFields}
                {!clip && <Row label={t('shell.export.fieldRes')} id="ex-res">
                  <select id="ex-res" value={res} onChange={(e) => { setPreset(''); setRes(e.target.value as Resolution); }} className={select}>
                    {RES_LIST.map((r) => <option key={r} value={r}>{r === '1080p' ? t('shell.export.resRec', { name: RES_NAMES[r] }) : RES_NAMES[r]}</option>)}
                  </select>
                </Row>}
                <Row label={t('shell.export.fieldFormat')} id="ex-alpha">
                  <select id="ex-alpha" value={alpha} onChange={(e) => { setAlpha(e.target.value as AlphaFormat | ''); setPicked(null); }} className={select}>
                    <option value="">{t('shell.export.fmt.mp4')}</option>
                    <option value="prores4444">{t('shell.export.fmt.prores4444')}</option>
                    <option value="hevc_alpha">{t('shell.export.fmt.hevc_alpha')}</option>
                    <option value="vp9">{t('shell.export.fmt.vp9')}</option>
                    <option value="png">{t('shell.export.fmt.png')}</option>
                  </select>
                </Row>
                {alpha && !other && !multi && templates.length > 0 && <Row label={t('shell.export.template')} id="ex-template">
                  <select className={select} id="ex-template" value={template} onChange={(e) => setTemplate(e.target.value)}>
                    <option value="">{t('shell.export.allLayers')}</option>{templates.map((c) => <option value={c.id} key={c.id}>{c.name || (c.source.type === 'template' ? c.source.template : c.id)} · {showTime(c.start)}</option>)}
                  </select>
                </Row>}
                {clip && <Row label={t('shell.export.scale')} id="ex-scale"><select className={select} id="ex-scale" value={scale} onChange={(e) => setScale(Number(e.target.value))}>{[0.5, 1, 1.5, 2].map((v) => <option key={v} value={v}>{v}×</option>)}</select></Row>}
                {alpha ? <Hint>{t(`shell.export.alphaHint.${alpha}`)}</Hint> : null}
                {alpha === 'prores4444' || (!alpha && codec === 'prores422hq') ? (
                  <p role="alert" data-testid="prores-size" className="m-0 rounded-md bg-[color-mix(in_srgb,var(--warn)_14%,transparent)] px-2.5 py-2 text-cap text-warn">
                    {t(alpha ? 'shell.export.proresSize' : 'shell.export.prores422Size', { dur: usDuration(secs * 1e6), size: bytes(estimate) })}
                  </p>
                ) : alpha === 'png' ? (
                  <p role="alert" data-testid="png-size" className="m-0 rounded-md bg-[color-mix(in_srgb,var(--warn)_14%,transparent)] px-2.5 py-2 text-cap text-warn">
                    {t('shell.export.pngSize', { dur: usDuration(secs * 1e6), frames: Math.ceil(secs * fps), lo: bytes(estimate / 4), hi: bytes(estimate) })}
                  </p>
                ) : null}
                {!huge && <Row label={t('shell.export.rate')} id="ex-rate">
                  <select className={select} id="ex-rate" value={rate} onChange={(e) => { setPreset(''); patch({ rate: e.target.value as Remembered['rate'] }); }}>
                    <option value="level">{t('shell.export.level')}</option><option value="bitrate">{t('shell.export.bitrate')}</option>
                    {!alpha && <option value="size">{t('shell.export.size')}</option>}
                  </select>
                </Row>}
                {!huge && rate !== 'level' && <Row label={t(rate === 'size' ? 'shell.export.size' : 'shell.export.bitrate')} id="ex-value">
                  <input className={select} type="number" required id="ex-value" min={0.1} max={rate === 'size' ? 100000 : 200} step="any" value={rate === 'size' ? opts.mb ?? 50 : opts.mbps ?? 10} onChange={(e) => patch(rate === 'size' ? { mb: Number(e.target.value) } : { mbps: Number(e.target.value) })} />
                </Row>}
                {huge || rate !== 'level' ? null : (
                  <Row label={t('shell.export.fieldBitrate')} id="ex-q">
                    <select id="ex-q" value={quality} onChange={(e) => { setPreset(''); setQuality(e.target.value as typeof quality); }} className={select}>
                      <option value="normal">{t('shell.export.q.normal')}</option>
                      <option value="high">{t('shell.export.q.high')}</option>
                      <option value="master">{t('shell.export.q.master')}</option>
                    </select>
                  </Row>
                )}
                {alpha ? null : (
                  <Row label={t('shell.export.fieldCodec')} id="ex-codec">
                    <select id="ex-codec" value={codec} onChange={(e) => { setCodec(e.target.value as VideoCodec); setPicked(null); }} className={select}>
                      <option value="h264">{t('shell.export.codec.h264')}</option>
                      <option value="hevc">{t('shell.export.codec.hevc')}</option>
                      <option value="prores422hq">{t('shell.export.codec.prores422hq')}</option>
                    </select>
                  </Row>
                )}
                <Row label={t('shell.export.fieldFps')} id="ex-fps">
                  <select id="ex-fps" value={fps} onChange={(e) => { setPreset(''); setFps(Number(e.target.value) === filmFps ? undefined : Number(e.target.value)); }} className={select}>
                    {(FPS.some((f) => f === filmFps) ? FPS : [filmFps, ...FPS]).map((f) => <option key={f} value={f}>{t(f === filmFps && fixedFps !== f ? 'shell.export.followFps' : 'shell.export.fps', { n: f })}</option>)}
                  </select>
                </Row>
                {fixedFps && <div className="flex flex-wrap gap-3"><Btn onClick={() => { setPreset(''); setFps(undefined); setKeepFps(false); }}>{t('shell.export.follow')}</Btn><Check2 on={keepFps} onChange={setKeepFps}>{t('shell.export.rememberFps')}</Check2></div>}
                <details>
                  <summary className="cursor-pointer text-body font-semibold">{t('shell.export.more')}</summary>
                  <div className="mt-3 flex flex-col gap-3">
                    {!clip && alpha !== 'png' && <Check2 on={audio} onChange={(v) => patch({ audio: v })}>{t('shell.export.sound')}</Check2>}
                    {audio && loudnessField}
                    {!clip && <Row label={t('shell.export.sidecar')} id="ex-sidecar"><select className={select} id="ex-sidecar" value={opts.sidecar ?? ''} onChange={(e) => patch({ sidecar: e.target.value as Remembered['sidecar'] })}><option value="">{t('shell.export.noSidecar')}</option>{subFormats}</select></Row>}
                    {designs.length > 0 && <Row label={t('shell.export.coverFile')}>
                      <div className="flex flex-wrap gap-3">{designs.map((d, i) => <Check2 key={i} on={checkedCovers.includes(i)} onChange={(v) => setCoverIndices(v ? [...checkedCovers, i] : checkedCovers.filter((n) => n !== i))}>{coverRatio(d)}</Check2>)}</div>
                    </Row>}
                    {!clip && !designs.length && <Check2 on={!!opts.cover} onChange={(v) => patch({ cover: v })}>{t('shell.export.coverFile')}</Check2>}
                    {!alpha && !huge && <Check2 on={coverFirst} onChange={setCoverFirst}>{t('shell.export.coverFirst')}</Check2>}
                    <Row label={t('shell.export.workers')} id="ex-workers"><select className={select} id="ex-workers" value={opts.workers ?? 0} onChange={(e) => patch({ workers: Number(e.target.value) })}>
                      <option value={0}>{t('shell.export.autoWorkers')}</option>{[1,2,3,4,5,6,7,8].map((n) => <option key={n}>{n}</option>)}
                    </select></Row>
                  </div>
                </details>
              </>
            ) : kind === 'slides' ? (
              <>
                <h3 className="m-0 mt-2 border-t border-line pt-4 text-body font-semibold">{t('shell.export.slidesHead')}</h3>
                <Row label={t('shell.export.fieldFormat')} id="ex-slide">
                  <select id="ex-slide" value={slideFmt} onChange={(e) => { setSlideFmt(e.target.value as SlidesFormat); setPicked(null); }} className={select}>
                    {(Object.keys(SLIDE_NAMES) as SlidesFormat[]).map((f) => <option key={f} value={f}>{t(SLIDE_NAMES[f])}</option>)}
                  </select>
                </Row>
                <Row label={t('shell.export.fieldFrames')} id="ex-slide-at">
                  <select id="ex-slide-at" value={slideAt} onChange={(e) => setSlideAt(e.target.value)} className={select}>
                    <option value="interval">{t('shell.export.frames.interval')}</option>
                    <option value="markers">{t('shell.export.frames.markers')}</option>
                    <option value="manual">{t('shell.export.frames.manual')}</option>
                    <option value="each">{t('shell.export.frames.each')}</option>
                    <option value="here">{t('shell.export.frames.here', { time: usDuration(playhead) })}</option>
                  </select>
                </Row>
                {slideAt === 'interval' && <Row label={t('shell.export.seconds')} id="ex-interval"><input className={select} type="number" id="ex-interval" min={0.5} required step="any" value={interval} onChange={(e) => setIntervalSec(Number(e.target.value))} /></Row>}
                {slideAt === 'manual' && <>
                  <Row label={t('shell.export.moments')} id="ex-times"><input className={select} id="ex-times" value={times} onChange={(e) => setTimes(e.target.value)} /></Row>
                  <Hint>{t('shell.export.momentsHint')}</Hint>
                  <Btn onClick={() => setTimes((v) => [v, showTime(Math.min(playhead, dur - 1))].filter(Boolean).join(', '))}>{t('shell.export.atPlayhead')}</Btn>
                </>}
                {at && !invalid && <Hint>{t('shell.export.momentCount', { n: at.length })}</Hint>}
                {frameFields}
                <Row label={t('shell.export.fieldSharp')} id="ex-slide-size">
                  <select id="ex-slide-size" value={slideSize} onChange={(e) => setSlideSize(Number(e.target.value))} className={select}>
                    <option value={0}>{t('shell.export.sharp.default')}</option>
                    {[720, 1080, 1440, 2160].map((s) => <option key={s} value={s}>{t('shell.export.sharp.edge', { n: s })}</option>)}
                  </select>
                </Row>
                <Hint>{t('shell.export.slidesHint')}</Hint>
              </>
            ) : kind === 'subs' ? (
              <>
                <h3 className="m-0 mt-2 border-t border-line pt-4 text-body font-semibold">{t('shell.export.subsHead')}</h3>
                <Row label={t('shell.export.fieldFormat')} id="ex-sub">
                  <select id="ex-sub" value={subFmt} onChange={(e) => { setSubFmt(e.target.value as typeof subFmt); setPicked(null); }} className={select}>
                    {subFormats}
                  </select>
                </Row>
                <Hint>{t(subFmt === 'txt' ? 'shell.export.txtHint' : 'shell.export.subsHint')}</Hint>
              </>
            ) : kind === 'gif' ? (
              <>
                <h3 className="m-0 mt-2 border-t border-line pt-4 text-body font-semibold">{t('shell.export.gifHead')}</h3>
                <Row label={t('shell.export.gifLong')} id="ex-gif-long"><select className={select} id="ex-gif-long" value={opts.gifLong || 480} onChange={(e) => patch({ gifLong: Number(e.target.value) })}>{GIF_LONG.map((v) => <option key={v}>{v}</option>)}</select></Row>
                <Row label={t('shell.export.gifFps')} id="ex-gif-fps"><select className={select} id="ex-gif-fps" value={opts.gifFps ?? 12} onChange={(e) => patch({ gifFps: Number(e.target.value) })}>{GIF_FPS.map((v) => <option key={v}>{v}</option>)}</select></Row>
                {frameFields}
                {secs > 60 && !invalid && <p className="m-0 text-cap text-warn">{t('shell.export.gifLarge')}</p>}
                {!ranges && <Hint>{t('shell.export.gifAll', { len: usDuration(dur) })}</Hint>}
              </>
            ) : kind === 'project' ? (
              <>
                <h3 className="m-0 mt-2 border-t border-line pt-4 text-body font-semibold">{t('shell.export.projectHead')}</h3>
                <Row label={t('shell.export.fieldNle')} id="ex-nle">
                  <select id="ex-nle" value={nle} onChange={(e) => { setNle(e.target.value as Nle); setPicked(null); }} className={select}>
                    {nles.map((n) => <option key={n.value} value={n.value}>{t(n.label)}</option>)}
                  </select>
                </Row>
                <Row label={t('shell.export.fieldFps')} id="ex-nle-fps"><select id="ex-nle-fps" className={select} value={opts.draftFps ?? ''} onChange={(e) => patch({ draftFps: Number(e.target.value) || '' })}>
                  <option value="">{t('shell.export.follow')}</option>{DRAFT_FPS.map((v) => <option key={v}>{v}</option>)}
                </select></Row>
                {render && (nle === 'premiere' || nle === 'otio') && <Row label={t('shell.export.nlePng')} id="ex-nle-alpha"><select id="ex-nle-alpha" className={select} value={opts.png ? 'png' : 'prores'} onChange={(e) => patch({ png: e.target.value === 'png' })}><option value="prores">ProRes 4444</option><option value="png">PNG MOV</option></select></Row>}
                {tls.length > 1 && nle !== 'otio' && <Check2 on={!!opts.draftTimelines} onChange={(v) => patch({ draftTimelines: v })}>{t('shell.export.allTl')}</Check2>}
                <Check2 on={!!opts.draftStems} onChange={(v) => patch({ draftStems: v })}>{t('shell.export.nleStems')}</Check2>
                  <div className="flex flex-col gap-2" data-testid="nle-extras">
                    <Check2 on={render} onChange={setRender}>{t('shell.export.render')}</Check2>
                    <Hint>{t('shell.export.renderHint')}</Hint>
                    <Check2 on={collect} onChange={setCollect}>{t('shell.export.collect')}</Check2>
                    <Hint>{nle === 'jianying' ? t('shell.export.jinHint') : t('shell.export.collectHint', { name: output.split('/').pop()!.replace(/\.[^.]+$/, '') })}</Hint>
                  </div>
                <Hint>{[t(nleOf.how), ...(nle === 'jianying' || collect ? [] : [t('shell.export.relink')]), t('shell.export.moreLeft')].join(sp)}</Hint>
              </>
            ) : (
              <>
                <h3 className="m-0 mt-2 border-t border-line pt-4 text-body font-semibold">{t('shell.export.audioHead')}</h3>
                <Row label={t('shell.export.fieldFormat')} id="ex-aud">
                  <select id="ex-aud" value={audioFmt} onChange={(e) => { setAudioFmt(e.target.value as 'm4a' | 'mp3' | 'wav'); setPicked(null); }} className={select}>
                    <option value="m4a">{t('shell.export.aud.m4a')}</option>
                    <option value="mp3">{t('shell.export.aud.mp3')}</option>
                    <option value="wav">{t('shell.export.aud.wav')}</option>
                  </select>
                </Row>
                {loudnessField}
                <Check2 on={!!opts.stems} onChange={(v) => { setPicked(null); patch({ stems: v }); }}>{t('shell.export.stems')}</Check2>
              </>
            )}

            {invalid && <p role="alert" className="m-0 text-err-text">{invalid}</p>}
            {trouble ? <p role="alert" className="m-0 text-err-text">{trouble}</p> : null}
            <div className="sticky -bottom-6 flex flex-wrap items-center gap-2 border-t border-line bg-raised py-3">
              <span className="mr-auto text-cap text-muted">{kind === 'video' ? t(huge ? 'shell.export.estMax' : 'shell.export.estAbout', { dims: `${size.width}×${size.height}`, bytes: bytes(estimate) }) : ''}</span>
              <Btn onClick={onClose}>{t('shell.export.cancel')}</Btn>
              <Btn tone="primary" type="submit" className="px-5" disabled={!!invalid || busy || !loaded || (!dir && !picked)}>{t('shell.export.go')}</Btn>
            </div>
          </form>
        )}
        </div>
      </div>
    </Dialog>
  );
}
