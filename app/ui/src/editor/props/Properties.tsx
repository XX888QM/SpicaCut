import * as React from 'react';
import { FlipHorizontal2, FlipVertical2, Lock, Play } from 'lucide-react';
import { clipEnd, clipLen, findClip, frameUs, selKind, type SelKind } from '../geom';
import { judgeMask, useEd, useStore, type FeatureNote } from '../store';
import type { Clip, EditorBackend, Op, Project, Track, Us, Voice } from '../types';
import { Check, KeyBtns, PairRow, Row, Section, Seg, SliderRow, tabKeys, Toggle } from './controls';
import { forcedTab, recall, remember } from './tabMemory';
import { CurveEditor, PRESETS, type Pts } from './CurveEditor';
import { CompareBtn, CurvesPage, HslPage, WheelsPage, useDragWrite } from './Color';
import { AlignFit, CanvasRatio, CropRatio, MultiNote, TimeRows, type MoreCtx } from './More';
import { ClipLook, clipLookPaths } from './ClipLook';
import { ChangeVoice } from './ChangeVoice';
import { TemplateWords } from './TemplatePage';
import { fanOut } from './batch';
import { paintColor, type CoreTextStyle, type Paint } from './coreStyle';
import { FontPicker as FontSelect } from './FontPicker';
import { LIB } from './library.gen';
import { PresetTools } from './Presets';
import { libName } from './libName';
import { charAt, count, heightOfY, LANGS, MIXED, placeAt, placeOf, PLACES, runValue, shiftRuns, spokenLines, styleRuns, yOfHeight, type Place, type Run, type RunKey } from './captionText';
import { beatOps } from '../timeline/bits';
import { CueRows, CueWords } from './CueRows';
import { keyframeOps } from './keyframes';
import { CaptionLookTools } from './CaptionLooks';
import { t as tx, useLang, useT, type Key } from '../../i18n/index.ts';


const get = (o: unknown, path: string): unknown => path.split('/').slice(1).reduce<unknown>((x, k) => (x == null ? undefined : (x as Record<string, unknown>)[k]), o);

interface Target { clip: Clip; track: Track; onTrack?: boolean }
const read = (t: Target, path: string) => get(t.onTrack ? t.track : t.clip, path);
const write = (t: Target, path: string, value: unknown): Op => (t.onTrack ? { op: 'set_track', track: t.track.id, path, value } : { op: 'set', clip: t.clip.id, path, value });
const removeTransition = (clip: string) => ({ op: 'remove_transition', clip }) as unknown as Op;

type Fmt = { to: (v: number) => number; from: (ui: number) => number };
const pct: Fmt = { to: (v) => v * 100, from: (u) => +(u / 100).toFixed(4) };
const sec: Fmt = { to: (v) => v / 1e6, from: (u) => Math.round(u * 1e6) };
const db: Fmt = { to: (v) => (v <= 0.001 ? -60 : 20 * Math.log10(v)), from: (u) => (u <= -60 ? 0 : +Math.pow(10, u / 20).toFixed(4)) };
const lenS = (c: Clip) => +((clipEnd(c) - c.start) / 1e6).toFixed(1);

type Field =
  | { t: 'slider'; label: Key; path: string; also?: string[]; prop?: string; alsoProps?: string[]; min: number; max: number; step?: number; unit?: string; def: number; fmt?: Fmt;
      maxOf?: (t: Target) => number;
      narrow?: Key }
  | { t: 'pair'; label: Key; paths: [string, string]; props?: [string, string]; names: [string, string]; def: [number, number] }
  | { t: 'toggle'; label: Key; path: string; def: boolean }
  | { t: 'select'; label: Key; path: string; def: string | null; options: [string | null, Key][] }
  | { t: 'color'; label: Key; path: string; def: string; paint?: boolean }
  | { t: 'font'; label: Key; path: string; def: string };

interface Sec {
  id: string; title: Key; fields?: Field[];
  enable?: { path: string; on: unknown; off: unknown };
  effect?: string;
  run?: { name: string; label: Key; ready: (t: Target) => boolean };
  hint?: Key;
  needs?: string;
  whole?: string;
  off?: (t: Target) => string | null;
  toggle?: (c: Ctx) => { on: boolean; set: (on: boolean) => void };
  custom?: (c: Ctx) => React.ReactNode;
  paths?: [string, unknown][];
  closed?: boolean;
  avail?: (b: EditorBackend) => boolean;
  groups?: [Key | '', string[]][];
  faceFree?: string[];
  presets?: [Key, Record<string, number>][];
}

interface Ctx { t: Target; apply: (ops: Op[]) => void; project: Project; playhead: Us;
  drag?: { move: (ops: Op[]) => void; end: (ops: Op[]) => void };
  rawDrag?: MoreCtx['drag']; raw?: (ops: Op[]) => void; many?: { clip: Clip; track: Track }[];
   fan?: (ops: Op[]) => Op[] }
const more = (c: Ctx): MoreCtx => ({ t: c.t, apply: c.apply, drag: c.drag, raw: c.raw ?? c.apply, project: c.project, playhead: c.playhead, many: c.many ?? [c.t] });


const T = '/visual/transform';
const CROP_SIDES = ['left', 'top', 'right', 'bottom'] as const;
const BLEND_LABEL: Record<string, Key> = { normal: 'editor.blend.normal', multiply: 'editor.blend.multiply', screen: 'editor.blend.screen', overlay: 'editor.blend.overlay', darken: 'editor.blend.darken', lighten: 'editor.blend.lighten', color_dodge: 'editor.blend.colorDodge', color_burn: 'editor.blend.colorBurn', hard_light: 'editor.blend.hardLight', soft_light: 'editor.blend.softLight', difference: 'editor.blend.difference', exclusion: 'editor.blend.exclusion', add: 'editor.blend.add', hue: 'editor.blend.hue', saturation: 'editor.blend.saturation', color: 'editor.blend.color', luminosity: 'editor.blend.luminosity' };
const BASIC: Sec[] = [
  { id: 'transform', title: 'editor.props.transform', fields: [
    { t: 'slider', label: 'editor.props.scale', path: `${T}/scale_x`, also: [`${T}/scale_y`], prop: 'scale_x', alsoProps: ['scale_y'], min: 1, max: 500, unit: '%', def: 1, fmt: pct },
    { t: 'pair', label: 'editor.props.position', paths: [`${T}/x`, `${T}/y`], props: ['x', 'y'], names: ['X', 'Y'], def: [0, 0] },
    { t: 'slider', label: 'editor.props.rotation', path: `${T}/rotation`, prop: 'rotation', min: -180, max: 180, unit: '°', def: 0 },
  ], custom: (c) => (
    <>
      <Row label={tx('editor.props.mirror')}>
        <button type="button" className="ed-chip" aria-pressed={!!read(c.t, `${T}/flip_h`)} onClick={() => c.apply([{ op: 'mirror', clip: c.t.clip.id }])}><FlipHorizontal2 size={13} />{tx('editor.props.flipH')}</button>
        <button type="button" className="ed-chip" aria-pressed={!!read(c.t, `${T}/flip_v`)} onClick={() => c.apply([{ op: 'mirror', clip: c.t.clip.id, vertical: true }])}><FlipVertical2 size={13} />{tx('editor.props.flipV')}</button>
      </Row>
      <AlignFit {...more(c)} />
    </>
  ), paths: [[`${T}/flip_h`, false], [`${T}/flip_v`, false]] },
  { id: 'crop', title: 'editor.props.crop', whole: '/visual/crop', fields: CROP_SIDES.map((side, i): Field => ({
    t: 'slider', label: (['editor.props.cropLeft', 'editor.props.cropTop', 'editor.props.cropRight', 'editor.props.cropBottom'] as const)[i]!, path: `/visual/crop/${side}`, prop: `crop_${side}`, min: 0, max: 90, unit: '%', def: 0, fmt: pct,
    narrow: 'editor.props.cropNarrow',
    maxOf: (t) => Math.max(0, Math.min(90, Math.floor(95 - 100 * Number(read(t, `/visual/crop/${CROP_SIDES[(i + 2) % 4]}`) ?? 0)))),
  })), custom: (c) => <CropRatio {...more(c)} drag={c.rawDrag} /> },
  { id: 'look', title: 'editor.props.look', fields: [
    { t: 'slider', label: 'editor.props.opacity', path: '/visual/opacity', prop: 'opacity', min: 0, max: 100, unit: '%', def: 1, fmt: pct },
    { t: 'slider', label: 'editor.props.corner', path: '/visual/corner_radius', min: 0, max: 50, unit: '%', def: 0, fmt: pct },
    { t: 'slider', label: 'editor.props.blur', path: '/visual/adjust/blur', prop: 'blur', min: 0, max: 40, unit: 'px', def: 0 },
    { t: 'select', label: 'editor.props.blend', path: '/visual/blend', def: 'normal', options: LIB.enums.blend!.map((b) => [b, BLEND_LABEL[b] ?? (b as Key)]) },
  ] },
  { id: 'clip-look', title: 'editor.clipLook.title', closed: true, custom: (c) => <ClipLook {...more(c)} />, paths: clipLookPaths },
];
const CUTOUT: Sec[] = [{ id: 'smart', title: 'editor.props.smartCutout', effect: 'cutout', hint: 'editor.props.smartCutoutHint',
  run: { name: 'yunxin.pic-cutout', label: 'editor.props.smartCutout', ready: (t) => mattes(t.clip).length > 0 }, custom: ({ t }) => <CutoutTools clip={t.clip} locked={!!t.track.locked} /> }, { id: 'chroma', title: 'editor.props.chroma', effect: 'chroma_key', hint: 'editor.props.chromaHint' }];
const BEAUTY_PRESETS: [Key, Record<string, number>][] = [
  ['editor.beauty.natural', { smooth: 0.28, blemish: 0.15, highlights: 0.15, whiten: 0.1, even: 0.2, dark_circles: 0.25, detail: 0.12 }],
  ['editor.beauty.portrait', { smooth: 0.4, whiten: 0.16, rosy: 0.1, even: 0.25, dark_circles: 0.35, eye_bright: 0.15, teeth: 0.2, slim: 0.12 }],
  ['editor.beauty.makeup', { smooth: 0.25, whiten: 0.1, lip: 0.45, blush: 0.3, shadow: 0.25 }],
];
const BEAUTY: Sec[] = [{ id: 'beauty', title: 'editor.beauty.title', effect: 'beauty', hint: 'editor.beauty.hint',
  groups: [['editor.beauty.skin', ['smooth', 'texture', 'blemish', 'even', 'highlights', 'whiten', 'warm', 'rosy', 'detail', 'sharpen']], ['editor.beauty.eyes', ['dark_circles', 'eye_bright', 'teeth']], ['editor.beauty.makeupGroup', ['lip', 'lip_rgb', 'blush', 'blush_rgb', 'shadow', 'shadow_rgb']]],
  faceFree: ['smooth', 'whiten', 'sharpen'], presets: BEAUTY_PRESETS, custom: ({ t }) => <FaceTools clip={t.clip} /> }];
const RESHAPE: Sec = { id: 'reshape', title: 'editor.beauty.reshape', effect: 'reshape', hint: 'editor.beauty.reshapeHint',
  groups: [['', ['slim', 'jaw', 'chin', 'eyes', 'nose']]],
  run: { name: 'yunxin.pic-reshape', label: 'editor.beauty.detect', ready: (t) => !!faceFile(t.clip) }, custom: ({ t }) => <ReshapeTools clip={t.clip} /> };
