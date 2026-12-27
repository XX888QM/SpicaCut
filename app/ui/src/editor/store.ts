import * as React from 'react';
import { findClip, frameUs, projectEnd } from './geom';
import { t } from '../i18n/index.ts';
import { automaticEdits } from '../i18n/zh/editor.ts';
import { representatives, script, type Step } from './timeline/livePlan.ts';
import { SECOND, type EditorBackend, type FeatureProgress, type FeatureResult, type Op, type PreviewWarning, type Project, type ProjectChanged, type Source, type Us } from './types';

export type Tool = 'select' | 'split';
export const TRACK_MIN = 20, TRACK_MAX = 160;
export interface ClipRef { id: string; name: string; kind: string; start: Us; end: Us }
export type EditorAction =
  | { kind: 'talk' | 'captions' | 'record' | 'tts' | 'beats' | 'crop' | 'models'; clip?: string; detail?: unknown }
  | { kind: 'export' }
  | { kind: 'refer'; clips: ClipRef[] };

export interface Running { name: string; label: string; clip?: string; progress: FeatureProgress | null }
export interface FeatureNote { key: string; lines: string[]; warn?: string; tone: 'ok' | 'warn' | 'error' }

export interface EditorState {
  project: Project | null;
  unsaved: boolean;
  selection: string[];
  playhead: Us;
  skim: Us | null;
  playing: boolean;
  rate: number;
  zoom: number;
  tool: Tool;
  snap: boolean;
  previewAxis: boolean;
  live: ProjectChanged | null;
  liveBefore: Project | null;
  motion?: { revision: number; steps: Step[]; started: number };
  toast: string | null;
  focus: string | null;
  range: [Us, Us] | null;
  running: Running | null;
  notes: Record<string, FeatureNote>;
  previewError: string | null;
  previewWarnings: PreviewWarning[];
  boxFor: string | null;
  loop: boolean;
  coverSize: [number, number] | null;
  popup: Popup | null;
  comparing: boolean;
  trackH: Record<string, number>;
  oldTrackH: Record<string, number>;
  wordTicks: Record<string, { text: string; start: Us }[]>;
  gap: { track: string; from: Us; to: Us } | null;
}

export type Popup =
  | { kind: 'look'; x: number; y: number }
  | { kind: 'keys'; x: number; y: number }
  | { kind: 'feature'; name: string; clips?: string[]; x: number; y: number }
  | { kind: 'marker'; id: string; x: number; y: number }
  | { kind: 'reselect'; clip: string; x: number; y: number }
  | { kind: 'replace'; clip: string; source: Source; fresh?: boolean; x: number; y: number }
  | { kind: 'rename'; clip: string; x: number; y: number };

type Listener = () => void;

export class EditorStore {
  state: EditorState = {
    unsaved: false,
    project: null, selection: [], playhead: 0, skim: null, playing: false, rate: 1, zoom: 40, tool: 'select',
    snap: true, previewAxis: false, live: null, liveBefore: null, toast: null, focus: null, range: null, running: null, notes: {}, previewError: null, previewWarnings: [], boxFor: null, loop: false, coverSize: null, popup: null, comparing: false, trackH: {}, oldTrackH: {}, wordTicks: {}, gap: null,
  };
  private listeners = new Set<Listener>();
  private queue: ProjectChanged[] = [];
  private raf = 0;
  private toastTimer = 0;
  onAction: (a: EditorAction) => void = () => {};

  constructor(readonly backend: EditorBackend) { this.subscribe(this.loopCheck); }

  get = () => this.state;
  subscribe = (l: Listener) => { this.listeners.add(l); return () => this.listeners.delete(l); };
  set(patch: Partial<EditorState>) {
    this.state = { ...this.state, ...patch };
    if (this.state.gap && (this.state.selection.length || 'project' in patch)) this.state.gap = null;
    this.listeners.forEach((l) => l());
  }

  private revision = -1;
  canUndo = false;
  canRedo = false;

