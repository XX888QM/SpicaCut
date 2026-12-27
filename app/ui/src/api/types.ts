
export type Us = number;
export type Id = string;
export const US = 1_000_000;

export interface Feature { id: string; title: string; description: string; input: unknown; effects: 'read' | 'write' | 'spend' | 'send' }

export interface CmdError { code: string; message: string }

export type MenuAction =
  | 'settings' | 'connect_ai' | 'search' | 'ui_larger' | 'ui_smaller' | 'ui_actual'
  | 'new_project' | 'open_project_folder' | 'open_home' | 'import_media' | 'export'
  | 'split' | 'zoom_in' | 'zoom_out' | 'zoom_fit'
  | 'help';

export interface AppInfo {
  name: string; version: string;
  edition: 'self';
  dataDir: string; projectsDir: string; exportsDir: string;
  modules: Record<'core' | 'media' | 'export' | 'models' | 'ai' | 'preview' | 'mcp', 'ready' | 'stub'>;
}

export interface ProjectInfo {
  warning?: string;
  id: Id; name: string; dir: string;
  temporary?: boolean;
  createdAt: number; modifiedAt: number;
  width?: number; height?: number;
  duration?: Us;
  cover?: string | null;
}
export interface TrashedProject extends ProjectInfo { deletedAt: number; size: number }
export interface StorageInfo { projectsDir: string; free: number | null; total: number | null; drafts: { id: Id; name: string; size: number }[]; trash: number }
export interface Purged { freed: number; deleted: string[]; kept: { id: Id; name: string; usedBy: string[] }[] }

export interface Project {
  name: string;
  stage: { width: number; height: number; fps: { num: number; den: number } };
  settings?: { magnet?: boolean; linkage?: boolean };
  tracks: Track[];
  [k: string]: unknown;
}
export interface Track { id: Id; kind: 'video' | 'text' | 'sticker' | 'effect' | 'audio' | 'caption'; name?: string; main?: boolean; locked?: boolean; clips: Clip[]; [k: string]: unknown }
export interface Clip { id: Id; name?: string; source: { type: string; [k: string]: unknown }; start: Us; src_in?: Us; src_out: Us; speed?: { constant: number } | { curve: [number, number][] }; [k: string]: unknown }
export type Op = { op: string; [k: string]: unknown };

export interface MepStatus { state: 'open' | 'stopped' | 'expired' | 'offline'; expiresAt?: number }

export interface McpActivity {
  source?: 'mcp' | 'mep';
  id: string;
  project: string | null;
  action: string;
  state: 'running' | 'done' | 'failed';
  at: number;
  count?: number;
  ops?: string[];
  revision?: number;
  clip?: string;
  feature?: string;
}

export interface Changed {
  historyWarning?: string;
  undoStep?: boolean;
  ops?: Op[];
  unsaved?: boolean;
  id: Id; revision: number; project: Project; created: Id[];
  canUndo: boolean; canRedo: boolean;
  by: 'open' | 'ui' | 'ai' | 'mcp' | 'undo' | 'redo';
}

export interface HistoryItem {
  snap: string; at: number ; reason: string; size: number ;
  summary: string; manual: boolean;
}
export interface HistoryPeek extends Omit<HistoryItem, 'size'> {
  poster: string | null; clips: number; captions: number; duration: Us;
}

export interface ShelfEntry { path: string; name: string; size: number; addedAt: number; missing: boolean; duplicate: boolean; drafts: string[]; usedBy: string[] }
export interface MediaItem {
  path: string; name: string;
  kind: 'video' | 'audio' | 'image';
  duration?: Us; width?: number; height?: number; fps?: number;
  hasAudio: boolean; audioStreams?: number; size: number; addedAt: number; modifiedAt?: number;
  from?: string;
  missing?: boolean;
  markIn?: Us; markOut?: Us;
}
export interface MissingMedia { path: string; name: string; size: number }
export interface Relinked { found: { from: string; to: string }[]; still: string[] }
export interface Filmstrip { path: string; thumbW: number; thumbH: number; times: number[] }
export interface Waveform { peaks: [number, number][]; perSec: number }

