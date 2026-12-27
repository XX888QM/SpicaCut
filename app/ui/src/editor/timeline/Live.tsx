import * as React from 'react';
import { createPortal } from 'react-dom';
import { MousePointer2 } from 'lucide-react';
import { useStore, type EditorState } from '../store';
import type { ProjectChanged } from '../types';
import type { Geo, Row } from './Timeline';
import { useT } from '../../i18n/index.ts';
import { script, type Step, type Task } from './livePlan';

const TRAVEL = 760, STAGGER = 78, SETTLE = 400, HOLD = 360;
const colors = ['lime', 'cyan', 'pink', 'amber', 'violet', 'mint', 'blue'];
const tones: Record<Task, number> = {
  split: 0, trim: 3, delete: 2, cutRange: 2, move: 4, caption: 1, audio: 5, voice: 3, music: 5,
  effect: 2, sticker: 6, title: 4, insert: 0, speed: 3, volume: 5, grade: 6, transition: 1, edit: 0, marker: 3, keyframe: 6,
};

type Point = { x: number; y: number };
const clamp = (v: number, min: number, max: number) => Math.max(min, Math.min(max, v));
const mix = (a: Point, b: Point, t: number) => ({ x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t });
const ease = (t: number) => 1 - (1 - t) ** 2 * (1 + 0.8 * t);
const prior = (s: Step) => s.kind === 'strike' || s.kind === 'cut';

function source(lanes: DOMRect, fromChat: boolean): Point {
  const dock = document.querySelector<HTMLElement>('[data-live-source]');
  const button = dock?.querySelector('button');
  const rect = (dock?.dataset.liveSource === 'rail' ? button : dock)?.getBoundingClientRect();
  if (!rect?.width) return { x: innerWidth - 42, y: Math.max(30, lanes.top - 158) };
  const tools = fromChat && dock?.querySelectorAll('[data-live-tool]');
  const tool = tools && tools[tools.length - 1]?.getBoundingClientRect();
  if (tool && tool.width && tool.top >= rect.top + 40 && tool.top + 20 <= rect.bottom)
    return { x: tool.left + 17, y: tool.top + 17 };
  const symbol = dock?.querySelector('header svg')?.getBoundingClientRect();
  if (symbol?.width) return { x: symbol.left + symbol.width / 2, y: symbol.top + symbol.height / 2 };
  return { x: rect.left + rect.width * 0.5, y: rect.top + Math.min(rect.height / 2, 134) };
}

type Tag = Point & { width: number };
function fly(el: HTMLElement, trail: SVGPathElement, a: Point, b: Point, index: number, elapsed: number, width: number, tags: Tag[]) {
  const u = clamp(elapsed / TRAVEL, 0, 1);
  const end = ease(u), start = ease(clamp((elapsed - 166) / TRAVEL, 0, 1));
  const spread = ((index * 3) % 7 - 3) * 31;
  const c = { x: a.x * .65 + b.x * .35 + spread, y: a.y * .26 + b.y * .74 + spread * .7 };
  const along = (i: number, j: number) => mix(mix(a, c, i), mix(c, b, i), j);
  const p = along(end, end);
  const alpha = clamp(elapsed / 100, 0, 1) * clamp((TRAVEL + HOLD - elapsed) / 148, 0, 1);
  el.style.transform = 'translate3d(' + p.x + 'px,' + p.y + 'px,0)';
  el.style.opacity = String(alpha);
  const label = el.lastElementChild as HTMLElement;
  const x = clamp(p.x + 11, 6, innerWidth - width - 6);
  const y = clamp(p.y + (index % 2 ? -23 : 14), 5, innerHeight - 26);
  let opacity = clamp((elapsed - 60) / 90, 0, 1);
  for (const tag of tags) {
    const overlap = Math.min(tag.x + tag.width - x, x + width - tag.x, 22 - Math.abs(tag.y - y));
    opacity = Math.min(opacity, clamp(1 - overlap / 7, 0, 1));
  }
  if (opacity * alpha > .5) tags.push({ x, y, width });
  label.style.opacity = String(opacity);
  label.style.transform = 'translate(' + (x - p.x) + 'px,' + (y - p.y) + 'px)';
  if (start === end) {
    trail.style.opacity = '0';
  } else {
    const q = along(start, start), m = along(start, end);
    trail.setAttribute('d', 'M' + q.x + ' ' + q.y + ' Q' + m.x + ' ' + m.y + ' ' + p.x + ' ' + p.y);
    trail.style.opacity = String(alpha * Math.min(1, (end - start) * 9));
    const g = trail.previousElementSibling as SVGLinearGradientElement;
    g.setAttribute('x1', String(q.x)); g.setAttribute('y1', String(q.y));
    g.setAttribute('x2', String(p.x)); g.setAttribute('y2', String(p.y));
  }
}