  async start(): Promise<() => void> {
    const off = this.backend.onChanged((e) => this.changed(e));
    const offPv = this.backend.preview?.onState((st) => {
      if ((st.error ?? null) !== this.state.previewError) this.set({ previewError: st.error ?? null });
      const w = st.warnings ?? [];
      if (JSON.stringify(w) !== JSON.stringify(this.state.previewWarnings)) this.set({ previewWarnings: w });
      if (st.peeking || this.scrubbing || (!st.playing && performance.now() < this.quietUntil)) return;
      this.set({ playhead: Math.round(st.at), playing: st.playing, ...(st.rate ? { rate: st.rate } : {}) });
    });
    const opened = await this.backend.open();
    this.changed(opened);
    if (opened.historyWarning) this.say(opened.historyWarning);
    const draft = this.backend.draftId?.();
    if (draft) this.backend.uiGet?.('trackHeights').then((v) => { const m = (v as Record<string, Record<string, number>> | undefined)?.[draft]; if (m) this.set({ oldTrackH: m }); }, () => {});
    return () => { off(); offPv?.(); };
  }

  changed = (e: ProjectChanged) => {
    if (e.revision < this.revision || (e.revision === this.revision && e.by !== 'open')) return;
    this.revision = e.revision;
    this.canUndo = !!e.canUndo; this.canRedo = !!e.canRedo;
    if (this.state.unsaved !== !!e.unsaved) this.set({ unsaved: !!e.unsaved });
    const before = this.queue.at(-1)?.project ?? this.state.live?.project ?? this.state.project;
    const remote = e.by === 'ai' || e.by === 'mcp';
    const local = e.by === 'ui' && automaticEdits.has(e.undoLabel ?? '');
    const show = before && !e.unsaved && e.ops?.length && (local || remote) &&
      activeTimeline(before) === activeTimeline(e.project) && !reducedMotion();
    const now = performance.now();
    let motion: EditorState['motion'];
    if (show && now < this.skipUntil) this.skipUntil = now + 3000;
    else if (show && remote) {
      this.queue.push(e);
      this.nextLive();
      return;
    } else if (show && before) {
      const { steps } = script(before, e);
      const prev = this.state.motion;
      if (steps.length) motion = { revision: e.revision, started: now,
        steps: prev && now - prev.started < 180 ? representatives([...prev.steps, ...steps]) : steps };
    }
    if (this.state.live) {
      this.queue = [];
      this.set({ live: null, liveBefore: null });
    }
    this.take(e.project, motion);
  };
  private take(project: Project, motion?: EditorState['motion']) {
    const prev = this.state.project, was = activeTimeline(prev), now = activeTimeline(project);
    if (prev && was !== now) return this.switched(prev, project, was, now);
    const sel = this.state.selection.filter((id) => findClip(project, id));
    this.set({ project, motion, selection: sel, playhead: Math.min(this.state.playhead, projectEnd(project)) });
    if (this.state.loop && !this.state.range) this.syncLoop();
  }
  private perTab = new Map<string | null, Pick<EditorState, 'selection' | 'playhead' | 'zoom' | 'range'>>();
  private switched(prev: Project, project: Project, was: string | null, now: string | null) {
    const other = (p: Project, not: string | null) => (p.timelines?.length === 2 ? p.timelines.find((t) => t.id !== not)?.id ?? null : null);
    const s = this.state;
    this.perTab.set(was ?? other(project, now), { selection: s.selection, playhead: s.playhead, zoom: s.zoom, range: s.range });
    const back = this.perTab.get(now ?? other(prev, was));
    this.set({ project, motion: undefined, selection: (back?.selection ?? []).filter((id) => findClip(project, id)), zoom: back?.zoom ?? s.zoom, range: back?.range ?? null, popup: null });
    this.seek(back?.playhead ?? 0);
    if (this.state.loop) this.syncLoop();
  }
  private nextLive() {
    if (this.state.live) return;
    const e = this.queue.shift();
    if (!e) return;
    this.set({ live: e, liveBefore: this.state.project, motion: undefined });
  }
  private skipUntil = 0;
  settleLive = (change: ProjectChanged) => {
    if (this.state.live !== change) return;
    this.take(change.project);
    this.set({ liveBefore: change.project });
  };
  skipLive = () => {
    const last = this.queue.at(-1) ?? this.state.live;
    this.queue = [];
    this.skipUntil = performance.now() + 3000;
    this.set({ live: null, liveBefore: null, motion: undefined });
    if (last) this.take(last.project);
  };
  finishLive = (revision: number) => {
    if (this.state.motion?.revision === revision) { this.set({ motion: undefined }); return; }
    const e = this.state.live;
    if (e?.revision !== revision) return;
    this.set({ live: null, liveBefore: null });
    if (this.state.project !== e.project) this.take(e.project);
    this.nextLive();
  };