const MASK_SHAPE: Record<string, Key> = { linear: 'editor.mask.linear', mirror: 'editor.mask.mirror', ellipse: 'editor.mask.ellipse', rect: 'editor.mask.rect', star: 'editor.mask.star', heart: 'editor.mask.heart' };
const M = '/visual/mask';
const MASK_DEF = { shape: 'ellipse', x: 0, y: 0, w: 0.5, h: 0.5, rotation: 0, feather: 0, radius: 0, invert: false };
const MASK: Sec[] = [
  { id: 'mask_shape', title: 'editor.mask.shape', custom: ({ t, apply }) => {
    const m = read(t, M) as typeof MASK_DEF | null | undefined;
    return (
      <div className="ed-grid ed-grid-4">
        {[null, ...LIB.enums.mask_shape!].map((shape) => (
          <button key={shape ?? 'none'} type="button" className="ed-tile" aria-pressed={(m?.shape ?? null) === shape}
            onClick={() => apply([write(t, M, shape ? { ...(m ?? MASK_DEF), shape } : null)])}>
            <i className={`ed-mask-ico ed-mask-${shape ?? 'none'}`} />{shape ? tx(MASK_SHAPE[shape] ?? (shape as Key)) : tx('editor.props.none')}
          </button>
        ))}
      </div>
    );
  }, paths: [[M, null]] },
  { id: 'mask_params', title: 'editor.mask.params', needs: M, fields: [
    { t: 'slider', label: 'editor.mask.x', path: `${M}/x`, prop: 'mask_x', min: -100, max: 100, unit: '%', def: 0, fmt: pct },
    { t: 'slider', label: 'editor.mask.y', path: `${M}/y`, prop: 'mask_y', min: -100, max: 100, unit: '%', def: 0, fmt: pct },
    { t: 'slider', label: 'editor.mask.w', path: `${M}/w`, prop: 'mask_w', min: 1, max: 200, unit: '%', def: 0.5, fmt: pct },
    { t: 'slider', label: 'editor.mask.h', path: `${M}/h`, prop: 'mask_h', min: 1, max: 200, unit: '%', def: 0.5, fmt: pct },
    { t: 'slider', label: 'editor.props.rotation', path: `${M}/rotation`, prop: 'mask_rotation', min: -180, max: 180, unit: '°', def: 0 },
    { t: 'slider', label: 'editor.mask.feather', path: `${M}/feather`, prop: 'mask_feather', min: 0, max: 100, unit: '%', def: 0, fmt: pct },
    { t: 'slider', label: 'editor.mask.radius', path: `${M}/radius`, min: 0, max: 100, unit: '%', def: 0, fmt: pct },
    { t: 'toggle', label: 'editor.mask.invert', path: `${M}/invert`, def: false },
  ] },
  { id: 'mask-stroke', title: 'editor.clipLook.maskStroke', needs: M, custom: (c) => <ClipLook {...more(c)} maskStroke />, paths: [['/visual/mask_stroke', null]] },
];
const MOSAIC: Sec[] = [{ id: 'mosaic', title: 'editor.props.mosaic', paths: [], custom: ({ t }) => <MaskTools clip={t.clip} /> }];
const STEADY: Sec = { id: 'steady', title: 'editor.props.steady', paths: [], custom: ({ t }) => (
  <FeatureTools clip={t.clip} name="yunxin.motion-edit" noteKey={`steady:${t.clip.id}`} items={[
    [tx('editor.props.steadyLight'), { clip: t.clip.id, steady: 'least' }, tx('editor.props.steadyRun')], [tx('editor.props.steadyNormal'), { clip: t.clip.id, steady: 'normal' }, tx('editor.props.steadyRun')], [tx('editor.props.steadyMost'), { clip: t.clip.id, steady: 'most' }, tx('editor.props.steadyRun')], [tx('editor.props.steadyOff'), { clip: t.clip.id, steady: 'off' }, tx('editor.props.steadyOffRun')],
  ]} />
) };
function Smooth({ clip, slow }: { clip: Clip; slow: boolean }) {
  const saved = useEd((s) => s.project?.meta?.interpolated);
  let active = false;
  try { active = !!saved && clip.source.type === 'video' && !!JSON.parse(saved)?.[clip.source.path]; } catch {  }
  if (!slow && !active) return null;
  const items: [string, Record<string, unknown>, string][] = slow ? [
    [tx('editor.props.smoothBlend'), { clip: clip.id, smooth: 'blend' }, tx('editor.props.smoothRun')],
    [tx('editor.props.smoothFlow'), { clip: clip.id, smooth: 'flow' }, tx('editor.props.smoothRun')],
  ] : [];
  if (active) items.push([tx('editor.props.smoothOff'), { clip: clip.id, smooth: 'off' }, tx('editor.props.smoothOff')]);
  return <Section title={tx('editor.props.smooth')} id="smooth" defaultOpen={false}>
    <FeatureTools clip={clip} name="yunxin.motion-edit" noteKey={`smooth:${clip.id}`} items={items} />
  </Section>;
}
const voiceModes = (): [string, string][] => LIB.voices.map((v) => [v.id, libName(v)]);
const VOICE_FX: Sec[] = [
  { id: 'denoise', title: 'editor.audio.denoise', paths: [], custom: ({ t }) => <Denoise clip={t.clip} /> },
  { id: 'enhance', title: 'editor.audio.enhanceTitle', paths: [], custom: ({ t }) => <><Enhance key={t.clip.id} clip={t.clip} /><ChangeVoice key={`change-${t.clip.id}`} clip={t.clip} /></> },
  { id: 'split', title: 'editor.audio.split', paths: [], custom: ({ t }) => <FeatureTools clip={t.clip} name="yunxin.voice" noteKey={`split:${t.clip.id}`} items={[[tx('editor.audio.vocals'), { clips: [t.clip.id], mode: 'vocals' }, tx('editor.audio.vocalsRun')], [tx('editor.audio.noVocals'), { clips: [t.clip.id], mode: 'accompaniment' }, tx('editor.audio.noVocalsRun')]]} /> },
  { id: 'voice', title: 'editor.audio.voice', paths: [], closed: true, custom: ({ t }) => <VoiceFx clip={t.clip} /> },
];
function Denoise({ clip }: { clip: Clip }) {
  const tx = useT();
  const tr = useTry(clip, 'denoise');
  return (
    <>
      <FeatureTools clip={clip} name="yunxin.voice" noteKey={`denoise:${clip.id}`} items={[[tx('editor.audio.removeNoise'), { clips: [clip.id], mode: 'denoise' }, tx('editor.audio.denoiseRun')], [tx('editor.audio.restore'), { clips: [clip.id], mode: 'off' }, tx('editor.audio.restoreRun')]]} />
      <div className="ed-try-row">{tr.btn('denoise', tx('editor.audio.denoised'))}{tr.btn('off', tx('editor.audio.original'))}</div>
      {tr.player}
    </>
  );
}
function VoiceFx({ clip }: { clip: Clip }) {
  const tx = useT();
  const tr = useTry(clip, 'voice');
  const modes = voiceModes();
  return (
    <>
      <FeatureTools clip={clip} name="yunxin.voice" noteKey={`voice:${clip.id}`} grid items={modes.map(([mode, label]) => [label, { clips: [clip.id], mode }, tx('editor.audio.voiceRun', { name: label })])}
        side={(i) => tr.btn(modes[i]![0], modes[i]![1], undefined, true)} />
      {tr.player}
    </>
  );
}
function Enhance({ clip }: { clip: Clip }) {
  const cur = (clip.audio as { voice?: string } | undefined)?.voice ?? '';
  const on = /^enhance(:\d+)?$/.test(cur);
  const now = on ? Number(cur.split(':')[1] ?? 100) : 100;
  const [amt, setAmt] = React.useState(now);
  const tx = useT();
  const tr = useTry(clip, 'enhance');
  const amount = amt / 100;
  return (
    <>
      <p className="ed-hint">{tx('editor.audio.enhanceHint')}{on ? tx('editor.audio.enhanceOn', { n: now }) : ''}</p>
      <SliderRow label={tx('editor.audio.strength')} value={amt} min={1} max={100} unit="%" onCommit={setAmt} />
      <FeatureTools clip={clip} name="yunxin.voice-enhance" noteKey={`enhance:${clip.id}`}
        items={[[on ? (amt === now ? tx('editor.audio.again') : tx('editor.audio.changeTo', { n: amt })) : tx('editor.audio.enhance'), { clips: [clip.id], ...(amt !== 100 ? { amount } : {}) }, tx('editor.audio.enhanceTitle')], ...(on ? [[tx('editor.props.remove'), { clips: [clip.id], off: true }, tx('editor.audio.enhanceOff')] as [string, Record<string, unknown>, string]] : [])]} />
      <div className="ed-try-row">{tr.btn('enhance', tx('editor.audio.tryEnhance', { n: amt }), amount)}{tr.btn('off', tx('editor.audio.original'))}</div>
      {tr.player}
    </>
  );
}
function Beats({ clip }: { clip: Clip }) {
  const [bpm, setBpm] = React.useState(0);
  const tx = useT();
  const hint = bpm ? { bpm } : {};
  const store = useStore();
  const project = useEd((s) => s.project), now = useEd((s) => s.playhead);
  const actions = [['add', 'editor.audio.beatAdd'], ['remove', 'editor.audio.beatRemove'], ['clear', 'editor.audio.beatClear']] as const;
  return (
    <>
      <FeatureTools clip={clip} name="yunxin.beats" noteKey={`beats:${clip.id}`} items={[[tx('editor.audio.beat1'), { clip: clip.id, every: 1, ...hint }, tx('editor.audio.beatsRun')], [tx('editor.audio.beat2'), { clip: clip.id, every: 2, ...hint }, tx('editor.audio.beatsRun')], [tx('editor.audio.beat4'), { clip: clip.id, every: 4, ...hint }, tx('editor.audio.beatsRun')]]} />
      <SliderRow label={tx('editor.audio.bpm')} value={bpm} min={0} max={300} unit={tx('editor.audio.bpmUnit')} onCommit={setBpm} />
      <p className="ed-hint">{tx('editor.audio.bpmHint')}</p>
      <div className="ed-feat-row">{actions.map(([action, key]) => {
        const ops = project && !findClip(project, clip.id)?.track.locked ? beatOps(project, clip, action, now) : [];
        return <button key={action} type="button" className="ed-chip" disabled={!ops.length} data-beat={action} onClick={() => void store.apply(ops)}>{tx(key)}</button>;
      })}</div>
    </>
  );
}
const BEATS: Sec = { id: 'beats', title: 'editor.audio.beats', paths: [], custom: ({ t }) => <Beats key={t.clip.id} clip={t.clip} /> };
const DUCK_SPEAK = -17, DUCK_BETWEEN = -10;
function Duck({ clip }: { clip: Clip }) {
  const [speak, setSpeak] = React.useState(DUCK_SPEAK);
  const [between, setBetween] = React.useState(DUCK_BETWEEN);
  const tx = useT();
  const levels = { ...(speak !== DUCK_SPEAK ? { speak } : {}), ...(between !== DUCK_BETWEEN ? { between } : {}) };
  return (
    <>
      <SliderRow label={tx('editor.audio.speak')} value={speak} min={-60} max={0} unit="dB" onCommit={setSpeak} />
      <SliderRow label={tx('editor.audio.between')} value={between} min={-60} max={0} unit="dB" onCommit={setBetween} />
      <FeatureTools clip={clip} name="yunxin.duck" noteKey={`duck:${clip.id}`} items={[[tx('editor.audio.duckOn'), { clips: [clip.id], ...levels }, tx('editor.audio.duckRun')], [tx('editor.audio.duckOff'), { clips: [clip.id], off: true }, tx('editor.audio.duckOffRun')]]} />
      <p className="ed-hint">{tx('editor.audio.duckHint')}</p>
    </>
  );
}
const DUCK: Sec = { id: 'duck', title: 'editor.audio.duck', paths: [], custom: ({ t }) => <Duck key={t.clip.id} clip={t.clip} /> };
function Even({ clip }: { clip: Clip }) {
  const sel = useEd((s) => s.selection);
  const tx = useT();
  const clips = sel.includes(clip.id) ? sel : [clip.id];
  const [target, setTarget] = React.useState(-14);
  return <>
    <Row label={tx('editor.audio.evenTarget')}><Seg label={tx('editor.audio.evenTarget')} value={target} options={[[-14, '−14 LUFS'], [-16, '−16 LUFS']]} onChange={setTarget} /></Row>
    <FeatureTools clip={clip} name="yunxin.even" noteKey={`even:${clip.id}`} items={[
      [clips.length > 1 ? tx('editor.audio.evenMany', { n: clips.length }) : tx('editor.audio.evenOne'), target === -14 ? { clips } : { clips, target }, tx('editor.audio.evenRun')],
      [tx('editor.audio.evenAll'), { target }, tx('editor.audio.evenRun')],
    ]} />
  </>;
}
const EVEN: Sec = { id: 'even', title: 'editor.audio.even', paths: [], closed: true, custom: ({ t }) => <Even clip={t.clip} /> };
const AUDIO: Sec[] = [
  { id: 'audio', title: 'editor.audio.basic', fields: [
    { t: 'slider', label: 'editor.audio.volume', path: '/audio/volume', prop: 'volume', min: -60, max: 20, step: 0.1, unit: 'dB', def: 1, fmt: db },
    { t: 'slider', label: 'editor.audio.fadeIn', path: '/audio/fade_in', min: 0, max: 10, step: 0.1, unit: 's', def: 0, fmt: sec, maxOf: (t) => Math.min(10, lenS(t.clip)) },
    { t: 'slider', label: 'editor.audio.fadeOut', path: '/audio/fade_out', min: 0, max: 10, step: 0.1, unit: 's', def: 0, fmt: sec, maxOf: (t) => Math.min(10, lenS(t.clip)) },
  ] },
];
const ADJ: [string, Key][] = [['brightness', 'editor.adjust.brightness'], ['contrast', 'editor.adjust.contrast'], ['saturation', 'editor.adjust.saturation'], ['vibrance', 'editor.adjust.vibrance'], ['exposure', 'editor.adjust.exposure'], ['highlights', 'editor.adjust.highlights'], ['shadows', 'editor.adjust.shadows'], ['whites', 'editor.adjust.whites'], ['blacks', 'editor.adjust.blacks'], ['brilliance', 'editor.adjust.brilliance'], ['temperature', 'editor.adjust.temperature'], ['tint', 'editor.adjust.tint'], ['sharpen', 'editor.adjust.sharpen'], ['vignette', 'editor.adjust.vignette'], ['grain', 'editor.adjust.grain'], ['fade', 'editor.adjust.fade']];
const NO_KEYS = ['vibrance', 'whites', 'blacks', 'brilliance', 'fade'];
const FROM_ZERO = ['sharpen', 'vignette', 'grain', 'fade'];
const FILTER: Sec = { id: 'filter', title: 'editor.adjust.filter', paths: [['/visual/filter', null]], custom: ({ t, apply, drag, raw }) => {
  const layer = t.clip.source.type === 'effect';
  const f = read(t, '/visual/filter') as { name: string; intensity: number } | null | undefined;
  const groups = [...new Set(LIB.filters.map((x) => x.group_name ?? ''))];
  return (
    <>
      <Row label={tx('editor.adjust.filter')}>
        <select className="ed-select" aria-label={tx('editor.adjust.filter')} value={f?.name ?? ''} onChange={(e) => apply([write(t, '/visual/filter', e.target.value ? { name: e.target.value, intensity: f?.intensity ?? 1 } : null)])}>
          <option value="">{tx('editor.props.none')}</option>
          {groups.map((g) => { const items = LIB.filters.filter((x) => (x.group_name ?? '') === g); return <optgroup key={g} label={libName(items[0]!, 'group_name')}>{items.map((x) => <option key={x.id} value={x.id}>{libName(x)}</option>)}</optgroup>; })}
        </select>
      </Row>
      {f && !layer && <button type="button" className="ed-chip" data-testid="filter-layer" onClick={() => {
        const track = `t_filter_${Date.now().toString(36)}`;
        (raw ?? apply)([
          { op: 'add_track', kind: 'effect', id: track, name: tx('editor.adjust.layer') },
          { op: 'add_clip', track, clip: { name: tx('editor.adjust.layer'), start: t.clip.start, src_in: 0, src_out: clipLen(t.clip), source: { type: 'effect', name: 'filter_layer' }, visual: { filter: f } } } as Op,
          write(t, '/visual/filter', null),
        ]);
      }}>{tx('editor.adjust.layerMove')}</button>}
      {layer && <p className="ed-hint">{tx('editor.adjust.layerHint')}</p>}
      {f && <SliderRow label={tx('editor.adjust.filterStrength')} value={Math.round(f.intensity * 100)} min={0} max={100} unit="%" onLive={drag ? (v) => drag.move([write(t, '/visual/filter/intensity', v / 100)]) : undefined} onCommit={(v) => (drag ? drag.end : apply)([write(t, '/visual/filter/intensity', v / 100)])} />}
    </>
  );
} };
function LutRows({ t, apply }: Ctx) {
  const tx = useT();
  const store = useStore();
  const lut = read(t, '/visual/lut') as string | null | undefined;
  const pick = store.backend.pickFile;
  const choose = () => pick?.(['cube']).then((p) => p && apply([write(t, '/visual/lut', p)]), (e) => store.say(errOf(e)));
  return (
    <>
      <Row label={tx('editor.adjust.lutFile')}>{lut ? <code className="ed-color-hex" title={lut}>{lut.split('/').pop()}</code> : <span className="ed-hint">{tx('editor.adjust.noLut')}</span>}</Row>
      <Row label="">
        {pick ? <button type="button" className="ed-chip" onClick={choose}>{lut ? tx('editor.adjust.lutReplace') : tx('editor.adjust.lutImport')}</button> : <span className="ed-hint">{tx('editor.adjust.noPicker')}</span>}
        {lut && <button type="button" className="ed-chip" onClick={() => apply([write(t, '/visual/lut', null)])}>{tx('editor.props.remove')}</button>}
      </Row>
    </>
  );
}
const LUT: Sec = { id: 'lut', title: 'editor.adjust.lut', paths: [['/visual/lut', null]], closed: true, custom: (c) => <LutRows {...c} /> };
function ColorAuto({ t, project }: Ctx) {
  const [ask, setAsk] = React.useState(false);
  const tx = useT();
  const running = useEd((s) => s.running);
  const c = t.clip, key = `color:${c.id}`;
  const book = (project as Project & { meta?: Record<string, string> }).meta?.auto_color;
  const recs = (() => { try { return ((book ? JSON.parse(book) : {}).recs ?? []) as { src: string; values: Record<string, number> }[]; } catch { return []; } })();
  const mine = recs.find((g) => g.src === (c.source as { path?: string }).path);
  const adj = (read(t, '/visual/adjust') ?? {}) as Record<string, unknown>;
  const at = (k: string) => (typeof adj[k] === 'number' ? (adj[k] as number) : 0);
  const ours = !!mine && Object.entries(mine.values).every(([k, v]) => Math.abs(at(k) - v) < 1e-9);
  const touched = !ours && (Object.keys(adj).some((k) => k !== 'blur' && at(k) !== 0) ||  Object.keys(c.keyframes ?? {}).some((k) => ADJ.some(([a]) => a === k)));
  const go: [string, Record<string, unknown>, string][] = [[mine ? tx('editor.adjust.autoAgain') : tx('editor.adjust.auto'), { clips: [c.id] }, tx('editor.adjust.auto')], ...(mine ? [[tx('editor.adjust.autoUndo'), { clips: [c.id], off: true }, tx('editor.adjust.autoOff')] as [string, Record<string, unknown>, string]] : [])];
  React.useEffect(() => { if (!touched) setAsk(false); }, [touched]);
  return (
    <>
      <p className="ed-hint">{tx('editor.adjust.autoHint')}</p>
      {touched && !ask && <div className="ed-feat-row"><button type="button" className="ed-chip" data-testid="color-ask" disabled={!!running} onClick={() => setAsk(true)}>{mine ? tx('editor.adjust.autoAgain') : tx('editor.adjust.auto')}</button></div>}
      {touched && ask ? (
        <div className="ed-note" data-tone="warn" role="alert" data-testid="color-confirm">
          <b>{tx('editor.adjust.autoTouched')}</b>
          <p>{tx('editor.adjust.autoAsk')}</p>
          <FeatureTools clip={c} name="yunxin.color-auto" noteKey={key} items={[[tx('editor.adjust.autoForce'), { clips: [c.id], force: true }, tx('editor.adjust.auto')]]} />
          <button type="button" className="ed-chip" onClick={() => setAsk(false)}>{tx('editor.preset.cancel')}</button>
        </div>
      ) : <FeatureTools clip={c} name="yunxin.color-auto" noteKey={key} items={touched ? go.slice(1) : go} />}
    </>
  );
}
const LOOK_LIST = LIB.looks;
function LookTools({ t }: Ctx) {
  const tx = useT();
  const f = read(t, '/visual/filter') as { name: string } | null | undefined;
  const cur = LOOK_LIST.find((l) => l.id === f?.name);
  const was = f && !cur ? LIB.filters.find((x) => x.id === f.name) : undefined;
  const other = f && !cur ? (was ? libName(was) : f.name) : null;
  return (
    <>
      {other && <p className="ed-hint" data-testid="look-replaces">{tx('editor.adjust.lookReplaces', { name: other })}</p>}
      <FeatureTools clip={t.clip} name="yunxin.pic-look" noteKey={`look:${t.clip.id}`} grid on={cur ? libName(cur) : ''}
        items={[...LOOK_LIST.map((l): [string, Record<string, unknown>, string] => [libName(l), { name: l.id, clips: [t.clip.id] }, tx('editor.adjust.lookRun', { name: libName(l) })]),
          ...(cur ? [[tx('editor.adjust.lookOff'), { name: 'off', clips: [t.clip.id] }, tx('editor.adjust.lookOff')] as [string, Record<string, unknown>, string]] : [])]} />
    </>
  );
}
const AUTO_COLOR: Sec = { id: 'color_auto', title: 'editor.adjust.auto', paths: [], custom: (c) => <ColorAuto {...c} /> };
const LOOKS_ONE: Sec = { id: 'look_one', title: 'editor.adjust.looks', paths: [], custom: (c) => <LookTools {...c} /> };
const COMPARE: Sec = { id: 'compare', title: 'editor.adjust.compare', paths: [], avail: (b) => !!b.preview?.compare, custom: () => <CompareBtn /> };
const CSS_NAME: Record<string, Key> = { brightness: 'editor.adjust.brightness', contrast: 'editor.adjust.contrast', saturate: 'editor.adjust.saturation', 'hue-rotate': 'editor.adjust.hue', grayscale: 'editor.adjust.grayscale', invert: 'editor.adjust.invert', sepia: 'editor.adjust.sepia' };
const LEGACY: Sec = { id: 'legacy_filter', title: 'editor.adjust.legacy', paths: [], needs: '/visual/legacy_filter', custom: ({ t, apply }) => {
  const list = (read(t, '/visual/legacy_filter') ?? []) as [string, number][];
  return (
    <Row label="">
      <span className="ed-hint" data-testid="legacy-filter">{list.map(([n, v]) => `${CSS_NAME[n] ? tx(CSS_NAME[n]) : n} ${n === 'hue-rotate' ? `${v}°` : `×${v}`}`).join(tx('editor.preset.listSep'))}</span>
      <button type="button" className="ed-chip" onClick={() => apply([write(t, '/visual/legacy_filter', [])])}>{tx('editor.props.remove')}</button>
    </Row>
  );
} };
const ADJUST: Sec[] = [LEGACY, COMPARE, AUTO_COLOR, LOOKS_ONE, FILTER, LUT, { id: 'adjust', title: 'editor.adjust.basic', fields: ADJ.map(([k, label]): Field => ({ t: 'slider', label, path: `/visual/adjust/${k}`, prop: NO_KEYS.includes(k) ? undefined : k, min: FROM_ZERO.includes(k) ? 0 : -100, max: 100, def: 0, fmt: pct })) }];

