import { useEffect, useRef, useState } from 'react';
import { Video } from 'lucide-react';
import { call, fileSrc, type ProjectInfo } from '../api';

let rendering = Promise.resolve();

type Poster = Pick<ProjectInfo, 'id'> & Partial<Pick<ProjectInfo, 'modifiedAt' | 'cover' | 'duration'>>;

export function DraftPoster({ draft, size = 22, alt = '' }: { draft: Poster; size?: number; alt?: string }) {
  const { id, modifiedAt, cover, duration } = draft;
  const box = useRef<HTMLSpanElement>(null);
  const [path, setPath] = useState(cover);
  useEffect(() => {
    setPath(cover);
    if (cover || duration === 0 || !box.current) return;
    let live = true, visible = false, queued = false;
    const watch = new IntersectionObserver(([entry]) => {
      visible = !!entry?.isIntersecting;
      if (queued || !visible) return;
      queued = true;
      rendering = rendering.then(async () => {
        if (!live || !visible) { queued = false; return; }
        watch.disconnect();
        const picture = await call('project_cover', { id, modifiedAt }).catch(() => null);
        if (live) setPath(picture);
      });
    }, { rootMargin: '120px' });
    watch.observe(box.current);
    return () => { live = false; watch.disconnect(); };
  }, [id, modifiedAt, cover, duration]);
  return <span ref={box} className="grid size-full min-h-0 min-w-0 place-items-center overflow-hidden text-muted">
    {path ? <img src={fileSrc(path)} alt={alt} draggable={false} loading="lazy" onError={() => setPath(null)} className="size-full min-h-0 min-w-0 object-contain" />
      : <Video size={size} strokeWidth={1.5} aria-hidden />}
  </span>;
}
