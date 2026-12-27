import React from 'react';
import { GripVertical, ListEnd } from 'lucide-react';
import { marksOf, type Marks } from './marks';
import { sourceRange } from './sourceRange';
import { useApp } from '../App';
import { call, DRAG_TYPE, fileSrc, toError, type MediaItem } from '../api';
import { usDuration } from '../lib/format';
import { showTime } from '../shell/exportValues';
import { Btn, Dialog } from '../ui/kit';
import { useT } from '../i18n';
import { reducedMotion } from '../editor/store';

const US = 1_000_000;

export function MediaPreview({ m, draftId, suggestion, onMarked, onClose, onInsert }: { m: MediaItem; draftId?: string; suggestion?: [number, number]; onMarked?: (path: string, marks: Marks) => void; onClose: () => void; onInsert?: (m: MediaItem, range: [number, number], overwrite: boolean) => void | Promise<void | boolean> }) {
  const t = useT();
  const { toast } = useApp();
  const src = fileSrc(m.path);
  const el = React.useRef<HTMLVideoElement & HTMLAudioElement>(null);
  const [failed, setFailed] = React.useState(false);
  const [retryNote, setRetryNote] = React.useState('');
  const [choosing, setChoosing] = React.useState(false);
  const reselect = async () => {
    setChoosing(true);
    try {
      const paths = await call('dialog_pick_media', { original: m.path });
      if (!paths.length) return;
      if (!paths.includes(m.path)) { setRetryNote(t('audition.sameFile')); return; }
      setRetryNote(t('audition.unsupported'));
      setFailed(false);
    } catch (e) { setRetryNote(toError(e).message); }
    finally { setChoosing(false); }
  };
  const [duration, setDuration] = React.useState(0);
  const finishDrag = React.useRef<(() => void) | null>(null);
  React.useEffect(() => {
    const player = el.current;
    return () => {
      finishDrag.current?.();
      if (player && !player.isConnected) {
        player.pause();
        player.removeAttribute('src');
        player.load();
      }
    };
  }, [src, failed]);
  React.useEffect(() => {
    const stop = () => { el.current?.pause(); onClose(); };
    window.addEventListener('yx-material-hidden', stop);
    return () => window.removeEventListener('yx-material-hidden', stop);
  }, [onClose]);
  const media = {
    src, controls: true, autoPlay: !reducedMotion(),
    onLoadedMetadata: () => {
      setDuration(Math.round((el.current?.duration || 0) * US));
      if (suggestion && el.current) el.current.currentTime = suggestion[0] / US;
    },
    onPlay: () => {
      const v = el.current;
      if (suggestion && v && (v.currentTime < suggestion[0] / US || v.currentTime >= suggestion[1] / US)) v.currentTime = suggestion[0] / US;
    },
    onTimeUpdate: () => {
      const v = el.current;
      if (suggestion && v && !v.paused && v.currentTime >= suggestion[1] / US) v.pause();
    },
    onError: () => setFailed(true),
  };
  const [marks, setMarksState] = React.useState<Marks>(() => marksOf(m));
  const marksRef = React.useRef(marks);
  const inserting = React.useRef(false);
  const setMarks = (next: { from: number | null; to: number | null }) => {
    marksRef.current = next;
    setMarksState(next);
    if (draftId) call('media_marks', { id: draftId, path: m.path, markIn: next.from ?? undefined, markOut: next.to ?? undefined }).then(() => onMarked?.(m.path, next), (e) => toast(toError(e).message, true));
  };
  const { from, to } = marks;
  const now = () => Math.round((el.current?.currentTime ?? 0) * US);
  const ranged = m.kind !== 'image';
  const total = m.duration ?? duration;
  const setIn = () => { const at = now(), curTo = marksRef.current.to; setMarks({ from: at, to: curTo !== null && curTo <= at ? null : curTo }); };
  const setOut = () => { const at = now(), curFrom = marksRef.current.from; setMarks({ from: curFrom !== null && curFrom >= at ? null : curFrom, to: at }); };
  const range = sourceRange(from, to, total);
  const insert = async (overwrite = false) => {
    const r = suggestion ?? sourceRange(marksRef.current.from, marksRef.current.to, total);
    if (!onInsert || !r || inserting.current) return;
    inserting.current = true;
    try { if (await onInsert(m, r, overwrite) === false) return; }
    finally { inserting.current = false; }
    onClose();
  };
  const drag = (e: React.DragEvent) => {
    if (!range) { e.preventDefault(); return; }
    e.dataTransfer.setData(DRAG_TYPE, JSON.stringify({ from: 'media', item: m, range }));
    e.dataTransfer.effectAllowed = 'copy';
    const shade = e.currentTarget.closest('[role=dialog]')?.parentElement;
    if (!shade) return;
    finishDrag.current?.();
    const end = () => {
      finishDrag.current = null;
      shade.style.removeProperty('pointer-events');
      shade.style.removeProperty('opacity');
      removeEventListener('dragend', end);
      removeEventListener('drop', end);
      removeEventListener('blur', end);
    };
    finishDrag.current = end;
    addEventListener('blur', end);
    addEventListener('dragend', end);
    addEventListener('drop', end);
    shade.style.pointerEvents = 'none';
    shade.style.opacity = '0';
  };
  const onKey = (e: React.KeyboardEvent) => {
    if (suggestion || !ranged || !onInsert || e.metaKey || e.ctrlKey || e.altKey || (e.target as HTMLElement).closest('input,textarea')) return;
    const act = { KeyI: setIn, KeyO: setOut, KeyX: () => setMarks({ from: null, to: null }), Comma: () => insert(), Period: () => insert(true) }[e.code];
    if (!act || (failed && (act === setIn || act === setOut))) return;
    e.preventDefault();
    e.stopPropagation();
    act();
  };
  return (
    <Dialog title={t('material.preview.title', { name: m.name.replace(/\.[^./]{1,5}$/, '') })} onClose={onClose} className="w-[min(720px,94vw)]">
      <div onKeyDown={onKey} className="flex flex-col">
        <div className="grid min-h-40 place-items-center bg-scrim p-2">
          {failed ? <div className="flex flex-col items-center gap-3 px-5 text-center">
              <p role="status" className="text-on-scrim">{retryNote || t('audition.checkFile')}</p>
              <Btn tone="primary" disabled={choosing} onClick={reselect}>{t('audition.reselect')}</Btn>
            </div>
            : m.kind === 'video' ? <video ref={el} {...media} playsInline className="max-h-[60vh] max-w-full" />
              : m.kind === 'image' ? <img src={src} onError={media.onError} alt={m.name} className="max-h-[70vh] max-w-full object-contain" />
                : <audio ref={el} {...media} className="w-full" />}
        </div>
        {suggestion && onInsert ? (
          <div className="flex flex-wrap items-center gap-2 border-t border-line px-4 py-3">
            <span className="mr-auto text-cap text-muted tabular-nums">{suggestion.map(showTime).join(' – ')}</span>
            <Btn disabled={failed} onClick={() => insert(true)}>{t('material.preview.overwrite')}</Btn>
            <Btn disabled={failed} tone="primary" onClick={() => insert()}>{t('material.preview.insert')}</Btn>
          </div>
        ) : ranged && onInsert ? (
          <div className="flex flex-wrap items-center gap-2 border-t border-line px-4 py-3" data-testid="preview-range">
            <Btn disabled={failed} onClick={setIn} title={t('material.preview.keyIn')}>{t('material.preview.setIn')}</Btn>
            <Btn disabled={failed} onClick={setOut} title={t('material.preview.keyOut')}>{t('material.preview.setOut')}</Btn>
            <span className="text-cap text-muted tabular-nums" aria-live="polite" data-testid="preview-marks">
              {from === null && to === null ? t('material.preview.hint') : `${from === null ? t('material.preview.start') : usDuration(from)} – ${to === null ? (total ? usDuration(total) : t('material.preview.end')) : usDuration(to)}`}
            </span>
            {from !== null || to !== null ? <Btn tone="quiet" onClick={() => setMarks({ from: null, to: null })} title={t('material.preview.keyClear')}>{t('material.preview.clear')}</Btn> : null}
            <span className="ml-auto flex cursor-grab items-center gap-1 text-cap text-muted" draggable={!!range} onDragStart={drag}>
              <GripVertical aria-hidden size={14} />{t('material.preview.drag')}
            </span>
            <Btn disabled={!range} onClick={() => insert(true)} title={t('material.preview.overwrite') + ' (.)'}>{t('material.preview.overwrite')}</Btn>
            <Btn tone="primary" disabled={!range} onClick={() => insert()} title={t('material.preview.keyInsert')}>
              <ListEnd size={14} aria-hidden />{t('material.preview.insert')}
            </Btn>
          </div>
        ) : null}
      </div>
    </Dialog>
  );
}