const SLOT_TITLE = { in: 'editor.anim.in', out: 'editor.anim.out', loop: 'editor.anim.loop' } as const satisfies Record<string, Key>;
function animSec(which: 'in' | 'out' | 'loop', sticker: boolean, text = false, base = '/visual/anim'): Sec[] {
  const path = `${base}/${which}`;
  const list = LIB.animations.filter((a) => a.slot === which && (a.group === which || (sticker && a.group === 'sticker')));
  const own = text ? LIB.text_anims.filter((a) => a.slot === which).map((a) => ({ ...a, duration_ms: 1000 })) : [];
  return [{ id: `anim_${which}`, title: SLOT_TITLE[which], paths: [[path, null]], custom: ({ t, apply, drag }) => {
    const cur = read(t, path) as { name: string; duration: Us } | undefined | null;
    const max = Math.max(0.1, lenS(t.clip));
    const tile = (a: { id: string; name: string; duration_ms: number }) => (
      <button key={a.id} type="button" className="ed-tile" aria-pressed={cur?.name === a.id}
        onClick={() => apply([write(t, path, { name: a.id, duration: cur?.duration ?? Math.min(a.duration_ms * 1000, Math.round(max * 1e6)) })])}>
        <i className="ed-anim-ico" />{libName(a)}
      </button>
    );
    return (
      <>
        <div className="ed-grid ed-grid-4">
          <button type="button" className="ed-tile" aria-pressed={!cur} onClick={() => apply([write(t, path, null)])}><i className="ed-anim-ico" />{tx('editor.props.none')}</button>
          {list.map(tile)}
        </div>
        {own.length > 0 && <><p className="ed-hint">{tx('editor.anim.textOnly')}</p><div className="ed-grid ed-grid-4" data-testid={`text-anims-${which}`}>{own.map(tile)}</div></>}
        {cur && <SliderRow label={which === 'loop' ? tx('editor.anim.loopLen') : tx('editor.anim.duration')} value={Math.min(max, +(cur.duration / 1e6).toFixed(1))} min={0.1} max={max} step={0.1} unit="s" narrow={tx('editor.anim.durNarrow')}
          onLive={drag ? (v) => drag.move([write(t, path, { ...cur, duration: Math.round(v * 1e6) })]) : undefined} onCommit={(v) => (drag ? drag.end : apply)([write(t, path, { ...cur, duration: Math.round(v * 1e6) })])} />}
      </>
    );
  } }];
}

const S = '/source/style';
const ALIGN: [string, Key][] = [['left', 'editor.text.alignLeft'], ['center', 'editor.text.alignCenter'], ['right', 'editor.text.alignRight']];
const wordArtOf = (t: Target) => LIB.word_art.find((w) => w.id === read(t, '/source/word_art'));
function textStyle(base: string, caption: boolean): Sec[] {
  const off = caption ? undefined : (t: Target) => { const w = wordArtOf(t); return w ? libName(w) : null; };
  return [
    { id: 'font', title: 'editor.text.font', fields: [
      { t: 'font', label: 'editor.text.font', path: `${base}/font`, def: '' },
      { t: 'slider', label: 'editor.text.size', path: `${base}/size`, min: 8, max: 300, def: caption ? 56 : 64, narrow: 'editor.text.sizeNarrow' },
      { t: 'slider', label: 'editor.text.weight', path: `${base}/weight`, min: 100, max: 900, step: 100, def: caption ? 700 : 400 },
      { t: 'toggle', label: 'editor.text.italic', path: `${base}/italic`, def: false },
      { t: 'toggle', label: 'editor.text.underline', path: `${base}/underline`, def: false },
      { t: 'select', label: 'editor.text.align', path: `${base}/align`, def: 'center', options: ALIGN },
    ] },
    { id: 'fill', title: 'editor.text.fill', off, fields: [
      { t: 'color', label: 'editor.text.color', path: `${base}/fill`, def: '#FFFFFF', paint: true },
      { t: 'slider', label: 'editor.text.spacing', path: `${base}/letter_spacing`, min: -50, max: 200, unit: '%', def: 0, fmt: pct },
      { t: 'slider', label: 'editor.text.lineHeight', path: `${base}/line_height`, min: 0.5, max: 3, step: 0.05, unit: 'editor.text.times', def: 1.2, narrow: 'editor.text.lineNarrow' },
    ] },
    { id: 'stroke', title: 'editor.text.stroke', off, enable: { path: `${base}/strokes`, on: [{ color: '#000000', width: 0.08 }], off: [] }, fields: [
      { t: 'color', label: 'editor.text.color', path: `${base}/strokes/0/color`, def: '#000000' },
      { t: 'slider', label: 'editor.text.strokeWidth', path: `${base}/strokes/0/width`, min: 0, max: 50, unit: '%', def: 0.08, fmt: pct },
    ] },
    { id: 'shadow', title: 'editor.text.shadow', off, enable: { path: `${base}/shadows`, on: [{ color: '#000000B3', x: 0.03, y: 0.05, blur: 0.15 }], off: [] }, closed: true, fields: [
      { t: 'color', label: 'editor.text.color', path: `${base}/shadows/0/color`, def: '#000000' },
      { t: 'slider', label: 'editor.text.blur', path: `${base}/shadows/0/blur`, min: 0, max: 100, unit: '%', def: 0.15, fmt: pct },
      { t: 'slider', label: 'editor.text.offsetX', path: `${base}/shadows/0/x`, min: -50, max: 50, unit: '%', def: 0.03, fmt: pct },
      { t: 'slider', label: 'editor.text.offsetY', path: `${base}/shadows/0/y`, min: -50, max: 50, unit: '%', def: 0.05, fmt: pct },
    ] },
    { id: 'box', title: 'editor.text.box', off, enable: { path: `${base}/background`, on: { paint: { solid: '#000000' }, opacity: 0.6, radius: 0.15, pad_x: 0.3, pad_y: 0.12 }, off: null }, closed: true, fields: [
      { t: 'color', label: 'editor.text.color', path: `${base}/background/paint`, def: '#000000', paint: true },
      { t: 'slider', label: 'editor.props.opacity', path: `${base}/background/opacity`, min: 0, max: 100, unit: '%', def: 0.6, fmt: pct },
      { t: 'slider', label: 'editor.text.padX', path: `${base}/background/pad_x`, min: 0, max: 100, unit: '%', def: 0.3, fmt: pct },
      { t: 'slider', label: 'editor.text.padY', path: `${base}/background/pad_y`, min: 0, max: 100, unit: '%', def: 0.12, fmt: pct },
      { t: 'slider', label: 'editor.props.corner', path: `${base}/background/radius`, min: 0, max: 100, unit: '%', def: 0.15, fmt: pct },
    ] },
  ];
}
function detachArt(t: Target): Op[] {
  const art = wordArtOf(t)!, cur = (read(t, S) ?? {}) as Partial<CoreTextStyle>;
  const style = { ...art.style, size: cur.size ?? 64, font: cur.font || art.style.font, align: cur.align ?? art.style.align, vertical: !!cur.vertical,
    italic: art.style.italic || !!cur.italic, underline: art.style.underline || !!cur.underline, weight: Math.max(art.style.weight, (cur.weight ?? 0) > 400 ? cur.weight! : 0) };
  return [write(t, S, style), write(t, '/source/word_art', null)];
}
const ART_LOCK: Sec = { id: 'art_lock', title: 'editor.text.art', paths: [], needs: '/source/word_art', custom: ({ t, apply }) => (
  <>
    <p className="ed-hint">{tx('editor.text.artHint', { name: (() => { const w = wordArtOf(t); return w ? libName(w) : ''; })() })}</p>
    <button type="button" className="ed-chip" onClick={() => apply(detachArt(t))}>{tx('editor.text.detach')}</button>
  </>
) };
const TEXT_BODY: Sec = { id: 'text', title: 'editor.text.content', paths: [], custom: ({ t }) => <CueWords key={t.clip.id} clip={t.clip} track={t.track} /> };
function textOps(t: Target, v: string): Op[] {
  const runs = (read(t, '/source/runs') ?? []) as Run[];
  return [write(t, '/source/text', v), ...(runs.length ? [write(t, '/source/runs', shiftRuns(runs, String(read(t, '/source/text') ?? ''), v))] : [])];
}
const TEXT_RUNS: Sec = { id: 'text', title: 'editor.text.content', paths: [], custom: (c) => <TextAndRuns key={c.t.clip.id} {...c} /> };
const RUN_WEIGHTS: [number, Key][] = [[0, 'editor.runs.same'], [400, 'editor.runs.regular'], [700, 'editor.runs.bold'], [900, 'editor.runs.heavy']];
function TextAndRuns({ t, apply: batch, raw }: Ctx) {
  const apply = raw ?? batch;
  const tx = useT();
  const text = String(read(t, '/source/text') ?? '');
  const runs = (read(t, '/source/runs') ?? []) as Run[];
  const n = count(text);
  const [pick, setPick] = React.useState<[number, number] | null>(null);
  const range = pick && pick[0] < pick[1] && pick[1] <= n ? pick : null;
  const set = (patch: Partial<Record<RunKey, unknown>>) => range && apply([write(t, '/source/runs', styleRuns(runs, n, range[0], range[1], patch))]);
  const val = (k: RunKey) => (range ? runValue(runs, n, range[0], range[1], k) : undefined);
  const words = range ? [...text].slice(range[0], range[1]).join('').replace(/\s+/g, ' ') : '';
  const size = val('size'), weight = val('weight'), color = val('color'), font = val('font');
  const main = (read(t, S) ?? {}) as Partial<CoreTextStyle>;
  return (
    <>
      <TextBox value={text} disabled={t.track.locked} onCommit={(v) => apply(textOps(t, v))} onPick={(a, b) => setPick(a < b ? [a, b] : null)} />
      {range ? (
        <div className="ed-runs" data-testid="runs-picked">
          <p className="ed-hint">{tx('editor.runs.picked', { n: range[1] - range[0], text: words.length > 14 ? `${[...words].slice(0, 12).join('')}…` : words })}</p>
          <Row label={tx('editor.text.color')}>
            <input type="color" className="ed-color" aria-label={tx('editor.runs.color')} value={hex6(typeof color === 'string' ? color : paintColor(main.fill as Paint | undefined, '#FFFFFF'))} onChange={(e) => set({ color: e.target.value.toUpperCase() })} />
            {color !== undefined && <button type="button" className="ed-chip" onClick={() => set({ color: null })}>{tx('editor.runs.same')}</button>}
          </Row>
          <SliderRow label={tx('editor.runs.size')} value={typeof size === 'number' ? Math.round(size * 100) : 100} min={30} max={300} unit="%" narrow={tx('editor.runs.sizeNarrow')} onCommit={(v) => set({ size: Math.round(v) === 100 ? null : +(v / 100).toFixed(2) })} />
          <Row label={tx('editor.text.weight')}><Seg small label={tx('editor.runs.weight')} value={typeof weight === 'number' ? weight : weight === MIXED ? -1 : 0} options={RUN_WEIGHTS.map(([w, k]) => [w, tx(k)] as const)} onChange={(w) => set({ weight: w || null })} /></Row>
          <Row label={tx('editor.text.font')}><FontSelect value={typeof font === 'string' ? font : ''} onChange={(f) => set({ font: f || null })} preview={(f) => (range ? [write(t, '/source/runs', styleRuns(runs, n, range[0], range[1], { font: f || null }))] : [])} /></Row>
          <button type="button" className="ed-chip" onClick={() => setPick(null)}>{tx('editor.runs.whole')}</button>
        </div>
      ) : runs.length ? (
        <p className="ed-hint" data-testid="runs-apart">{tx('editor.runs.apart', { n: runs.reduce((k, r) => k + Math.min(r.to, n) - Math.min(r.from, n), 0) })}
          <button type="button" className="ed-chip" onClick={() => apply([write(t, '/source/runs', [])])}>{tx('editor.runs.clear')}</button></p>
      ) : <p className="ed-hint">{tx('editor.runs.hint')}</p>}
    </>
  );
}

