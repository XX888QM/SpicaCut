
export type Us = number;
export const SECOND = 1_000_000;

export type TrackKind = 'video' | 'text' | 'sticker' | 'effect' | 'audio' | 'caption';

export type Speed = { constant: number } | { curve: [number, number][] };

export interface Transform { x: number; y: number; scale_x: number; scale_y: number; rotation: number; flip_h: boolean; flip_v: boolean }
export interface Crop { left: number; top: number; right: number; bottom: number }
export interface Adjust { [k: string]: number }
export interface Anim { name: string; duration: Us }
export interface Visual {
  transform: Transform; crop: Crop; corner_radius: number; opacity: number; blend: string;
  mask?: { shape: string; x: number; y: number; w: number; h: number; rotation: number; feather: number; radius: number; invert: boolean } | null;
  adjust: Adjust; filter?: { name: string; intensity: number } | null;
  anim: { in?: Anim; out?: Anim; loop?: Anim };
}
export interface AudioProps { volume: number; fade_in: Us; fade_out: Us; voice?: string | null; denoise: boolean;  muted?: boolean }
import type { CaptionStyle, TextStyle } from './core.gen';
export type { CaptionStyle, Paint, TextStyle } from './core.gen';
export interface WordTime { text: string; start: Us; end: Us }

export type Source =
  | { type: 'video'; path: string; duration?: Us }
  | { type: 'image'; path: string }
  | { type: 'audio'; path: string; duration?: Us; stream?: number }
  | { type: 'freeze'; path: string; at: Us }
  | { type: 'text'; text: string; max_width?: number; style?: TextStyle; word_art?: string }
  | { type: 'cue'; text: string; words?: WordTime[]; second?: string }
  | { type: 'sticker'; name: string }
  | { type: 'effect'; name: string; params?: Record<string, number> }
  | { type: 'template'; template: string; params?: unknown; duration?: Us }
  | { type: 'solid'; color: string }
  | { type: 'compound'; tracks: Track[] };

export interface Keyframe { at: Us; value: number; ease?: string }

export interface Clip {
  id: string;
  name?: string;
  source: Source;
  start: Us;
  src_in: Us;
  src_out: Us;
  speed?: Speed;
  reverse?: boolean;
  disabled?: boolean;
  link?: string | null;
  visual?: Visual;
  audio?: AudioProps;
  keyframes?: Record<string, Keyframe[]>;
  transition?: { kind: string; duration: Us } | null;
  len?: Us;
  timeline?: string | null;
  caption_style?: CaptionStyle | null;
  face_mask?: { faces?: boolean; picks?: unknown[]; frames?: { oval?: boolean }[][] } | null;
}

export interface Track {
  id: string; kind: TrackKind; name?: string; main?: boolean;
  locked?: boolean; hidden?: boolean; muted?: boolean; solo?: boolean;
  height?: number;
  clips: Clip[];
  caption_style?: CaptionStyle | null;
}

export interface Marker { id: string; at: Us; label?: string; color?: string | null }

export interface Project {
  version: number; name: string;
  stage: { width: number; height: number; fps: { num: number; den: number }; background?: unknown;
     motion_blur?: { samples: number; shutter: number } | null };
  settings: { magnet: boolean; linkage: boolean; snap?: boolean; preview_axis?: boolean; [k: string]: unknown };
  tracks: Track[];
  markers?: Marker[];
  meta?: Record<string, string>;
  cover?: { at?: Us; image?: string; text?: string; sub?: string; style?: string;
    designs?: import('./cover/doc').CoverDesign[]; main?: number } | null;
  timelines?: Timeline[];
}

export interface Timeline { id: string; name: string; body?: { tracks: Track[]; [k: string]: unknown } | null }

export type Edge = 'start' | 'end';

export type { Op } from './core.gen';
import type { Op } from './core.gen';

export interface ProjectChanged {
  historyWarning?: string;
  id?: string;
  unsaved?: boolean;
  revision: number;
  project: Project;
  created: string[];
  canUndo?: boolean;
  undoStep?: boolean;
  canRedo?: boolean;
  by: 'open' | 'ui' | 'ai' | 'mcp' | 'undo' | 'redo';
  undoLabel?: string | null;
  ops?: Op[];
  notes?: (string | null)[];
}

export interface PreviewState { id?: string; at: Us; playing: boolean; scrubbing?: boolean; rate?: number;  peeking?: boolean;  error?: string | null;
   warnings?: PreviewWarning[];
   levels?: Levels | null }
