import * as React from 'react';
import { ChevronRight } from 'lucide-react';
import { clipEnd, humanName } from '../geom';
import { menuKeys } from '../timeline/Floating';
import { hint } from '../timeline/keymap';
import { commands } from '../commands';
import { useStore } from '../store';
import type { Clip, Track } from '../types';
import { useT } from '../../i18n/index.ts';
import type { LayerBox } from './layers';
import { ALIGN_EDGES, type AlignEdge } from './snap';

interface Item { id: string; label: string; run?: () => unknown; sub?: Item[]; kbd?: string; danger?: boolean; off?: boolean; on?: boolean }
const SEP: Item = { id: '-', label: '' };

export function StageMenu({ at, picked, all, onClose, onArrange, onCrop, onMask }: {
  at: { x: number; y: number };
  picked: LayerBox[];
  all: LayerBox[];
  onClose: () => void;
  onArrange: (how: AlignEdge | 'dx' | 'dy') => void;
  onCrop?: (b: LayerBox) => void;
  onMask?: (b: LayerBox, shape: string | null) => void;
}) {
  const store = useStore();
  const t = useT();
  const cmd = React.useMemo(() => commands(store), [store]);
  const ref = React.useRef<HTMLDivElement>(null);
  const [sub, setSub] = React.useState<{ id: string; top: number } | null>(null);
  const close = React.useRef(onClose);
  close.current = onClose;
  React.useEffect(() => {
    const el = ref.current!;
    (el.querySelector<HTMLButtonElement>('button:not(:disabled)') ?? el).focus({ preventScroll: true });
    const away = (e: Event) => { if (!ref.current?.contains(e.target as Node)) close.current(); };
    window.addEventListener('pointerdown', away, true);
    window.addEventListener('focusin', away, true);
    return () => {
      window.removeEventListener('pointerdown', away, true);
      window.removeEventListener('focusin', away, true);
    };
  }, []);

  const p = store.state.project!;
  const one = picked.length === 1 ? picked[0] : undefined;
  const lockedAny = picked.some((b) => b.track.locked);
  const run = (f: () => unknown) => () => { onClose(); void f(); };
  const say = (k: Parameters<typeof t>[0]) => () => store.say(t(k));
  const tracksOf = (bs: LayerBox[]) => [...new Map(bs.map((b) => [b.track.id, b.track])).values()];
  const restack = (b: LayerBox, top: boolean) => {
    const main = p.tracks.findIndex((x) => x.main);
    const visual = all.filter((x) => !x.track.main);
    if (visual.at(top ? -1 : 0)?.clip.id === b.clip.id) return store.say(t(top ? 'editor.stage.alreadyTop' : 'editor.stage.alreadyBottom'));
    const id = `t${Date.now().toString(36)}`;
    return store.apply([{ op: 'add_track', kind: b.track.kind as Track['kind'], id, at: top ? p.tracks.length : main + 1 }, { op: 'move', clip: b.clip.id, start: b.clip.start, track: id }]);
  };
  const resetTf = (b: LayerBox) => {
    const onTrack = b.trackPlaced && !b.clip.caption_style && !!b.track.caption_style;
    const base = { x: 0, y: 0, scale_x: 1, scale_y: 1, rotation: 0 } as const;
    const ops = (Object.keys(base) as (keyof typeof base)[]).filter((k) => b.tf[k] !== base[k])
      .map((k) => (onTrack ? { op: 'set_track' as const, track: b.track.id, path: `/caption_style/transform/${k}`, value: base[k] } : { op: 'set' as const, clip: b.clip.id, path: `/${b.trackPlaced && b.clip.caption_style ? "caption_style" : "visual"}/transform/${k}`, value: base[k] }));
    return ops.length ? store.apply(ops) : store.say(t('editor.stage.nothingToReset'));
  };
  const exportOne = (c: Clip) => { store.setRange(c.start, clipEnd(c)); store.onAction({ kind: 'export' }); };
  const hide = (bs: LayerBox[]) => store.apply(bs.map((b) => ({ op: 'set' as const, clip: b.clip.id, path: '/disabled', value: true })));
  const lock = (bs: LayerBox[]) => store.apply(tracksOf(bs).map((x) => ({ op: 'set_track' as const, track: x.id, path: '/locked', value: true })));

  const now = store.state.playhead;
  const gone: Item[] = [
    ...p.tracks.flatMap((x) => x.clips.filter((c) => c.disabled && c.start <= now && now < clipEnd(c) && x.kind !== 'audio')
      .map((c): Item => ({ id: `show-${c.id}`, off: !!x.locked, label: t('editor.stage.showClip', { name: humanName(c) || c.id }), run: () => store.apply([{ op: 'set', clip: c.id, path: '/disabled', value: false }]) }))),
    ...p.tracks.filter((x) => x.hidden && x.kind !== 'audio').map((x): Item => ({ id: `unhide-${x.id}`, off: !!x.locked, label: t('editor.stage.showTrack', { name: trackName(x, p.tracks, t) }), run: () => store.apply([{ op: 'set_track', track: x.id, path: '/hidden', value: false }]) })),
    ...p.tracks.filter((x) => x.locked && x.kind !== 'audio').map((x): Item => ({ id: `unlock-${x.id}`, label: t('editor.stage.unlockTrack', { name: trackName(x, p.tracks, t) }), run: () => store.apply([{ op: 'set_track', track: x.id, path: '/locked', value: false }]) })),
  ];
  const align: Item = {
    id: 'align', label: t(picked.length > 1 ? 'editor.stage.align' : 'editor.stage.alignStage'), off: lockedAny,
    sub: [
      ...ALIGN_EDGES.map((e): Item => ({ id: `align-${e}`, label: t(`editor.stage.align.${e}`), run: () => onArrange(e) })),
      ...(picked.length >= 3 ? [SEP, { id: 'dx', label: t('editor.stage.distributeH'), run: () => onArrange('dx') }, { id: 'dy', label: t('editor.stage.distributeV'), run: () => onArrange('dy') }] : []),
    ],
  };
  const masks = ['ellipse', 'rect', 'linear', 'mirror', 'star', 'heart'];
  const items: Item[] = one ? [
    { id: 'split', label: t('editor.stage.split'), run: () => cmd.splitAt(), kbd: hint('split'), off: !!one.track.locked },
    { id: 'copy', label: t('editor.menu.copy'), run: cmd.copy, kbd: hint('copy') },
    { id: 'paste', label: t('editor.tb.paste'), run: cmd.paste, kbd: hint('paste'), off: !cmd.canPaste() },
    { id: 'duplicate', label: t('editor.menu.duplicate'), run: cmd.duplicate, kbd: hint('duplicate'), off: !!one.track.locked },
    SEP,
    ...(onCrop && one.clip.source.type !== 'cue' ? [{ id: 'crop', label: t('editor.stage.crop'), run: () => onCrop(one), kbd: 'C', off: !!one.track.locked }] : []),
    ...(onMask && one.clip.source.type !== 'cue' ? [{ id: 'mask', label: t('editor.stage.mask'), off: !!one.track.locked, sub: [
      ...masks.map((m): Item => ({ id: `mask-${m}`, label: t(`editor.mask.${m}` as Parameters<typeof t>[0]), on: one.clip.visual?.mask?.shape === m, run: () => onMask(one, m) })),
      ...(one.clip.visual?.mask ? [SEP, { id: 'mask-none', label: t('editor.stage.maskNone'), run: () => onMask(one, null) }] : []),
    ] }] : []),
    SEP,
    align,
    { id: 'front', label: t('editor.stage.front'), run: () => restack(one, true), off: !!one.track.locked || !!one.track.main || one.clip.source.type === 'cue' },
    { id: 'back', label: t('editor.stage.back'), run: () => restack(one, false), off: !!one.track.locked || !!one.track.main || one.clip.source.type === 'cue' },
    { id: 'reset', label: t('editor.stage.reset'), run: () => resetTf(one), off: !!one.track.locked },
    { id: 'export', label: t('editor.stage.exportOne'), run: () => exportOne(one.clip) },
    SEP,
    { id: 'hide', label: t('editor.stage.hide'), run: () => hide([one]), off: !!one.track.locked },
    { id: 'lock', label: t('editor.stage.lockTrack'), run: () => lock([one]), off: !!one.track.locked },
    ...(gone.length ? [{ id: 'gone', label: t('editor.stage.bringBack'), sub: gone }] : []),
    SEP,
    { id: 'delete', label: t('common.delete'), run: () => cmd.remove(), danger: true, kbd: hint('remove'), off: !!one.track.locked },
  ] : picked.length > 1 ? [
    align,
    SEP,
    { id: 'copy', label: t('editor.menu.copy'), run: cmd.copy, kbd: hint('copy') },
    { id: 'hide', label: t('editor.stage.hideMany', { n: picked.length }), run: () => hide(picked), off: lockedAny },
    { id: 'lock', label: t('editor.stage.lockTrack'), run: () => lock(picked), off: lockedAny },
    ...(gone.length ? [{ id: 'gone', label: t('editor.stage.bringBack'), sub: gone }] : []),
    SEP,
    { id: 'delete', label: t('common.delete'), run: () => cmd.remove(), danger: true, kbd: hint('remove'), off: lockedAny },
  ] : [
    { id: 'paste', label: t('editor.tb.paste'), run: cmd.paste, kbd: hint('paste'), off: !cmd.canPaste() },
    ...(gone.length ? [{ id: 'gone', label: t('editor.stage.bringBack'), sub: gone }] : []),
  ];

  const onKey = (e: React.KeyboardEvent) => {
    if (e.key === 'Escape' || e.key === 'Tab') onClose();
    else if (e.key === 'ArrowLeft' && sub) { const id = sub.id; setSub(null); ref.current?.querySelector<HTMLButtonElement>(`[data-item="${id}"]`)?.focus(); }
    else if (e.key === 'ArrowRight') (document.activeElement as HTMLElement | null)?.dataset.sub !== undefined && (document.activeElement as HTMLButtonElement).click();
    else return menuKeys(e);
    e.preventDefault();
    e.stopPropagation();
  };
  const row = (it: Item, i: number, inSub: boolean) => it === SEP
    ? (i ? <hr key={`sep-${i}`} className="ed-menu-sep" /> : null)
    : (
      <button key={it.id} type="button" role={it.on !== undefined ? 'menuitemradio' : 'menuitem'} aria-checked={it.on} data-item={it.id} data-sub={it.sub ? '' : undefined}
        aria-haspopup={it.sub ? 'menu' : undefined} aria-expanded={it.sub ? sub?.id === it.id : undefined} disabled={it.off || (it.sub && !it.sub.length)}
        className={it.danger ? 'ed-danger' : undefined} title={it.off && one?.track.locked ? t('editor.store.locked') : it.label}
        onMouseEnter={inSub ? undefined : (e) => (it.sub && !it.off ? setSub({ id: it.id, top: e.currentTarget.getBoundingClientRect().top }) : setSub(null))}
        onClick={(e) => {
          if (!it.sub) return run(it.run ?? say('editor.store.locked'))();
          setSub({ id: it.id, top: e.currentTarget.getBoundingClientRect().top });
          requestAnimationFrame(() => ref.current?.querySelector<HTMLButtonElement>('[data-testid=stage-submenu] button:not(:disabled)')?.focus());
        }}>
        <span>{it.label}</span>{it.sub ? <ChevronRight size={13} aria-hidden /> : it.kbd ? <kbd>{it.kbd}</kbd> : null}
      </button>
    );
  const open = items.find((x) => x.id === sub?.id && !x.off)?.sub;
  const scale = Number(document.documentElement.style.zoom) || 1;
  const width = innerWidth / scale, height = innerHeight / scale;
  const left = Math.max(8, Math.min(at.x / scale, width - 208));
  const subLeft = left + 404 <= width ? left + 196 : Math.max(8, left - 196);
  return (
    <div ref={ref} tabIndex={-1} onKeyDown={onKey} onContextMenu={(e) => e.preventDefault()}>
      <div className="ed-menu" role="menu" aria-label={t('editor.stage.menu')} data-testid="stage-menu"
        style={{ left, top: Math.max(8, Math.min(at.y / scale, height - 30 * items.length - 16)), maxHeight: height - 16 }}>
        {items.map((it, i) => row(it, i, false))}
      </div>
      {open && sub && (
        <div className="ed-menu" role="menu" data-testid="stage-submenu" style={{ left: subLeft, top: Math.max(8, Math.min(sub.top / scale - 4, height - 30 * open.length - 16)), maxHeight: height - 16 }}>
          {open.map((it, i) => row(it, i, true))}
        </div>
      )}
    </div>
  );
}

function trackName(x: Track, all: Track[], t: ReturnType<typeof useT>): string {
  if (x.name) return x.name;
  const same = all.filter((y) => y.kind === x.kind);
  return t('editor.stage.trackN', { kind: t(`editor.stage.kind.${x.kind}` as Parameters<typeof t>[0]), n: same.indexOf(x) + 1 });
}