  settle = () => { if (this.state.live) this.skipLive(); };
  apply = async (ops: Op[], group?: string) => {
    if (!ops.length) return;
    this.settle();
    if (this.state.running) this.say(t('editor.store.queued', { label: this.state.running.label }));
    await this.run(this.backend.apply(ops, group));
  };
  applyChecked = async (ops: Op[], project: Project) => {
    if (!ops.length || this.state.project !== project || this.state.running || this.state.live) return null;
    try {
      const before = this.revision;
      const result = await this.backend.apply(ops, undefined, before);
      this.changed(result);
      if (result.undoStep !== true || !result.canUndo || result.unsaved) return null;
      return result.revision > before && this.revision === result.revision ? result.revision : null;
    } catch (err) { this.say(errText(err)); return null; }
  };
  undoChecked = async (revision: number, undo = () => this.backend.undo(revision)) => {
    if (this.revision !== revision || this.state.running || this.state.live) return 'stale';
    try {
      const result = await undo();
      this.changed(result);
      return result.revision > revision ? 'undone' : 'failed';
    } catch (err) {
      if (err && typeof err === 'object' && 'code' in err && err.code === 'stale') return 'stale';
      this.say(errText(err));
      return 'failed';
    }
  };
  undo = () => this.run(this.backend.undo());
  redo = () => this.run(this.backend.redo());
  setTrackH = (track: string, h: number | null, save = true) => {
    const next = { ...this.state.trackH };
    if (h == null) delete next[track]; else next[track] = Math.round(Math.max(TRACK_MIN, Math.min(TRACK_MAX, h)));
    const t = this.state.project?.tracks.find((x) => x.id === track);
    if (!t || t.locked) return;
    if (!save) return this.set({ trackH: next });
    const value = next[track] ?? null;
    delete next[track];
    this.set({ trackH: next });
    if ((t.height ?? null) !== value) void this.apply([{ op: 'set_track', track, path: '/height', value }]);
    const draft = this.backend.draftId?.();
    if (draft && track in this.state.oldTrackH) {
      const oldTrackH = { ...this.state.oldTrackH };
      delete oldTrackH[track];
      this.set({ oldTrackH });
      void this.backend.uiSet?.('trackHeights', { [draft]: { [track]: null } }).catch(() => {});
    }
  };
  goStep = (at: number) => (this.backend.editStepsGo ? this.run(this.backend.editStepsGo(at)) : Promise.resolve());
  private async run(p: Promise<ProjectChanged>) {
    try { this.changed(await p); } catch (err) { this.say(errText(err)); }
  }

  say(text: string) {
    this.set({ toast: text });
    clearTimeout(this.toastTimer);
    this.toastTimer = window.setTimeout(() => this.set({ toast: null }), 2600);
  }

  select = (id: string | null, add = false) => {
    if (id === null) return this.set({ selection: [] });
    const s = this.state.selection;
    this.set({ selection: add ? (s.includes(id) ? s.filter((x) => x !== id) : [...s, id]) : [id] });
  };

