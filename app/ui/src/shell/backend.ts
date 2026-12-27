import { call, fileSrc, on, usingMock } from '../api';
import { tauriBackend, type EditorBackend, type ProjectChanged } from '../editor';

export function editorBackend(id: string, dir: string): EditorBackend {
  if (!usingMock) return tauriBackend(id, dir);
  const changed = (p: Promise<unknown>) => p as Promise<ProjectChanged>;
  return {
    open: () => changed(call('project_open', { id })),
    apply: (ops, group, expectedRevision) => changed(call('edit_apply', { id, ops, group, expectedRevision })),
    undo: (expectedRevision) => changed(call('edit_undo', { id, expectedRevision })),
    redo: () => changed(call('edit_redo', { id })),
    snapPoints: async (p, exclude) => [0, ...p.tracks.flatMap((t) => t.clips.filter((c) => !exclude.includes(c.id)).map((c) => c.start))],
    async thumbs(path, count, maxW, maxH) {
      const f = await call('media_thumbs', { path, count, maxW, maxH });
      return { ...f, src: fileSrc(f.path)! };
    },
    waveform: (path, pxPerSec) => call('media_waveform', { path, pxPerSec }),
    onChanged: (cb) => on('project:changed', (c) => { if (c.id === id) cb(c as unknown as ProjectChanged); }),
  };
}