export interface ExportOptions {
  output?: string; width?: number; height?: number;
  fps?: number;
  codec?: VideoCodec;
  alpha?: AlphaFormat;
  quality?: 'normal' | 'high' | 'master'; range?: [Us, Us]; ranges?: [Us, Us][];
  frame?: string; fill?: 'contain' | 'cover'; bitrate?: number; sizeMb?: number;
  audio?: boolean; loudness?: number; sidecar?: 'srt' | 'vtt' | 'txt'; cover?: boolean; coverIndices?: number[];
  workers?: number; coverFirst?: boolean; templateClip?: string; templateScale?: number;
  timeline?: Id;
}
export type AlphaFormat = 'prores4444' | 'hevc_alpha' | 'vp9' | 'png';
export type VideoCodec = 'h264' | 'hevc' | 'prores422hq';
export interface ExportJob {
  job: string; id: Id; output: string; queued?: boolean; files?: string[];
  retryable?: boolean; interrupted?: boolean; restored?: boolean; createdAt?: number; persistenceError?: string;
  kind?: 'video' | 'gif' | 'audio';
  warnings?: string[];
  state: 'running' | 'done' | 'failed' | 'cancelled';
  progress: number; fps?: number; etaSec?: number; error?: string;
}

export interface ExtraOptions { path?: string; timeline?: Id }
export interface SubtitlesOptions extends ExtraOptions { format: 'srt' | 'vtt' | 'txt'; ranges?: [Us, Us][] }
export interface GifOptions extends ExtraOptions { from_us: Us; to_us: Us; more?: { long?: number; fps?: number; frame?: string; fill?: 'contain' | 'cover' } }
export interface AudioOptions extends ExtraOptions { format: 'm4a' | 'mp3' | 'wav'; ranges?: [Us, Us][]; loudness?: number }

export interface OldDraft { path: string; name: string; modifiedAt: number; duration?: Us }
export interface OldDraftImported { id: Id; name: string; notCarried: string[]; changed: string[]; report: string }

export interface JianyingResult { folder: string; left_out: string[]; changed: string[] }
export interface EditorProjectResult { file: string; subtitles: string | null; left_out: string[]; changed: string[];
  media?: string | null }
export interface SlidesExported { path: string; pages: number; lines: string[] }
export type SlidesFormat = 'png' | 'jpg' | 'zip' | 'pdf' | 'pptx';
export interface DocsImported { items: MediaItem[]; clips: Id[]; lines: string[];  missing?: string[] }
export interface LostData { clip: Id; kind: 'matte' | 'face_points' }

export interface ChatTask {
  id: string;
  task: number;
  seq: number;
  step: number;
  phase: 'planning' | 'waiting' | 'running' | 'finished' | 'stopped' | 'failed';
  paused: boolean;
  stale: boolean;
  undone: boolean;
  canUndo: boolean;
  before: { revision: number; clips: number; duration: number; tracks: number; cues: number };
  after: ChatTask['before'];
  steps: { name: string; state: 'waiting' | 'running' | 'done' | 'failed' | 'skipped' | 'stopped' }[];
}

export interface UpdateInfo { checked: boolean; current: string; latest?: string; newer: boolean; url?: string; notes?: string }

export interface ModelProgress {
  id: string;
  phase: 'downloading' | 'verifying' | 'extracting' | 'done' | 'failed' | 'cancelled';
  downloaded: number; total: number; speedBps: number; etaSec: number | null; error?: string;
}
export interface ModelPack {
  id: string; name: string; description: string; kind: string; features: string[]; license: string;
  downloadSize: number; sizeOnDisk: number;
  status: 'missing' | 'installed' | 'outdated';
  version?: string; latest?: string; job?: ModelProgress;
  noUrl: boolean;
  files: PackFile[];
}
export interface PackFile {
  name: string; size: number; optional: boolean; noUrl: boolean; installed: boolean;
  title?: string; titleEn?: string;
}
export interface RunningJob { name: string; title: string; by: 'ui' | 'mcp'; secs: number }