  private scrubbing = false;
  private quietUntil = 0;
  seekRevision = 0;
  private clampT(t: Us) { const p = this.state.project; return Math.max(0, Math.min(p ? projectEnd(p) : 0, Math.round(t))); }
  seek = (t: Us) => {
    this.seekRevision++;
    const at = this.clampT(t);
    this.set({ playhead: at });
    this.quietUntil = performance.now() + 300;
    this.backend.preview?.seek(at).catch(() => {});
  };
  runFeature = async (name: string, input: Record<string, unknown>, label: string, key: string, judge?: (r: { lines: string[]; data: Record<string, unknown> | null }) => FeatureNote, call?: () => Promise<FeatureResult>): Promise<FeatureResult | null> => {
    const fc = this.backend.feature;
    if (!fc) { this.say(t('editor.store.appOnly')); return null; }
    if (this.state.running) { this.say(t('editor.store.busy', { label: this.state.running.label })); return null; }
    const clip = typeof input.clip === 'string' ? input.clip : Array.isArray(input.clips) ? String(input.clips[0]) : undefined;
    this.set({ running: { name, label, clip, progress: null } });
    const off = fc.onProgress((p) => { if (this.state.running?.name === p.name || !p.name) this.set({ running: { ...this.state.running!, progress: p } }); });
    const put = (n: FeatureNote) => this.set({ notes: { ...this.state.notes, [key]: n } });
    try {
      const r = await (call ? call() : fc.run(name, input));
      put(judge ? judge({ lines: r.lines ?? [], data: r.data ?? null }) : { key, lines: r.lines ?? [], tone: 'ok' });
      return r;
    } catch (e) {
      const code = typeof e === 'object' && e && 'code' in e ? String((e as { code: unknown }).code) : '';
      const msg = errText(e);
      if (code === 'cancelled') put({ key, lines: [t('editor.store.stopped')], tone: 'warn' });
      else if (code === 'busy') put({ key, lines: [t('editor.store.draftBusy', { msg })], tone: 'warn' });
      else if (needsModels(msg)) { put({ key, lines: [msg], tone: 'error' }); openModels({ feature: name, message: msg }, this); }
      else put({ key, lines: [msg], tone: 'error' });
      return null;
    } finally {
      off();
      this.set({ running: null });
    }
  };
  stopFeature = () => { this.backend.feature?.cancel().catch(() => {}); };
  importDocs = async (paths: string[], at: Us) => {
    const go = this.backend.docsImport;
    if (!go) return this.say(t('editor.store.docsAppOnly'));
    for (const path of paths) {
      const r = await this.runFeature('yunxin.docs-import', { path }, t('editor.store.importing', { file: path.split(/[\\/]/).pop() ?? path }), 'tl:yunxin.docs-import', undefined, async () => {
        const d = await go(path, at);
        return { lines: d.lines, data: { pages: d.items.length, clips: d.clips } };
      });
      if (!r) return;
      at += Number(r.data?.pages ?? 0) * 3 * SECOND;
    }
  };
  dropNote = (key: string) => { const n = { ...this.state.notes }; delete n[key]; this.set({ notes: n }); };

  peek = (t: Us) => { this.set({ skim: this.clampT(t) }); this.backend.preview?.peek(this.clampT(t)).catch(() => {}); };
  peekEnd = () => { if (this.state.skim === null) return; this.set({ skim: null }); this.backend.preview?.peekEnd().catch(() => {}); };
  setRate = (rate: number) => {
    const r = rate < 0 ? Math.min(-0.5, Math.max(-2, rate)) : Math.min(4, Math.max(0.25, rate));
    this.set({ rate: r });
    this.backend.preview?.rate(r).catch(() => {});
  };
  setIn = () => { const t = this.state.playhead, r = this.state.range; this.setRange(t, r && r[1] > t ? r[1] : Infinity); };
  setOut = () => { const t = this.state.playhead, r = this.state.range; this.setRange(r && r[0] < t ? r[0] : 0, t); };
  setRange = (a: Us, b: Us) => {
    const start = this.clampT(Math.min(a, b)), end = this.clampT(Math.max(a, b));
    if (end > start) { this.set({ range: [start, end] }); this.syncLoop(); }
  };
  clearRange = () => { this.set({ range: null }); this.syncLoop(); };
  scrub = (t: Us) => {
    this.seekRevision++;
    const at = this.clampT(t);
    this.set({ playhead: at });
    if (!this.backend.preview) return;
    this.scrubbing = true;
    this.backend.preview.scrub(at).catch(() => {});
  };
  scrubEnd = () => {
    if (!this.scrubbing) return;
    this.scrubbing = false;
    this.quietUntil = performance.now() + 300;
    this.backend.preview?.scrubEnd().catch(() => {});
  };
  step(frames: number) {
    const p = this.state.project;
    if (p) this.seek(this.state.playhead + frames * frameUs(p));
  }

