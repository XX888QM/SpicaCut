import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { t } from '../i18n/index.ts';
import { listen } from '@tauri-apps/api/event';
import { previewAttach } from '../shell/attachQueue.ts';
import type { EditStep, EditorBackend, Quad, FeatureInfo, FeatureProgress, FeatureResult, Filmstrip, Op, PreviewState, Project, ProjectChanged, Us, Voice, Waveform } from './types';

export function tauriBackend(id: string, dir: string): EditorBackend {
  const abs = (p: string) => (p.startsWith('/') || /^[A-Za-z]:[\\/]/.test(p) ? p : `${dir.replace(/\/$/, '')}/${p}`);
  const importMedia = async (path: string) => {
    const [item] = await invoke<{ path: string; kind: 'video' | 'audio' | 'image'; duration?: Us }[]>('media_import', { id, paths: [path] });
    if (!item) throw { code: 'invalid', message: t('editor.media.unreadable') };
    dispatchEvent(new Event('yx-media-changed'));
    return item;
  };
  const ready = <T>(send: () => Promise<T>) => previewAttach.idle(3000).then(send, () => Promise.reject({ code: 'not_ready', message: t('editor.player.notReady') }));
  return {
    draftId: () => id,
    mediaSrc: (path) => convertFileSrc(abs(path)),
    open: () => invoke<ProjectChanged>('project_open', { id }),
    apply: (ops: Op[], group?: string, expectedRevision?: number) => invoke<ProjectChanged>('edit_apply', { id, ops, expectedRevision, ...(group ? { group } : {}) }),
    undo: (expectedRevision) => invoke<ProjectChanged>('edit_undo', { id, expectedRevision }),
    redo: () => invoke<ProjectChanged>('edit_redo', { id }),
    editSteps: () => invoke<{ steps: EditStep[]; at: number }>('edit_steps', { id }),
    editStepsGo: (at) => invoke<ProjectChanged>('edit_steps_go', { id, at }),
    snapPoints: (_p: Project, exclude: string[]) => invoke<Us[]>('edit_snap_points', { id, exclude }),
    async thumbs(path, count, maxW, maxH) {
      const f = await invoke<Filmstrip>('media_thumbs', { path: abs(path), count, maxW, maxH });
      return { ...f, src: convertFileSrc(f.path) };
    },
    waveform: (path, pxPerSec) => invoke<Waveform>('media_waveform', { path: abs(path), pxPerSec }),
    preview: {
      seek: (at) => ready(() => invoke('preview_seek', { id, at: Math.round(at) })),
      play: () => ready(() => invoke('preview_play', { id })),
      pause: () => ready(() => invoke('preview_pause', { id })),
      toggle: () => ready(() => invoke('preview_toggle', { id })),
      scrub: (at) => ready(() => invoke('preview_scrub', { id, at: Math.round(at) })),
      scrubEnd: () => ready(() => invoke('preview_scrub_end', { id })),
      rate: (rate) => ready(() => invoke('preview_rate', { id, rate })),
      peek: (t) => ready(() => invoke('preview_peek', { id, t: Math.round(t) })),
      peekEnd: () => ready(() => invoke('preview_peek_end', { id })),
      layersAt: (t) => ready(() => invoke<{ id: string; quad: Quad }[]>('layers_at', { id, t_us: Math.round(t) })),
      loop: (on, range) => ready(() => invoke('preview_loop', { id, on, ...(on && range ? { from_us: Math.round(range[0]), to_us: Math.round(range[1]) } : {}) })),
      compare: (on, clip) => ready(() => invoke('preview_compare', { id, on, ...(on && clip ? { clip } : {}) })),
      volume: (volume, muted) => invoke('preview_volume', { volume, muted }),
      uncrop: (clip) => ready(() => invoke('preview_uncrop', { id, ...(clip ? { clip } : {}) })),
      trial: (ops) => ready(() => invoke('preview_try', { id, ops })),
      fullscreen: (on) => invoke<boolean>('preview_fullscreen', { on }),
      onState: (cb) => listenOff<PreviewState>('preview:state', (s) => { if (!s.id || s.id === id) cb(s); }),
    },
    voice: {
      list: () => invoke<Voice[]>('voice_list'),
      speak: (req) => invoke<{ lines: string[] }>('voice_speak', { id, ...req, ...(req.at != null ? { at: Math.round(req.at) } : {}) }),
      sampleSrc: (s) => (/^(https?|data|blob):/.test(s) ? s : convertFileSrc(s)),
      onProgress: (cb) => listenOff<{ id: string; done: number; total: number; message: string }>('voice:progress', (p) => { if (!p.id || p.id === id) cb(p); }),
    },
    feature: {
      list: () => invoke<FeatureInfo[]>('feature_list'),
      run: (name, input) => invoke<FeatureResult>('feature_run', { id, name, input }),
      cancel: () => invoke('feature_cancel', { id }),
      onProgress: (cb) => listenOff<FeatureProgress & { id: string }>('feature:progress', (p) => { if (!p.id || p.id === id) cb(p); }),
    },
    onChanged: (cb) => listenOff<ProjectChanged>('project:changed', (c) => { if (!c.id || c.id === id) cb(c); }),
    onMenu: (cb) => listenOff<{ action: string }>('menu', (m) => cb(m.action)),
    exportCover: ({ at, title, platform, sub, style }) => invoke<string>('export_cover', { id, t_us: Math.round(at), title: title ?? '', ...(platform ? { platform } : {}), ...(sub !== undefined ? { sub } : {}), ...(style ? { style } : {}) }),
    coverWarnings: () => invoke<string[]>('export_cover_warnings', { id }),
    coverDoc: () => invoke('cover_doc', { id }),
    async coverPreview(design) {
      const r = await invoke<{ image: string; width: number; height: number; boxes: (Quad | null)[]; picture: { path: string; width: number; height: number } | null; warnings: string[] }>('cover_preview', { id, design });
      return { ...r, image: convertFileSrc(r.image), picture: r.picture && { ...r.picture, src: convertFileSrc(r.picture.path) } };
    },
    reveal: (path) => invoke('app_reveal', { path }),
    record: {
      start: () => invoke<string>('record_start', { id }),
      stop: () => invoke<{ path: string; clip: string }>('record_stop', { id }),
    },
    pickFile: (kinds) => invoke<string | null>('dialog_pick_file', { id, kinds }),
    uiGet: async (key) => (await invoke<{ ui?: Record<string, unknown> } | null>('settings_get'))?.ui?.[key],
    uiSet: async (key, value) => { await invoke('settings_set', { patch: { ui: { [key]: value } } }); },
    menuKeys: async (keys) => { await invoke('menu_set_keys', { keys }); },
    async docsImport(path, at) {
      const r = await invoke<{ items: unknown[]; clips: string[]; lines: string[] }>('docs_import', { id, path, ...(at != null ? { at: Math.round(at) } : {}) });
      dispatchEvent(new Event('yx-media-changed'));
      return r;
    },
    async pickMedia() {
      const [path] = await invoke<string[]>('dialog_pick_media');
      return path ? importMedia(path) : null;
    },
    pickVideo: async () => (await invoke<string[]>('dialog_pick_media', { video: true }))[0] ?? null,
    importMedia,
  };
}

function listenOff<T>(name: string, cb: (p: T) => void): () => void {
  let off: (() => void) | null = null, gone = false;
  listen<T>(name, (e) => cb(e.payload)).then((f) => (gone ? f() : (off = f)));
  return () => { gone = true; off?.(); };
}