export interface ChatLine { role: 'user' | 'assistant'; text: string;  refs?: string[] }
export interface ChatRunning { running: boolean; seq: number; history: ChatLine[]; user?: ChatLine; events?: AgentEvent[] }
export type AgentEvent =
  | { type: 'text'; text: string }
  | { type: 'reasoning'; text: string }
  | { type: 'tool_start'; id: string; name: string }
  | { type: 'tool_call'; id: string; name: string; args: unknown }
  | { type: 'tool_result'; id: string; name: string; ok: boolean; text: string }
  | { type: 'usage'; usage: { prompt_tokens: number; completion_tokens: number; [k: string]: unknown }; cost_micro: number | null; guessed: boolean }
  | { type: 'done'; reason: 'finished' | 'step_limit' | 'cancelled'; steps: number }
  | { type: 'error'; kind: string; message: string };

export type Provider = 'custom';
export interface Settings {
  ai: { provider: Provider; model?: string; baseUrl?: string; thinking: boolean; vision: boolean; keys?: { custom?: string } };
  export: { dir?: string; codec: VideoCodec; quality: 'normal' | 'high' | 'master' };
  shop?: { name?: string };
  preview?: { keepPitch: boolean; scrubAudio: boolean; proxyOn?: boolean; proxySize?: 540 | 720 | 1080; finePreview?: boolean };
  storage?: { autoEmptyBin: boolean; home?: string };
  media?: { copyOnImport: boolean };
  ui: Record<string, unknown>;
  cloneVoice?: { home?: string; voices?: string };
  localVoice?: { home?: string; voices?: string; enabled?: boolean };
}
type DeepPartial<T> = { [K in keyof T]?: NonNullable<T[K]> extends object ? DeepPartial<NonNullable<T[K]>> | null : T[K] | null };

export interface AiClient {
  id: string; name: string; note: string;
  detected: boolean; connected: boolean | null;
  how: string[]; hand: string; config: string; file: string;
}

export type LibraryTab = 'audio' | 'text' | 'sticker' | 'effect' | 'transition' | 'filter' | 'animation' | 'template';
export interface LibraryItem {
  id: string;
  group: string;
  name: string;
  kind: LibraryTab;
  thumb?: string;
  preview?: string;
  duration?: Us;
  ref: string;
  about?: string;
  template?: TemplateSpec;
  name_en?: string;
  group_en?: string;
  about_en?: string;
}

export interface TemplateSpec {
  make?: 'product' | 'car' | 'promo' | 'talk';
  slots: { name: string; secs: number; kind: 'photo' | 'video' | 'any' }[];
  fields: {
    id: string; name: string; default: string; lines?: boolean;
    maxLen?: number;
    kind?: 'text' | 'lines' | 'times' | 'photos' | 'photo';
    hint?: string;
  }[];
  themes: { name: string; color?: string; id?: string }[];
  talk?: boolean;
}

export type FavKind = 'media' | LibraryTab;
export interface Fav {
  key: string; kind: FavKind;
  item: MediaItem | LibraryItem;
  missing: boolean; addedAt: number;
}
export interface Folder { id: string; name: string; createdAt: number }
export interface Folders { folders: Folder[]; placed: Record<Id, string> }
export interface PackPlan { name: string; bytes: number; files: number; outside: number; missing: string[]; fonts: string[]; masked: string[] }
export interface Packed { path: string; bytes: number; missing: string[]; fonts: string[] }
export interface PackOpened { id: Id; name: string; missing: string[]; fonts: string[] }
export type CacheId = 'proxy' | 'computed' | 'try' | 'versions' | 'export' | 'thumbs' | 'models';
export interface CachePart { id: CacheId; name: string; about: string; bytes: number; twice: boolean }
export interface CacheCleared { freed: number; skipped: string[] }

export interface TemplateFill { media: { path: string; video: boolean; secs?: number }[]; texts: Record<string, string>; theme: number;
   starts?: Record<string, number> }

