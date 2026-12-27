import React from 'react';
import { Check, Eye, Image as ImageIcon, Info, Music, Pause, Play, Plus, Star, Trash2, X } from 'lucide-react';
import { call, DRAG_TYPE, fileSrc, type Dragged, type LibraryItem, type MediaItem } from '../api';
import { usDuration } from '../lib/format';
import { useLang, useT } from '../i18n';
import { libText } from './tabs';
import { Btn, Dialog, Menu, MenuItem } from '../ui/kit';
import { mediaDetails } from './details';
import { reducedMotion, StoreContext } from '../editor/store';
import { Audition } from './Audition';

function useThumb(m: MediaItem) {
  const [src, setSrc] = React.useState<string | undefined>(m.kind === 'image' ? fileSrc(m.path) : undefined);
  React.useEffect(() => {
    if (m.kind !== 'video' || m.missing) return;
    let live = true;
    call('media_thumbs', { path: m.path, count: 1, maxW: 320, maxH: 320 }).then((f) => { if (live) setSrc(fileSrc(f.path)); }, () => {});
    return () => { live = false; };
  }, [m.kind, m.path, m.missing, m.modifiedAt]);
  return src;
}

export interface StarProp { on: boolean; toggle: () => void }

function Shell({ drag, name, label, tip, onAdd, onPreview, onRemove, onDetails, addLabel, used, star, children, shape = 'square' }: { drag: Dragged; name: string; label?: string; tip?: string; onAdd?: () => void; onPreview?: () => void; onRemove?: () => void; onDetails?: () => void; addLabel?: string; used?: boolean; star?: StarProp; children: (hover: boolean) => React.ReactNode; shape?: 'square' | 'row' | 'tall' }) {
  const t = useT();
  const add = addLabel ?? t('material.cards.addDefault');
  const [hover, setHover] = React.useState(false);
  const card = React.useRef<HTMLDivElement>(null);
  const previewTitle = t(drag.from === 'library' ? 'material.cards.try' : 'material.cards.previewTitle');
  const preview = () => { setHover(false); playing?.pause(); onPreview?.(); };
  const run = (fn: () => void, close: () => void) => { close(); card.current?.focus({ preventScroll: true }); fn(); };
  React.useEffect(() => {
    if (!hover) return;
    const stop = () => setHover(false);
    window.addEventListener('blur', stop);
    window.addEventListener('yx-material-hidden', stop);
    document.addEventListener('visibilitychange', stop);
    return () => {
      window.removeEventListener('blur', stop);
      window.removeEventListener('yx-material-hidden', stop);
      document.removeEventListener('visibilitychange', stop);
    };
  }, [hover]);
  return (
    <li className={shape === 'row' ? 'col-span-full' : ''}>
      <div ref={card} data-media-path={drag.from === 'media' ? drag.item.path : undefined} data-library-id={drag.from === 'library' ? drag.item.id : undefined}
        tabIndex={onAdd || onPreview ? 0 : undefined} aria-label={name} aria-keyshortcuts={onPreview ? 'Space Enter' : undefined}
        title={onAdd && onPreview ? t('audition.hint') : undefined}
        onClick={(e) => { if (!(e.target as Element).closest('button')) e.currentTarget.focus(); }}
        onDoubleClick={(e) => { if (!(e.target as Element).closest('button')) onAdd?.(); }}
        onKeyDown={(e) => {
          if (e.target !== e.currentTarget || e.shiftKey || e.altKey || e.ctrlKey || e.metaKey) return;
          const act = e.key === 'Enter' ? onAdd : e.code === 'Space' && onPreview ? preview : undefined;
          if (act) { e.preventDefault(); e.stopPropagation(); if (!e.repeat) act(); }
        }}
        draggable={drag.from !== 'media' || !drag.item.missing} onDragStart={(e) => {
          if (drag.from === 'media' && drag.item.missing) { e.preventDefault(); return; }
          setHover(false);
          e.dataTransfer.setData(DRAG_TYPE, JSON.stringify(drag));
          e.dataTransfer.effectAllowed = 'copy';
        }}
        onMouseEnter={() => setHover(true)} onMouseLeave={() => setHover(false)} onContextMenu={() => setHover(false)}
        onFocus={(e) => { if (e.currentTarget === e.target && e.currentTarget.matches(':focus-visible')) setHover(true); }}
        onBlur={(e) => { if (!e.currentTarget.contains(e.relatedTarget as Node)) setHover(false); }}
        className="group relative rounded-md focus:outline-2 focus:outline-accent">
        <div className={`relative ${{ square: 'aspect-square', row: 'h-12', tall: 'aspect-[3/4]' }[shape]} overflow-hidden rounded-md bg-raised ring-inset transition-shadow ${hover ? 'ring-1 ring-line-strong' : ''}`}>
          {children(hover)}
          {used ? <span className="absolute top-1 left-1 flex items-center gap-0.5 rounded bg-scrim/65 px-1 text-[11px] leading-4 text-on-scrim"><Check size={10} aria-hidden />{t('material.cards.added')}</span> : null}
          {onPreview || onRemove ? (
            <div className="absolute bottom-1 left-1 flex gap-1 opacity-0 transition-opacity group-hover:opacity-100 group-focus-within:opacity-100">
              {onPreview ? <button type="button" onClick={preview} aria-label={t('material.cards.previewAria', { name })} title={previewTitle} className="grid size-6 place-items-center rounded-full bg-scrim/60 text-on-scrim hover:bg-scrim/80"><Eye size={13} aria-hidden /></button> : null}
              {onRemove ? <button type="button" onClick={onRemove} aria-label={t('material.cards.removeAria', { name })} title={t('material.cards.removeTitle')} className="grid size-6 place-items-center rounded-full bg-scrim/60 text-on-scrim hover:bg-[var(--err)]"><Trash2 size={13} aria-hidden /></button> : null}
            </div>
          ) : null}
          {star ? (
            <button type="button" onClick={star.toggle} aria-pressed={star.on} aria-label={star.on ? t('material.cards.unfavAria', { name }) : t('material.cards.favAria', { name })} title={star.on ? t('material.cards.unfavTitle') : t('material.cards.favTitle')}
              className={`absolute grid size-6 place-items-center rounded-full bg-scrim/55 transition-opacity hover:bg-scrim/80 focus-visible:opacity-100 ${shape === 'row' ? 'top-3 right-8' : 'top-1 right-1'} ${star.on ? 'text-warn opacity-100' : 'text-on-scrim opacity-0 group-hover:opacity-100'}`}>
              <Star size={13} fill={star.on ? 'currentColor' : 'none'} aria-hidden />
            </button>
          ) : null}
          {onAdd ? (
            <button type="button" onClick={(e) => { if (e.detail < 2) onAdd(); }} aria-label={t('material.cards.addAria', { name, label: add })} title={add}
              className="absolute right-1 bottom-1 grid size-6 place-items-center rounded-full bg-primary text-on-primary opacity-0 shadow transition-opacity group-hover:opacity-100 group-focus-within:opacity-100">
              <Plus size={14} strokeWidth={2.5} aria-hidden />
            </button>
          ) : null}
        </div>
        {shape === 'row' ? null : <p className="m-0 mt-1 truncate text-cap text-muted" title={tip ?? name}>{label ?? name}</p>}
      </div>
      {onPreview || onAdd || star || onRemove || onDetails ? (
        <Menu contextTarget={card} button={() => null}>
          {(close) => <>
            {onPreview ? <MenuItem icon={Eye} onClick={() => run(preview, close)}>{previewTitle}</MenuItem> : null}
            {onAdd ? <MenuItem icon={Plus} onClick={() => run(onAdd, close)}>{add}</MenuItem> : null}
            {onDetails ? <MenuItem icon={Info} onClick={() => run(onDetails, close)}>{t('material.detail.menu')}</MenuItem> : null}
            {star ? <MenuItem icon={Star} onClick={() => run(star.toggle, close)}>{t(star.on ? 'material.cards.unfavTitle' : 'material.cards.favTitle')}</MenuItem> : null}
            {onRemove ? <MenuItem icon={Trash2} onClick={() => run(onRemove, close)}>{t('material.cards.removeTitle')}</MenuItem> : null}
          </>}
        </Menu>
      ) : null}
    </li>
  );
}

