import * as React from 'react';
import { convertFileSrc } from '@tauri-apps/api/core';
import { AlertTriangle, Check, ChevronDown } from 'lucide-react';
import { useEd, useStore } from '../store';
import type { Op } from '../types';
import { Floating } from '../timeline/Floating';
import { useFonts } from './fonts';
import { fontMenu, latest, pushRecent, usedFonts, type FontRow, type GroupId } from './fontMenu';
import { useT, type Key } from '../../i18n/index.ts';
import './fontPicker.css';

const ROW = 30;
const VIEW = 330;
const GROUP: Record<GroupId, Key> = { inDraft: 'editor.font.inDraft', recent: 'editor.font.recent', cjk: 'editor.font.cjk', latin: 'editor.font.latin' };
const RECENT_KEY = 'yx.font.recent';
const NO_FONTS: { family: string; file?: string }[] = [];

function readRecent(): string[] {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(RECENT_KEY) ?? '[]');
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : [];
  } catch { return []; }
}
function remember(family: string) {
  try { localStorage.setItem(RECENT_KEY, JSON.stringify(pushRecent(readRecent(), family))); } catch {  }
}

const faces = new Set<string>();
function loadFace(family: string, url: string | undefined) {
  if (!url || faces.has(family) || typeof FontFace === 'undefined') return;
  faces.add(family);
  new FontFace(family, `url(${JSON.stringify(url)})`).load().then((f) => { document.fonts.add(f); }, () => {});
}
const css = (family: string) => `"${family.replace(/["\\]/g, '\\$&')}", var(--font-ui, sans-serif)`;

type Item = { head: GroupId } | { row: FontRow };

