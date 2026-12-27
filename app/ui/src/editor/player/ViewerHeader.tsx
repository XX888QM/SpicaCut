import * as React from 'react';
import { Eye, EyeOff, GripVertical, Layers, LayoutPanelLeft, Lock, LockOpen, PanelRight } from 'lucide-react';
import { clipEnd, humanName } from '../geom';
import { useEd, useStore } from '../store';
import { useT, type Key } from '../../i18n/index.ts';
import type { Track } from '../types';

export type LayoutKind = 'standard' | 'portraitLeft' | 'portraitRight';
export interface LayoutOptions {
  kind: LayoutKind;
  setKind: (kind: LayoutKind) => void;
  props: boolean;
  setProps: (open: boolean | null) => void;
}

export function ViewerHeader({ layout, at }: { layout?: LayoutOptions; at: number }) {
  const store = useStore(), t = useT();
  const p = useEd((s) => s.project)!;
  const selection = useEd((s) => s.selection);
  const [open, show] = React.useState<'layers' | 'layout' | null>(null);
  const ref = React.useRef<HTMLDivElement>(null);
  React.useEffect(() => {
    if (!open) return;
    const away = (e: Event) => { if (!ref.current?.contains(e.target as Node)) show(null); };
    const close = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return;
      e.stopImmediatePropagation();
      show(null);
      ref.current?.querySelector<HTMLButtonElement>('[aria-expanded=true]')?.focus();
    };
    ref.current?.querySelector<HTMLButtonElement>('.ed-viewer-popup button:not(:disabled)')?.focus({ preventScroll: true });
    addEventListener('pointerdown', away, true);
    addEventListener('focusin', away, true);
    addEventListener('keydown', close, true);
    return () => { removeEventListener('pointerdown', away, true); removeEventListener('focusin', away, true); removeEventListener('keydown', close, true); };
  }, [open]);
  const rows = open === 'layers' ? p.tracks.flatMap((tr) => tr.kind === 'audio' ? [] :
    tr.clips.filter((c) => c.start <= at && at < clipEnd(c)).map((c) => ({ c, tr }))).reverse() : [];
  const move = (id: string, dest: Track) => {
    const src = p.tracks.find((tr) => tr.id === id);
    if (!src || src === dest) return;
    if (src.main || dest.main) return store.say(t('editor.layers.mainNoMove'));
    if (src.locked || dest.locked) return store.say(t('editor.store.locked'));
    void store.apply([{ op: 'move_track', track: id, to: p.tracks.indexOf(dest) }]);
  };
  const propsTitle = t(layout?.props ? 'editor.layout.propsHide' : 'editor.layout.propsShow');
  const mime = 'application/x-yx-stage-track';
  return <div className="ed-panel-head ed-viewer-head" ref={ref}>
    <span>{t('editor.player.title')}</span>
    <button type="button" className="ed-bar-btn" title={t('editor.layers.open')} aria-label={t('editor.layers.title')} aria-expanded={open === 'layers'} data-testid="viewer-layers" onClick={() => show(open === 'layers' ? null : 'layers')}><Layers size={15} /></button>
    {layout && <>
      <button type="button" className="ed-bar-btn" title={t('editor.layout.title')} aria-label={t('editor.layout.title')} aria-expanded={open === 'layout'} data-testid="viewer-layout" onClick={() => show(open === 'layout' ? null : 'layout')}><LayoutPanelLeft size={15} /></button>
      {selection.length > 0 && <button type="button" className="ed-bar-btn" title={propsTitle} aria-label={propsTitle} aria-pressed={layout.props} data-testid="viewer-props" onClick={() => { show(null); layout.setProps(!layout.props); }}><PanelRight size={15} /></button>}
      {open === 'layout' && <div className="ed-menu ed-viewer-popup" data-testid="layout-options">
        {(['standard', 'portraitLeft', 'portraitRight'] as const).map((kind) =>
          <button type="button" key={kind} aria-pressed={kind === layout.kind} data-layout={kind} onClick={() => { layout.setKind(kind); show(null); }}>{t(`editor.layout.${kind}`)}</button>)}
        {selection.length > 0 && <button type="button" onClick={() => { layout.setProps(null); show(null); }}>{t('editor.layout.propsAuto')}</button>}
      </div>}
    </>}
    {open === 'layers' && <div className="ed-viewer-popup ed-layer-list" data-testid="layer-list" aria-label={t('editor.layers.title')}>
      {!rows.length && <span>{t('editor.layers.empty')}</span>}
      {rows.map(({ c, tr }, i) => {
        const name = humanName(c) || c.id, hidden = c.disabled || tr.hidden;
        const title = t('editor.layers.row', { name, kind: t(`editor.stage.kind.${tr.kind}` as Key) });
        const eye = t(hidden ? 'editor.layers.show' : 'editor.layers.hide', { name });
        const lock = t(tr.locked ? 'editor.layers.unlock' : 'editor.layers.lock', { name });
        return <div key={c.id} data-layer-id={c.id} data-selected={selection.includes(c.id) ? '' : undefined}
          onDragOver={(e) => { if (e.dataTransfer.types.includes(mime)) e.preventDefault(); }}
          onDrop={(e) => { e.preventDefault(); move(e.dataTransfer.getData(mime), tr); }}>
          <button type="button" title={title} aria-label={title} aria-pressed={selection.includes(c.id)} draggable={!tr.main && !tr.locked}
            onClick={(e) => {
              const add = e.shiftKey || e.metaKey || e.ctrlKey || e.altKey;
              store.select(c.id, add);
              if (!add && (c.source.type === 'text' || c.source.type === 'cue') && store.state.selection[0] === c.id) {
                dispatchEvent(new CustomEvent('yx-open-tab', { detail: 'text' }));
              }
            }}
            onDragStart={(e) => e.dataTransfer.setData(mime, tr.id)}
            onKeyDown={(e) => {
              if (!e.altKey || !['ArrowUp', 'ArrowDown'].includes(e.key)) return;
              e.preventDefault(); e.stopPropagation();
              const dest = rows[i + (e.key === 'ArrowUp' ? -1 : 1)]?.tr;
              if (dest) move(tr.id, dest);
            }}>
            {!tr.main && !tr.locked && <GripVertical size={13} />}<span>{name}</span>
          </button>
          <button type="button" title={eye} aria-label={eye} disabled={!!tr.locked} onClick={() => void store.apply([
            ...(tr.hidden ? [{ op: 'set_track' as const, track: tr.id, path: '/hidden', value: false }] : []),
            ...(!tr.hidden || c.disabled ? [{ op: 'set' as const, clip: c.id, path: '/disabled', value: !hidden }] : []),
          ])}>{hidden ? <EyeOff size={14} /> : <Eye size={14} />}</button>
          <button type="button" title={lock} aria-label={lock} onClick={() => void store.apply([{ op: 'set_track', track: tr.id, path: '/locked', value: !tr.locked }])}>{tr.locked ? <Lock size={14} /> : <LockOpen size={14} />}</button>
        </div>;
      })}
    </div>}
  </div>;
}