export interface Commands {
  app_info: [void, AppInfo];
  voice_change_voices: [{ apiKey: string }, { id: string; name: string; description: string }[]];
  voice_change_make: [{ id: Id; clip: import('../editor/types').Clip; voice: string; apiKey: string; confirmed: boolean }, string];
  voice_change_use: [{ id: Id; preview: string; apply: boolean }, void];
  app_take_links: [void, string[]];
  app_play: [{ path: string; job?: string }, void];
  app_reveal: [{ path: string }, void];
  app_open_url: [{ url: string }, void];
  dialog_pick_media: [{ original?: string; video?: boolean } | undefined, string[]];
  dialog_pick_save: [{ name: string }, string | null];
  dialog_pick_folder: [{ media?: boolean } | undefined, string | null];

  project_list: [{ editing?: Id; covers?: boolean } | undefined, ProjectInfo[]];
  project_cover: [{ id: Id; modifiedAt?: number }, string | null];
  project_create: [{ name?: string; temporary?: boolean }, ProjectInfo];
  project_finish_start: [{ id: Id }, void];
  project_retry_save: [{ id: Id }, void];
  project_snapshot: [{ id: Id }, Changed];
  batch_folder: [{ path: string }, string[]];
  highlight_listen: [{ id: Id; revision: number }, { lines: string[]; data: {
    lines?: { at: number; end: number; text: string }[]; state: 'ready' | 'silent' | 'missing';
  } }];
  batch_create: [{ spec: import('../studio/batchPlan.ts').BatchSpec }, ProjectInfo];
  batch_preview: [{ spec: import('../studio/batchPlan.ts').BatchSpec }, string];
  brand_voices: [void, { id: string; name: string }[]];
  highlight_create: [{ id: Id; cut: { revision: number; start: Us; end: Us; title: string; cues: {start: Us; end: Us; text: string}[] } }, ProjectInfo];
  broll_probe: [{ paths: string[] }, MediaItem[]];
  media_audition: [{ id: Id; token: string; ops: Op[]; times: Us[]; small: boolean }, string[]];
  media_audition_cancel: [{ token: string }, void];
  platform_version: [{ id: Id; platform: string; mode: string; seconds: number; preview: boolean; token?: string; revision?: number },
    { draft?: ProjectInfo; poster?: string | null; duration: Us; tracked: number; centered: number; preserved: number; captions: number; layers?: number; safe: number[] }];
  platform_cancel: [{ token: string }, void];
  preflight_verify: [{ id: Id; job: string }, void];
  preflight_output: [{ id: Id; job: string; run: string }, { issues: { kind: string; at: Us; end?: Us; boxes?: number[][] }[]; samples: number; visionSamples: number; fps: number; aspect: number }];
  preflight_scan: [{ id: Id; run: string }, { issues: { kind: string; at: Us; end?: Us; boxes?: number[][] }[]; samples: number; visionSamples?: number }];
  preflight_cancel: [{ run: string }, void];
  project_open: [{ id: Id }, Changed];
  project_close: [{ id: Id }, void];
  project_rename: [{ id: Id; name: string }, ProjectInfo];
  project_delete: [{ id: Id }, void];
  project_trash_list: [void, TrashedProject[]];
  project_restore: [{ id: Id }, ProjectInfo];
  media_shelf: [{ paths: string[]; folders: string[]; duplicates: boolean }, { entries: ShelfEntry[]; warnings: string[] }];
  media_trial: [{ id: Id; at: Us; ops: Op[] }, string];
  storage_info: [void, StorageInfo];
  storage_move: [{ home: string }, { projectsDir: string; drafts: number; bytes: number; left: string[] }];
  project_purge: [{ ids: Id[] }, Purged];
  project_trash_empty: [void, Purged];