function HoverVideo({ src, poster, hover }: { src?: string; poster?: string; hover: boolean }) {
  const ref = React.useRef<HTMLVideoElement>(null);
  const [active, setActive] = React.useState(false);
  React.useEffect(() => {
    if (!src || !hover || reducedMotion()) return;
    const timer = window.setTimeout(() => setActive(true), 180);
    return () => { clearTimeout(timer); setActive(false); };
  }, [hover, src]);
  React.useEffect(() => {
    const video = ref.current;
    if (!active || !src || !video) return;
    let live = true;
    video.muted = true;
    video.src = src;
    void video.play().catch(() => { if (live) setActive(false); });
    const stop = window.setTimeout(() => setActive(false), 6000);
    return () => {
      live = false;
      clearTimeout(stop);
      video.pause();
      video.removeAttribute('src');
      video.load();
    };
  }, [active, src]);
  if (!active || !hover || !src) return poster ? <img src={poster} alt="" draggable={false} className="size-full object-cover" /> : null;
  return <video ref={ref} poster={poster} muted playsInline onEnded={() => setActive(false)} onError={() => setActive(false)} className="size-full object-cover" />;
}

let playing: HTMLAudioElement | null = null;
const stopListening = () => playing?.pause();
function Listen({ src, name }: { src?: string; name: string }) {
  const t = useT();
  const [on, setOn] = React.useState(false);
  const audio = React.useRef<HTMLAudioElement | null>(null);
  React.useEffect(() => () => {
    const el = audio.current;
    if (!el) return;
    if (playing === el) {
      window.removeEventListener('yx-material-hidden', stopListening);
      playing = null;
    }
    el.onpause = el.onended = null;
    el.pause();
    el.removeAttribute('src');
    el.load();
    audio.current = null;
  }, [src]);
  if (!src) return null;
  const toggle = () => {
    if (on) { audio.current?.pause(); return; }
    playing?.pause();
    audio.current ??= Object.assign(new Audio(src), { onpause: () => setOn(false), onended: () => setOn(false) });
    playing = audio.current;
    window.addEventListener('yx-material-hidden', stopListening, { once: true });
    const current = audio.current;
    void current.play().then(() => { if (current === audio.current && !current.paused) setOn(true); }, () => { if (current === audio.current) setOn(false); });
  };
  return (
    <button type="button" onClick={toggle} aria-label={on ? t('material.cards.stopListen', { name }) : t('material.cards.listen', { name })} aria-pressed={on}
      className="absolute inset-0 m-auto grid size-9 place-items-center rounded-full bg-scrim/55 text-on-scrim opacity-0 transition-opacity group-hover:opacity-100 focus-visible:opacity-100 aria-pressed:opacity-100">
      {on ? <Pause size={16} aria-hidden /> : <Play size={16} aria-hidden className="translate-x-px" />}
    </button>
  );
}