type Props = {
  change: ProjectChanged | null;
  motion: EditorState['motion'];
  geo: Geo;
  destinations: Row[];
  root: React.RefObject<HTMLDivElement | null>;
};

export function LiveLayer({ change, motion, geo, destinations, root }: Props) {
  const store = useStore(), t = useT();
  const overlay = React.useRef<HTMLDivElement>(null);
  const uid = React.useId().replace(/[^a-zA-Z0-9_-]/g, '');
  const revision = change?.revision ?? motion!.revision;
  const [plan] = React.useState(() => {
    const before = store.state.liveBefore;
    const { steps, origin } = change && before ? script(before, change) : { steps: motion?.steps ?? [], origin: new Map<string, {track: string; start: number}>() };
    const seen = new Map<Task, number>();
    const used = new Set<number>();
    const tasks = steps.map(s => {
      const count = seen.get(s.task) ?? 0;
      seen.set(s.task, count + 1);
      const number = steps.some(other => other !== s && other.task === s.task) ? count + 1 : undefined;
      let tone = (tones[s.task] + count * 3) % colors.length;
      while (used.has(tone)) tone = (tone + 1) % colors.length;
      used.add(tone);
      if (used.size === colors.length) used.clear();
      return { ...s, number, color: colors[tone]! };
    });
    return { tasks, origin };
  });
  const { tasks } = plan;
  const settled = !!change && store.state.liveBefore === change.project;
  const latest = React.useRef({ geo, destinations });
  const oldRows = React.useRef(geo.rows);
  React.useLayoutEffect(() => {
    latest.current = { geo, destinations };
    if (!settled) oldRows.current = geo.rows;
  }, [geo, destinations, settled]);

  React.useLayoutEffect(() => {
    const panel = overlay.current, lanes = root.current;
    const finish = () => store.finishLive(revision);
    if (!panel || !lanes || !tasks.length) {
      const timer = setTimeout(finish, 0);
      return () => clearTimeout(timer);
    }
    const pointers = panel.querySelectorAll<HTMLElement>('.ed-live-ai');
    const trails = panel.querySelectorAll<SVGPathElement>('.ed-live-trail');
    const widths = Array.from(pointers, p => (p.lastElementChild as HTMLElement).offsetWidth);
    const from = source(lanes.getBoundingClientRect(), !!change);
    const start = performance.now();
    const land = (tasks.length - 1) * STAGGER + TRAVEL;
    let raf = 0, fallback = 0;
    const media = window.matchMedia('(prefers-reduced-motion: reduce)');
    const reduce = () => { if (media.matches) store.skipLive(); };
    if (media.matches) { reduce(); return; }
    media.addEventListener('change', reduce);
    const rowFor = (s: Step) => (prior(s) ? oldRows.current : latest.current.destinations).find(r => r.track.id === s.track);
    function target(s: Step, sc: HTMLElement): Point | null {
      const row = rowFor(s);
      if (!row) return null;
      const { xOf } = latest.current.geo;
      const left = Math.max(0, xOf(s.from) - sc.scrollLeft);
      const right = Math.min(sc.clientWidth, xOf(s.to) - sc.scrollLeft);
      const top = Math.max(0, row.y - sc.scrollTop);
      const bottom = Math.min(sc.clientHeight, row.y + row.h - sc.scrollTop);
      if (right < left || (s.from < s.to && right === left) || (s.task !== 'marker' && top >= bottom)) return null;
      return { x: (left + right) / 2, y: s.task === 'marker' ? -14 : (top + bottom) / 2 };
    }
    if (change && !tasks.some(s => target(s, lanes))) {
      const first = tasks[0]!;
      lanes.scrollLeft = Math.max(0, latest.current.geo.xOf(first.from) - lanes.clientWidth / 3);
      const r = rowFor(first);
      if (r && first.task !== 'marker') lanes.scrollTop = Math.max(0, r.y + (r.h - lanes.clientHeight) / 2);
    }

    const frame = () => {
      const time = performance.now() - start;
      const box = lanes.getBoundingClientRect();
      const tags: Tag[] = [];
      const points = tasks.map(s => target(s, lanes));
      points.forEach((point, i) => {
        if (!point) {
          pointers[i]!.style.opacity = trails[i]!.style.opacity = '0';
          return;
        }
        const to = { x: box.left + point.x, y: box.top + point.y };
        fly(pointers[i]!, trails[i]!, from, to, i, time - i * STAGGER, widths[i]!, tags);
      });
      if (time < land + HOLD) {
        if (document.hidden) fallback = window.setTimeout(frame, 32);
        else raf = requestAnimationFrame(frame);
      }
    };
    frame();
    const swap = window.setTimeout(() => {
      if (change) store.settleLive(change);
    }, land + 95);
    const end = window.setTimeout(finish, land + SETTLE + 185);
    return () => {
      media.removeEventListener('change', reduce);
      cancelAnimationFrame(raf);
      clearTimeout(fallback); clearTimeout(swap); clearTimeout(end);
    };
  }, [root, revision, store, change, tasks, plan]);

  const flipped = React.useRef(false);
  React.useLayoutEffect(() => {
    if (!settled || !root.current || flipped.current) return;
    flipped.current = true;
    const positions = new Map<string, Point>();
    for (const r of oldRows.current) for (const c of r.track.clips) positions.set(c.id, { x: geo.xOf(c.start), y: r.y });
    const animations: Animation[] = [];
    for (const el of root.current.querySelectorAll<HTMLElement>('.ed-row .ed-clip[data-clip-id]')) {
      const id = el.dataset.clipId!;
      const origin = plan.origin.get(id);
      const prev = positions.get(id) ?? (origin && { x: geo.xOf(origin.start), y: oldRows.current.find(r => r.track.id === origin.track)?.y });
      const end = el.style.transform;
      const row = el.closest<HTMLElement>('[data-track]')?.dataset.track;
      const y = row && geo.rowOf(row)?.y;
      if (!prev) {
        animations.push(el.animate([{ translate: '0 -12px', opacity: 0 }, { translate: '0 0', opacity: 1 }], { duration: 300, easing: 'ease-out' }));
      } else {
        const begin = 'translate(' + prev.x + 'px,' + ((prev.y ?? 0) - (y || 0)) + 'px)';
        if (prev.y === y && end === 'translateX(' + prev.x + 'px)') continue;
        animations.push(el.animate([{ transform: begin }, { transform: end }], { duration: SETTLE, easing: 'cubic-bezier(.3,.85,.2,1)' }));
      }
    }
    return () => animations.forEach(a => a.cancel());
  }, [settled, root, geo, plan]);

  if (!tasks.length) return null;
  return <>
    <div className="ed-live" aria-hidden>
      {tasks.map((s, i) => {
        if (s.task === 'marker' || (settled && prior(s))) return null;
        const r = (prior(s) ? geo.rows : destinations).find(row => row.track.id === s.track);
        if (!r) return null;
        const delay = i * STAGGER + TRAVEL - 65;
        const style = { left: geo.xOf(s.from), top: r.y, height: r.h, width: Math.max(3, geo.xOf(s.to - s.from)),
          color: 'var(--flight-' + s.color + ')', animationDelay: delay + 'ms' };
        if (s.kind === 'cut') return <i key={i} className="ed-live-blade" style={{ ...style, top: r.y - 5, height: r.h + 10, width: 2 }} />;
        if (s.kind === 'strike' && change) return <div key={i} className="ed-live-strike" style={{ ...style, color: undefined }}>
          <span>{s.note || t(s.task === 'trim' ? 'editor.live.trimmed' : 'editor.live.deleted')}</span>
        </div>;
        return <i key={i} className="ed-live-ring" style={style} />;
      })}
    </div>
    {createPortal(<div ref={overlay} className="ed-live-flights" data-testid="live-flights" aria-hidden="true">
      <svg className="ed-live-paths" width="100%" height="100%">
        {tasks.map((s, i) => <g key={i} style={{ color: 'var(--flight-' + s.color + ')' }}>
          <linearGradient id={uid + 'tail' + i} gradientUnits="userSpaceOnUse">
            <stop stopColor="currentColor" stopOpacity="0" />
            <stop offset="1" stopColor="currentColor" />
          </linearGradient>
          <path className="ed-live-trail" fill="none" stroke={'url(#' + uid + 'tail' + i + ')'} strokeWidth="2.5" strokeLinecap="round" />
        </g>)}
      </svg>
      {tasks.map((s,i) => <div key={i} className="ed-live-ai" data-testid="live-cursor" data-track={s.track} data-tone={s.color}
        style={{ color: 'var(--flight-' + s.color + ')', animationDelay: i * STAGGER + TRAVEL - 50 + 'ms' }}>
        <MousePointer2 size={19} fill="currentColor" strokeWidth={1.7} />
        <span data-number={s.number}>{t(`editor.live.action.${s.task}`)}</span>
      </div>)}
    </div>, document.body)}
  </>;
}