  media_import: [{ id: Id; paths: string[] }, MediaItem[]];
  media_shots: [{ id: Id; path: string }, { at: Us; end?: Us; sharp: number; light: number; thumb?: string }[]];
  media_list: [{ id: Id }, MediaItem[]];
  media_remove: [{ id: Id; path: string }, void];
  media_marks: [{ id: Id; path: string; markIn?: Us; markOut?: Us }, MediaItem];
  media_missing: [{ id: Id }, MissingMedia[]];
  media_relink: [{ id: Id; folder: string }, Relinked];
  media_thumbs: [{ path: string; count: number; maxW: number; maxH: number }, Filmstrip];
  media_waveform: [{ path: string; pxPerSec: number }, Waveform];

  edit_apply: [{ id: Id; ops: Op[]; group?: string; expectedRevision?: number }, Changed];
  edit_undo: [{ id: Id; expectedRevision?: number }, Changed];
  edit_redo: [{ id: Id }, Changed];

  preview_attach: [{ id: Id; rect: { x: number; y: number; w: number; h: number } }, void];
  preview_seek: [{ id: Id; at: Us }, void];
  preview_play: [{ id: Id }, void];
  preview_pause: [{ id: Id }, void];

  export_start: [{ id: Id; options: ExportOptions }, ExportJob];
  export_retry: [{ job: string; folder?: string }, ExportJob];
  export_cancel: [{ job: string }, void];
  export_jobs: [void, ExportJob[]];
  export_subtitles: [{ id: Id } & SubtitlesOptions, string];
  export_gif: [{ id: Id } & GifOptions, string];
  export_audio_stems: [{ id: Id; folder?: string; name?: string } & Omit<AudioOptions, 'path'>, string[]];
  export_audio: [{ id: Id } & AudioOptions, string];
  export_jianying: [{ id: Id; path?: string }, JianyingResult];
  export_premiere: [{ id: Id; path?: string; render?: boolean; collect?: boolean }, EditorProjectResult];
  export_fcpxml: [{ id: Id; path?: string; render?: boolean; collect?: boolean }, EditorProjectResult];
  export_otio: [{ id: Id; path?: string; render?: boolean; collect?: boolean }, EditorProjectResult];
  export_slides: [{ id: Id; format: SlidesFormat; path?: string; size?: number; at_us?: Us[]; frame?: string; fill?: string }, SlidesExported];
  dialog_pick_doc: [void, string | null];
  docs_import: [{ id: Id; path: string; at?: Us; per_page_secs?: number }, DocsImported];

  app_check_update: [void, UpdateInfo];
  old_drafts_list: [void, OldDraft[]];
  old_draft_import: [{ path: string }, OldDraftImported];
  project_duplicate: [{ id: Id }, ProjectInfo];

  history_list: [{ id: Id }, HistoryItem[]];
  history_peek: [{ id: Id; snap: string }, HistoryPeek];
  history_recover: [{ id: Id; snap: string }, ProjectInfo];
  history_restore: [{ id: Id; snap: string }, Changed];
  history_snapshot: [{ id: Id; reason?: string }, string | null];

  models_list: [void, ModelPack[]];
  models_download: [{ id: string }, void];
  models_cancel: [{ id: string }, void];
  models_remove: [{ id: string }, void];
  models_missing: [{ feature: string }, string[]];
  models_install_file: [{ id: string; paths: string[] }, void];
  models_locate: [{ id: string }, string[]];
  dialog_pick_files: [void, string[]];

  ai_chat_send: [{ id: Id; text: string;  clips?: string[] }, void];
  mcp_activity: [void, McpActivity[]];
  mep_status: [{ id: Id }, MepStatus];
  mep_start: [{ id: Id }, string];
  mep_stop: [{ id: Id }, void];
  ai_chat_task: [{ id: Id }, ChatTask | null];
  ai_chat_control: [{ id: Id; task: number; step: number; action: 'pause' | 'resume' | 'skip' | 'undo' }, Changed | null];
  ai_chat_stop: [{ id: Id }, void];
  ai_chat_history: [{ id: Id }, ChatLine[]];
  ai_chat_running: [{ id: Id }, ChatRunning];
  ai_chat_clear: [{ id: Id }, void];

  settings_get: [void, Settings];
  settings_set: [{ patch: DeepPartial<Settings> }, Settings];
  shell_set_lang: [{ lang: 'zh' | 'en' }, void];

