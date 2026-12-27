export const SHELL: Record<string, Record<string, { ts: string; rust: string; optional: boolean }>> = {
  ai_chat_clear: { id: { ts: "string", rust: "String", optional: false } },
  ai_chat_control: { id: { ts: "string", rust: "String", optional: false }, task: { ts: "number", rust: "u64", optional: false }, step: { ts: "number", rust: "usize", optional: false }, action: { ts: "string", rust: "String", optional: false } },
  ai_chat_history: { id: { ts: "string", rust: "String", optional: false } },
  ai_chat_running: { id: { ts: "string", rust: "String", optional: false } },
  ai_chat_send: { id: { ts: "string", rust: "String", optional: false }, text: { ts: "string", rust: "String", optional: false }, clips: { ts: "string[]", rust: "Option<Vec<String>>", optional: true } },
  ai_chat_stop: { id: { ts: "string", rust: "String", optional: false } },
  ai_chat_task: { id: { ts: "string", rust: "String", optional: false } },
  ai_clients_connect: { client: { ts: "string", rust: "String", optional: false }, on: { ts: "boolean", rust: "bool", optional: false } },
  ai_clients_list: {  },
  ai_find_typos: { id: { ts: "string", rust: "String", optional: false }, run: { ts: "string", rust: "Option<String>", optional: true }, revision: { ts: "number", rust: "Option<u64>", optional: true } },
  ai_folders_add: {  },
  ai_folders_list: {  },
  ai_folders_remove: { path: { ts: "string", rust: "String", optional: false } },
  ai_publish_copy: { ask: { ts: "CopyAsk", rust: "CopyAsk", optional: false } },
  ai_test: {  },
  app_check_update: {  },
  app_diagnose: {  },
  app_info: {  },
  app_open_url: { url: { ts: "string", rust: "String", optional: false } },
  app_play: { path: { ts: "string", rust: "String", optional: false }, job: { ts: "string", rust: "Option<String>", optional: true } },
  app_reveal: { path: { ts: "string", rust: "String", optional: false } },
  app_take_links: {  },
  batch_create: { spec: { ts: "BatchSpec", rust: "BatchSpec", optional: false } },
  batch_folder: { path: { ts: "string", rust: "String", optional: false } },
  batch_preview: { spec: { ts: "BatchSpec", rust: "BatchSpec", optional: false } },
  brand_voices: {  },
  broll_probe: { paths: { ts: "string[]", rust: "Vec<String>", optional: false } },
  cache_clear: { cat: { ts: "string", rust: "String", optional: false }, keep: { ts: "string", rust: "Option<String>", optional: true }, twice: { ts: "boolean", rust: "Option<bool>", optional: true } },
  cache_usage: {  },
  cover_doc: { id: { ts: "string", rust: "String", optional: false } },
  cover_preview: { id: { ts: "string", rust: "String", optional: false }, design: { ts: "unknown", rust: "Value", optional: false } },
  debug_menu_text: {  },
  debug_preview_frame: { id: { ts: "string", rust: "String", optional: false }, path: { ts: "string", rust: "String", optional: false }, at: { ts: "number", rust: "Option<i64>", optional: true }, scrub: { ts: "boolean", rust: "Option<bool>", optional: true }, long: { ts: "number", rust: "Option<u32>", optional: true } },
  debug_snapshot: { path: { ts: "string", rust: "String", optional: false } },
  dialog_pick_doc: {  },
  dialog_pick_file: { id: { ts: "string", rust: "String", optional: false }, kinds: { ts: "string[]", rust: "Vec<String>", optional: false } },
  dialog_pick_files: {  },
  dialog_pick_folder: { media: { ts: "boolean", rust: "Option<bool>", optional: true } },
  dialog_pick_media: { original: { ts: "string", rust: "Option<String>", optional: true }, video: { ts: "boolean", rust: "Option<bool>", optional: true } },
  dialog_pick_save: { name: { ts: "string", rust: "String", optional: false } },
  dialog_pick_zip: {  },
  docs_import: { id: { ts: "string", rust: "String", optional: false }, path: { ts: "string", rust: "String", optional: false }, at: { ts: "number", rust: "Option<i64>", optional: true }, per_page_secs: { ts: "number", rust: "Option<f64>", optional: true } },
  edit_apply: { id: { ts: "string", rust: "String", optional: false }, ops: { ts: "unknown[]", rust: "Vec<Op>", optional: false }, group: { ts: "string", rust: "Option<String>", optional: true }, expectedRevision: { ts: "number", rust: "Option<u64>", optional: true } },
  edit_redo: { id: { ts: "string", rust: "String", optional: false } },
  edit_snap_points: { id: { ts: "string", rust: "String", optional: false }, exclude: { ts: "string[]", rust: "Option<Vec<String>>", optional: true } },
  edit_steps: { id: { ts: "string", rust: "String", optional: false } },
  edit_steps_go: { id: { ts: "string", rust: "String", optional: false }, at: { ts: "number", rust: "usize", optional: false } },
  edit_undo: { id: { ts: "string", rust: "String", optional: false }, expectedRevision: { ts: "number", rust: "Option<u64>", optional: true } },
  export_audio: { id: { ts: "string", rust: "String", optional: false }, format: { ts: "string", rust: "String", optional: false }, path: { ts: "string", rust: "Option<String>", optional: true }, ranges: { ts: "unknown[]", rust: "Option<Vec<?>>", optional: true }, loudness: { ts: "number", rust: "Option<f64>", optional: true }, timeline: { ts: "string", rust: "Option<String>", optional: true } },
  export_audio_stems: { id: { ts: "string", rust: "String", optional: false }, format: { ts: "string", rust: "String", optional: false }, folder: { ts: "string", rust: "Option<String>", optional: true }, name: { ts: "string", rust: "Option<String>", optional: true }, ranges: { ts: "unknown[]", rust: "Option<Vec<?>>", optional: true }, loudness: { ts: "number", rust: "Option<f64>", optional: true }, timeline: { ts: "string", rust: "Option<String>", optional: true } },
  export_cancel: { job: { ts: "string", rust: "String", optional: false } },
  export_cover: { id: { ts: "string", rust: "String", optional: false }, t_us: { ts: "number", rust: "Option<i64>", optional: true }, title: { ts: "string", rust: "Option<String>", optional: true }, path: { ts: "string", rust: "Option<String>", optional: true }, platform: { ts: "string", rust: "Option<String>", optional: true }, width: { ts: "number", rust: "Option<u32>", optional: true }, height: { ts: "number", rust: "Option<u32>", optional: true }, style: { ts: "string", rust: "Option<String>", optional: true }, sub: { ts: "string", rust: "Option<String>", optional: true } },
  export_cover_warnings: { id: { ts: "string", rust: "String", optional: false } },
  export_fcpxml: { id: { ts: "string", rust: "String", optional: false }, path: { ts: "string", rust: "Option<String>", optional: true }, render: { ts: "boolean", rust: "Option<bool>", optional: true }, collect: { ts: "boolean", rust: "Option<bool>", optional: true }, masks_ok: { ts: "boolean", rust: "Option<bool>", optional: true } },
  export_gif: { id: { ts: "string", rust: "String", optional: false }, from_us: { ts: "number", rust: "i64", optional: false }, to_us: { ts: "number", rust: "i64", optional: false }, path: { ts: "string", rust: "Option<String>", optional: true }, more: { ts: "GifMore", rust: "Option<GifMore>", optional: true }, timeline: { ts: "string", rust: "Option<String>", optional: true } },
  export_jianying: { id: { ts: "string", rust: "String", optional: false }, path: { ts: "string", rust: "Option<String>", optional: true }, masks_ok: { ts: "boolean", rust: "Option<bool>", optional: true } },
  export_jobs: {  },
  export_otio: { id: { ts: "string", rust: "String", optional: false }, path: { ts: "string", rust: "Option<String>", optional: true }, render: { ts: "boolean", rust: "Option<bool>", optional: true }, collect: { ts: "boolean", rust: "Option<bool>", optional: true }, masks_ok: { ts: "boolean", rust: "Option<bool>", optional: true } },
  export_premiere: { id: { ts: "string", rust: "String", optional: false }, path: { ts: "string", rust: "Option<String>", optional: true }, render: { ts: "boolean", rust: "Option<bool>", optional: true }, collect: { ts: "boolean", rust: "Option<bool>", optional: true }, masks_ok: { ts: "boolean", rust: "Option<bool>", optional: true } },
  export_retry: { job: { ts: "string", rust: "String", optional: false }, folder: { ts: "string", rust: "Option<String>", optional: true } },
  export_slides: { id: { ts: "string", rust: "String", optional: false }, format: { ts: "'png' | 'jpg' | 'zip' | 'pdf' | 'pptx'", rust: "SlidesFormat", optional: false }, path: { ts: "string", rust: "Option<String>", optional: true }, size: { ts: "number", rust: "Option<u32>", optional: true }, at_us: { ts: "number[]", rust: "Option<Vec<i64>>", optional: true }, frame: { ts: "string", rust: "Option<String>", optional: true }, fill: { ts: "string", rust: "Option<String>", optional: true } },
  export_start: { id: { ts: "string", rust: "String", optional: false }, options: { ts: "ExportOptions", rust: "ExportOptions", optional: false } },
  export_subtitles: { id: { ts: "string", rust: "String", optional: false }, format: { ts: "string", rust: "String", optional: false }, path: { ts: "string", rust: "Option<String>", optional: true }, ranges: { ts: "unknown[]", rust: "Option<Vec<?>>", optional: true }, timeline: { ts: "string", rust: "Option<String>", optional: true } },
  fav_list: {  },
  fav_set: { kind: { ts: "string", rust: "String", optional: false }, item: { ts: "unknown", rust: "Value", optional: false }, on: { ts: "boolean", rust: "bool", optional: false } },
  feature_cancel: { id: { ts: "string", rust: "String", optional: false } },
  feature_list: {  },
  feature_run: { id: { ts: "string", rust: "String", optional: false }, name: { ts: "string", rust: "String", optional: false }, input: { ts: "unknown", rust: "Option<Value>", optional: true } },
  feature_running: { id: { ts: "string", rust: "String", optional: false } },
  folder_create: { name: { ts: "string", rust: "String", optional: false } },
  folder_delete: { folder: { ts: "string", rust: "String", optional: false } },
  folder_list: {  },
  folder_move: { ids: { ts: "string[]", rust: "Vec<String>", optional: false }, folder: { ts: "string", rust: "Option<String>", optional: true } },
  folder_rename: { folder: { ts: "string", rust: "String", optional: false }, name: { ts: "string", rust: "String", optional: false } },
  fonts_list: {  },
  highlight_create: { id: { ts: "string", rust: "String", optional: false }, cut: { ts: "Cut", rust: "Cut", optional: false } },
  highlight_listen: { id: { ts: "string", rust: "String", optional: false }, revision: { ts: "number", rust: "u64", optional: false } },
  history_list: { id: { ts: "string", rust: "String", optional: false } },
  history_peek: { id: { ts: "string", rust: "String", optional: false }, snap: { ts: "string", rust: "String", optional: false } },
  history_recover: { id: { ts: "string", rust: "String", optional: false }, snap: { ts: "string", rust: "String", optional: false } },
  history_restore: { id: { ts: "string", rust: "String", optional: false }, snap: { ts: "string", rust: "String", optional: false } },
  history_snapshot: { id: { ts: "string", rust: "String", optional: false }, reason: { ts: "string", rust: "Option<String>", optional: true } },
  layers_at: { id: { ts: "string", rust: "String", optional: false }, t_us: { ts: "number", rust: "i64", optional: false } },
  library_list: { tab: { ts: "string", rust: "String", optional: false } },
  mcp_activity: {  },
  media_audition: { id: { ts: "string", rust: "String", optional: false }, token: { ts: "string", rust: "String", optional: false }, ops: { ts: "unknown[]", rust: "Vec<Op>", optional: false }, times: { ts: "number[]", rust: "Vec<i64>", optional: false }, small: { ts: "boolean", rust: "bool", optional: false } },
  media_audition_cancel: { token: { ts: "string", rust: "String", optional: false } },
  media_import: { id: { ts: "string", rust: "String", optional: false }, paths: { ts: "string[]", rust: "Vec<String>", optional: false } },
  media_list: { id: { ts: "string", rust: "String", optional: false } },
  media_marks: { id: { ts: "string", rust: "String", optional: false }, path: { ts: "string", rust: "String", optional: false }, markIn: { ts: "number", rust: "Option<i64>", optional: true }, markOut: { ts: "number", rust: "Option<i64>", optional: true } },
  media_missing: { id: { ts: "string", rust: "String", optional: false } },
  media_proxy_cancel: { path: { ts: "string", rust: "Option<String>", optional: true } },
  media_relink: { id: { ts: "string", rust: "String", optional: false }, folder: { ts: "string", rust: "String", optional: false } },
  media_remove: { id: { ts: "string", rust: "String", optional: false }, path: { ts: "string", rust: "String", optional: false } },
  media_shelf: { paths: { ts: "string[]", rust: "Vec<String>", optional: false }, folders: { ts: "string[]", rust: "Vec<String>", optional: false }, duplicates: { ts: "boolean", rust: "bool", optional: false } },
  media_shots: { id: { ts: "string", rust: "String", optional: false }, path: { ts: "string", rust: "String", optional: false } },
  media_thumbs: { path: { ts: "string", rust: "String", optional: false }, count: { ts: "number", rust: "u32", optional: false }, maxW: { ts: "number", rust: "u32", optional: false }, maxH: { ts: "number", rust: "u32", optional: false } },
  media_trial: { id: { ts: "string", rust: "String", optional: false }, ops: { ts: "unknown[]", rust: "Vec<Op>", optional: false }, at: { ts: "number", rust: "i64", optional: false } },
  media_waveform: { path: { ts: "string", rust: "String", optional: false }, pxPerSec: { ts: "number", rust: "f64", optional: false } },
  menu_set_keys: { keys: { ts: "unknown", rust: "HashMap<String, Option<String>>", optional: false } },
  mep_start: { id: { ts: "string", rust: "String", optional: false } },
  mep_status: { id: { ts: "string", rust: "String", optional: false } },
  mep_stop: { id: { ts: "string", rust: "String", optional: false } },
  models_cancel: { id: { ts: "string", rust: "String", optional: false } },
  models_download: { id: { ts: "string", rust: "String", optional: false } },
  models_install_file: { id: { ts: "string", rust: "String", optional: false }, paths: { ts: "string[]", rust: "Vec<String>", optional: false } },
  models_list: {  },
  models_locate: { id: { ts: "string", rust: "String", optional: false } },
  models_missing: { feature: { ts: "string", rust: "String", optional: false } },
  models_remove: { id: { ts: "string", rust: "String", optional: false } },
  old_draft_import: { path: { ts: "string", rust: "String", optional: false } },
  old_drafts_list: {  },
  pack_cancel: {  },
  pack_open: { path: { ts: "string", rust: "String", optional: false }, name: { ts: "string", rust: "Option<String>", optional: true } },
  pack_plan: { id: { ts: "string", rust: "String", optional: false }, history: { ts: "boolean", rust: "Option<bool>", optional: true }, fonts: { ts: "boolean", rust: "Option<bool>", optional: true } },
  pack_start: { id: { ts: "string", rust: "String", optional: false }, dir: { ts: "string", rust: "String", optional: false }, zip: { ts: "boolean", rust: "bool", optional: false }, history: { ts: "boolean", rust: "Option<bool>", optional: true }, fonts: { ts: "boolean", rust: "Option<bool>", optional: true }, masksOk: { ts: "boolean", rust: "Option<bool>", optional: true } },
  platform_cancel: { token: { ts: "string", rust: "String", optional: false } },
  platform_version: { id: { ts: "string", rust: "String", optional: false }, platform: { ts: "string", rust: "String", optional: false }, mode: { ts: "string", rust: "String", optional: false }, seconds: { ts: "number", rust: "u32", optional: false }, preview: { ts: "boolean", rust: "bool", optional: false }, token: { ts: "string", rust: "Option<String>", optional: true }, revision: { ts: "number", rust: "Option<u64>", optional: true } },
  preflight_cancel: { run: { ts: "string", rust: "String", optional: false } },
  preflight_output: { id: { ts: "string", rust: "String", optional: false }, job: { ts: "string", rust: "String", optional: false }, run: { ts: "string", rust: "String", optional: false } },
  preflight_scan: { id: { ts: "string", rust: "String", optional: false }, run: { ts: "string", rust: "String", optional: false } },
  preflight_verify: { id: { ts: "string", rust: "String", optional: false }, job: { ts: "string", rust: "String", optional: false } },
  preview_attach: { id: { ts: "string", rust: "String", optional: false }, rect: { ts: "Rect", rust: "Rect", optional: false } },
  preview_compare: { id: { ts: "string", rust: "String", optional: false }, on: { ts: "boolean", rust: "bool", optional: false }, clip: { ts: "string", rust: "Option<String>", optional: true } },
  preview_fullscreen: { on: { ts: "boolean", rust: "bool", optional: false } },
  preview_keep_pitch: { on: { ts: "boolean", rust: "bool", optional: false } },
  preview_loop: { id: { ts: "string", rust: "String", optional: false }, on: { ts: "boolean", rust: "bool", optional: false }, from_us: { ts: "number", rust: "Option<i64>", optional: true }, to_us: { ts: "number", rust: "Option<i64>", optional: true } },
  preview_pause: { id: { ts: "string", rust: "String", optional: false } },
  preview_peek: { id: { ts: "string", rust: "String", optional: false }, t: { ts: "number", rust: "i64", optional: false } },
  preview_peek_end: { id: { ts: "string", rust: "String", optional: false } },
  preview_play: { id: { ts: "string", rust: "String", optional: false } },
  preview_rate: { id: { ts: "string", rust: "String", optional: false }, rate: { ts: "number", rust: "f64", optional: false } },
  preview_render: { action: { ts: "string", rust: "String", optional: false } },
  preview_scrub: { id: { ts: "string", rust: "String", optional: false }, at: { ts: "number", rust: "i64", optional: false } },
  preview_scrub_audio: { on: { ts: "boolean", rust: "bool", optional: false } },
  preview_scrub_end: { id: { ts: "string", rust: "String", optional: false } },
  preview_seek: { id: { ts: "string", rust: "String", optional: false }, at: { ts: "number", rust: "i64", optional: false } },
  preview_toggle: { id: { ts: "string", rust: "String", optional: false } },
  preview_try: { id: { ts: "string", rust: "String", optional: false }, ops: { ts: "unknown[]", rust: "Option<Vec<Op>>", optional: true } },
  preview_uncrop: { id: { ts: "string", rust: "String", optional: false }, clip: { ts: "string", rust: "Option<String>", optional: true } },
  preview_volume: { volume: { ts: "number", rust: "f64", optional: false }, muted: { ts: "boolean", rust: "bool", optional: false } },
  project_close: { id: { ts: "string", rust: "String", optional: false } },
  project_cover: { id: { ts: "string", rust: "String", optional: false }, modifiedAt: { ts: "number", rust: "Option<u64>", optional: true } },
  project_create: { name: { ts: "string", rust: "Option<String>", optional: true }, temporary: { ts: "boolean", rust: "Option<bool>", optional: true } },
  project_delete: { id: { ts: "string", rust: "String", optional: false } },
  project_duplicate: { id: { ts: "string", rust: "String", optional: false } },
  project_finish_start: { id: { ts: "string", rust: "String", optional: false } },
  project_list: { editing: { ts: "string", rust: "Option<String>", optional: true }, covers: { ts: "boolean", rust: "Option<bool>", optional: true } },
  project_open: { id: { ts: "string", rust: "String", optional: false } },
  project_purge: { ids: { ts: "string[]", rust: "Vec<String>", optional: false } },
  project_rename: { id: { ts: "string", rust: "String", optional: false }, name: { ts: "string", rust: "String", optional: false } },
  project_restore: { id: { ts: "string", rust: "String", optional: false } },
  project_retry_save: { id: { ts: "string", rust: "String", optional: false } },
  project_snapshot: { id: { ts: "string", rust: "String", optional: false } },
  project_trash_empty: {  },
  project_trash_list: {  },
  record_start: { id: { ts: "string", rust: "String", optional: false }, path: { ts: "string", rust: "Option<String>", optional: true } },
  record_stop: { id: { ts: "string", rust: "String", optional: false } },
  settings_get: {  },
  settings_set: { patch: { ts: "unknown", rust: "Value", optional: false } },
  shell_set_lang: { lang: { ts: "'zh' | 'en'", rust: "Lang", optional: false } },
  storage_info: {  },
  storage_move: { home: { ts: "string", rust: "String", optional: false } },
  voice_change_make: { id: { ts: "string", rust: "String", optional: false }, clip: { ts: "unknown", rust: "Value", optional: false }, voice: { ts: "string", rust: "String", optional: false }, apiKey: { ts: "string", rust: "String", optional: false }, confirmed: { ts: "boolean", rust: "bool", optional: false } },
  voice_change_use: { id: { ts: "string", rust: "String", optional: false }, preview: { ts: "string", rust: "String", optional: false }, apply: { ts: "boolean", rust: "bool", optional: false } },
  voice_change_voices: { apiKey: { ts: "string", rust: "String", optional: false } },
  voice_list: {  },
  voice_speak: { id: { ts: "string", rust: "String", optional: false }, text: { ts: "string", rust: "String", optional: false }, voice: { ts: "string", rust: "Option<String>", optional: true }, at: { ts: "number", rust: "Option<i64>", optional: true }, captions: { ts: "boolean", rust: "Option<bool>", optional: true }, hold: { ts: "boolean", rust: "Option<bool>", optional: true } },
};