export function Look({ s }: { s: Omit<CoreTextStyle, 'size'> }) {
  const p = s.fill as Paint;
  const img = 'solid' in p ? `linear-gradient(${p.solid},${p.solid})` : `linear-gradient(${p.linear.angle}deg,${p.linear.stops.map(([at, c]) => `${c} ${at * 100}%`).join(',')})`;
  const st = s.strokes?.[0], box = s.background;
  const b = <b style={{ backgroundImage: img, WebkitTextStroke: st ? `1px ${st.color}` : undefined, fontWeight: s.weight }}>{tx('editor.text.sample')}</b>;
  return box ? <span style={{ background: paintColor(box.paint), opacity: Math.max(0.5, box.opacity), borderRadius: 3, padding: '0 4px' }}>{b}</span> : b;
}
const ART: Sec[] = [{ id: 'word_art', title: 'editor.text.art', paths: [['/source/word_art', null]], custom: ({ t, apply }) => (
  <div className="ed-grid ed-grid-4">
    {[null, ...LIB.word_art].map((w) => (
      <button key={w?.id ?? 'none'} type="button" className="ed-tile ed-art" title={w ? libName(w, 'about') : undefined} aria-pressed={(read(t, '/source/word_art') ?? null) === (w?.id ?? null)} onClick={() => apply([write(t, '/source/word_art', w?.id ?? null)])}>
        {w ? <Look s={w.style} /> : <b>{tx('editor.text.sample')}</b>}{w ? libName(w) : tx('editor.props.none')}
      </button>
    ))}
  </div>
) }];

const CS = '/caption_style';
const MINE: Sec = { id: 'presets', title: 'editor.preset.defaultName', paths: [], closed: true, custom: ({ t }) => <PresetTools clip={t.clip} /> };
const LOOKS: Sec = { id: 'looks', title: 'editor.text.looks', paths: [], custom: ({ t, apply }) => {
  const cur = (read(t, `${CS}/text`) ?? {}) as Partial<CoreTextStyle>;
  const { size, ...rest } = cur;
  return (
    <>
    <CaptionLookTools track={t.track} clip={t.clip} cur={rest} same={sameValue} onPick={(style) => apply([write(t, `${CS}/text`, { ...style, size: size ?? 56 })])} />
    <div className="ed-grid ed-grid-3">
      {LIB.caption_looks.map((l) => (
        <button key={l.id} type="button" className="ed-tile ed-art" aria-pressed={sameValue(rest, l.style)} onClick={() => apply([write(t, `${CS}/text`, { ...l.style, size: size ?? 56 })])}>
          <Look s={l.style} />{libName(l)}
        </button>
      ))}
    </div>
    </>
  );
} };
const CAPTION_ART: Sec = { id: 'caption_art', title: 'editor.text.art', paths: [], custom: ({ t, apply }) => {
  const cur = (read(t, `${CS}/text`) ?? {}) as Partial<CoreTextStyle>;
  const { size, ...rest } = cur;
  return (
    <div className="ed-grid ed-grid-4" data-testid="caption-art">
      {LIB.word_art.map((w) => (
        <button key={w.id} type="button" className="ed-tile ed-art" title={libName(w, 'about')} aria-pressed={sameValue({ ...rest, font: '' }, { ...w.style, font: '' })}
          onClick={() => apply([write(t, `${CS}/text`, { ...w.style, size: size ?? 56, font: cur.font || w.style.font })])}>
          <Look s={w.style} />{libName(w)}
        </button>
      ))}
    </div>
  );
} };
const PLACE_LABEL: Record<Place, Key> = { top: 'editor.cap.top', middle: 'editor.cap.middle', bottom: 'editor.cap.bottom' };
const PLACE: Sec = { id: 'place', title: 'editor.cap.place', paths: [], custom: ({ t, apply, project }) => {
  const { width: w, height: h } = project.stage;
  const y = Number(read(t, `${CS}/transform/y`) ?? 0);
  const put = (v: number) => apply([write(t, `${CS}/transform/y`, v)]);
  return (
    <>
      <Row label={tx('editor.cap.place')}><Seg small label={tx('editor.cap.place')} value={placeOf(y, w, h) ?? ('' as Place)} options={PLACES.map((p) => [p, tx(PLACE_LABEL[p])] as const)} onChange={(p) => put(yOfHeight(placeAt(p, w, h) * 100, h))} /></Row>
      <SliderRow label={tx('editor.cap.height')} value={heightOfY(y, h)} min={0} max={100} step={0.5} unit="%" testid="caption-height" onCommit={(v) => put(yOfHeight(v, h))} />
    </>
  );
} };
const SECOND: Sec = { id: 'second', title: 'editor.cap.second', paths: [], custom: ({ t, apply }) => {
  if (!t.track.clips.some((c) => c.source.type === 'cue' && c.source.second)) return <p className="ed-hint">{tx('editor.cap.secondNone')}</p>;
  const main = (read(t, `${CS}/text`) ?? {}) as Partial<CoreTextStyle>;
  const own = read(t, `${CS}/second`) as Partial<CoreTextStyle> | null | undefined;
  const cur = { ...main, size: Math.round((main.size ?? 56) * 0.6), ...(own ?? {}) };
  const put = (patch: Partial<CoreTextStyle>) => apply([write(t, `${CS}/second`, { ...cur, ...patch })]);
  const c = paintColor(cur.fill as Paint | undefined, '#FFFFFF');
  return (
    <>
      <SliderRow label={tx('editor.text.size')} value={cur.size ?? 34} min={8} max={300} narrow={tx('editor.text.sizeNarrow')} testid="second-size" onCommit={(v) => put({ size: Math.round(v) })} />
      <Row label={tx('editor.text.color')}><input type="color" className="ed-color" aria-label={tx('editor.cap.secondColor')} value={hex6(c)} onChange={(e) => put({ fill: { solid: e.target.value.toUpperCase() } })} /><code className="ed-color-hex">{c}</code></Row>
      {own && <button type="button" className="ed-chip" onClick={() => apply([write(t, `${CS}/second`, null)])}>{tx('editor.cap.secondSame')}</button>}
    </>
  );
} };
const TWO: Sec = { id: 'two', title: 'editor.cap.two', paths: [], custom: ({ t }) => {
  const has = t.track.clips.some((c) => c.source.type === 'cue' && c.source.second);
  return <FeatureTools clip={t.clip} name="yunxin.talk-two" noteKey={`two:${t.track.id}`} items={[has ? [tx('editor.cap.twoOff'), { track: t.track.id, off: true }, tx('editor.cap.twoOff')] : [tx('editor.cap.twoAdd'), { track: t.track.id }, tx('editor.cap.twoAdd')]]} />;
} };
const KARAOKE_LABEL: Record<string, Key> = { sung: 'editor.text.karaokeSung', word: 'editor.text.karaokeWord', box: 'editor.text.karaokeBox', pop: 'editor.text.karaokePop',
  color: 'editor.text.karaokeColor', reveal: 'editor.text.karaokeReveal', fade: 'editor.text.karaokeFade', rise: 'editor.text.karaokeRise', pop_in: 'editor.text.karaokePopIn',
  blur: 'editor.text.karaokeBlur', grow: 'editor.text.karaokeGrow', bump: 'editor.text.karaokeBump', mark: 'editor.text.karaokeMark', underline: 'editor.text.karaokeUnderline' };
const KARAOKE: Sec = { id: 'karaoke', title: 'editor.text.karaoke', hint: 'editor.text.karaokeHint',
  enable: { path: `${CS}/highlight`, on: '#FFD400', off: null }, fields: [
    { t: 'color', label: 'editor.text.highlight', path: `${CS}/highlight`, def: '#FFD400' },
    { t: 'select', label: 'editor.text.karaokeHow', path: `${CS}/karaoke`, def: 'sung', options: LIB.enums.karaoke!.map((k) => [k, KARAOKE_LABEL[k] ?? (k as Key)]) },
  ] };

function ttsSec(): Sec[] {
  return [{ id: 'tts', title: 'editor.tts.title', paths: [], custom: ({ t, many }) => {
    const lines = spokenLines((many ?? [t]).map((x) => x.clip));
    return <VoicePanel key={JSON.stringify([lines.at, lines.text])} clip={t.clip} text0={lines.text} at={lines.at ?? t.clip.start} captions0={false} />;
  } }];
}
const DUB: Sec = { id: 'dub', title: 'editor.tts.dub', paths: [], closed: true, custom: ({ t, playhead }) => <VoicePanel key={t.clip.id} clip={t.clip} text0="" at={playhead} captions0 /> };

function SpeedNormal({ t, apply, drag }: Ctx) {
  const tx = useT();
  const s = t.clip.speed && 'constant' in t.clip.speed ? t.clip.speed.constant : 1;
  const len = (clipEnd(t.clip) - t.clip.start) / 1e6;
  const src = (t.clip.src_out - t.clip.src_in) / 1e6;
  const rate = (convert: (v: number) => number) => {
    const ops = (v: number): Op[] => [{ op: 'set_speed', clip: t.clip.id, speed: { constant: convert(v) } }];
    return { onLive: drag ? (v: number) => drag.move(ops(v)) : undefined, onCommit: (v: number) => (drag?.end ?? apply)(ops(v)) };
  };
  return (
    <>
      <SliderRow label={tx('editor.speed.rate')} value={s} min={0.1} max={100} step={0.01} unit="x" curve="log" testid="speed" {...rate((v) => +v.toFixed(2))} />
      <SliderRow label={tx('editor.speed.duration')} value={+len.toFixed(1)} min={Math.max(0.1, Math.ceil((src / 100) * 10) / 10)} max={Math.floor(+((src / 0.1) * 10).toFixed(6)) / 10} step={0.1} unit="s"
        {...rate((v) => +Math.min(100, Math.max(0.1, src / v)).toFixed(3))} />
      {t.clip.source.type === 'video' && <Smooth clip={t.clip} slow={s < 1} />}
    </>
  );
}
function SpeedCurve({ t, apply }: Ctx) {
  const tx = useT();
  const pts: Pts = t.clip.speed && 'curve' in t.clip.speed ? t.clip.speed.curve : [[0, 1], [1, 1]];
  const set = (curve: Pts) => apply([{ op: 'set_speed', clip: t.clip.id, speed: curve.length === 2 && curve.every((p) => p[1] === 1) ? { constant: 1 } : { curve } }]);
  const cur = PRESETS.find(([, p]) => JSON.stringify(p) === JSON.stringify(pts))?.[0] ?? 'editor.curve.custom';
  return (
    <>
      <div className="ed-grid ed-grid-3">
        {PRESETS.map(([name, p]) => <button key={name} type="button" className="ed-tile ed-tile-flat" aria-pressed={name === cur} onClick={() => set(p)}>{tx(name)}</button>)}
      </div>
      <CurveEditor value={pts} onCommit={set} />
      <p className="ed-hint" data-testid="curve-len">{tx('editor.speed.curveLen', { a: ((t.clip.src_out - t.clip.src_in) / 1e6).toFixed(1), b: ((clipEnd(t.clip) - t.clip.start) / 1e6).toFixed(1) })}</p>
      <p className="ed-hint">{tx('editor.speed.curveHint')}</p>
      {t.clip.source.type === 'video' && <Smooth clip={t.clip} slow />}
    </>
  );
}

const prevOf = (t: Target) => t.track.clips.find((c) => c !== t.clip && clipEnd(c) === t.clip.start);
function TransitionPage({ t, apply, drag }: Ctx) {
  const tx = useT();
  const prev = prevOf(t);
  if (!prev) return <p className="ed-hint">{tx('editor.trans.needPrev')}</p>;
  const tr = t.clip.transition;
  const max = Math.max(0.1, Math.min(clipLen(prev), clipLen(t.clip)) / 1e6);
  const transition = (kind: string, us: Us): Op[] => [{ op: 'add_transition', clip: t.clip.id, kind, duration: Math.max(1, Math.min(us, Math.floor(max * 1e6))) }];
  const put = (kind: string, us: Us) => (drag?.end ?? apply)(transition(kind, us));
  return (
    <Section title={tx('editor.trans.section')} id="transition">
      <Row label={tx('editor.trans.label')}>
        <select className="ed-select" aria-label={tx('editor.trans.label')} value={tr?.kind ?? ''} onChange={(e) => (e.target.value ? put(e.target.value, tr?.duration ?? (LIB.transitions.find((x) => x.id === e.target.value)?.duration_ms ?? 500) * 1000) : apply([removeTransition(t.clip.id)]))}>
          <option value="">{tx('editor.props.none')}</option>
          {LIB.transitions.map((x) => <option key={x.id} value={x.id}>{libName(x)}</option>)}
        </select>
      </Row>
      {tr && <SliderRow label={tx('editor.trans.duration')} value={Math.min(+(tr.duration / 1e6).toFixed(1), +max.toFixed(1))} min={0.1} max={+max.toFixed(1)} step={0.1} unit="s" onLive={drag ? (v) => drag.move(transition(tr.kind, Math.round(v * 1e6))) : undefined} onCommit={(v) => put(tr.kind, Math.round(v * 1e6))} />}
      {tr && <Row label={tx('editor.props.remove')}><button type="button" className="ed-chip" onClick={() => apply([removeTransition(t.clip.id)])}>{tx('editor.trans.remove')}</button></Row>}
    </Section>
  );
}