  play = (rate = 1) => {
    if (this.backend.preview) {
      if (rate !== this.state.rate) this.setRate(rate);
      this.set({ playing: true });
      this.backend.preview.play().catch((e) => this.say(errText(e)));
      return;
    }
    cancelAnimationFrame(this.raf);
    const end = this.state.project ? projectEnd(this.state.project) : 0;
    if (rate > 0 && this.state.playhead >= end) this.set({ playhead: 0 });
    this.set({ playing: true, rate });
    let last = performance.now();
    const tick = (now: number) => {
      const p = this.state.project;
      if (!p || !this.state.playing) return;
      const t = this.state.playhead + (now - last) * 1000 * this.state.rate;
      last = now;
      const end = projectEnd(p);
      if (t >= end || t <= 0) { this.set({ playhead: Math.max(0, Math.min(end, t)), playing: false }); return; }
      this.set({ playhead: Math.round(t) });
      this.raf = requestAnimationFrame(tick);
    };
    this.raf = requestAnimationFrame(tick);
  };
  pause = () => {
    this.once = false;
    cancelAnimationFrame(this.raf);
    this.set({ playing: false });
    this.backend.preview?.pause().catch(() => {});
  };
  toggle = () => (this.state.playing ? this.pause() : this.play(Math.abs(this.state.rate) || 1));

  playRange = () => {
    const r = this.state.range;
    if (!r) return this.say(t('editor.store.setRange'));
    this.seek(r[0]);
    this.play(Math.abs(this.state.rate) || 1);
    this.once = true;
  };
  toggleLoop = () => { this.set({ loop: !this.state.loop }); this.syncLoop(); };
  private syncLoop() {
    const s = this.state;
    this.backend.preview?.loop?.(s.loop, s.loop ? s.range ?? undefined : undefined).catch((e) => this.say(errText(e)));
  }
  private once = false;
  private wasPlaying = false;
  private loopCheck = () => {
    const s = this.state, p = s.project, was = this.wasPlaying;
    this.wasPlaying = s.playing;
    const uiLoop = s.loop && !this.backend.preview?.loop;
    if (!p || !(uiLoop || this.once) || s.rate < 0) return;
    const [a, b] = s.range ?? [0, projectEnd(p)];
    const f = frameUs(p);
    if (!(s.playing ? s.playhead >= b - f / 2 : was && s.playhead >= b - f)) return;
    if (this.once) { this.pause(); return; }
    this.seek(a);
    if (!s.playing) this.play(Math.abs(s.rate) || 1);
  };
}

export function judgeMask(r: { lines: string[]; data: Record<string, unknown> | null }): FeatureNote {
  const key = 'mask';
  const clean = (ls: string[]) => ls.filter((l) => !/打好了/.test(l));
  if (r.data?.ok === false) return { key, tone: 'warn', warn: t('editor.store.maskLeft', { line: r.lines[0] ?? t('editor.store.maskFace') }), lines: clean(r.lines.slice(1)) };
  if (r.data?.checked === false) return { key, tone: 'warn', warn: t('editor.store.maskBoxOnly'), lines: clean(r.lines) };
  return { key, tone: 'ok', lines: r.lines };
}

export const needsModels = (m: string) => /还没装/.test(m) && /下载/.test(m);

let modelsOpener: ((need: { feature: string; message: string }) => void) | null = null;
export function setModelsOpener(fn: typeof modelsOpener) { modelsOpener = fn; }
function openModels(need: { feature: string; message: string }, store: EditorStore) {
  if (modelsOpener) modelsOpener(need); else store.onAction({ kind: 'models', detail: need });
}

export const errText = (e: unknown) => (typeof e === 'object' && e && 'message' in e ? String((e as { message: unknown }).message) : String(e));

export const activeTimeline = (p: Project | null) => p?.timelines?.find((t) => !t.body)?.id ?? null;

export const reducedMotion = () => typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;

export const StoreContext = React.createContext<EditorStore | null>(null);
export function useStore(): EditorStore {
  const s = React.useContext(StoreContext);
  if (!s) throw new Error('EditorStore is not in StoreContext');
  return s;
}
export function useEd<T>(pick: (s: EditorState) => T): T {
  const store = useStore();
  return React.useSyncExternalStore(store.subscribe, () => pick(store.state));
}