export const STRUCTS: Record<string, Record<string, { ts: string; rust: string; optional: boolean }>> = {
  BatchSpec: { name: { ts: "string", rust: "String", optional: false }, paths: { ts: "string[]", rust: "Vec<String>", optional: false }, seconds: { ts: "number", rust: "u32", optional: false }, template: { ts: "'car' | 'shop' | 'product'", rust: "BatchTemplate", optional: false }, keepFrame: { ts: "boolean", rust: "bool", optional: true }, shop: { ts: "string", rust: "String", optional: false }, contact: { ts: "string", rust: "String", optional: false }, music: { ts: "string", rust: "String", optional: false }, script: { ts: "string", rust: "String", optional: false }, voice: { ts: "boolean", rust: "bool", optional: false }, voiceId: { ts: "string", rust: "String", optional: false }, logo: { ts: "string", rust: "String", optional: true }, intro: { ts: "string", rust: "String", optional: true }, outro: { ts: "string", rust: "String", optional: true }, font: { ts: "string", rust: "String", optional: true }, color: { ts: "string", rust: "String", optional: true }, subtitleStyle: { ts: "string", rust: "String", optional: true } },
  CopyAsk: { subject: { ts: "string", rust: "String", optional: false }, points: { ts: "string[]", rust: "Vec<String>", optional: true }, brand: { ts: "string", rust: "String", optional: true }, category: { ts: "'general' | 'mobility' | 'food' | 'tutorial' | 'product' | 'service' | 'lifestyle'", rust: "Option<Category>", optional: true }, lang: { ts: "'zh' | 'en'", rust: "Lang", optional: false }, avoid: { ts: "string[]", rust: "Vec<String>", optional: true } },
  Cut: { revision: { ts: "number", rust: "u64", optional: false }, start: { ts: "unknown", rust: "Us", optional: false }, end: { ts: "unknown", rust: "Us", optional: false }, title: { ts: "string", rust: "String", optional: false }, cues: { ts: "Line[]", rust: "Vec<Line>", optional: false } },
  ExportOptions: { output: { ts: "string", rust: "Option<String>", optional: true }, width: { ts: "number", rust: "Option<u32>", optional: true }, height: { ts: "number", rust: "Option<u32>", optional: true }, fps: { ts: "number", rust: "Option<f64>", optional: true }, codec: { ts: "'h264' | 'hevc' | 'prores422hq'", rust: "Option<VideoCodec>", optional: true }, alpha: { ts: "'prores4444' | 'hevc_alpha' | 'vp9' | 'png'", rust: "Option<AlphaFormat>", optional: true }, quality: { ts: "'normal' | 'high' | 'master'", rust: "Option<Quality>", optional: true }, range: { ts: "unknown", rust: "Option<?>", optional: true }, timeline: { ts: "string", rust: "Option<String>", optional: true }, frame: { ts: "string", rust: "Option<String>", optional: true }, fill: { ts: "'contain' | 'cover'", rust: "Option<Fill>", optional: true }, bitrate: { ts: "number", rust: "Option<f64>", optional: true }, sizeMb: { ts: "number", rust: "Option<f64>", optional: true }, audio: { ts: "boolean", rust: "Option<bool>", optional: true }, loudness: { ts: "number", rust: "Option<f64>", optional: true }, sidecar: { ts: "'srt' | 'vtt' | 'txt'", rust: "Option<SubFormat>", optional: true }, cover: { ts: "boolean", rust: "Option<bool>", optional: true }, coverIndices: { ts: "number[]", rust: "Option<Vec<usize>>", optional: true }, ranges: { ts: "unknown[]", rust: "Option<Vec<?>>", optional: true }, workers: { ts: "number", rust: "Option<usize>", optional: true }, coverFirst: { ts: "boolean", rust: "Option<bool>", optional: true }, templateClip: { ts: "string", rust: "Option<String>", optional: true }, templateScale: { ts: "number", rust: "Option<f64>", optional: true } },
  GifMore: { long: { ts: "number", rust: "Option<u32>", optional: true }, fps: { ts: "number", rust: "Option<u32>", optional: true }, frame: { ts: "string", rust: "Option<String>", optional: true }, fill: { ts: "'contain' | 'cover'", rust: "Option<Fill>", optional: true } },
  Line: { start: { ts: "unknown", rust: "Us", optional: false }, end: { ts: "unknown", rust: "Us", optional: false }, text: { ts: "string", rust: "String", optional: false } },
  Rect: { x: { ts: "number", rust: "f64", optional: false }, y: { ts: "number", rust: "f64", optional: false }, w: { ts: "number", rust: "f64", optional: false }, h: { ts: "number", rust: "f64", optional: false } },
};