function EffectPage({ t, apply, drag }: Ctx) {
  const tx = useT();
  const src = t.clip.source as { type: 'effect'; name: string; params?: Record<string, number> };
  const fx = LIB.effects.find((e) => e.id === src.name);
  return (
    <Section title={tx('editor.fx.effect')} id="effect">
      <Row label={tx('editor.fx.effect')}>
        <select className="ed-select" aria-label={tx('editor.fx.effect')} value={src.name} onChange={(e) => apply([write(t, '/source/name', e.target.value)])}>
          {!fx && <option value={src.name}>{src.name}</option>}
          {LIB.effects.map((e) => <option key={e.id} value={e.id}>{libName(e, 'group_name')} · {libName(e)}</option>)}
        </select>
      </Row>
      {fx?.params.map((p) => {
        const v = src.params?.[p.key] ?? p.default, unit = p.max <= 1 ? 100 : 1;
        const ops = (x: number) => [write(t, `/source/params/${p.key}`, +(x / unit).toFixed(4))];
        return <SliderRow key={p.key} label={libName(p)} value={+(v * unit).toFixed(2)} min={p.min * unit} max={p.max * unit} step={p.key === 'speed' ? 0.05 : 1} unit={unit === 100 ? '%' : p.key === 'speed' ? 'x' : ''}
          onLive={drag ? (x) => drag.move(ops(x)) : undefined} onCommit={(x) => (drag ? drag.end(ops(x)) : apply(ops(x)))} />;
      })}
    </Section>
  );
}

function CueTools({ t }: { t: Target }) {
  const tx = useT();
  const store = useStore();
  const { lang } = useLang();
  const [open, setOpen] = React.useState(false);
  const note = useEd((s) => s.notes['caption-import']);
  const names = React.useMemo(() => { try { return new Intl.DisplayNames([lang === 'en' ? 'en' : 'zh-CN'], { type: 'language' }); } catch { return null; } }, [lang]);
  const nameOf = (code: string, native: string) => { try { return names?.of(code) ?? native; } catch { return native; } };
  const importFile = async () => {
    const path = await store.backend.pickFile!(['srt', 'vtt']).catch((e) => { store.say(errOf(e)); return null; });
    if (path) await store.runFeature('yunxin.caption-import', { path }, tx('editor.cap.importing'), 'caption-import');
  };
  return (
    <>
      <div className="ed-feat-row">
        <button type="button" className="ed-chip" aria-expanded={open} data-testid="caption-translate" onClick={() => setOpen(!open)}>{tx('editor.cap.translate')}</button>
        {store.backend.pickFile && store.backend.feature && <button type="button" className="ed-chip" data-testid="caption-import" onClick={() => void importFile()}>{tx('editor.cap.import')}</button>}
      </div>
      {open && <>
        <p className="ed-hint">{tx('editor.cap.translateHint')}</p>
        <FeatureTools clip={t.clip} name="yunxin.caption-translate" noteKey={`translate:${t.track.id}`} grid
          items={LANGS.map(([code, native]) => [nameOf(code, native), { track: t.track.id, to: code }, tx('editor.cap.translating', { lang: nameOf(code, native) })])} />
      </>}
      {note && <NoteView note={note} onClose={() => store.dropNote('caption-import')} />}
    </>
  );
}

function CueList({ t }: Ctx) {
  return <><CueTools t={t} /><CueRows key={t.track.id} track={t.track} /></>;
}

type Bg = { type: 'color'; color: string } | { type: 'blur'; amount: number } | { type: 'image'; path: string };
const BLUR_STEPS: [number, Key][] = [[0.8, 'editor.draft.blurNormal'], [1, 'editor.draft.blurMore']];
function Background({ project, apply }: Ctx) {
  const tx = useT();
  const bg = (project.stage.background ?? { type: 'color', color: '#000000' }) as Bg;
  const set = (value: unknown) => apply([{ op: 'set_project', path: '/stage/background', value }]);
  const kinds: [Bg['type'], string][] = [['color', tx('editor.draft.solid')], ['blur', tx('editor.draft.blur')], ...(bg.type === 'image' ? [['image', tx('editor.draft.image')] as [Bg['type'], string]] : [])];
  const steps: [number, string][] = BLUR_STEPS.map(([a, k]) => [a, tx(k)]);
  return (
    <>
      <Row label={tx('editor.draft.bg')}><Seg label={tx('editor.draft.bg')} small value={bg.type} options={kinds} onChange={(v) => v !== bg.type && v !== 'image' && set(v === 'blur' ? { type: 'blur', amount: 1 } : { type: 'color', color: '#000000' })} /></Row>
      {bg.type === 'color' && <Row label={tx('editor.draft.bgColor')}><input type="color" className="ed-color" aria-label={tx('editor.draft.bgColor')} value={bg.color.slice(0, 7).toLowerCase()} onChange={(e) => set({ type: 'color', color: e.target.value.toUpperCase() })} /><code className="ed-color-hex">{bg.color}</code></Row>}
      {bg.type === 'blur' && <Row label={tx('editor.draft.blurAmount')}><Seg label={tx('editor.draft.blurAmount')} small value={bg.amount} options={steps.some(([a]) => a === bg.amount) ? steps : [[bg.amount, tx('editor.draft.blurDrawn', { pct: Math.round(bg.amount * 100) })], ...steps]} onChange={(amount) => set({ type: 'blur', amount })} /></Row>}
      {bg.type !== 'color' && <p className="ed-hint">{bg.type === 'blur' ? tx('editor.draft.blurHint') : tx('editor.draft.imageBg', { path: bg.path })}</p>}
    </>
  );
}
const FPS: [number, number][] = [[24000, 1001], [24, 1], [25, 1], [30000, 1001], [30, 1], [48, 1], [50, 1], [60000, 1001], [60, 1], [120, 1]];
const DRAFT: Sec[] = [{ id: 'draft', title: 'editor.draft.title', paths: [], custom: (c) => {
  const { project, apply } = c;
  const { width: w, height: h } = project.stage;
  const { num, den } = project.stage.fps;
  const fps = FPS.find(([n, d]) => n * den === num * d) ?? [num, den];
  const fpsList = FPS.includes(fps) ? FPS : [...FPS, fps];
  const long = Math.max(w, h);
  const set = (nw: number, nh: number) => apply([{ op: 'set_project', path: '/stage/width', value: nw }, { op: 'set_project', path: '/stage/height', value: nh }]);
  return (
    <>
      <CanvasRatio project={project} apply={apply} />
      <Row label={tx('editor.draft.res')}><select className="ed-select" aria-label={tx('editor.draft.res')} value={long} onChange={(e) => { const L = Number(e.target.value); set(Math.round((w / long) * L), Math.round((h / long) * L)); }}>{[720, 1080, 1920, 2560, 3840].map((L) => <option key={L} value={L}>{tx('editor.draft.resOpt', { name: L === 3840 ? '4K' : L === 2560 ? '2K' : `${Math.round(L * 9 / 16)}P`, long: L })}</option>)}</select></Row>
      <Row label={tx('editor.draft.fps')}><select className="ed-select" aria-label={tx('editor.draft.fps')} value={`${fps[0]}/${fps[1]}`} data-testid="draft-fps" onChange={(e) => { const [n, d] = e.target.value.split('/').map(Number); apply([{ op: 'set_project', path: '/stage/fps', value: { num: n!, den: d! } }]); }}>
        {fpsList.map(([n, d]) => <option key={`${n}/${d}`} value={`${n}/${d}`}>{tx('editor.draft.fpsOpt', { n: +(n / d).toFixed(3) })}</option>)}</select></Row>
      <Background {...c} />
    </>
  );
} }, {
  id: 'motion-blur', title: 'editor.draft.motionBlur',
  toggle: ({ project, apply }) => ({ on: !!project.stage.motion_blur, set: (on) => apply([{ op: 'set_project', path: '/stage/motion_blur', value: on ? { samples: 8, shutter: 0.5 } : null }]) }),
  custom: ({ project, apply, drag }) => {
    const mb = project.stage.motion_blur;
    if (!mb) return null;
    const ops = (k: 'samples' | 'shutter', value: number): Op[] => [{ op: 'set_project', path: `/stage/motion_blur/${k}`, value }];
    const live = (k: 'samples' | 'shutter', f: (v: number) => number) => ({ onLive: drag ? (v: number) => drag.move(ops(k, f(v))) : undefined, onCommit: (v: number) => (drag ? drag.end(ops(k, f(v))) : apply(ops(k, f(v)))) });
    return (
      <>
        <SliderRow label={tx('editor.draft.mbSamples')} value={mb.samples} min={2} max={64} {...live('samples', Math.round)} testid="mb-samples" />
        <SliderRow label={tx('editor.draft.mbShutter')} value={Math.round(mb.shutter * 360)} min={0} max={360} step={18} unit="°" {...live('shutter', (v) => +(v / 360).toFixed(4))} testid="mb-shutter" />
        <p className="ed-hint">{tx('editor.draft.mbHint')}</p>
      </>
    );
  },
}];

type Sub = { id: string; label: Key; secs: Sec[] | ((c: Ctx) => React.ReactNode) };
type Tab = { id: string; label: Key; subs: Sub[] };
const one = (id: string, label: Key, secs: Sub['secs']): Tab => ({ id, label, subs: [{ id, label, secs }] });

const TIME: Sec = { id: 'time', title: 'editor.time.title', paths: [], closed: true, custom: (c) => <TimeRows {...more(c)} /> };
const TEXT_BOX: Sec[] = [BASIC[0]!, { id: 'look', title: 'editor.props.look', fields: BASIC[2]!.fields!.filter((f) => f.label !== 'editor.props.corner') }];
const WORDS: Tab = { id: 'words', label: 'editor.tab.words', subs: [{ id: 'words', label: 'editor.tab.words', secs: (c) => <TemplateWords key={c.t.clip.id} clip={c.t.clip} apply={c.raw ?? c.apply} /> }] };

function kindOf(c: Clip | undefined): SelKind {
  return c?.source.type === 'template' ? 'image' : selKind(c);
}

function tabsFor(kind: SelKind, c: Clip | undefined, transition: boolean): Tab[] {
  const sticker = c?.source.type === 'sticker';
  const picture: Tab = { id: 'picture', label: 'editor.tab.picture', subs: [{ id: 'basic', label: 'editor.tab.basic', secs: [...BASIC, MINE] }, { id: 'cutout', label: 'editor.tab.cutout', secs: CUTOUT }, { id: 'mask', label: 'editor.tab.mask', secs: MASK }, { id: 'beauty', label: 'editor.tab.beauty', secs: BEAUTY }, { id: 'mosaic', label: 'editor.tab.mosaic', secs: MOSAIC }] };
  const anim: Tab = { id: 'anim', label: 'editor.tab.anim', subs: (['in', 'out', 'loop'] as const).map((w) => ({ id: w, label: SLOT_TITLE[w], secs: animSec(w, sticker, kind === 'text') })) };
  const speed: Tab = { id: 'speed', label: 'editor.tab.speed', subs: [{ id: 'normal', label: 'editor.tab.speedNormal', secs: (c) => <SpeedNormal {...c} /> }, { id: 'curve', label: 'editor.tab.speedCurve', secs: (c) => <SpeedCurve {...c} /> }] };
  const tr = transition ? [one('transition', 'editor.tab.transition', (c) => <TransitionPage {...c} />)] : [];
  const adjust: Tab = { id: 'adjust', label: 'editor.tab.adjust', subs: [{ id: 'basic', label: 'editor.tab.basic', secs: ADJUST }, { id: 'hsl', label: 'editor.tab.hsl', secs: (c) => <HslPage {...c} /> }, { id: 'curves', label: 'editor.tab.curves', secs: (c) => <CurvesPage {...c} /> }, { id: 'wheels', label: 'editor.tab.wheels', secs: (c) => <WheelsPage {...c} /> }] };
  switch (kind) {
    case 'video': return [{ ...picture, subs: picture.subs.map((x) => (x.id === 'basic' ? { ...x, secs: [TIME, ...BASIC, STEADY, MINE] } : x.id === 'beauty' && c?.source.type === 'video' ? { ...x, secs: [...BEAUTY, RESHAPE] } : x)) }, one('audio', 'editor.tab.audio', [...AUDIO, ...VOICE_FX, EVEN]), speed, anim, adjust, ...tr];
    case 'image': return [...(c?.source.type === 'template' ? [WORDS] : []), { ...picture, subs: picture.subs.filter((x) => x.id !== 'mosaic').map((x) => (x.id === 'basic' ? { ...x, secs: [TIME, ...BASIC, MINE] } : x)) }, anim, adjust, ...tr];
    case 'text': return [one('text', 'editor.tab.text', [TEXT_RUNS, ART_LOCK, ...textStyle(S, false), MINE]), one('picture', 'editor.tab.picture', [TIME, ...TEXT_BOX]), one('art', 'editor.tab.art', ART), anim, one('tts', 'editor.tab.tts', ttsSec())];
    case 'caption': return [one('text', 'editor.tab.text', [TEXT_BODY, TWO]), { id: 'style', label: 'editor.tab.style', subs: [
      { id: 'basic', label: 'editor.tab.basic', secs: [LOOKS, ...textStyle(`${CS}/text`, true), PLACE, SECOND] },
      { id: 'art', label: 'editor.tab.art', secs: [CAPTION_ART] },
      { id: 'motion', label: 'editor.tab.anim', secs: [KARAOKE, ...(['in', 'loop', 'out'] as const).flatMap((w) => animSec(w, false, true, `${CS}/anim`))] },
    ] }, one('cues', 'editor.tab.cues', (c) => <CueList {...c} />), one('tts', 'editor.tab.tts', ttsSec())];
    case 'audio': return [one('audio', 'editor.tab.audio', [TIME, ...AUDIO, ...VOICE_FX, EVEN, BEATS, DUCK, DUB]), { ...speed, subs: speed.subs.slice(0, 1) }];
    case 'other': return c?.source.type === 'effect' && c.source.name === 'filter_layer' ? [one('filter', 'editor.adjust.layer', [TIME, FILTER])] : c?.source.type === 'effect' ? [one('effect', 'editor.tab.effect', (c) => <EffectPage {...c} />)] : [one('draft', 'editor.tab.draft', DRAFT)];
    default: return [one('draft', 'editor.tab.draft', DRAFT)];
  }
}


function useKeys(t: Target, project: Project, playhead: Us, apply: Ctx['apply']) {
  const store = useStore();
  const c = t.clip;
  const speed = c.speed && 'constant' in c.speed ? c.speed.constant : 1;
  const half = frameUs(project) / 2;
  const times = (prop: string) => (c.keyframes?.[prop] ?? []).map((k) => c.start + (k.at - c.src_in) / speed);
  return (prop: string | undefined, value: number, also: [string, number][] = []) => {
    if (!prop || t.onTrack) return undefined;
    const ts = times(prop);
    const has = ts.some((x) => Math.abs(x - playhead) <= half);
    const prev = [...ts].reverse().find((x) => x < playhead - half), next = ts.find((x) => x > playhead + half);
    const inside = playhead >= c.start && playhead < clipEnd(c);
    return (
      <KeyBtns has={has}
        onToggle={() => { if (!inside) return store.say(tx('editor.props.keyOutside')); apply(keyframeOps(c.id, playhead, has, [[prop, value], ...also])); }}
        onPrev={prev !== undefined ? () => store.seek(prev) : undefined} onNext={next !== undefined ? () => store.seek(next) : undefined} />
    );
  };
}

