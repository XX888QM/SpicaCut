import type { Track } from '../editor/types';

export function maskedClips(tracks: Track[], others: Track[][] = []): string[] {
  const out: string[] = [];
  const walk = (list: Track[]) => {
    for (const c of list.flatMap((t) => t.clips)) {
      const file = 'path' in c.source && typeof c.source.path === 'string' ? c.source.path.split('/').pop() : '';
      const name = c.name || file || c.id;
      if (c.face_mask && !out.includes(name)) out.push(name);
      if (c.source.type === 'compound') walk(c.source.tracks);
    }
  };
  walk(tracks);
  others.forEach(walk);
  return out;
}