  ai_clients_list: [void, { server: string; launcher: string; ready: boolean; clients: AiClient[] }];
  ai_clients_connect: [{ client: string; on: boolean }, { backup: string; message: string }];
  ai_folders_list: [void, string[]];
  ai_folders_add: [void, string[] | null];
  ai_folders_remove: [{ path: string }, string[]];
  ai_test: [void, { ok: boolean; message: string }];
  ai_publish_copy: [{ ask: { subject: string; points?: string[]; brand?: string; category?: 'general' | 'mobility' | 'food' | 'tutorial' | 'product' | 'service' | 'lifestyle'; lang: 'zh' | 'en'; avoid?: string[] } },
    { titles: string[]; platforms: Record<'douyin' | 'xiaohongshu' | 'channels', { caption: string; tags: string[]; coverTitle: string }> }];
  ai_find_typos: [{ id: Id; run?: string; revision?: number }, { errors: { at: Us; wrong: string; right: string }[]; skipped: number }];

  preview_keep_pitch: [{ on: boolean }, void];
  preview_scrub_audio: [{ on: boolean }, void];
  preview_render: [{ action: 'render' | 'status' | 'cancel' | 'clear' }, { available: boolean; state: 'idle' | 'making' | 'ready' | 'failed'; ready: number; total: number; hits: number; error?: string | null }];
  app_diagnose: [void, string];

  feature_list: [void, Feature[]];
  feature_run: [{ id: Id; name: string; input?: Record<string, unknown> }, { lines: string[]; data: any }]; // eslint-disable-line @typescript-eslint/no-explicit-any
  feature_cancel: [{ id: Id }, void];
  feature_running: [{ id: Id }, RunningJob | null];

  library_list: [{ tab: LibraryTab }, LibraryItem[]];

  fav_list: [void, Fav[]];
  fav_set: [{ kind: FavKind; item: MediaItem | LibraryItem; on: boolean }, Fav[]];
  folder_list: [void, Folders];
  folder_create: [{ name: string }, Folders];
  folder_rename: [{ folder: string; name: string }, Folders];
  folder_delete: [{ folder: string }, Folders];
  folder_move: [{ ids: Id[]; folder?: string | null }, Folders];
  pack_plan: [{ id: Id; history?: boolean; fonts?: boolean }, PackPlan];
  pack_start: [{ id: Id; history?: boolean; fonts?: boolean; masksOk?: boolean; dir: string; zip: boolean }, Packed];
  pack_cancel: [void, void];
  pack_open: [{ path: string; name?: string }, PackOpened];
  dialog_pick_zip: [void, string | null];
  cache_usage: [void, CachePart[]];
  cache_clear: [{ cat: CacheId; keep?: Id | null; twice?: boolean }, CacheCleared];
}

export interface EventMap {
  'preflight:progress': { run: string; progress: number };
  menu: { action: MenuAction };
  'deep-link': { url: string };
  'project:focus': { id: Id };
  'media:skipped': { id: Id; items: { path: string; message: string }[] };
  'media:imported': { id: Id };
  'mcp:activity': McpActivity;
  'project:changed': Changed;
  'preview:state': { id: Id; playing: boolean; at: Us; error?: string | null; warnings?: LostData[] };
  'export:progress': ExportJob;
  'model:progress': ModelProgress;
  'ai:event': { id: Id; event: AgentEvent; seq?: number };
  'settings:changed': Settings;
  'ai:task': ChatTask;
  'export:finished': ExportJob;
  'settings:open': { page: 'ai'; reason: string };
  'feature:progress': { id: Id; name: string; task: string; done: number; total: number; message: string; by?: 'ui' | 'mcp' };
  'pack:progress': { phase: 'pack' | 'open'; done: number; total: number };
}

export const DRAG_TYPE = 'application/x-yunxin-material';
export type Dragged = { from: 'media'; item: MediaItem; range?: [Us, Us] } | { from: 'library'; item: LibraryItem };