const hex6 = (c: string) => c.slice(0, 7).toLowerCase();
const keepAlpha = (picked: string, old: string) => picked.toUpperCase() + (old.length === 9 ? old.slice(7) : '');

const FONT_FILES = ['ttf', 'otf', 'ttc', 'woff', 'woff2'];
function AddFont({ onAdded }: { onAdded: (family: string) => void }) {
  const tx = useT();
  const store = useStore();
  const note = useEd((s) => s.notes['font-add']);
  if (!store.backend.pickFile || !store.backend.feature) return null;
  const add = async () => {
    const path = await store.backend.pickFile!(FONT_FILES).catch((e) => { store.say(errOf(e)); return null; });
    if (!path) return;
    const r = await store.runFeature('yunxin.font-add', { path }, tx('editor.font.adding'), 'font-add');
    const fam = r?.data && typeof (r.data as { family?: unknown }).family === 'string' ? String((r.data as { family: string }).family) : '';
    if (fam) onAdded(fam);
  };
  return (
    <>
      <button type="button" className="ed-chip" data-testid="font-add" title={tx('editor.font.addTip')} onClick={() => void add()}>{tx('editor.font.add')}</button>
      {note && note.tone !== 'ok' && <NoteView note={note} onClose={() => store.dropNote('font-add')} />}
    </>
  );
}

function FieldView({ f, ctx, keys, off }: { f: Field; ctx: Ctx; keys: ReturnType<typeof useKeys>; off?: boolean }) {
  const tx = useT();
  const { t, apply } = ctx;
  const label = tx(f.label);
  const num = (p: string, d: number) => { const v = read(t, p); return typeof v === 'number' ? v : d; };
  switch (f.t) {
    case 'slider': {
      const v = num(f.path, f.def), fmt = f.fmt ?? { to: (x: number) => x, from: (x: number) => x };
      const max = f.maxOf ? f.maxOf(t) : f.max;
      const ops = (ui: number) => { const x = fmt.from(ui); return [f.path, ...(f.also ?? [])].map((p) => write(t, p, x)); };
      const { drag } = ctx;
      return <SliderRow label={label} value={+fmt.to(v).toFixed(2)} min={f.min} max={max} step={f.step ?? 1} unit={f.unit && tx(f.unit as Key)} disabled={off} narrow={f.narrow && tx(f.narrow)}
        onLive={drag && !off ? (ui) => drag.move(ops(ui)) : undefined}
        onCommit={(ui) => (drag ? drag.end(ops(ui)) : apply(ops(ui)))} keys={off ? undefined : keys(f.prop, v, f.alsoProps?.map((p, i) => [p, f.also?.[i] ? num(f.also[i], v) : v]))} />;
    }
    case 'pair': {
      const a = num(f.paths[0], f.def[0]), b = num(f.paths[1], f.def[1]);
      return <PairRow label={label} a={a} b={b} names={f.names} onCommit={(i, v) => apply([write(t, f.paths[i], v)])} keys={f.props ? keys(f.props[0], a, [[f.props[1], b]]) : undefined} />;
    }
    case 'toggle': return <Row label={label}><Toggle label={label} disabled={off} on={Boolean(read(t, f.path) ?? f.def)} onChange={(v) => apply([write(t, f.path, v)])} /></Row>;
    case 'select': {
      const v = (read(t, f.path) as string | null | undefined) ?? f.def;
      return <Row label={label}><select className="ed-select" aria-label={label} disabled={off} value={v ?? ''} onChange={(e) => apply([write(t, f.path, f.options.find(([k]) => (k ?? '') === e.target.value)![0])])}>{f.options.map(([k, l]) => <option key={l} value={k ?? ''}>{tx(l)}</option>)}</select></Row>;
    }
    case 'color': {
      const raw = read(t, f.path);
      const old = f.paint ? paintColor(raw as Paint | undefined, f.def) : String(raw ?? f.def);
      return (
        <Row label={label}>
          <input type="color" className="ed-color" aria-label={label} disabled={off} value={hex6(old)} onChange={(e) => { const c = keepAlpha(e.target.value, old); apply([write(t, f.path, f.paint ? { solid: c } : c)]); }} />
          <code className="ed-color-hex">{old}</code>
        </Row>
      );
    }
    case 'font': return <Row label={label}><FontSelect value={String(read(t, f.path) ?? f.def)} disabled={off} onChange={(v) => apply([write(t, f.path, v)])} preview={(v) => (ctx.fan ?? ((o: Op[]) => o))([write(t, f.path, v)])} />{!off && <AddFont onAdded={(fam) => apply([write(t, f.path, fam)])} />}</Row>;
  }
}

type FxList = { name: string; params?: Record<string, number> }[];
function EffectSec({ s, ctx }: { s: Sec & { effect: string }; ctx: Ctx }) {
  const tx = useT();
  const store = useStore();
  const running = useEd((x) => x.running);
  const busy = !!s.run && running?.name === s.run.name && running.clip === ctx.t.clip.id;
  const def = LIB.clip_effects.find((e) => e.id === s.effect)!;
  const list = ((read(ctx.t, '/visual/effects') as FxList | undefined) ?? []);
  const mine = list.find((e) => e.name === s.effect);
  const put = (next: FxList) => ctx.apply([write(ctx.t, '/visual/effects', next)]);
  const defaults = Object.fromEntries(def.params.map((p) => [p.key, p.default]));
  const clip = ctx.t.clip, video = clip.source.type === 'video';
  const shown = def.params.filter((p) => {
    if (s.effect === 'cutout') return p.key !== 'mode' && (mine?.params?.mode === 3 || !['color_rgb', 'key_tolerance', 'key_softness'].includes(p.key));
    return !s.faceFree || video || s.faceFree.includes(p.key.replace(/_rgb$/, ''));
  });
  const needsFace = (key: string) => !!s.faceFree && !s.faceFree.includes(key) && video && !faceFile(clip);
  const track = () => { if (!store.state.running) void store.runFeature('yunxin.pic-face', { clips: [clip.id] }, tx('editor.props.faceRun'), `face:${clip.id}`); };
  const withParam = (key: string, v: number) => list.map((e) => (e === mine ? { ...e, params: { ...e.params, [key]: v } } : e));
  const setParam = (key: string, v: number) => { if (ctx.drag) ctx.drag.end([write(ctx.t, '/visual/effects', withParam(key, v))]); else put(withParam(key, v)); if (needsFace(key.replace(/_rgb$/, '')) && v !== (mine?.params?.[key] ?? defaults[key])) track(); };
  const onEnable = (on: boolean) => {
    if (ctx.t.track.locked) return store.say(tx('editor.store.locked'));
    if (on && s.run && !s.run.ready(ctx.t)) return void store.runFeature(s.run.name, { clips: [clip.id] }, tx(s.run.label), `${s.effect}:${clip.id}`);
    if (busy) return;
    put(on ? [...list, { name: s.effect, params: defaults }] : list.filter((e) => e !== mine));
    if (on && s.faceFree && video && !faceFile(clip)) track();
  };
  const groups: [Key | '', typeof shown][] = s.groups ? s.groups.map(([g, keys]) => [g, keys.flatMap((k) => shown.filter((p) => p.key === k))]) : [['', shown]];
  const rest = shown.filter((p) => !groups.some(([, ps]) => ps.includes(p)));
  if (rest.length) groups.at(-1)![1].push(...rest);
  const param = (p: (typeof shown)[number]) => {
    const v = mine?.params?.[p.key] ?? p.default;
    const label = (s.effect === 'beauty' && p.key === 'whiten' ? tx('editor.beauty.whiten') : libName(p, 'label')).replace(/\uff08.*\uff09$|\s*\(.*\)$/, '');
    if (p.key.endsWith('_rgb')) {
      const c = `#${Math.round(v).toString(16).padStart(6, '0')}`;
      return <Row key={p.key} label={label}><input type="color" className="ed-color" aria-label={label} value={c} onChange={(e) => setParam(p.key, parseInt(e.target.value.slice(1), 16))} /><code className="ed-color-hex">{c.toUpperCase()}</code></Row>;
    }
    return <SliderRow key={p.key} label={label} value={Math.round(v * 100)} min={p.min * 100} max={p.max * 100} unit="%" onLive={ctx.drag ? (x) => ctx.drag!.move([write(ctx.t, '/visual/effects', withParam(p.key, x / 100))]) : undefined} onCommit={(x) => setParam(p.key, x / 100)} />;
  };
  return (
    <Section title={tx(s.title)} id={s.id} enabled={!!mine || busy} onEnable={onEnable} showWhenOff={s.effect === 'cutout'}
      onReset={mine ? () => put(list.map((e) => (e === mine ? { ...e, params: s.effect === 'cutout' ? { ...defaults, mode: mine.params?.mode ?? 1 } : defaults } : e))) : undefined}>
      {s.hint && <p className="ed-hint">{tx(s.hint)}</p>}
      {mine && s.presets && <PresetChips s={s as Sec & { effect: string }} ctx={ctx} keys={shown.map((p) => p.key)} onFace={() => { if (video && !faceFile(clip)) track(); }} />}
      {s.custom?.(ctx)}
      {mine && groups.map(([g, ps]) => (ps.length ? <React.Fragment key={g || 'all'}>{g && <h4 className="ed-fx-group">{tx(g)}</h4>}{ps.map(param)}</React.Fragment> : null))}
    </Section>
  );
}

function PresetChips({ s, ctx, keys, onFace }: { s: Sec & { effect: string }; ctx: Ctx; keys: string[]; onFace: () => void }) {
  const tx = useT();
  const list = ((read(ctx.t, '/visual/effects') as FxList | undefined) ?? []);
  const video = ctx.t.clip.source.type === 'video';
  const KEEP = ['texture', 'sharpen'];
  const of = (name: string) => LIB.clip_effects.find((e) => e.id === name)!.params;
  const valuesFor = (name: string, pick: Record<string, number>, only?: string[]) => Object.fromEntries(of(name).map((p) => {
    const was = list.find((e) => e.name === name)?.params?.[p.key];
    const keep = p.key.endsWith('_rgb') ? p.default : KEEP.includes(p.key) ? was ?? p.default : (only && !only.includes(p.key) ? 0 : pick[p.key] ?? 0);
    return [p.key, keep];
  }));
  const matches = (pick: Record<string, number>) => {
    const mine = list.find((e) => e.name === s.effect);
    return !!mine && keys.every((k) => k.endsWith('_rgb') || KEEP.includes(k) || Math.abs((mine.params?.[k] ?? 0) - (pick[k] ?? 0)) < 1e-6);
  };
  const use = (pick: Record<string, number>) => {
    const reshape = video && (list.some((e) => e.name === 'reshape') || of('reshape').some((p) => pick[p.key]));
    let next = list.map((e) => (e.name === s.effect ? { ...e, params: valuesFor(s.effect, pick, keys) } : e));
    if (reshape) next = next.some((e) => e.name === 'reshape') ? next.map((e) => (e.name === 'reshape' ? { ...e, params: valuesFor('reshape', pick) } : e)) : [...next, { name: 'reshape', params: valuesFor('reshape', pick) }];
    ctx.apply([write(ctx.t, '/visual/effects', next)]);
    onFace();
  };
  return (
    <div className="ed-feat-row" role="group" aria-label={tx('editor.beauty.presets')}>
      {s.presets!.map(([name, pick]) => <button key={name} type="button" className="ed-chip" aria-pressed={matches(pick)} onClick={() => use(pick)}>{tx(name)}</button>)}
    </div>
  );
}

const isOn = (v: unknown) => v != null && v !== false && !(Array.isArray(v) && !v.length);
const shown = (s: Sec, t: Target) => !s.needs || read(t, s.needs) != null;

function SecView({ s, ctx, keys }: { s: Sec; ctx: Ctx; keys: ReturnType<typeof useKeys> }) {
  const backend = useStore().backend;
  const tx = useT();
  if (s.avail && !s.avail(backend)) return null;
  if (s.effect) return <EffectSec s={s as Sec & { effect: string }} ctx={ctx} />;
  const { t, apply } = ctx;
  if (!shown(s, t)) return null;
  const tg = s.toggle?.(ctx);
  const enabled = tg ? tg.on : s.enable ? isOn(read(t, s.enable.path)) : undefined;
  const why = s.off?.(t) ?? null;
  const reset = s.fields && !why ? () => apply(resetOps(s, t)) : undefined;
  return (
    <Section title={tx(s.title)} id={s.id} enabled={enabled} defaultOpen={!s.closed || !!enabled}
      onEnable={t.track.locked ? undefined : tg ? tg.set : s.enable && !why ? (on) => apply([write(t, s.enable!.path, on ? s.enable!.on : s.enable!.off)]) : undefined}
      onReset={t.track.locked ? undefined : reset}>
      {(s.fields?.length || s.custom || s.hint) ? <>
        {why && <p className="ed-hint">{tx('editor.text.artLocked', { name: why })}</p>}
        {s.hint && <p className="ed-hint">{tx(s.hint)}</p>}
        {s.fields?.map((f, i) => f.label === 'editor.mask.radius' && read(t, `${M}/shape`) !== 'rect' ? null : <FieldView key={i} f={f} ctx={ctx} keys={keys} off={!!why || !!t.track.locked} />)}{s.custom?.(ctx)}
      </> : null}
    </Section>
  );
}

function resetOps(s: Sec, t: Target): Op[] {
  if (!shown(s, t) || s.off?.(t)) return [];
  const out: [string, unknown][] = [...(s.paths ?? [])];
  for (const f of s.fields ?? []) {
    if (f.t === 'pair') { out.push([f.paths[0], f.def[0]], [f.paths[1], f.def[1]]); continue; }
    out.push([f.path, f.t === 'color' && f.paint ? { solid: f.def } : f.def]);
    if (f.t === 'slider') for (const p of f.also ?? []) out.push([p, f.def]);
  }
  if (s.effect) out.push(['/visual/effects', []]);
  return out.filter(([p, v]) => !sameValue(read(t, p) ?? null, v) && (s.enable ? isOn(read(t, s.enable.path)) : true)).map(([p, v]) => write(t, p, v));
}
function copyOps(s: Sec, from: Target, to: Target): Op[] {
  if (!shown(s, from) || s.off?.(from) || s.off?.(to)) return [];
  const paths: string[] = [...(s.paths ?? []).map(([p]) => p)];
  if (s.whole) paths.push(s.whole);
  else if (s.enable) paths.push(s.enable.path);
  else for (const f of s.fields ?? []) f.t === 'pair' ? paths.push(...f.paths) : paths.push(f.path, ...(f.t === 'slider' ? f.also ?? [] : []));
  if (s.effect) paths.push('/visual/effects');
  const cap = (p: string, v: unknown) => {
    const f = s.fields?.find((x) => x.t === 'slider' && x.path === p && x.maxOf) as Extract<Field, { t: 'slider' }> | undefined;
    return f && typeof v === 'number' ? Math.min(v, (f.fmt ?? { from: (x: number) => x }).from(f.maxOf!(to))) : v;
  };
  return [...new Set(paths)].filter((p) => read(from, p) !== undefined).map((p) => [p, cap(p, read(from, p))] as const)
    .filter(([p, v]) => !sameValue(v, read(to, p))).map(([p, v]) => write(to, p, v));
}

