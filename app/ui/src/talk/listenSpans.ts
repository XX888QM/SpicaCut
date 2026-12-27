import type { EditorStore } from '../editor/store.ts';
import type { TalkScript } from './marks.ts';

type Span = [number, number];

export function listenSpans(script: Pick<TalkScript, 'at' | 'end' | 'ranges'>, edited: boolean, focus = -1): Span[] {
  const chosen = script.ranges[focus];
  const from = chosen ? Math.max(script.at, chosen[0] - 2) : script.at;
  const to = chosen ? Math.min(script.end, chosen[1] + 2) : script.end;
  const spans: Span[] = [];
  let at = from;
  if (edited) for (const [a, b] of script.ranges) {
    if (a >= to) break;
    if (a > at) spans.push([at, a]);
    at = Math.max(at, b);
  }
  if (at < to) spans.push([at, to]);
  return spans.map(([a, b]) => [Math.round(a * 1e6), Math.round(b * 1e6)]);
}

export function audition(store: EditorStore, spans: Span[], ended: () => void) {
  if (!spans.length) { ended(); return () => {}; }
  const { loop, rate, project } = store.state;
  if (store.state.playing) store.pause();
  if (loop) store.toggleLoop();
  let i = 0, stopped = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let last = -1;
  store.peekEnd();
  store.seek(spans[0]![0]);
  let seekRevision = store.seekRevision;
  store.play();
  const stop = () => {
    if (stopped) return;
    stopped = true;
    clearTimeout(timer);
    off();
    if (store.state.playing) store.pause();
    if (loop && !store.state.loop) store.toggleLoop();
    if (rate !== 1 && store.state.rate === 1) store.setRate(rate);
    ended();
  };
  const advance = () => {
    if (stopped) return;
    clearTimeout(timer);
    const next = spans[++i];
    if (!next) return stop();
    seekRevision++;
    store.seek(next[0]);
  };
  const sync = () => {
    const s = store.state;
    if (store.seekRevision !== seekRevision || !s.playing || s.loop || s.rate < 0 || s.project !== project || s.running) return stop();
    if (s.playhead === last || s.playhead < spans[i]![0]) return;
    last = s.playhead;
    const ms = (spans[i]![1] - s.playhead) / (1000 * s.rate);
    clearTimeout(timer);
    if (ms <= 0) advance();
    else if (ms <= 500) timer = setTimeout(advance, ms);
  };
  const off = store.subscribe(sync);
  sync();
  return stop;
}
