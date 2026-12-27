import * as React from 'react';
import { createPortal } from 'react-dom';
import { Pause, Play } from 'lucide-react';
import { capture, findClip, frameUs, humanName, shortDur } from '../geom';
import { useEd, useStore } from '../store';
import { SECOND, type Clip, type Us } from '../types';
import { slicePeaks, useFilmstrip, useWaveform, Wave } from './media';
import { useT } from '../../i18n/index.ts';

const STRIP_H = 56;
const sec = (t: Us) => `${(t / SECOND).toFixed(2)}s`;

export function canReselect(c: Clip, locked: boolean): boolean {
  const s = c.source;
  return !locked && (s.type === 'video' || s.type === 'audio') && !!s.duration && s.duration > c.src_out - c.src_in;
}

export function ReselectDialog({ clip: id, onClose }: { clip: string; onClose: () => void }) {
  const store = useStore();
  const t = useT();
  const project = useEd((s) => s.project);
  const hit = project ? findClip(project, id) : undefined;
  const c = hit?.clip;
  const s = c?.source as { type: string; path: string; duration?: Us } | undefined;
  const total = s?.duration ?? 0, span = c ? c.src_out - c.src_in : 0;
  const [inUs, setIn] = React.useState(c?.src_in ?? 0);
  const [busy, setBusy] = React.useState(false);
  const player = React.useRef<HTMLVideoElement>(null);
  const [playing, setPlaying] = React.useState(false);
  const [previewError, setPreviewError] = React.useState(false);
  const mediaSrc = s?.path && store.backend.mediaSrc?.(s.path);
  React.useEffect(() => {
    const el = player.current;
    if (el) { el.pause(); setPlaying(false); }
    return () => el?.pause();
  }, [inUs, mediaSrc]);
  const preview = () => {
    const el = player.current;
    if (!el || !mediaSrc) return;
    if (!el.paused) { el.pause(); return; }
    store.pause();
    setPreviewError(false);
    el.currentTime = inUs / SECOND;
    el.playbackRate = c?.speed && 'constant' in c.speed ? Math.max(0.25, Math.min(4, c.speed.constant)) : 1;
    void el.play().catch((err) => { if (err.name !== 'AbortError') setPreviewError(true); });
  };
  const stripRef = React.useRef<HTMLDivElement>(null);
  const drag = React.useRef<{ x: number; from: Us } | null>(null);
  const [w, setW] = React.useState(560);
  React.useLayoutEffect(() => { const el = stripRef.current; if (el) setW(el.clientWidth); }, []);
  const sound = s?.type === 'audio';
  const strip = useFilmstrip(sound ? null : s?.path ?? null, 64);
  const wave = useWaveform(sound ? s?.path ?? null : null, Math.max(4, w / Math.max(1, total / SECOND)));
  const frame = project ? frameUs(project) : 33_333;
  const place = React.useCallback((v: Us) => Math.max(0, Math.min(total - span, Math.round(v / frame) * frame)), [total, span, frame]);
  const ok = async () => {
    if (!c || busy) return;
    if (inUs === c.src_in) return onClose();
    player.current?.pause();
    setBusy(true);
    await store.apply([{ op: 'slip', clip: c.id, by: inUs - c.src_in }]);
    setBusy(false);
    const updated = store.state.project && findClip(store.state.project, id);
    if (updated?.clip.src_in === inUs) onClose();
  };
  const keys = React.useRef({ ok, place, inUs, onClose, preview });
  keys.current = { ok, place, inUs, onClose, preview };
  React.useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const k = keys.current;
      e.stopImmediatePropagation();
      if ((e.target as Element | null)?.closest?.('[data-reselect] button')) return;
      const step = e.shiftKey ? SECOND : frame;
      let used = true;
      if (e.key === 'Escape') k.onClose();
      else if (e.code === 'Space') k.preview();
      else if (e.key === 'Enter') void k.ok();
      else if (e.key === 'ArrowLeft') setIn(k.place(k.inUs - step));
      else if (e.key === 'ArrowRight') setIn(k.place(k.inUs + step));
      else if (e.key === 'Home') setIn(0);
      else if (e.key === 'End') setIn(k.place(Infinity));
      else used = false;
      if (used) e.preventDefault();
    };
    addEventListener('keydown', onKey, true);
    stripRef.current?.focus({ preventScroll: true });
    return () => removeEventListener('keydown', onKey, true);
  }, [frame]);
  if (!c || !s || total <= span) return null;

  const pxOf = (us: Us) => (us / total) * w;
  const onDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    e.preventDefault();
    capture(e.currentTarget, e.pointerId);
    const box = e.currentTarget.getBoundingClientRect(), at = ((e.clientX - box.left) / box.width) * total;
    let from = inUs;
    if (at < inUs || at > inUs + span) { from = place(at - span / 2); setIn(from); }
    drag.current = { x: e.clientX, from };
  };
  const onMove = (e: React.PointerEvent) => { const d = drag.current; if (d) setIn(place(d.from + ((e.clientX - d.x) / w) * total)); };
  const onUp = () => { drag.current = null; };

  const cellW = strip ? (STRIP_H * strip.thumbW) / strip.thumbH : STRIP_H;
  const cells = strip?.times.length ? Math.ceil(w / cellW) : 0;
  const shot = (us: Us) => (strip ? Math.min(strip.times.length - 1, Math.max(0, Math.round(((us / total) * strip.times.length) - 0.5))) : 0);
  const big = (us: Us): React.CSSProperties => (strip ? { backgroundImage: `url("${strip.src}")`, backgroundSize: `${strip.times.length * 100}% 100%`, backgroundPosition: `${(shot(us) / Math.max(1, strip.times.length - 1)) * 100}% 0`, aspectRatio: `${strip.thumbW} / ${strip.thumbH}` } : {});
  const first = c.reverse ? inUs + span - frame : inUs;

  return createPortal(
    <div className="ed-modal" data-testid="reselect-backdrop">
      <div className="ed-menu ed-coverbox ed-reselect" role="dialog" aria-modal="true" aria-label={t('editor.reselect.title')} data-reselect="" data-testid="reselect">
        <div className="ed-coverbox-head"><b>{t('editor.reselect.title')}</b><button type="button" aria-label={t('common.close')} onClick={onClose}>×</button></div>
        <p>{t('editor.reselect.about', { clip: humanName(c), len: shortDur(hit!.clip.len ?? span) })}</p>
        <div className="ed-reselect-big" data-sound={sound ? '' : undefined}>
          {sound ? <Wave peaks={slicePeaks(wave, inUs, inUs + span)} width={520} height={120} color="--tl-wave" /> : !playing && <i style={big(first)} data-testid="reselect-picture" />}
          {mediaSrc && <video ref={player} src={mediaSrc} preload="metadata" playsInline muted={!!c.audio?.muted} hidden={!playing || sound}
            onPlaying={() => setPlaying(true)} onPause={() => setPlaying(false)} onEnded={() => setPlaying(false)}
            onTimeUpdate={(e) => { if (e.currentTarget.currentTime * SECOND >= inUs + span) e.currentTarget.pause(); }} />}

        </div>
        <div className="ed-reselect-times">
          <span data-testid="reselect-range">{t('editor.reselect.picked', { from: sec(inUs), to: sec(inUs + span) })}</span>
          <span>{t('editor.reselect.whole', { len: sec(total) })}</span>
        </div>
        <div ref={stripRef} className="ed-reselect-strip" data-sound={sound ? '' : undefined} role="slider" tabIndex={0} aria-label={t('editor.reselect.strip')}
          aria-valuemin={0} aria-valuemax={total - span} aria-valuenow={inUs} aria-valuetext={`${sec(inUs)} – ${sec(inUs + span)}`} data-testid="reselect-strip"
          onPointerDown={onDown} onPointerMove={onMove} onPointerUp={onUp} onPointerCancel={onUp}>
          {Array.from({ length: cells }, (_, i) => <i key={i} style={{ left: i * cellW, width: cellW, backgroundImage: `url("${strip!.src}")`, backgroundSize: `${strip!.times.length * cellW}px ${STRIP_H}px`, backgroundPosition: `${-shot(((i + 0.5) * cellW / w) * total) * cellW}px 0` }} />)}
          {sound && <Wave peaks={slicePeaks(wave, 0, total)} width={w} height={STRIP_H} color="--tl-wave" />}
          <span className="ed-reselect-dim" style={{ left: 0, width: pxOf(inUs) }} />
          <span className="ed-reselect-dim" style={{ left: pxOf(inUs + span), right: 0 }} />
          <span className="ed-reselect-win" style={{ left: pxOf(inUs), width: Math.max(6, pxOf(span)) }} title={t('editor.reselect.hint')} data-testid="reselect-window" />
        </div>
        <div className="ed-coverbox-row">
          {mediaSrc && <button type="button" aria-label={t(playing ? 'editor.reselect.pause' : 'editor.reselect.preview')} data-testid="reselect-play" onClick={preview}>{playing ? <Pause size={14} /> : <Play size={14} />}</button>}
          {previewError && <span role="alert">{t('editor.reselect.unplayable')}</span>}
          <span className="ed-reselect-keys">{t('editor.reselect.keys')}</span>
          <button type="button" onClick={onClose}>{t('common.cancel')}</button>
          <button type="button" className="ed-coverbox-go" disabled={busy} onClick={() => void ok()} data-testid="reselect-ok">{t('editor.reselect.ok')}</button>
        </div>
      </div>
    </div>,
    document.body,
  );
}