export const ENUMS: Record<string, readonly string[]> = {
  AiProvider: ['custom'],
  AlphaFormat: ['prores4444', 'hevc_alpha', 'vp9', 'png'],
  BatchTemplate: ['car', 'shop', 'product'],
  Category: ['general', 'mobility', 'food', 'tutorial', 'product', 'service', 'lifestyle'],
  Fill: ['contain', 'cover'],
  Lang: ['zh', 'en'],
  Quality: ['normal', 'high', 'master'],
  SlidesFormat: ['png', 'jpg', 'zip', 'pdf', 'pptx'],
  SubFormat: ['srt', 'vtt', 'txt'],
  VideoCodec: ['h264', 'hevc', 'prores422hq'],
};

export type AiProvider = 'custom';
export type AlphaFormat = 'prores4444' | 'hevc_alpha' | 'vp9' | 'png';
export type BatchTemplate = 'car' | 'shop' | 'product';
export type Category = 'general' | 'mobility' | 'food' | 'tutorial' | 'product' | 'service' | 'lifestyle';
export type Fill = 'contain' | 'cover';
export type Lang = 'zh' | 'en';
export type Quality = 'normal' | 'high' | 'master';
export type SlidesFormat = 'png' | 'jpg' | 'zip' | 'pdf' | 'pptx';
export type SubFormat = 'srt' | 'vtt' | 'txt';
export type VideoCodec = 'h264' | 'hevc' | 'prores422hq';
export interface BatchSpec { name: string; paths: string[]; seconds: number; template: 'car' | 'shop' | 'product'; keepFrame?: boolean | null; shop: string; contact: string; music: string; script: string; voice: boolean; voiceId: string; logo?: string | null; intro?: string | null; outro?: string | null; font?: string | null; color?: string | null; subtitleStyle?: string | null }
export interface CopyAsk { subject: string; points?: string[] | null; brand?: string | null; category?: 'general' | 'mobility' | 'food' | 'tutorial' | 'product' | 'service' | 'lifestyle' | null; lang: 'zh' | 'en'; avoid?: string[] | null }
export interface Cut { revision: number; start: unknown; end: unknown; title: string; cues: Line[] }
export interface ExportOptions { output?: string | null; width?: number | null; height?: number | null; fps?: number | null; codec?: 'h264' | 'hevc' | 'prores422hq' | null; alpha?: 'prores4444' | 'hevc_alpha' | 'vp9' | 'png' | null; quality?: 'normal' | 'high' | 'master' | null; range?: unknown | null; timeline?: string | null; frame?: string | null; fill?: 'contain' | 'cover' | null; bitrate?: number | null; sizeMb?: number | null; audio?: boolean | null; loudness?: number | null; sidecar?: 'srt' | 'vtt' | 'txt' | null; cover?: boolean | null; coverIndices?: number[] | null; ranges?: unknown[] | null; workers?: number | null; coverFirst?: boolean | null; templateClip?: string | null; templateScale?: number | null }
export interface GifMore { long?: number | null; fps?: number | null; frame?: string | null; fill?: 'contain' | 'cover' | null }
export interface Line { start: unknown; end: unknown; text: string }
export interface Rect { x: number; y: number; w: number; h: number }

