import * as React from 'react';
import { Minimize, Pause, Play, Volume1, Volume2, VolumeX } from 'lucide-react';
import { editingBlocked } from '../timeline/Floating';
import { projectEnd, timecode } from '../geom';
import { useEd, useStore } from '../store';
import { useT } from '../../i18n/index.ts';

function rangeKeys(e: React.KeyboardEvent) {
  if (/^(Arrow|Home|End|Page)/.test(e.key)) e.stopPropagation();
}

const KEY = 'yx.pvVolume';
export interface Vol { volume: number; muted: boolean }
const read = (): Vol => {
  try { const v = JSON.parse(localStorage.getItem(KEY) ?? 'null') as Vol | null; if (v && v.volume >= 0 && v.volume <= 1) return { volume: v.volume, muted: !!v.muted }; } catch {  }
  return { volume: 1, muted: false };
};

export function useVolume(): [Vol, (v: Vol) => void] {
  const store = useStore();
  const [vol, setVol] = React.useState(read);
  React.useEffect(() => { void store.backend.preview?.volume?.(vol.volume, vol.muted).catch(() => {}); }, [store, vol]);
  const set = React.useCallback((v: Vol) => { setVol(v); try { localStorage.setItem(KEY, JSON.stringify(v)); } catch {  } }, []);
  return [vol, set];
}

export function VolumeControl({ vol, set, wide }: { vol: Vol; set: (v: Vol) => void; wide?: boolean }) {
  const t = useT();
  const Icon = vol.muted || vol.volume === 0 ? VolumeX : vol.volume < 0.5 ? Volume1 : Volume2;
  return (
    <span className="ed-preview-volume" data-wide={wide ? '' : undefined}>
      <button type="button" className="ed-bar-btn" aria-pressed={vol.muted} data-testid="pv-mute"
        aria-label={t(vol.muted ? 'editor.player.unmute' : 'editor.player.mute')} title={t(vol.muted ? 'editor.player.unmute' : 'editor.player.mute')}
        onClick={() => set({ ...vol, muted: !vol.muted })}><Icon size={15} /></button>
      <input type="range" min={0} max={100} step={1} value={Math.round((vol.muted ? 0 : vol.volume) * 100)} data-testid="pv-volume" onKeyDown={rangeKeys}
        aria-label={t('editor.player.volume')} title={t('editor.player.volumeNow', { n: Math.round(vol.volume * 100) })}
        onChange={(e) => set({ volume: Number(e.target.value) / 100, muted: false })} />
    </span>
  );
}

export function FullBar({ vol, setVol, onExit, rates }: { vol: Vol; setVol: (v: Vol) => void; onExit: () => void; rates: number[] }) {
  const store = useStore();
  const t = useT();
  const project = useEd((s) => s.project);
  const playhead = useEd((s) => s.playhead);
  const playing = useEd((s) => s.playing);
  const rate = useEd((s) => s.rate);
  const [shown, setShown] = React.useState(true);
  const timer = React.useRef(0);
  const show = React.useCallback(() => { setShown(true); clearTimeout(timer.current); timer.current = window.setTimeout(() => setShown(false), 2500); }, []);
  React.useEffect(() => {
    show();
    addEventListener('pointermove', show);
    addEventListener('pointerdown', show);
    return () => { removeEventListener('pointermove', show); removeEventListener('pointerdown', show); clearTimeout(timer.current); };
  }, [show]);
  const latest = React.useRef({ vol, setVol, onExit });
  latest.current = { vol, setVol, onExit };
  React.useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.isComposing || editingBlocked() || e.metaKey || e.ctrlKey || e.altKey || (e.target as HTMLElement | null)?.closest?.('input[type=text], textarea, [contenteditable="true"]')) return;
      const k = e.key.toLowerCase(), l = latest.current;
      const act = k === 'k' ? store.toggle : k === 'm' ? () => l.setVol({ ...l.vol, muted: !l.vol.muted }) : k === 'f' || k === 'escape' ? l.onExit : null;
      if (!act) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      if (!e.repeat) act();
      show();
    };
    addEventListener('keydown', onKey, true);
    return () => removeEventListener('keydown', onKey, true);
  }, [store, show]);
  if (!project) return null;
  const end = projectEnd(project), fps = project.stage.fps.num / project.stage.fps.den;
  return (
    <div className="ed-fullbar" role="toolbar" aria-label={t('editor.full.bar')} data-hidden={!shown && playing ? '' : undefined} data-testid="full-bar" onPointerDown={(e) => e.stopPropagation()}>
      <input type="range" className="ed-fullbar-seek" min={0} max={Math.max(1, end)} step={1} value={Math.min(end, playhead)} aria-label={t('editor.full.seek')} data-testid="full-seek" onKeyDown={rangeKeys}
        aria-valuetext={timecode(playhead, fps)}
        onChange={(e) => store.scrub(Number(e.target.value))} onPointerUp={store.scrubEnd} onPointerCancel={store.scrubEnd} onBlur={store.scrubEnd} onKeyUp={store.scrubEnd} />
      <div className="ed-fullbar-row">
        <button type="button" className="ed-play" onClick={store.toggle} aria-label={t(playing ? 'editor.player.pause' : 'editor.player.play')} data-testid="full-play">
          {playing ? <Pause size={18} fill="currentColor" /> : <Play size={18} fill="currentColor" />}
        </button>
        <span className="ed-tc"><b>{timecode(playhead, fps)}</b><span>{timecode(end, fps)}</span></span>
        <VolumeControl vol={vol} set={setVol} wide />
        <span className="ed-grow" />
        <button type="button" className="ed-bar-btn" aria-label={t('editor.player.rate')} title={t('editor.player.rate')} data-testid="full-rate"
          onClick={() => store.setRate(rates[(rates.indexOf(Math.abs(rate)) + 1) % rates.length]!)}>{Math.abs(rate)}×</button>
        <button type="button" className="ed-bar-btn" aria-label={t('editor.full.exit')} title={t('editor.full.exit')} onClick={onExit} data-testid="full-exit"><Minimize size={15} /></button>
      </div>
    </div>
  );
}