export function FontPicker({ value, onChange, disabled, preview }: { value: string; onChange: (v: string) => void; disabled?: boolean;
   preview?: (family: string) => Op[] }) {
  const tx = useT();
  const store = useStore();
  const previewRef = React.useRef(preview);
  previewRef.current = preview;
  const trial = React.useMemo(() => latest<string | null>((family) => {
    const ops = family === null ? [] : previewRef.current?.(family) ?? [];
    return store.backend.preview?.trial?.(ops.length ? ops : null) ?? Promise.resolve();
  }, null), [store]);
  const look = (family: string | null) => trial(family === null || family === value || !previewRef.current ? null : family);
  React.useEffect(() => () => trial(null), [trial]);
  const fonts = useFonts();
  const project = useEd((s) => s.project);
  const own = (project as { fonts?: { family: string; file?: string }[] } | null)?.fonts ?? NO_FONTS;
  const [anchor, setAnchor] = React.useState<HTMLButtonElement | null>(null);
  const [open, setOpen] = React.useState(false);
  const [query, setQuery] = React.useState('');
  const [active, setActive] = React.useState(0);
  const [top, setTop] = React.useState(0);
  const listRef = React.useRef<HTMLDivElement>(null);
  const listId = React.useId();
  const used = React.useMemo(() => (open ? usedFonts(project) : []), [open, project]);
  const items = React.useMemo<Item[]>(() => {
    if (!open) return [];
    const groups = fontMenu({ fonts, own, used, recent: readRecent(), query });
    return [
      ...(query.trim() ? [] : [{ row: { family: '', name: tx('editor.font.default') } }]),
      ...groups.flatMap((g) => [{ head: g.id }, ...g.rows.map((row) => ({ row }))]),
    ];
  }, [open, fonts, own, used, query, tx]);
  const known = !value || fonts.some((f) => f.family === value) || own.some((f) => f.family === value);
  const named = fonts.find((f) => f.family === value)?.name ?? value;
  const url = (draftFile?: string, file?: string) => (draftFile ? store.backend.mediaSrc?.(draftFile) : file && '__TAURI_INTERNALS__' in window ? convertFileSrc(file) : undefined);
  const src = (r: FontRow) => url(r.draftFile, r.file);

  const ownFile = own.find((f) => f.family === value)?.file, packFile = fonts.find((f) => f.family === value)?.file;
  React.useEffect(() => { if (value) loadFace(value, url(ownFile, packFile)); });

  const first = Math.max(0, Math.floor(top / ROW) - 3);
  const last = Math.min(items.length, Math.ceil((top + VIEW) / ROW) + 3);
  const shown = items.slice(first, last);
  React.useEffect(() => { for (const it of shown) if ('row' in it && it.row.family) loadFace(it.row.family, src(it.row)); });

  const isRow = (i: number) => !!items[i] && 'row' in items[i]!;
  const reveal = (i: number) => {
    const el = listRef.current;
    if (!el) return;
    const y = i * ROW;
    if (y < el.scrollTop) el.scrollTop = y;
    else if (y + ROW > el.scrollTop + el.clientHeight) el.scrollTop = y + ROW - el.clientHeight;
  };
  React.useLayoutEffect(() => {
    if (!open) return;
    look(null);
    const at = query.trim() ? items.findIndex((it) => 'row' in it) : items.findIndex((it) => 'row' in it && it.row.family === value);
    const i = at >= 0 ? at : items.findIndex((it) => 'row' in it);
    setActive(i);
    if (listRef.current) listRef.current.scrollTop = Math.max(0, i * ROW - (query.trim() ? 0 : VIEW / 3));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, query]);

  const close = () => { trial(null); setOpen(false); setQuery(''); setTop(0); };
  const pick = (family: string) => {
    close();
    anchor?.focus({ preventScroll: true });
    if (family) remember(family);
    if (family !== value) onChange(family);
  };
  const move = (by: number) => {
    let i = active;
    do i += by; while (i >= 0 && i < items.length && !isRow(i));
    if (i < 0 || i >= items.length) return;
    setActive(i);
    reveal(i);
    look((items[i] as { row: FontRow }).row.family);
  };
  const activeRow = items[active] && 'row' in items[active]! ? items[active] as { row: FontRow } : null;

  return (
    <>
      <button ref={setAnchor} type="button" role="combobox" aria-haspopup="listbox" aria-expanded={open} aria-label={tx('editor.text.font')} data-testid="font-picker"
        className="ed-font-trigger" disabled={disabled} data-gone={known ? undefined : ''} title={known ? named || undefined : tx('editor.font.gone')}
        onClick={() => (open ? close() : setOpen(true))}>
        <span className="ed-font-name" style={value && known ? { fontFamily: css(value) } : undefined}>{!value ? tx('editor.font.default') : known ? named : tx('editor.font.missing', { name: value })}</span>
        {!known && <AlertTriangle size={12} className="ed-font-warn" aria-hidden />}
        <ChevronDown size={12} aria-hidden />
      </button>
      {open && anchor && (
        <Floating at={anchor} role="dialog" aria-label={tx('editor.text.font')} className="ed-font-pop" onClose={close}>
          <input className="ed-font-search" value={query} placeholder={tx('editor.font.search')} aria-label={tx('editor.font.search')}
            aria-controls={listId} aria-activedescendant={activeRow ? `${listId}-${active}` : undefined}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.nativeEvent.isComposing) return;
              if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); e.stopPropagation(); move(e.key === 'ArrowDown' ? 1 : -1); }
              else if (e.key === 'Enter') { e.preventDefault(); e.stopPropagation(); if (activeRow) pick(activeRow.row.family); }
            }} />
          <div ref={listRef} id={listId} role="listbox" aria-label={tx('editor.font.list')} className="ed-font-list" style={{ height: Math.min(VIEW, items.length * ROW) }}
            onScroll={(e) => setTop(e.currentTarget.scrollTop)} onPointerLeave={() => look(null)}>
            <div style={{ height: items.length * ROW }}>
              {shown.map((it, k) => {
                const i = first + k;
                if ('head' in it) return <div key={`h-${it.head}`} role="presentation" className="ed-font-head" style={{ top: i * ROW, height: ROW }}>{tx(GROUP[it.head])}</div>;
                const r = it.row, on = r.family === value;
                return (
                  <div key={`${i}-${r.family}`} id={`${listId}-${i}`} role="option" aria-selected={on} data-family={r.family} data-active={i === active ? '' : undefined}
                    className="ed-font-opt" style={{ top: i * ROW, height: ROW }} title={r.gone ? tx('editor.font.gone') : r.cjk === false ? r.name + tx('editor.font.noCjk') : r.name}
                    onMouseDown={(e) => e.preventDefault()} onPointerEnter={() => { setActive(i); look(r.family); }} onClick={() => pick(r.family)}>
                    <span className="ed-font-name" style={r.family && !r.gone ? { fontFamily: css(r.family) } : undefined}>{r.name}</span>
                    {r.gone && <AlertTriangle size={12} className="ed-font-warn" aria-label={tx('editor.font.gone')} />}
                    <Check size={12} className="ed-font-tick" aria-hidden />
                  </div>
                );
              })}
            </div>
          </div>
          {!items.some((it) => 'row' in it) && <p className="ed-hint ed-font-none">{tx('editor.font.noMatch')}</p>}
        </Floating>
      )}
    </>
  );
}