function MediaInfo({ m, rows, onClose }: { m: MediaItem; rows: ReturnType<typeof mediaDetails>; onClose: () => void }) {
  const t = useT();
  return (
    <Dialog title={t('material.detail.title', { name: m.name })} onClose={onClose} className="w-[min(420px,94vw)]">
      <dl className="m-0 grid grid-cols-[auto_1fr] gap-x-4 gap-y-2 p-4 text-body" data-testid="media-details">
        {rows.map((r) => <React.Fragment key={r.id}><dt className="text-muted">{t(`material.detail.${r.id}`)}</dt><dd className="m-0 min-w-0 break-all text-fg">{r.value}</dd></React.Fragment>)}
      </dl>
      <div className="flex justify-end border-t border-line px-4 py-3"><Btn onClick={onClose}>{t('common.close')}</Btn></div>
    </Dialog>
  );
}

export function MediaCard({ m, onAdd, onPreview, onRemove, used, star }: { m: MediaItem; onAdd?: () => void; onPreview?: () => void; onRemove?: () => void; used?: boolean; star?: StarProp }) {
  const t = useT();
  const thumb = useThumb(m);
  const name = m.name.replace(/\.[^./]{1,5}$/, '');
  const rows = mediaDetails(m);
  const tip = [m.name, ...rows.filter((r) => r.id !== 'path').map((r) => r.value), m.from ? t('material.cards.copiedFrom', { path: m.from }) : m.path].join('\n');
  const [info, setInfo] = React.useState(false);
  return (
    <>
    <Shell drag={{ from: 'media', item: m }} name={name} tip={tip} onAdd={m.missing ? undefined : onAdd} onPreview={m.missing ? undefined : onPreview} onRemove={onRemove} onDetails={() => setInfo(true)} used={used} star={star}>
      {(hover) => (
        <>
          {m.missing ? <span data-missing className="absolute inset-x-1 top-1 z-10 rounded bg-[var(--err)] px-1 text-center text-[11px] leading-4 text-on-scrim">{t('material.cards.missing')}</span> : null}
          {m.kind === 'audio' ? <div className="grid size-full place-items-center bg-[var(--clip-audio)]"><Music size={22} aria-hidden className="text-on-scrim/70" /></div>
            : m.kind === 'video' ? <HoverVideo src={hover && !m.missing ? fileSrc(m.path) : undefined} poster={thumb} hover={hover} />
              : thumb ? <img src={thumb} alt="" draggable={false} className="size-full object-cover" /> : <ImageIcon size={20} aria-hidden className="absolute inset-0 m-auto text-faint" />}
          {m.kind === 'audio' && !m.missing ? <Listen src={fileSrc(m.path)} name={name} /> : null}
          {m.duration ? <span className="absolute right-1 bottom-1 rounded bg-scrim/65 px-1 text-[11px] leading-4 text-on-scrim tabular-nums transition-opacity group-hover:opacity-0 group-focus-within:opacity-0">{usDuration(m.duration)}</span> : null}
        </>
      )}
    </Shell>
    {info ? <MediaInfo m={m} rows={rows} onClose={() => setInfo(false)} /> : null}
    </>
  );
}

