import * as React from 'react';
import { VolumeX } from 'lucide-react';
import { clipLen, clipTone, humanName, shortDur } from '../geom';
import type { Clip, Us } from '../types';
import { slicePeaks, useFilmstrip, useWaveform, Wave } from './media';
import { wordTicks } from './bits';
import { VolumeLine } from './VolumeLine';
import { t } from '../../i18n/index.ts';

interface Props {
  clip: Clip;
  x: number;
  w: number;
  h: number;
  zoom: number;
  selected: boolean;
  missing?: boolean;
  frame?: Us;
  words?: { text: string; start: Us }[];
  ghost?: boolean;
  locked?: boolean;
  drop?: 'replace' | 'look';
}

const speedOf = (c: Clip) => (c.speed && 'constant' in c.speed ? c.speed.constant : 1);

export function kfTime(c: Clip, at: Us): Us {
  const f = (at - c.src_in) / Math.max(1, c.src_out - c.src_in);
  return c.start + Math.round((c.reverse ? 1 - f : f) * clipLen(c));
}

function Strip({ clip, w, h, zoom }: { clip: Clip; w: number; h: number; zoom: number }) {
  const s = clip.source;
  const path = 'path' in s ? s.path : null;
  const still = s.type === 'image' || s.type === 'freeze';
  const fileSec = 'duration' in s && s.duration ? s.duration / 1e6 : (clip.src_out - clip.src_in) / 1e6;
  const perSec = (zoom * speedOf(clip)) / Math.max(16, h * 0.6);
  const strip = useFilmstrip(path, still ? 1 : Math.ceil(perSec * fileSec));
  if (!strip?.times.length) return <div className="ed-strip ed-strip-empty" />;
  const scale = h / strip.thumbH, tw = Math.max(8, strip.thumbW * scale), n = Math.min(Math.ceil(w / tw), 400);
  const last = strip.times.length - 1, span = clip.src_out - clip.src_in;
  return (
    <div className="ed-strip" style={{ transform: clip.visual?.transform.flip_h ? 'scaleX(-1)' : undefined }}>
      {Array.from({ length: n }, (_, i) => {
        const u = (i + 0.5) / n, t = (still && s.type === 'freeze' ? s.at : clip.src_in + (clip.reverse ? 1 - u : u) * span) / 1e6;
        const idx = still ? 0 : Math.min(last, Math.max(0, Math.round((t / Math.max(1e-6, fileSec)) * strip.times.length - 0.5)));
        return <i key={i} style={{ width: tw, backgroundImage: `url("${strip.src}")`, backgroundSize: `${strip.times.length * strip.thumbW * scale}px ${h}px`, backgroundPosition: `${-idx * tw}px 0` }} />;
      })}
    </div>
  );
}

function ClipWave({ clip, w, h, zoom }: { clip: Clip; w: number; h: number; zoom: number }) {
  const s = clip.source;
  const path = 'path' in s ? s.path : null;
  const wave = useWaveform(path, (zoom * speedOf(clip)) / 2);
  return <Wave peaks={slicePeaks(wave, clip.src_in, clip.src_out)} width={w} height={h} color="--tl-wave" />;
}

export const ClipView = React.memo(function ClipView({ clip, x, w, h, zoom, selected, ghost, locked, drop, missing, frame, words }: Props) {
  const tone = clipTone(clip);
  const s = clip.source;
  const name = missing ? t('editor.tl.missing') + ' · ' + humanName(clip) : humanName(clip);
  const visual = s.type === 'video' || s.type === 'image' || s.type === 'freeze';
  const tall = h >= 40;
  const speed = speedOf(clip);
  const sound = (s.type === 'audio' || s.type === 'video' || s.type === 'compound') && h >= 30;
  const keys = clip.keyframes ? [...new Set(Object.entries(clip.keyframes).filter(([p]) => !(sound && p === 'volume')).flatMap(([, k]) => k).map((k) => k.at))] : [];
  return (
    <div
      className="ed-clip" data-clip-id={clip.id} data-missing={missing ? '' : undefined} data-tone={tone} data-selected={selected ? '' : undefined} data-ghost={ghost ? '' : undefined}
      data-disabled={clip.disabled ? '' : undefined} data-kind={s.type} data-drop={drop} data-muted={clip.audio?.muted ? '' : undefined}
      style={{ transform: `translateX(${x}px)`, width: Math.max(2, w), height: h }}
      role="button" aria-label={`${name} ${shortDur(Math.round(w / zoom * 1e6))}`} aria-pressed={selected}
    >
      {!missing && visual && tall && <Strip clip={clip} w={w} h={h} zoom={zoom} />}
      {!missing && (s.type === 'audio' || (s.type === 'video' && tall)) && (
        <div className="ed-clip-wave" style={{ height: s.type === 'audio' ? h - 14 : Math.min(14, h * 0.28) }}>
          <ClipWave clip={clip} zoom={zoom} w={w} h={s.type === 'audio' ? h - 14 : Math.min(14, h * 0.28)} />
        </div>
      )}
      <div className="ed-clip-label">
        {clip.audio?.muted && <span className="ed-clip-muted" title={t('editor.menu.mutedTip')} data-testid="clip-muted"><VolumeX size={11} strokeWidth={2} aria-label={t('editor.menu.mutedTip')} /></span>}
        <span className="ed-clip-name">{name}</span>
        {w > 90 && s.type !== 'cue' && s.type !== 'text' && <span className="ed-clip-dur">{speed !== 1 ? `${speed}x · ` : ''}{shortDur(Math.round((w / zoom) * 1e6))}</span>}
      </div>
      {words && !ghost && wordTicks(clip, words, zoom).map(({ x, text }) =>
        <i key={x} className="ed-word-tick" style={{ left: x }} data-word-tick="" title={text}>{zoom >= 150 ? text : null}</i>)}
      {keys.map((at) => {
        const px = ((kfTime(clip, at) - clip.start) / 1e6) * zoom;
        return px >= 0 && px <= w ? <i key={at} className="ed-kf" data-kf={at} style={{ left: px }} title={selected ? t('editor.kf.tip') : undefined} /> : null;
      })}
      {sound && <VolumeLine frame={frame} clip={clip} len={clipLen(clip)} w={w} h={h} zoom={zoom} live={selected && !locked && !ghost} />}
      {clip.transition && <i className="ed-trans" data-trans="" role="button" tabIndex={selected ? 0 : -1} aria-label={t('editor.tl.transLabel', { kind: clip.transition.kind })} title={t('editor.tl.transTip', { kind: clip.transition.kind })} />}
      <i className="ed-edge" data-edge="start" /><i className="ed-edge" data-edge="end" />
    </div>
  );
});