function sameValue(a: unknown, b: unknown): boolean {
  if (typeof a === 'string' && typeof b === 'string') return a.toUpperCase() === b.toUpperCase();
  if (Array.isArray(a) || Array.isArray(b)) return Array.isArray(a) && Array.isArray(b) && a.length === b.length && a.every((x, i) => sameValue(x, b[i]));
  if (a && b && typeof a === 'object' && typeof b === 'object') {
    const ka = Object.keys(a).filter((k) => (a as Record<string, unknown>)[k] !== undefined), kb = Object.keys(b).filter((k) => (b as Record<string, unknown>)[k] !== undefined);
    return ka.length === kb.length && ka.every((k) => sameValue((a as Record<string, unknown>)[k], (b as Record<string, unknown>)[k]));
  }
  return a === b;
}

function TextBox({ value, onCommit, rows = 3, onPick, disabled }: { value: string; onCommit: (v: string) => void; rows?: number; onPick?: (from: number, to: number) => void; disabled?: boolean }) {
  const tx = useT();
  const [v, setV] = React.useState(value);
  React.useEffect(() => setV(value), [value]);
  const picked = (e: React.SyntheticEvent<HTMLTextAreaElement>) => { const b = e.currentTarget; if (onPick && b.value === value) onPick(charAt(value, b.selectionStart), charAt(value, b.selectionEnd)); };
  return <textarea className="ed-textarea" rows={rows} value={v} disabled={disabled} aria-label={tx('editor.text.body')} onChange={(e) => setV(e.target.value)} onSelect={picked}
    onBlur={() => {
      if (v !== value && v.trim()) onCommit(v);
      else setV(value);
    }}
    onKeyDown={(e) => { if (e.key === 'Enter' && (e.metaKey || rows === 1)) { e.preventDefault(); (e.target as HTMLTextAreaElement).blur(); } }} />;
}

function VoicePanel({ clip, text0, at, captions0 }: { clip: Clip; text0: string; at: Us; captions0: boolean }) {
  const tx = useT();
  const store = useStore();
  const vc = store.backend.voice;
  const [voices, setVoices] = React.useState<Voice[] | null>(null);
  const [voice, setVoice] = React.useState('');
  const [text, setText] = React.useState(text0);
  const [captions, setCaptions] = React.useState(captions0);
  const [tail, setTail] = React.useState(false);
  const [hold, setHold] = React.useState(false);
  const [busy, setBusy] = React.useState<{ done: number; total: number; message: string } | null>(null);
  const [lines, setLines] = React.useState<string[]>([]);
  const sample = React.useRef<HTMLAudioElement | null>(null);
  React.useEffect(() => {
    if (!vc) return;
    let live = true;
    vc.list().then((l) => { if (!live) return; setVoices(l); setVoice((v) => v || (l.find((x) => x.id)?.id ?? '')); }, (e) => store.say(errOf(e)));
    const off = vc.onProgress((p) => setBusy((b) => (b ? p : b)));
    return () => { live = false; off(); sample.current?.pause(); };
  }, [vc, store]);
  if (!vc) return <button type="button" className="ed-primary-btn" onClick={() => store.onAction({ kind: 'tts', clip: clip.id, detail: { text } })}>{tx('editor.tts.start')}</button>;
  const speak = () => {
    if (!text.trim()) return store.say(tx('editor.tts.writeFirst'));
    setBusy({ done: 0, total: 1, message: tx('editor.tts.preparing') }); setLines([]);
    vc.speak({ text, voice: voice || undefined, ...(tail ? {} : { at }), captions, ...(hold ? { hold } : {}) }).then((r) => setLines(r.lines), (e) => store.say(errOf(e))).finally(() => setBusy(null));
  };
  const listen = (v: Voice) => {
    sample.current?.pause();
    if (!v.sample) return;
    sample.current = new Audio(vc.sampleSrc(v.sample));
    sample.current.play().catch(() => store.say(tx('editor.tts.cantPlay')));
  };
  return (
    <div className="ed-voice" data-testid="voice">
      <textarea className="ed-textarea" rows={3} value={text} aria-label={tx('editor.tts.text')} placeholder={tx('editor.tts.placeholder')} onChange={(e) => setText(e.target.value)} />
      {!voices ? <p className="ed-hint">{tx('editor.tts.loading')}</p> : (
        <div className="ed-grid ed-grid-3" role="radiogroup" aria-label={tx('editor.tts.voices')}>
          {voices.map((v) => (v.id ? (
            <span key={v.id} className="ed-voice-tile">
              <button type="button" role="radio" aria-checked={voice === v.id} className="ed-tile ed-tile-flat" aria-pressed={voice === v.id} onClick={() => setVoice(v.id)}>{v.name}</button>
              {v.sample && <button type="button" className="ed-voice-try" aria-label={tx('editor.tts.tryOf', { name: v.name })} title={tx('editor.tts.try')} onClick={() => listen(v)}><Play size={10} fill="currentColor" /></button>}
            </span>
          ) : <p key={v.name} className="ed-hint ed-voice-note">{v.name}</p>))}
        </div>
      )}
      <label className="ed-check-row" data-testid="voice-tail"><Check on={tail} onChange={setTail} label={tx('editor.tts.tail')} />{tx('editor.tts.tail')}</label>
      <Row label={tx('editor.tts.captionsRow')}><Toggle label={tx('editor.tts.captions')} on={captions} onChange={setCaptions} /></Row>
      <label className="ed-check-row" data-testid="voice-hold"><Check on={hold} onChange={setHold} label={tx('editor.tts.hold')} />{tx('editor.tts.hold')}</label>
      {hold && <p className="ed-hint">{tx('editor.tts.holdHint')}</p>}
      {busy ? (
        <div className="ed-progress" role="progressbar" aria-valuemin={0} aria-valuemax={busy.total} aria-valuenow={busy.done} aria-label={tx('editor.tts.progress')}>
          <i style={{ width: `${(busy.done / Math.max(1, busy.total)) * 100}%` }} />
          <span>{busy.message || `${busy.done}/${busy.total}`}</span>
        </div>
      ) : <button type="button" className="ed-primary-btn" onClick={speak} disabled={!voices}>{tx('editor.tts.start')}</button>}
      {lines.map((l) => <p key={l} className="ed-hint">{l}</p>)}
    </div>
  );
}

function FeatureTools({ clip, name, items, noteKey, grid, judge, on, side }: {
  clip: Clip; name: string; items: [string, Record<string, unknown>, string][]; noteKey: string; grid?: boolean;
  judge?: (r: { lines: string[]; data: Record<string, unknown> | null }) => FeatureNote;
  on?: string;
  side?: (i: number) => React.ReactNode;
}) {
  const tx = useT();
  const store = useStore();
  const running = useEd((s) => s.running);
  const note = useEd((s) => s.notes[noteKey]);
  const mine = running && running.name === name && running.clip === clip.id;
  return (
    <div className="ed-feat" data-testid={`feat-${noteKey.split(':')[0]}`}>
      {mine ? <RunBar /> : (
        <div className={grid ? 'ed-grid ed-grid-4' : 'ed-feat-row'}>
          {items.map(([label, input, what], i) => {
            const b = (
              <button key={label} type="button" className={grid ? 'ed-tile ed-tile-flat' : 'ed-chip'} disabled={!!running} aria-pressed={on === undefined ? undefined : on === label}
                title={running ? tx('editor.fx.waitTip', { label: running.label }) : undefined}
                onClick={() => store.runFeature(name, input, what, noteKey, judge)}>{label}</button>
            );
            return side ? <span key={label} className="ed-voice-tile">{b}{side(i)}</span> : b;
          })}
        </div>
      )}
      {running && !mine && <p className="ed-hint">{tx('editor.fx.waitHint', { label: running.label })}</p>}
      {note && <NoteView note={note} onClose={() => store.dropNote(noteKey)} />}
    </div>
  );
}

export function RunBar({ compact }: { compact?: boolean }) {
  const tx = useT();
  const store = useStore();
  const r = useEd((s) => s.running);
  if (!r) return null;
  const p = r.progress, pct = p && p.total > 0 ? Math.round((p.done / p.total) * 100) : null;
  return (
    <div className="ed-runbar" data-compact={compact ? '' : undefined} data-testid="runbar">
      <div className="ed-progress" role="progressbar" aria-label={tx('editor.fx.running', { label: r.label })} aria-valuemin={0} aria-valuemax={100} aria-valuenow={pct ?? undefined} data-indeterminate={pct === null ? '' : undefined}>
        <i style={pct === null ? undefined : { width: `${pct}%` }} />
        <span>{tx('editor.fx.running', { label: r.label })}{pct !== null ? ` ${pct}%` : ''}{p?.message ? ` · ${p.message}` : ''}</span>
      </div>
      <button type="button" className="ed-chip" onClick={store.stopFeature}>{tx('editor.fx.stop')}</button>
      {!compact && <p className="ed-hint">{tx('editor.fx.queueHint')}</p>}
    </div>
  );
}

export function NoteView({ note, onClose }: { note: FeatureNote; onClose: () => void }) {
  const tx = useT();
  return (
    <div className="ed-note" data-tone={note.tone} role={note.tone === 'ok' ? 'status' : 'alert'} data-testid="feat-note">
      {note.warn && <b>{note.warn}</b>}
      {note.lines.map((l, i) => <p key={i}>{l}</p>)}
      <button type="button" className="ed-icon-btn" aria-label={tx('editor.fx.closeNote')} onClick={onClose}>×</button>
    </div>
  );
}

let playing: HTMLAudioElement | null = null;
function useTry(clip: Clip, what: string) {
  const tx = useT();
  const store = useStore();
  const playhead = useEd((s) => s.playhead);
  const running = useEd((s) => s.running);
  const key = `try-${what}:${clip.id}`;
  const note = useEd((s) => s.notes[key]);
  const [got, setGot] = React.useState<{ file: string; label: string; from: number; to: number; n: number } | null>(null);
  const go = (mode: string, label: string, amount?: number) => void store.runFeature('yunxin.voice-try', { clip: clip.id, mode, ...(amount ? { amount } : {}), at: +(playhead / 1e6).toFixed(3) }, tx('editor.audio.try', { label }), key, (r) => {
    const d = r.data ?? {};
    if (typeof d.file === 'string') setGot((g) => ({ file: d.file as string, label, from: Number(d.from ?? 0), to: Number(d.to ?? 0), n: (g?.n ?? 0) + 1 }));
    return { key, tone: 'ok', lines: [] };
  });
  const btn = (mode: string, label: string, amount?: number, icon?: boolean) => (icon ? (
    <button type="button" className="ed-voice-try" data-try={mode} aria-label={tx('editor.audio.try', { label })} title={tx('editor.audio.tryTip', { label })} disabled={!!running} onClick={() => go(mode, label, amount)}><Play size={9} fill="currentColor" /></button>
  ) : (
    <button key={mode} type="button" className="ed-try" data-try={mode} title={tx('editor.audio.tryHint')} disabled={!!running} onClick={() => go(mode, label, amount)}><Play size={10} fill="currentColor" />{tx('editor.audio.try', { label })}</button>
  ));
  const src = got && store.backend.voice ? store.backend.voice.sampleSrc(got.file) : null;
  const player = (
    <>
      {note && note.tone !== 'ok' && <NoteView note={note} onClose={() => store.dropNote(key)} />}
      {got && src && <TryPlayer key={got.n} src={`${src}${src.includes('?') ? '&' : '?'}v=${got.n}`} file={got.file} what={tx('editor.audio.tryWhat', { label: got.label, from: got.from.toFixed(1), to: got.to.toFixed(1) })} />}
    </>
  );
  return { btn, player };
}
function TryPlayer({ src, file, what }: { src: string; file: string; what: string }) {
  const tx = useT();
  const ref = React.useRef<HTMLAudioElement>(null);
  React.useEffect(() => {
    const a = ref.current;
    if (!a) return;
    if (playing && playing !== a) playing.pause();
    playing = a;
    void a.play().catch(() => {});
    return () => { a.pause(); if (playing === a) playing = null; };
  }, []);
  return (
    <div className="ed-try-player" data-testid="try-player">
      <span>{tx('editor.audio.tryPlayer', { what })}</span>
      <audio ref={ref} controls preload="auto" src={src} data-file={file} />
    </div>
  );
}

const mattes = (c: Clip) => (c as Clip & { matte?: { from: number; to: number; file: string }[] }).matte ?? [];

function CutoutTools({ clip, locked }: { clip: Clip; locked: boolean }) {
  const tx = useT();
  const store = useStore();
  const cutout = (get(clip, '/visual/effects') as FxList | undefined)?.find((e) => e.name === 'cutout');
  const mode = cutout?.params?.mode ?? 1;
  const options = [1, 0, 3];
  const available = options.includes(mode);
  const parts = [...mattes(clip)].sort((a, b) => a.from - b.from);
  let at = clip.src_in;
  for (const p of parts) if (p.from <= at && p.to > at) at = p.to;
  const gap = parts.length > 0 && at < clip.src_out;
  const lost = useLost(clip, 'matte', parts.length > 0);
  return (
    <>
      <Row label={tx('editor.cut.mode')}>
        <select className="ed-select" aria-label={tx('editor.cut.mode')} value={cutout && available ? mode : ''} disabled={locked || !!store.state.running}
          onChange={(e) => void store.runFeature('yunxin.pic-cutout', { clips: [clip.id], mode: Number(e.target.value) }, tx('editor.props.smartCutout'), `cutout:${clip.id}`)}>
          {(!cutout || !available) && <option value="" disabled>{tx(cutout ? 'editor.cut.unavailable' : 'editor.props.none')}</option>}
          {options.map((k) => <option key={k} value={k}>{tx(`editor.cut.mode${k}` as Key)}</option>)}
        </select>
      </Row>
      {mode !== 3 && lost && <p className="ed-note" data-tone="warn" role="alert" data-testid="cutout-lost" >{tx('editor.props.cutoutLost')}</p>}
      {mode !== 3 && !parts.length && <p className="ed-hint">{tx('editor.props.cutoutNone')}</p>}
      {mode !== 3 && gap && <p className="ed-hint">{tx('editor.props.cutoutGap')}</p>}
      <FeatureTools clip={clip} name="yunxin.pic-cutout" noteKey={`cutout:${clip.id}`} items={locked || !available || mode === 3 ? [] : [[parts.length ? tx('editor.props.cutoutAgain') : tx('editor.props.cutoutStart'), { clips: [clip.id], mode }, tx('editor.props.smartCutout')]]} />
    </>
  );
}

const faceFile = (c: Clip) => (c as Clip & { face_points?: string }).face_points;