export function LibraryCard({ it, onAdd, addLabel, star }: { it: LibraryItem; onAdd?: () => void; addLabel?: string; star?: StarProp }) {
  const { lang } = useLang();
  const { name, about } = libText(it, lang);
  const store = React.useContext(StoreContext);
  const [open, setOpen] = React.useState(false);
  const canTry = store && ['filter', 'sticker', 'effect', 'transition', 'text'].includes(it.kind);
  const onPreview = canTry ? () => { if (store.state.playing) store.pause(); setOpen(true); } : undefined;
  return (<>
    <Shell drag={{ from: 'library', item: it }} name={name} onPreview={onPreview} onAdd={onAdd} addLabel={addLabel} star={star} shape={it.kind === 'audio' ? 'row' : it.kind === 'template' && it.thumb ? 'tall' : 'square'}>
      {(hover) => {
        if (it.kind === 'audio') return (
          <div className="flex size-full items-center gap-3 pr-16 pl-1.5">
            <span className="relative grid size-9 shrink-0 place-items-center rounded bg-[var(--clip-audio)]"><Music size={16} aria-hidden className="text-on-scrim/80" /><Listen src={fileSrc(it.preview)} name={name} /></span>
            <span className="min-w-0 flex-1 truncate text-body text-fg" title={about}>{name}{about ? <span className="ml-2 text-cap text-faint">{about}</span> : null}</span>
            {it.duration ? <span className="text-cap text-muted tabular-nums">{usDuration(it.duration)}</span> : null}
          </div>
        );
        if (it.kind === 'text') return (
          <div className="grid size-full place-items-center bg-thumb p-2">
            {it.thumb ? <img src={fileSrc(it.thumb)} alt="" draggable={false} className="size-full object-contain" />
              : <span className={`text-center font-black text-on-scrim [text-shadow:var(--thumb-text-shadow)] ${lang === 'en' ? 'text-body leading-5' : 'text-[18px] leading-6'}`}>{lang === 'en' ? name : name.slice(0, 6)}</span>}
          </div>
        );
        if (it.kind === 'sticker') return <img src={fileSrc(it.thumb)} alt="" draggable={false} className={`size-full object-contain p-2 transition-transform ${hover ? 'scale-110' : ''}`} />;
        if (it.kind === 'transition') return (
          <div className="relative size-full">
            <img src={fileSrc(it.thumb)} alt="" draggable={false} className="size-full object-cover" />
            <span aria-hidden className={`absolute inset-y-0 w-1/2 bg-gradient-to-r from-transparent via-on-scrim/60 to-transparent transition-[left] duration-700 ${hover ? 'left-full' : '-left-1/2'}`} />
          </div>
        );
        if (it.kind === 'template' && it.thumb) return <HoverVideo src={it.preview && /\.(mp4|mov|webm)$/i.test(it.preview) ? fileSrc(it.preview) : undefined} poster={fileSrc(it.thumb)} hover={hover} />;
        if (store && (it.kind === 'filter' || it.kind === 'effect')) return <>
          {it.thumb ? <img src={fileSrc(it.thumb)} alt="" draggable={false} className="size-full object-cover" />
            : <div className="grid size-full place-items-center bg-thumb p-2 text-center text-body font-semibold text-fg">{name}</div>}
          {hover && !open ? <Audition item={it} name={name} /> : null}
        </>;
        if (!it.thumb) return <div className="grid size-full place-items-center bg-thumb p-2 text-center text-body font-semibold text-fg">{name}</div>;
        return <img src={fileSrc(it.thumb)} alt="" draggable={false} className={`size-full object-cover transition-transform duration-300 ${hover ? 'scale-105' : ''}`} />;
      }}
    </Shell>
    {open && canTry ? <Audition item={it} name={name} close={() => setOpen(false)} /> : null}
  </>);
}

export function MissingCard({ name, onRemove }: { name: string; onRemove: () => void }) {
  const t = useT();
  return (
    <li>
      <div className="relative grid aspect-square place-items-center rounded-md border border-dashed border-line-strong bg-raised p-2 text-center">
        <span className="text-cap text-faint">{t('material.cards.missing')}</span>
        <button type="button" onClick={onRemove} aria-label={t('material.cards.missingRemoveAria', { name })} title={t('material.cards.missingRemoveTitle')}
          className="absolute top-1 right-1 grid size-6 place-items-center rounded-full bg-scrim/55 text-on-scrim hover:bg-[var(--err)]"><X size={13} aria-hidden /></button>
      </div>
      <p className="m-0 mt-1 truncate text-cap text-faint line-through" title={name}>{name}</p>
    </li>
  );
}