export interface Levels { peak: [number, number]; rms: [number, number] }
export interface EditStep { label: string; op?: string; count: number }
export interface PreviewWarning { clip: string; kind: 'matte' | 'face_points' }
export interface PreviewControl {
  seek(at: Us): Promise<void>;
  play(): Promise<void>;
  pause(): Promise<void>;
  toggle(): Promise<void>;
  scrub(at: Us): Promise<void>;
  scrubEnd(): Promise<void>;
  onState(cb: (s: PreviewState) => void): () => void;
  rate(rate: number): Promise<void>;
  peek(t: Us): Promise<void>;
  peekEnd(): Promise<void>;
  loop?(on: boolean, range?: [Us, Us]): Promise<void>;
  layersAt?(t: Us): Promise<{ id: string; quad: Quad }[]>;
  compare?(on: boolean, clip?: string): Promise<void>;
  volume?(volume: number, muted: boolean): Promise<void>;
  uncrop?(clip: string | null): Promise<void>;
  fullscreen?(on: boolean): Promise<boolean>;
  trial?(ops: Op[] | null): Promise<void>;
}
export type Quad = [[number, number], [number, number], [number, number], [number, number]];

export interface FeatureInfo {
  id: string; title: string; description: string; effects: string;
  input?: { properties?: Record<string, { type?: string | string[]; enum?: (string | number)[]; description?: string; minimum?: number; maximum?: number;  labels?: Record<string, string>;  counts?: Record<string, number> }> };
}
export interface FeatureResult { lines: string[]; data: Record<string, unknown> | null }
export interface FeatureProgress { name: string; task: string; done: number; total: number; message: string }
export interface FeatureControl {
  list(): Promise<FeatureInfo[]>;
  run(name: string, input: Record<string, unknown>): Promise<FeatureResult>;
  cancel(): Promise<void>;
  onProgress(cb: (p: FeatureProgress) => void): () => void;
}

export interface Voice { id: string; name: string; gender?: string; sample?: string; engine: string }
export interface VoiceControl {
  list(): Promise<Voice[]>;
  speak(req: { text: string; voice?: string; at?: Us; captions?: boolean; hold?: boolean }): Promise<{ lines: string[] }>;
  sampleSrc(sample: string): string;
  onProgress(cb: (p: { done: number; total: number; message: string }) => void): () => void;
}

export interface Filmstrip { path: string; thumbW: number; thumbH: number; times: number[] }
export interface Waveform { peaks: [number, number][]; perSec: number }

export interface EditorBackend {
  open(): Promise<ProjectChanged>;
  editSteps?(): Promise<{ steps: EditStep[]; at: number }>;
  editStepsGo?(at: number): Promise<ProjectChanged>;
  apply(ops: Op[],  group?: string, expectedRevision?: number): Promise<ProjectChanged>;
  undo(expectedRevision?: number): Promise<ProjectChanged>;
  redo(): Promise<ProjectChanged>;
  snapPoints(project: Project, exclude: string[]): Promise<Us[]>;
  thumbs(path: string, count: number, maxW: number, maxH: number): Promise<Filmstrip & { src: string }>;
  waveform(path: string, pxPerSec: number): Promise<Waveform>;
  preview?: PreviewControl;
  feature?: FeatureControl;
  voice?: VoiceControl;
  onChanged(cb: (e: ProjectChanged) => void): () => void;
  onMenu?(cb: (action: string) => void): () => void;
  exportCover?(req: { at: Us; title?: string;  platform?: string;
     sub?: string; style?: string }): Promise<string>;
  coverWarnings?(): Promise<string[]>;
  coverDoc?(): Promise<import('./cover/doc').CoverDoc>;
  coverPreview?(design: import('./cover/doc').CoverDesign): Promise<import('./cover/doc').CoverDrawn>;
  reveal?(path: string): Promise<void>;
  record?: { start(): Promise<string>; stop(): Promise<{ path: string; clip: string }> };
  pickMedia?(): Promise<{ path: string; kind: 'video' | 'audio' | 'image'; duration?: Us } | null>;
  pickVideo?(): Promise<string | null>;
  importMedia?(path: string): Promise<{ path: string; kind: 'video' | 'audio' | 'image'; duration?: Us }>;
  pickFile?(kinds: string[]): Promise<string | null>;
  draftId?(): string;
  mediaSrc?(path: string): string;
  uiGet?(key: string): Promise<unknown>;
  uiSet?(key: string, value: unknown): Promise<void>;
  menuKeys?(keys: Record<string, string | null>): Promise<void>;
  docsImport?(path: string, at?: Us): Promise<{ items: unknown[]; clips: string[]; lines: string[] }>;
}