function ReshapeTools({ clip }: { clip: Clip }) {
  const tx = useT();
  const file = faceFile(clip);
  const lost = useLost(clip, 'face_points', !!file);
  const has = !!file && !lost;
  return (
    <>
      {lost && <p className="ed-note" data-tone="warn" role="alert" data-testid="reshape-lost">{tx('editor.props.faceLost')}</p>}
      {!file && <p className="ed-hint">{tx('editor.props.reshapeFirst')}</p>}
      <FeatureTools clip={clip} name="yunxin.pic-reshape" noteKey={`reshape:${clip.id}`} items={[[has ? tx('editor.props.reshapeAgain') : tx('editor.beauty.detect'), { clips: [clip.id] }, tx('editor.props.faceRun')]]} />
    </>
  );
}

function FaceTools({ clip }: { clip: Clip }) {
  const tx = useT();
  const file = faceFile(clip);
  const lost = useLost(clip, 'face_points', !!file);
  if (clip.source.type !== 'video') return <p className="ed-hint">{tx('editor.props.faceImage')}</p>;
  return (
    <>
      {lost && <p className="ed-note" data-tone="warn" role="alert">{tx('editor.props.faceLost')}</p>}
      {!file && <p className="ed-hint">{tx('editor.props.faceNone')}</p>}
      <FeatureTools clip={clip} name="yunxin.pic-face" noteKey={`face:${clip.id}`} items={[[file && !lost ? tx('editor.props.faceAgain') : tx('editor.beauty.detect'), { clips: [clip.id] }, tx('editor.props.faceRun')]]} />
    </>
  );
}

function useLost(clip: Clip, kind: 'matte' | 'face_points', used: boolean) {
  return useEd((s) => used && s.previewWarnings.some((w) => w.clip === clip.id && w.kind === kind));
}

function MaskTools({ clip }: { clip: Clip }) {
  const tx = useT();
  const store = useStore();
  const boxFor = useEd((s) => s.boxFor);
  const running = useEd((s) => s.running);
  return (
    <>
      <FeatureTools clip={clip} name="yunxin.pic-mask" noteKey={`mask:${clip.id}`} judge={judgeMask} items={[
        [tx('editor.props.maskFaces'), { kind: 'faces', clips: [clip.id] }, tx('editor.props.maskFacesRun')], [tx('editor.props.maskOff'), { kind: 'off', clips: [clip.id] }, tx('editor.props.maskOff')],
      ]} />
      <div className="ed-feat-row">
        <button type="button" className="ed-chip" aria-pressed={boxFor === clip.id} disabled={!!running} data-testid="mask-box"
          onClick={() => store.set({ boxFor: boxFor === clip.id ? null : clip.id })}>{boxFor === clip.id ? tx('editor.props.maskBoxCancel') : tx('editor.props.maskBox')}</button>
      </div>
      {boxFor === clip.id && <p className="ed-hint">{tx('editor.props.maskBoxHint')}</p>}
    </>
  );
}

const errOf = (e: unknown) => (typeof e === 'object' && e && 'message' in e ? String((e as { message: unknown }).message) : String(e));


export function Properties({ textLibrary, projectSettings, pin }: { textLibrary?: { open: boolean; available: boolean; setOpen: (open: boolean) => void }; projectSettings?: boolean; pin?: string | null }) {
  const tx = useT();
  const store = useStore();
  const project = useEd((s) => s.project);
  const live = useEd((s) => s.selection);
  const selection = pin === undefined ? live : pin === null ? [] : [pin];
  const playhead = useEd((s) => s.playhead);
  const focus = useEd((s) => projectSettings ? null : s.focus);
  const hit = !projectSettings && project && selection.length ? findClip(project, selection[0]!) : undefined;
  const kind = kindOf(hit?.clip);
  const others = project && hit && !hit.track.locked ? selection.slice(1).map((id) => findClip(project, id)).filter((h): h is { clip: Clip; track: Track } => !!h && kindOf(h.clip) === kind && !h.track.locked) : [];
  const multi = selection.length > 1;
  const canTransition = !!hit && !multi && hit.track.kind === 'video' && !!prevOf({ clip: hit.clip, track: hit.track });
  const srcType = hit?.clip.source.type === 'effect' ? hit.clip.source.name : hit?.clip.source.type;
  const tabs = React.useMemo(() => tabsFor(kind, hit?.clip, canTransition), [kind, srcType, canTransition]); // eslint-disable-line react-hooks/exhaustive-deps -- 只看种类，片段每改一次不重建
  const drag = useDragWrite(!!hit?.track.locked);
  const [, repaint] = React.useReducer((n: number) => n + 1, 0);
  const draft = store.backend.draftId?.() ?? '';
  const { tab: tabId, sub: subId } = recall(draft, kind);
  const setTab = (id: string) => { remember(draft, kind, { tab: id }); repaint(); };
  const setSub = (patch: Record<string, string>) => { remember(draft, kind, { sub: { ...recall(draft, kind).sub, ...patch } }); repaint(); };
  const body = React.useRef<HTMLDivElement>(null);
  const tab = tabs.find((x) => x.id === tabId) ?? tabs[0]!;
  const sub = tab.subs.find((x) => x.id === subId[tab.id]) ?? tab.subs[0]!;
  const textId = textLibrary ? hit?.clip.id : undefined;
  const tabList = React.useRef<HTMLDivElement>(null);
  const textKind = React.useRef<string>(undefined);
  React.useLayoutEffect(() => {
    if (pin === null) return;
    const now = textId ? kind : undefined;
    const forced = forcedTab(textKind.current, now, recall(draft, kind).tab);
    textKind.current = now;
    if (forced) setTab(forced);
  }, [textId, kind, pin, draft]);
  React.useLayoutEffect(() => {
    if (textId) tabList.current?.querySelector('[aria-selected=true]')?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  }, [textId, tab.id, textLibrary?.open]);
  React.useLayoutEffect(() => {
    if (!body.current) return;
    body.current.scrollTop = 0;
  }, [tab.id, sub.id]);

  React.useEffect(() => {
    if (pin !== undefined) return;
    if (focus === 'speed') { setTab('speed'); setSub({ speed: 'normal' }); store.set({ focus: null }); return; }
    if (focus === 'transition') { setTab('transition'); store.set({ focus: null }); return; }
    if (focus === 'words') {
      setTab('words'); store.set({ focus: null });
      requestAnimationFrame(() => (body.current?.querySelector('[data-first]') as HTMLElement | null)?.focus());
      return;
    }
    if (focus !== 'crop') return;
    setTab('picture'); setSub({ picture: 'basic' });
    store.set({ focus: null });
    requestAnimationFrame(() => {
      const section = body.current?.querySelector('[data-section="crop"]');
      section?.querySelector<HTMLButtonElement>('.ed-sec-title[aria-expanded=false]')?.click();
      section?.scrollIntoView({ block: 'start', behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'instant' : 'smooth' });
    });
  }, [focus, store, pin]);

  const keysHook = useKeys(hit ? { clip: hit.clip, track: hit.track } : ({ clip: { id: '', source: { type: 'solid', color: '' }, start: 0, src_in: 0, src_out: 0 }, track: { id: '', kind: 'video', clips: [] } } as Target), project ?? ({ stage: { fps: { num: 30, den: 1 } } } as Project), playhead, store.apply);
  if (!project || pin === null) return <div className="ed-props" />;
  const target: Target = hit ? { clip: hit.clip, track: hit.track, onTrack: tab.id === 'style' && !hit.clip.caption_style } : { clip: { id: '', source: { type: 'solid', color: '' }, start: 0, src_in: 0, src_out: 0 }, track: { id: '', kind: 'video', clips: [] } };
  const fan = (ops: Op[]) => (hit && others.length && tab.id !== 'style' ? fanOut(hit.clip, others.map((h) => h.clip), ops) : ops);
  const locked = () => store.say(tx('editor.store.locked'));
  const ctx: Ctx = { t: target, apply: hit?.track.locked ? locked : (ops) => store.apply(fan(ops)), project, playhead,
    rawDrag: drag, drag: { move: (ops) => drag.move(fan(ops)), end: (ops) => drag.end(fan(ops)) }, raw: hit?.track.locked ? locked : store.apply,
    many: hit ? [{ clip: hit.clip, track: hit.track }, ...others] : [], fan: hit?.track.locked ? () => [] : fan };
  const keys: typeof keysHook = multi || hit?.track.locked ? () => undefined : keysHook;
  if (projectSettings) return (
    <div className="ed-props" style={{ height: 'auto' }} data-testid="project-properties"
      onPointerDownCapture={store.settle} onFocusCapture={store.settle} onKeyDownCapture={store.settle}>
      <div className="ed-props-body">
        {DRAFT.map(s => <SecView key={s.id} s={s.id === 'draft' ? { ...s, title: 'editor.tab.picture' } : s} ctx={ctx} keys={keys} />)}
      </div>
    </div>
  );
  const secs = typeof sub.secs === 'function' ? null : sub.secs;

  const gradeAll = () => {
    if (!hit || hit.track.locked) return;
    const paths = [...ADJ.map(([k]) => `/visual/adjust/${k}`), '/visual/filter', '/visual/lut', '/visual/hsl', '/visual/curves', '/visual/wheels'];
    const ops = project.tracks.filter((tr) => !tr.locked).flatMap((track) => track.clips
      .filter((clip) => clip.id !== hit.clip.id && clip.source.type === 'video')
      .flatMap((clip) => paths.flatMap((path) => {
        const value = read(target, path) ?? (path.endsWith('/filter') || path.endsWith('/lut') ? null : path.includes('/adjust/') ? 0 : {});
        return sameValue(value, read({ clip, track }, path)) ? [] : [write({ clip, track }, path, value)];
      })));
    if (ops.length) void store.apply(ops);
    else store.say(tx('editor.adjust.noTargets'));
  };
  const applyAll = () => {
    if (!hit || !secs || hit.track.locked) return;
    const others = hit.track.clips.filter((c) => c.id !== hit.clip.id && kindOf(c) === kind);
    store.apply(others.flatMap((c) => secs.flatMap((s) => copyOps(s, target, { clip: c, track: hit.track }))));
  };
  const resetAll = () => {
    if (!hit || hit.track.locked) return;
    if (tab.id === 'speed') return store.apply(fan([{ op: 'set_speed', clip: hit.clip.id, speed: { constant: 1 } }]));
    if (!secs) return;
    const ops = secs.flatMap((s) => resetOps(s, target)) as (Op & { path?: string; value?: unknown })[];
    const gone = ops.filter((o) => o.value === null && o.path).map((o) => `${o.path}/`);
    store.apply(fan(ops.filter((o) => !o.path || !gone.some((g) => o.path!.startsWith(g)))));
  };
  const footer = !!hit && (!!secs || tab.id === 'speed') && tab.id !== 'tts' && sub.id !== 'mosaic' && tab.id !== 'style';
  const canReset = footer && !hit.track.locked && (tab.id === 'speed'
    ? ctx.many?.some(({ clip }) => clip.speed && (!('constant' in clip.speed) || clip.speed.constant !== 1))
    : secs?.some((s) => resetOps(s, target).length > 0));
  const label = (x: Tab) => tx(textLibrary && x.id === 'text' ? 'editor.tab.edit' : x.label);
  const selected = (x: Tab) => !textLibrary?.open && x === tab;

  return (
    <div className="ed-props" style={textLibrary?.open ? { height: 'auto' } : undefined} data-kind={kind} data-testid="props" onPointerDownCapture={store.settle} onFocusCapture={store.settle} onKeyDownCapture={store.settle}>
      <div ref={tabList} className="ed-tabs" role="tablist" onKeyDown={tabKeys} aria-label={tx('editor.tab.list')}
        style={textLibrary ? { flexWrap: 'nowrap', overflowX: 'auto', scrollbarWidth: 'thin' } : undefined}>
        {tabs.map((x) => <button key={x.id} type="button" role="tab" tabIndex={selected(x) ? 0 : -1} aria-selected={selected(x)}
          data-testid={textLibrary && x.id === 'text' ? 'text-panel-edit' : undefined}
          onClick={() => { textLibrary?.setOpen(false); setTab(x.id); }}>{label(x)}</button>)}
        {textLibrary?.available && <button type="button" role="tab" data-testid="text-panel-templates" tabIndex={textLibrary.open ? 0 : -1}
          aria-selected={textLibrary.open} onClick={() => textLibrary.setOpen(true)}>{tx('material.tab.template')}</button>}
      </div>
      {!textLibrary?.open && <div className="ed-props-body" ref={body} role="tabpanel" aria-label={label(tab)}>
        {hit?.track.locked && <div className="ed-lock-note" role="status">
          <Lock size={14} aria-hidden />{tx('editor.store.locked')}
          <button type="button" className="ed-chip" onClick={() => void store.apply([{ op: 'set_track', track: hit.track.id, path: '/locked', value: false }])}>{tx('editor.tl.unlock')}</button>
        </div>}
        {tab.id === 'style' && hit && <Row label={tx('editor.cap.scope')}>
          <button type="button" className="ed-chip" data-testid="cue-style" disabled={hit.track.locked}
            onClick={() => void store.apply([{ op: 'set', clip: hit.clip.id, path: CS, value: hit.clip.caption_style ? null : hit.track.caption_style ?? {} }])}>
            {tx(hit.clip.caption_style ? 'editor.cap.inherit' : 'editor.cap.independent')}
          </button>
        </Row>}
        {tab.id === 'adjust' && <button type="button" className="ed-chip" data-testid="grade-all" disabled={!!hit?.track.locked} onClick={gradeAll}>{tx('editor.adjust.allVideos')}</button>}
        {tab.id === 'style' && hit && !hit.track.locked && (
          <p className={multi ? 'ed-note' : 'ed-hint'} data-tone={target.onTrack ? 'warn' : 'info'} role="status" data-testid={multi ? 'multi-note' : 'cue-scope'}>
            {tx(target.onTrack ? 'editor.cap.trackScope' : 'editor.cap.singleScope')}
          </p>
        )}
        {multi && tab.id !== 'style' && (tab.id === 'words' ? <p className="ed-note" role="status" data-testid="multi-note">{tx('editor.tpl.single')}</p> : <MultiNote n={selection.length} same={hit?.track.locked ? 0 : 1 + others.length} />)}
        {tab.subs.length > 1 && <Seg label={tx('editor.tab.subPages', { name: tx(tab.label) })} value={sub.id} options={tab.subs.map((x) => [x.id, tx(x.label)] as const)} onChange={(v) => setSub({ [tab.id]: v })} />}
        {secs ? secs.map((s) => <SecView key={`${hit?.clip.id}-${s.id}`} s={s} ctx={ctx} keys={keys} />) : (sub.secs as (c: Ctx) => React.ReactNode)(ctx)}
      </div>}
      {!textLibrary?.open && footer && (
        <div className="ed-props-foot">
          <button type="button" className="ed-foot-btn" onClick={resetAll} disabled={!canReset}>{tx('editor.tab.reset')}</button>
          <button type="button" className="ed-foot-btn" onClick={applyAll} disabled={!!hit?.track.locked || tab.id === 'speed' || tab.id === 'text'}>{tx('editor.tab.applyAll')}</button>
        </div>
      )}
    </div>
  );
}