export interface ShellArgs {
  ai_chat_clear: { id: string };
  ai_chat_control: { id: string; task: number; step: number; action: string };
  ai_chat_history: { id: string };
  ai_chat_running: { id: string };
  ai_chat_send: { id: string; text: string; clips?: string[] | null };
  ai_chat_stop: { id: string };
  ai_chat_task: { id: string };
  ai_clients_connect: { client: string; on: boolean };
  ai_clients_list: {  };
  ai_find_typos: { id: string; run?: string | null; revision?: number | null };
  ai_folders_add: {  };
  ai_folders_list: {  };
  ai_folders_remove: { path: string };
  ai_publish_copy: { ask: CopyAsk };
  ai_test: {  };
  app_check_update: {  };
  app_diagnose: {  };
  app_info: {  };
  app_open_url: { url: string };
  app_play: { path: string; job?: string | null };
  app_reveal: { path: string };
  app_take_links: {  };
  batch_create: { spec: BatchSpec };
  batch_folder: { path: string };
  batch_preview: { spec: BatchSpec };
  brand_voices: {  };
  broll_probe: { paths: string[] };
  cache_clear: { cat: string; keep?: string | null; twice?: boolean | null };
  cache_usage: {  };
  cover_doc: { id: string };
  cover_preview: { id: string; design: unknown };
  debug_menu_text: {  };
  debug_preview_frame: { id: string; path: string; at?: number | null; scrub?: boolean | null; long?: number | null };
  debug_snapshot: { path: string };
  dialog_pick_doc: {  };
  dialog_pick_file: { id: string; kinds: string[] };
  dialog_pick_files: {  };
  dialog_pick_folder: { media?: boolean | null };
  dialog_pick_media: { original?: string | null; video?: boolean | null };
  dialog_pick_save: { name: string };
  dialog_pick_zip: {  };
  docs_import: { id: string; path: string; at?: number | null; per_page_secs?: number | null };
  edit_apply: { id: string; ops: unknown[]; group?: string | null; expectedRevision?: number | null };
  edit_redo: { id: string };
  edit_snap_points: { id: string; exclude?: string[] | null };
  edit_steps: { id: string };
  edit_steps_go: { id: string; at: number };
  edit_undo: { id: string; expectedRevision?: number | null };
  export_audio: { id: string; format: string; path?: string | null; ranges?: unknown[] | null; loudness?: number | null; timeline?: string | null };
  export_audio_stems: { id: string; format: string; folder?: string | null; name?: string | null; ranges?: unknown[] | null; loudness?: number | null; timeline?: string | null };
  export_cancel: { job: string };
  export_cover: { id: string; t_us?: number | null; title?: string | null; path?: string | null; platform?: string | null; width?: number | null; height?: number | null; style?: string | null; sub?: string | null };
  export_cover_warnings: { id: string };
  export_fcpxml: { id: string; path?: string | null; render?: boolean | null; collect?: boolean | null; masks_ok?: boolean | null };
  export_gif: { id: string; from_us: number; to_us: number; path?: string | null; more?: GifMore | null; timeline?: string | null };
  export_jianying: { id: string; path?: string | null; masks_ok?: boolean | null };
  export_jobs: {  };
  export_otio: { id: string; path?: string | null; render?: boolean | null; collect?: boolean | null; masks_ok?: boolean | null };
  export_premiere: { id: string; path?: string | null; render?: boolean | null; collect?: boolean | null; masks_ok?: boolean | null };
  export_retry: { job: string; folder?: string | null };
  export_slides: { id: string; format: 'png' | 'jpg' | 'zip' | 'pdf' | 'pptx'; path?: string | null; size?: number | null; at_us?: number[] | null; frame?: string | null; fill?: string | null };
  export_start: { id: string; options: ExportOptions };
  export_subtitles: { id: string; format: string; path?: string | null; ranges?: unknown[] | null; timeline?: string | null };
  fav_list: {  };
  fav_set: { kind: string; item: unknown; on: boolean };
  feature_cancel: { id: string };
  feature_list: {  };
  feature_run: { id: string; name: string; input?: unknown | null };
  feature_running: { id: string };
  folder_create: { name: string };
  folder_delete: { folder: string };
  folder_list: {  };
  folder_move: { ids: string[]; folder?: string | null };
  folder_rename: { folder: string; name: string };
  fonts_list: {  };
  highlight_create: { id: string; cut: Cut };
  highlight_listen: { id: string; revision: number };
  history_list: { id: string };
  history_peek: { id: string; snap: string };
  history_recover: { id: string; snap: string };
  history_restore: { id: string; snap: string };
  history_snapshot: { id: string; reason?: string | null };
  layers_at: { id: string; t_us: number };
  library_list: { tab: string };
  mcp_activity: {  };
  media_audition: { id: string; token: string; ops: unknown[]; times: number[]; small: boolean };
  media_audition_cancel: { token: string };
  media_import: { id: string; paths: string[] };
  media_list: { id: string };
  media_marks: { id: string; path: string; markIn?: number | null; markOut?: number | null };
  media_missing: { id: string };
  media_proxy_cancel: { path?: string | null };
  media_relink: { id: string; folder: string };
  media_remove: { id: string; path: string };
  media_shelf: { paths: string[]; folders: string[]; duplicates: boolean };
  media_shots: { id: string; path: string };
  media_thumbs: { path: string; count: number; maxW: number; maxH: number };
  media_trial: { id: string; ops: unknown[]; at: number };
  media_waveform: { path: string; pxPerSec: number };
  menu_set_keys: { keys: unknown };
  mep_start: { id: string };
  mep_status: { id: string };
  mep_stop: { id: string };
  models_cancel: { id: string };
  models_download: { id: string };
  models_install_file: { id: string; paths: string[] };
  models_list: {  };
  models_locate: { id: string };
  models_missing: { feature: string };
  models_remove: { id: string };
  old_draft_import: { path: string };
  old_drafts_list: {  };
  pack_cancel: {  };
  pack_open: { path: string; name?: string | null };
  pack_plan: { id: string; history?: boolean | null; fonts?: boolean | null };
  pack_start: { id: string; dir: string; zip: boolean; history?: boolean | null; fonts?: boolean | null; masksOk?: boolean | null };
  platform_cancel: { token: string };
  platform_version: { id: string; platform: string; mode: string; seconds: number; preview: boolean; token?: string | null; revision?: number | null };
  preflight_cancel: { run: string };
  preflight_output: { id: string; job: string; run: string };
  preflight_scan: { id: string; run: string };
  preflight_verify: { id: string; job: string };
  preview_attach: { id: string; rect: Rect };
  preview_compare: { id: string; on: boolean; clip?: string | null };
  preview_fullscreen: { on: boolean };
  preview_keep_pitch: { on: boolean };
  preview_loop: { id: string; on: boolean; from_us?: number | null; to_us?: number | null };
  preview_pause: { id: string };
  preview_peek: { id: string; t: number };
  preview_peek_end: { id: string };
  preview_play: { id: string };
  preview_rate: { id: string; rate: number };
  preview_render: { action: string };
  preview_scrub: { id: string; at: number };
  preview_scrub_audio: { on: boolean };
  preview_scrub_end: { id: string };
  preview_seek: { id: string; at: number };
  preview_toggle: { id: string };
  preview_try: { id: string; ops?: unknown[] | null };
  preview_uncrop: { id: string; clip?: string | null };
  preview_volume: { volume: number; muted: boolean };
  project_close: { id: string };
  project_cover: { id: string; modifiedAt?: number | null };
  project_create: { name?: string | null; temporary?: boolean | null };
  project_delete: { id: string };
  project_duplicate: { id: string };
  project_finish_start: { id: string };
  project_list: { editing?: string | null; covers?: boolean | null };
  project_open: { id: string };
  project_purge: { ids: string[] };
  project_rename: { id: string; name: string };
  project_restore: { id: string };
  project_retry_save: { id: string };
  project_snapshot: { id: string };
  project_trash_empty: {  };
  project_trash_list: {  };
  record_start: { id: string; path?: string | null };
  record_stop: { id: string };
  settings_get: {  };
  settings_set: { patch: unknown };
  shell_set_lang: { lang: 'zh' | 'en' };
  storage_info: {  };
  storage_move: { home: string };
  voice_change_make: { id: string; clip: unknown; voice: string; apiKey: string; confirmed: boolean };
  voice_change_use: { id: string; preview: string; apply: boolean };
  voice_change_voices: { apiKey: string };
  voice_list: {  };
  voice_speak: { id: string; text: string; voice?: string | null; at?: number | null; captions?: boolean | null; hold?: boolean | null };
}
