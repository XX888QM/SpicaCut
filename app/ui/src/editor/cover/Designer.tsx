import * as React from 'react';
import { createPortal } from 'react-dom';
import { invoke, convertFileSrc } from '@tauri-apps/api/core';
import {
  ArrowDown, ArrowUp, Copy, Crop, Image as ImageIcon, LayoutTemplate, MonitorSmartphone, Plus, Redo2, Scissors, Smile, Sparkles, Star, Trash2, Type, Undo2, X,
} from 'lucide-react';
import { capture, clipEnd, frameUs, projectEnd, timecode } from '../geom';
import { useEd, useStore } from '../store';
import { LIB } from '../props/library.gen';
import { Look } from '../props/Properties';
import { libName } from '../props/libName';
import { useFonts } from '../props/fonts';
import { useFilmstrip } from '../timeline/media';
import type { Project, Quad, TextStyle, Us } from '../types';
import { useT, type Key } from '../../i18n/index.ts';
import { Mockups } from './Mockups';
import {
  addSticker, addWords, blank, bounds, clamp, copyLayer, copyTo, fillBox, GRADIENTS, history, inQuad, INK, kept, moveLayer, moved, openDoc, push, ratioOf, redo, removeLayer, scaled, setLayer,
  setWords, SHAPES, shapeFor, SWATCHES, undo, withAiWords, withBackground, withSubject, zoomAbout,
  type Box, type CoverDesign, type CoverDoc, type CoverDrawn, type CoverLayer, type History, type WordsKind,
} from './doc';
import './cover.css';

const SAVE = 'yunxin.cover-save', SUBJECT = 'yunxin.cover-subject', AUTO = 'yunxin.cover-auto';
const msg = (e: unknown) => (typeof e === 'object' && e && 'message' in e ? String((e as { message: unknown }).message) : String(e));
type Tab = 'text' | 'sticker' | 'picture' | 'auto';
const TABS: [Tab, Key, typeof Type][] = [['text', 'editor.cover.tabText', Type], ['sticker', 'editor.cover.tabSticker', Smile], ['picture', 'editor.cover.tabPicture', ImageIcon], ['auto', 'editor.cover.auto', Sparkles]];
const WHERE: Record<string, Key> = { '3:4': 'editor.cover.where34', '16:9': 'editor.cover.where169', '9:16': 'editor.cover.where916', '1:1': 'editor.cover.where11' };

const docOf = (p: Project | null): CoverDoc => ({ designs: p?.cover?.designs ?? [], main: p?.cover?.main ?? 0 });

export function CoverDesigner({ onClose }: { onClose: () => void }) {
  const store = useStore();
  const t = useT();
  const project = useEd((s) => s.project);
  const running = useEd((s) => s.running);
  const [h, setH] = React.useState<History<CoverDoc> | null>(null);
  const [cur, setCur] = React.useState(0);
  const [sel, setSel] = React.useState<number | null>(null);
  const [tab, setTab] = React.useState<Tab>('text');
  const [platform, setPlatform] = React.useState(false);
  const [live, setLive] = React.useState<CoverDesign | null>(null);
  const [crop, setCrop] = React.useState<Box | null>(null);
  const [asking, setAsking] = React.useState(false);
  const [saved, setSaved] = React.useState<string | null>(null);
  const [adding, setAdding] = React.useState(false);
  const first = React.useRef<CoverDoc | null>(null);
  const dialog = React.useRef<HTMLDivElement>(null);
  const [failure, setFailure] = React.useState('');
  const [warnings, setWarnings] = React.useState<string[]>([]);
  const blocked = running?.name === SAVE || running?.name === AUTO || running?.name === SUBJECT;
  React.useLayoutEffect(() => {
    const back = document.activeElement as HTMLElement | null;
    dialog.current?.focus();
    if (store.state.playing) store.pause();
    return () => back?.focus();
  }, [store]);
  React.useLayoutEffect(() => {
    if (asking) dialog.current?.querySelector<HTMLButtonElement>('[role="alertdialog"] button')?.focus();
    else if (document.activeElement === document.body) dialog.current?.focus();
  }, [asking, blocked]);

  React.useEffect(() => {
    let gone = false;
    void (async () => {
      let doc = docOf(store.state.project);
      try { if (store.backend.coverDoc) doc = await store.backend.coverDoc(); } catch (e) {
        if (!gone) setFailure(t('editor.cover.drawFailed', { msg: msg(e) }));
        return;
      }
      if (!doc.designs.length) {
        const p = store.state.project;
        doc = { designs: [blank(shapeFor(p?.stage ?? { width: 1080, height: 1920 }), { type: 'frame', at: store.state.playhead })], main: 0 };
      }
      if (gone) return;
      doc = openDoc(doc);
      first.current = doc;
      setH(history(doc));
      setCur(doc.main);
    })();
    return () => { gone = true; };
  }, [store, t]);

  const doc = h?.now ?? null;
  const d = doc?.designs[cur] ?? null;
  const shown = live ?? d;
  const dirty = !!doc && doc !== first.current;
  const change = React.useCallback((next: CoverDesign | ((d: CoverDesign) => CoverDesign)) => {
    setLive(null); setSaved(null); setFailure('');
    setH((was) => (was ? push(was, { ...was.now, designs: was.now.designs.map((x, i) => (i === cur ? (typeof next === 'function' ? next(x) : next) : x)) }) : was));
  }, [cur]);
  const setDoc = (next: CoverDoc) => { setFailure(''); setSaved(null); setH((was) => (was ? push(was, next) : was)); };
  const drawn = usePreview(shown);
  const close = () => { if (blocked) return; if (crop) setCrop(null); else if (dirty) setAsking(true); else onClose(); };
  const restore = (forward: boolean) => {
    if (!h) return;
    const next = forward ? redo(h) : undo(h);
    if (next === h) return;
    setCur(Math.min(cur, next.now.designs.length - 1));
    setSel(null); setLive(null); setCrop(null); setAdding(false); setSaved(null); setFailure(''); setH(next);
  };

  const keys = (e: React.KeyboardEvent) => {
    e.stopPropagation();
    if (blocked) { e.preventDefault(); return; }
    if (e.nativeEvent.isComposing) return;
    if (e.key === 'Tab') {
      const targets = [...e.currentTarget.querySelectorAll<HTMLElement>('button:enabled, input:enabled, textarea:enabled, select:enabled')].filter((el) => !el.closest('[inert]'));
      if (e.shiftKey && (e.target === targets[0] || e.target === e.currentTarget)) { e.preventDefault(); targets.at(-1)?.focus(); }
      if (!e.shiftKey && e.target === targets.at(-1)) { e.preventDefault(); targets[0]?.focus(); }
    }
    if (e.key === 'Escape' && adding) { setAdding(false); return; }
    const typing = /^(INPUT|TEXTAREA|SELECT)$/.test((e.target as HTMLElement).tagName);
    const mod = e.metaKey || e.ctrlKey;
    if (e.key === 'Escape') { if (crop) setCrop(null); else if (asking) setAsking(false); else if (sel !== null && !typing) setSel(null); else close(); return; }
    if (typing || !d || asking || crop) return;
    if (mod && e.key.toLowerCase() === 'z') { e.preventDefault(); restore(e.shiftKey); return; }
    if (sel === null || !d.layers[sel]) return;
    if (e.key === 'Delete' || e.key === 'Backspace') { e.preventDefault(); change(removeLayer(d, sel)); setSel(null); return; }
    const step = e.shiftKey ? 10 : 1, arrows: Record<string, [number, number]> = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step] };
    const a = arrows[e.key];
    if (a && !d.layers[sel]!.subject) { e.preventDefault(); change(setLayer(d, sel, moved(d.layers[sel]!, a[0], a[1], d))); }
  };

  if (!project) return null;
  const film = projectEnd(project);
  const shape = d ? ratioOf(d) : '';
  const mainAt = doc?.main ?? 0;
  const missing = SHAPES.filter((s) => !doc?.designs.some((x) => ratioOf(x) === s.id));
  const busy = running?.name === SAVE;
  const layer = d && sel !== null ? d.layers[sel] ?? null : null;

  const save = async () => {
    if (!doc || blocked || crop) return;
    setFailure(''); setSaved(null); setWarnings([]);
    const r = await store.runFeature(SAVE, { cover: { designs: doc.designs, main: doc.main } }, t('editor.cover.saving'), 'cover:save');
    const exports = (r?.data as { exports?: string[] } | null)?.exports;
    if (!exports) { setFailure(store.state.notes['cover:save']?.lines.join(' ') ?? t('editor.store.appOnly')); return; }
    setWarnings((r?.data?.warnings as string[] | undefined) ?? []);
    first.current = doc;
    setSaved(exports[doc.main] ?? exports[0] ?? '');
  };

  return createPortal(
    <div className="ed-cover-shade" onMouseDown={(e) => { if (e.target === e.currentTarget) close(); }}>
      <div className="ed-cover-dialog" ref={dialog} onPointerDownCapture={(e) => { if (adding && !(e.target as Element).closest('.ed-cover-add')) setAdding(false); }} role="dialog" aria-modal="true" aria-label={t('editor.cover.design')} data-testid="cover-designer" onKeyDown={keys} tabIndex={-1}>
        <header className="ed-cover-top" inert={blocked || asking || !!crop}>
          <b>{t('editor.cover.design')}</b>
          <span className="ed-cover-film">{project.name}</span>
          <div className="ed-cover-shapes" role="tablist" aria-label={t('editor.cover.shapes')} data-testid="cover-shapes">
            {doc?.designs.map((x, i) => {
              const r = ratioOf(x);
              return (
                <span key={`${r}-${i}`} className="ed-cover-shape" data-on={i === cur ? '' : undefined}>
                  <button type="button" role="tab" aria-selected={i === cur} data-shape={r} title={`${r} · ${WHERE[r] ? t(WHERE[r]!) : `${x.width}×${x.height}`}${i === mainAt ? ` · ${t('editor.cover.mainMark')}` : ''}`}
                    onClick={() => { setCur(i); setSel(null); setLive(null); setCrop(null); }}>
                    <i style={{ aspectRatio: `${x.width} / ${x.height}` }} />{r}{i === mainAt && <Star size={11} className="ed-cover-star" aria-label={t('editor.cover.mainMark')} />}
                  </button>
                </span>
              );
            })}
            {missing.length > 0 && (
              <span className="ed-cover-add">
                <button type="button" aria-label={t('editor.cover.shapeAdd')} title={t('editor.cover.shapeAdd')} aria-expanded={adding} onClick={() => setAdding((a) => !a)} data-testid="cover-shape-add"><Plus size={14} /></button>
                {adding && d && doc && (
                  <span className="ed-cover-addmenu" role="menu">
                    {missing.map((s) => (
                      <button key={s.id} type="button" role="menuitem" data-shape={s.id} onClick={() => { setDoc({ ...doc, designs: [...doc.designs, copyTo(d, s)] }); setCur(doc.designs.length); setSel(null); setAdding(false); }}>
                        <i style={{ aspectRatio: `${s.w} / ${s.h}` }} />{s.id}<small>{t(WHERE[s.id]!)}</small>
                      </button>
                    ))}
                  </span>
                )}
              </span>
            )}
          </div>
          <div className="ed-cover-mode" role="radiogroup" aria-label={t('editor.cover.modeLabel')}>
            <button type="button" role="radio" aria-checked={!platform} onClick={() => setPlatform(false)}><LayoutTemplate size={13} />{t('editor.cover.modeDesign')}</button>
            <button type="button" role="radio" aria-checked={platform} onClick={() => { setPlatform(true); setCrop(null); }} data-testid="cover-platform-mode"><MonitorSmartphone size={13} />{t('editor.cover.modePlatform')}</button>
          </div>
          <button type="button" className="ed-cover-x" aria-label={t('common.close')} onClick={close}><X size={16} /></button>
        </header>

        <div className="ed-cover-body" inert={blocked || asking}>
          <aside className="ed-cover-left" inert={!!crop}>
            <nav role="tablist" aria-label={t('editor.cover.design')}>
              {TABS.map(([id, label, Icon]) => (
                <button key={id} type="button" role="tab" aria-selected={tab === id} onClick={() => setTab(id)} data-tab={id}><Icon size={18} />{t(label)}</button>
              ))}
            </nav>
            <div className="ed-cover-panel">
              {d && tab === 'text' && <TextTab d={d} sel={layer?.source?.type === 'text' ? sel : null} onChange={(n, pick) => { change(n); if (pick !== undefined) setSel(pick); }} />}
              {d && tab === 'sticker' && <StickerTab onAdd={(name) => { change(addSticker(d, name)); setSel(d.layers.length); }} />}
              {d && tab === 'picture' && <PictureTab d={d} film={film} onChange={(n) => { change(n); setSel(null); }} />}
              {d && tab === 'auto' && <AutoTab d={d} onChange={(n) => { change(n); setSel(null); }} />}
            </div>
          </aside>

          <main className="ed-cover-main">
            {shown && (platform
              ? <Mockups ratio={shape} width={shown.width} height={shown.height} image={drawn.result?.image ?? null} title={project.name} seconds={film / 1e6} />
              : <Canvas d={shown} drawn={drawn.result} drawing={drawn.drawing} error={drawn.error} sel={sel} crop={crop} onCrop={setCrop}
                  onSelect={setSel} onLive={setLive} onCommit={(n) => change(n)} />)}
            {!platform && d && (
              <div className="ed-cover-bar" role="toolbar" aria-label={t('editor.cover.layers')}>
                {crop && drawn.result?.picture ? (
                  <CropBar d={d} box={crop} picture={drawn.result.picture} onBox={setCrop} onCancel={() => setCrop(null)} onDone={() => { change({ ...d, crop: crop }); setCrop(null); }} />
                ) : (
                  <>
                    <button type="button" aria-label={t('editor.cover.undo')} title={t('editor.cover.undo')} disabled={!h?.past.length} onClick={() => restore(false)} data-testid="cover-undo"><Undo2 size={15} /></button>
                    <button type="button" aria-label={t('editor.cover.redo')} title={t('editor.cover.redo')} disabled={!h?.future.length} onClick={() => restore(true)}><Redo2 size={15} /></button>
                    <i />
                    <button type="button" aria-label={t('editor.cover.up')} title={t('editor.cover.up')} disabled={sel === null || sel >= d.layers.length - 1} onClick={() => { const [n, j] = moveLayer(d, sel!, 1); change(n); setSel(j); }}><ArrowUp size={15} /></button>
                    <button type="button" aria-label={t('editor.cover.down')} title={t('editor.cover.down')} disabled={sel === null || sel === 0} onClick={() => { const [n, j] = moveLayer(d, sel!, -1); change(n); setSel(j); }} data-testid="cover-down"><ArrowDown size={15} /></button>
                    <button type="button" aria-label={t('editor.cover.copy')} title={t('editor.cover.copy')} disabled={sel === null || !!layer?.subject} onClick={() => { const [n, j] = copyLayer(d, sel!); change(n); setSel(j); }}><Copy size={15} /></button>
                    <button type="button" aria-label={t('editor.cover.remove')} title={t('editor.cover.remove')} disabled={sel === null} onClick={() => { change(removeLayer(d, sel!)); setSel(null); }} data-testid="cover-remove"><Trash2 size={15} /></button>
                    <span className="ed-cover-hint">{t('editor.cover.editHint')}</span>
                  </>
                )}
              </div>
            )}
          </main>

          <aside inert={!!crop} className="ed-cover-right" data-testid="cover-side">
            {d && layer?.source?.type === 'text' && sel !== null && <WordsPanel d={d} i={sel} onChange={change} />}
            {d && layer?.source?.type === 'sticker' && sel !== null && (
              <section className="ed-cover-sec">
                <h3>{t('editor.cover.layerSticker')}</h3>
                <Slider label={t('editor.cover.scale')} value={Math.round(layer.scale * 100)} min={5} max={200} unit="%" onLive={(v) => setLive(setLayer(d, sel, { scale: v / 100 }))} onCommit={(v) => change(setLayer(d, sel, { scale: v / 100 }))} />
              </section>
            )}
            {d && layer?.subject && <section className="ed-cover-sec"><h3>{t('editor.cover.layerSubject')}</h3><p className="ed-cover-hint">{t('editor.cover.subjectHint')}</p></section>}
            {d && sel === null && <PicturePanel d={d} drawn={drawn.result?.for === d ? drawn.result : null} onChange={change} onCrop={() => drawn.result?.picture && setCrop(d.crop ?? fillBox(d, drawn.result.picture.width / drawn.result.picture.height))} onLive={setLive} />}
            {d && doc && (
              <section className="ed-cover-sec">
                <h3>{t('editor.cover.layers')}</h3>
                <ol className="ed-cover-layers" data-testid="cover-layers">
                  {d.layers.map((l, i) => ({ l, i })).reverse().map(({ l, i }) => (
                    <li key={i}><button type="button" aria-pressed={sel === i} onClick={() => setSel(sel === i ? null : i)}>{layerName(l, t)}</button></li>
                  ))}
                  <li><button type="button" aria-pressed={sel === null} onClick={() => setSel(null)}>{t('editor.cover.picture')}</button></li>
                </ol>
                {doc.designs.length > 1 && (
                  <div className="ed-cover-row">
                    <button type="button" className="ed-chip" disabled={mainAt === cur} onClick={() => setDoc({ ...doc, main: cur })} data-testid="cover-set-main"><Star size={12} />{t('editor.cover.setMain')}</button>
                    <button type="button" className="ed-chip" onClick={() => {
                      const designs = doc.designs.filter((_, i) => i !== cur);
                      setDoc({ designs, main: mainAt === cur ? 0 : mainAt > cur ? mainAt - 1 : mainAt }); setCur(0); setSel(null);
                    }}>{t('editor.cover.removeShape')}</button>
                  </div>
                )}
              </section>
            )}
          </aside>
        </div>

        <footer className="ed-cover-foot" inert={asking || blocked || !!crop}>
          {failure && <span className="ed-cover-error ed-cover-warn" role="alert">{failure}</span>}
          {saved !== null && (
            <span className="ed-cover-saved" role="status" data-file={saved}>
              {t('editor.cover.savedAll', { file: saved.split(/[\\/]/).pop() ?? saved })}
              {store.backend.reveal && saved && <button type="button" onClick={() => store.backend.reveal!(saved).catch((e) => store.say(msg(e)))}>{t('editor.cover.reveal')}</button>}
            </span>
          )}
          {(saved ? warnings : drawn.result?.warnings)?.map((w) => <span key={w} className="ed-cover-warn" role="alert">{w}</span>)}
          <i />
          <button type="button" onClick={close}>{saved !== null ? t('editor.cover.closeDone') : t('common.cancel')}</button>
          <button type="button" className="ed-cover-go" disabled={!doc || !!running || !!crop} onClick={() => void save()} data-testid="cover-save">{busy ? t('editor.cover.saving') : t('editor.cover.setCover')}</button>
        </footer>
        {asking && (
          <div className="ed-cover-ask" role="alertdialog" aria-label={t('editor.cover.cancelAsk')}>
            <p>{t('editor.cover.cancelAsk')}</p>
            <div className="ed-cover-row">
              <button type="button" onClick={() => setAsking(false)}>{t('editor.cover.keep')}</button>
              <button type="button" className="ed-cover-go" onClick={onClose}>{t('editor.cover.discard')}</button>
            </div>
          </div>
        )}
      </div>
    </div>,
    document.body,
  );
}

function layerName(l: CoverLayer, t: ReturnType<typeof useT>): string {
  if (l.subject) return t('editor.cover.layerSubject');
  if (l.source?.type === 'text') return t('editor.cover.layerText', { text: l.source.text.replace(/\s+/g, ' ').slice(0, 12) });
  return t('editor.cover.layerSticker');
}


function usePreview(d: CoverDesign | null): { result: (CoverDrawn & { for: CoverDesign }) | null; drawing: boolean; error: string | null } {
  const store = useStore();
  const t = useT();
  const [result, setResult] = React.useState<(CoverDrawn & { for: CoverDesign }) | null>(null);
  const [drawing, setDrawing] = React.useState(false);
  const [error, setError] = React.useState<string | null>(null);
  const want = React.useRef(d);
  const busy = React.useRef(false);
  want.current = d;
  React.useEffect(() => {
    const draw = store.backend.coverPreview;
    if (!d) return;
    if (!draw) { setResult({ ...sketch(d), for: d }); return; }
    if (busy.current) return;
    busy.current = true;
    setDrawing(true);
    void (async () => {
      for (let ask = want.current; ask; ) {
        try { const r = await draw(ask); setResult({ ...r, for: ask }); setError(null); }
        catch (e) { if (want.current === ask) { setResult(null); setError(t('editor.cover.drawFailed', { msg: msg(e) })); } }
        if (want.current === ask) break;
        ask = want.current;
      }
      busy.current = false;
      setDrawing(false);
    })();
  }, [d, store, t]);
  return { result: result?.width === d?.width && result?.height === d?.height ? result : null, drawing, error };
}

function sketch(d: CoverDesign): CoverDrawn {
  const boxes = d.layers.map((l): Quad | null => {
    if (l.subject) return null;
    const s = l.source;
    let w = Math.min(d.width, d.height) * 0.25 * l.scale, hh = w;
    if (s?.type === 'text') {
      const size = (s.style?.size ?? 64) * l.scale;
      w = [...s.text].reduce((a, ch) => a + (/[\u2e80-\u9fff\uff00-\uffef]/.test(ch) ? 1 : 0.56), 0) * size;
      hh = size * 1.25;
    }
    const cx = l.x * d.width, cy = l.y * d.height;
    return [[cx - w / 2, cy - hh / 2], [cx + w / 2, cy - hh / 2], [cx + w / 2, cy + hh / 2], [cx - w / 2, cy + hh / 2]];
  });
  return { image: '', width: d.width, height: d.height, boxes, picture: null, warnings: [] };
}


function Canvas({ d, drawn, drawing, error, sel, crop, onCrop, onSelect, onLive, onCommit }: {
  d: CoverDesign; drawn: (CoverDrawn & { for: CoverDesign }) | null; drawing: boolean; error: string | null; sel: number | null; crop: Box | null;
  onCrop: (b: Box) => void; onSelect: (i: number | null) => void; onLive: (d: CoverDesign | null) => void; onCommit: (d: CoverDesign) => void;
}) {
  const t = useT();
  const room = React.useRef<HTMLDivElement>(null);
  const [size, setSize] = React.useState({ w: 0, h: 0 });
  React.useLayoutEffect(() => {
    const el = room.current;
    if (!el) return undefined;
    const fit = () => setSize({ w: el.clientWidth, h: el.clientHeight });
    fit();
    const seen = new ResizeObserver(fit);
    seen.observe(el);
    return () => seen.disconnect();
  }, []);
  const k = Math.max(0, Math.min((size.w - 32) / d.width, (size.h - 32) / d.height));
  const W = d.width * k, H = d.height * k;
  const boxOf = (i: number): Quad | null => {
    const q = drawn?.boxes[i];
    const was = drawn?.for.layers[i], now = d.layers[i];
    if (!q || !was || !now) return q ?? null;
    const f = now.scale / (was.scale || 1), ox = was.x * d.width, oy = was.y * d.height;
    const dx = (now.x - was.x) * d.width, dy = (now.y - was.y) * d.height;
    return q.map(([x, y]) => [ox + (x - ox) * f + dx, oy + (y - oy) * f + dy]) as Quad;
  };
  const stagePt = (e: { clientX: number; clientY: number }, el: Element) => { const r = el.getBoundingClientRect(); return [(e.clientX - r.left) / k, (e.clientY - r.top) / k] as const; };

  const drag = (e: React.PointerEvent, i: number, mode: 'move' | 'scale') => {
    const l0 = d.layers[i];
    if (!l0 || l0.subject || e.button !== 0) return;
    e.preventDefault(); e.stopPropagation();
    onSelect(i);
    (e.currentTarget as HTMLElement).closest<HTMLElement>('.ed-cover-dialog')?.focus({ preventScroll: true });
    const el = e.currentTarget as HTMLElement, stage = el.closest('.ed-cover-stage')!;
    capture(el, e.pointerId);
    const [x0, y0] = stagePt(e, stage);
    const cx = l0.x * d.width, cy = l0.y * d.height, r0 = Math.hypot(x0 - cx, y0 - cy);
    let last: CoverDesign | null = null;
    const move = (ev: PointerEvent) => {
      const [x, y] = stagePt(ev, stage);
      if (mode === 'move' && Math.hypot(x - x0, y - y0) * k < 2) return;
      last = setLayer(d, i, mode === 'move' ? moved(l0, x - x0, y - y0, d) : { scale: scaled(l0, r0, Math.hypot(x - cx, y - cy)) });
      onLive(last);
    };
    const up = () => {
      el.removeEventListener('pointermove', move); el.removeEventListener('pointerup', up); el.removeEventListener('pointercancel', up);
      if (last) onCommit(last); else onLive(null);
    };
    el.addEventListener('pointermove', move); el.addEventListener('pointerup', up); el.addEventListener('pointercancel', up);
  };
  const down = (e: React.PointerEvent) => {
    if (crop) return;
    const [x, y] = stagePt(e, e.currentTarget);
    const hit = d.layers.map((_, i) => i).reverse().find((i) => !d.layers[i]!.subject && (() => { const q = boxOf(i); return !!q && inQuad(q, x, y); })());
    if (hit === undefined) { onSelect(null); return; }
    drag(e, hit, 'move');
  };

  const selBox = sel !== null ? boxOf(sel) : null;
  const pic = drawn?.picture;
  return (
    <div className="ed-cover-room" ref={room}>
      <div className="ed-cover-stage" style={{ width: W, height: H }} onPointerDown={down} data-testid="cover-stage" data-k={k}>
        {drawn?.image ? <img src={drawn.image} alt={t('editor.cover.title')} draggable={false} data-testid="cover-image" /> : <p className="ed-cover-hint">{t(drawn ? 'editor.cover.noPreview' : 'editor.cover.drawing')}</p>}
        {d.layers.map((l, i) => {
          const q = boxOf(i);
          if (!q || l.subject) return null;
          const [bx, by, bw, bh] = bounds(q);
          return <i key={i} className="ed-cover-box" data-layer={i} data-on={sel === i ? '' : undefined} style={{ left: bx * k, top: by * k, width: bw * k, height: bh * k }} />;
        })}
        {selBox && !crop && (() => {
          const [bx, by, bw, bh] = bounds(selBox);
          return [[bx, by], [bx + bw, by], [bx + bw, by + bh], [bx, by + bh]].map(([x, y], j) => (
            <b key={j} className="ed-cover-handle" style={{ left: x! * k, top: y! * k }} onPointerDown={(e) => drag(e, sel!, 'scale')} data-testid={j === 2 ? 'cover-scale' : undefined} aria-hidden />
          ));
        })()}
        {crop && pic && <CropOverlay d={d} k={k} box={crop} src={pic.src} onBox={onCrop} />}
        {drawing && <span className="ed-cover-busy" aria-hidden />}
      </div>
      {error && <p className="ed-cover-error" role="alert">{error}</p>}
    </div>
  );
}

function CropOverlay({ d, k, box, src, onBox }: { d: CoverDesign; k: number; box: Box; src: string; onBox: (b: Box) => void }) {
  const el = React.useRef<HTMLDivElement>(null);
  const fill = fillBox(d, box[2] / box[3]);
  const live = React.useRef(box);
  live.current = box;
  React.useEffect(() => {
    const node = el.current;
    if (!node) return undefined;
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      const r = node.getBoundingClientRect();
      const f = Math.exp(-clamp(e.deltaY, -60, 60) * (e.ctrlKey ? 0.02 : 0.004));
      onBox(kept(zoomAbout(live.current, f, (e.clientX - r.left) / k, (e.clientY - r.top) / k), d, fill));
    };
    node.addEventListener('wheel', wheel, { passive: false });
    return () => node.removeEventListener('wheel', wheel);
  }, [d, k, fill, onBox]);
  const place = (b: Box): React.CSSProperties => ({ left: b[0] * k, top: b[1] * k, width: b[2] * k, height: b[3] * k });
  return (
    <div ref={el} className="ed-cover-reframe" data-testid="cover-crop"
      onPointerDown={(e) => {
        e.stopPropagation();
        const x0 = e.clientX, y0 = e.clientY, b0 = box, node = e.currentTarget;
        capture(node, e.pointerId);
        const move = (ev: PointerEvent) => onBox(kept([b0[0] + (ev.clientX - x0) / k, b0[1] + (ev.clientY - y0) / k, b0[2], b0[3]], d, fill));
        const up = () => { node.removeEventListener('pointermove', move); node.removeEventListener('pointerup', up); node.removeEventListener('pointercancel', up); };
        node.addEventListener('pointermove', move); node.addEventListener('pointerup', up); node.addEventListener('pointercancel', up);
      }}>
      <img src={src} alt="" draggable={false} className="ed-cover-crop-out" style={place(box)} />
      <span className="ed-cover-crop-in"><img src={src} alt="" draggable={false} style={place(box)} /></span>
      <span className="ed-cover-thirds" aria-hidden />
    </div>
  );
}

function CropBar({ d, box, picture, onBox, onCancel, onDone }: { d: CoverDesign; box: Box; picture: { width: number; height: number }; onBox: (b: Box) => void; onCancel: () => void; onDone: () => void }) {
  const t = useT();
  const fill = fillBox(d, picture.width / picture.height);
  const z = box[2] / fill[2];
  return (
    <>
      <b>{t('editor.cover.crop')}</b>
      <input type="range" min={100} max={500} value={Math.round(z * 100)} aria-label={t('editor.cover.cropZoom')} data-testid="cover-crop-zoom"
        onChange={(e) => onBox(kept(zoomAbout(box, Number(e.target.value) / 100 / z, d.width / 2, d.height / 2), d, fill))} />
      <span className="ed-cover-num">{Math.round(z * 100)}%</span>
      <button type="button" onClick={() => onBox(fill)}>{t('editor.cover.cropReset')}</button>
      <i />
      <button type="button" onClick={onCancel}>{t('common.cancel')}</button>
      <button type="button" className="ed-cover-go" onClick={onDone} data-testid="cover-crop-done">{t('editor.cover.cropDone')}</button>
    </>
  );
}


function TextTab({ d, sel, onChange }: { d: CoverDesign; sel: number | null; onChange: (d: CoverDesign, pick?: number) => void }) {
  const t = useT();
  const add = (kind: WordsKind, label: Key, style?: string) => onChange(addWords(d, kind, t(label), style), d.layers.length);
  const words: [WordsKind, Key, Key][] = [['title', 'editor.cover.addTitle', 'editor.cover.wordsTitle'], ['subtitle', 'editor.cover.addSubtitle', 'editor.cover.wordsSubtitle'], ['body', 'editor.cover.addBody', 'editor.cover.wordsBody']];
  return (
    <>
      <div className="ed-cover-words">
        {words.map(([kind, label, text]) => <button key={kind} type="button" data-words={kind} onClick={() => add(kind, text)}><Plus size={13} />{t(label)}</button>)}
      </div>
      <h4>{t('editor.cover.styles')}</h4>
      <p className="ed-cover-hint">{t('editor.cover.styleHint')}</p>
      <div className="ed-grid ed-cover-arts" data-testid="cover-styles">
        {[null, ...LIB.word_art].map((w) => (
          <button key={w?.id ?? 'classic'} type="button" className="ed-tile ed-art" data-value={w?.id ?? 'classic'} title={w ? libName(w, 'about') : t('editor.cover.classicAbout')}
            onClick={() => (sel !== null ? onChange(w ? setWords(d, sel, { word_art: w.id }) : setWords(d, sel, { word_art: null, style: { strokes: [{ color: INK, width: 0.08 }] } as Partial<TextStyle> }))
              : add('title', 'editor.cover.wordsTitle', w?.id))}>
            {w ? <Look s={w.style} /> : <b className="ed-art-classic">{t('editor.text.sample')}</b>}{w ? libName(w) : t('editor.cover.classic')}
          </button>
        ))}
      </div>
    </>
  );
}

interface StickerItem { ref: string; name: string; name_en?: string; thumb?: string }
let stickers: Promise<StickerItem[]> | null = null;
function StickerTab({ onAdd }: { onAdd: (name: string) => void }) {
  const t = useT();
  const [list, setList] = React.useState<StickerItem[] | null>(null);
  React.useEffect(() => {
    let live = true;
    stickers ??= '__TAURI_INTERNALS__' in window ? invoke<StickerItem[]>('library_list', { tab: 'sticker' }).catch(() => []) : Promise.resolve([]);
    stickers.then((l) => live && setList(l));
    return () => { live = false; };
  }, []);
  if (list && !list.length) return <p className="ed-cover-hint">{t('editor.cover.noStickers')}</p>;
  return (
    <div className="ed-grid ed-cover-stickers" data-testid="cover-stickers">
      {(list ?? []).map((s) => (
        <button key={s.ref} type="button" className="ed-tile" title={libName(s)} data-sticker={s.ref} onClick={() => onAdd(s.ref)}>
          {s.thumb ? <img src={/^(data|https?):/.test(s.thumb) ? s.thumb : convertFileSrc(s.thumb)} alt="" draggable={false} /> : <Smile size={20} />}
        </button>
      ))}
    </div>
  );
}

function PictureTab({ d, film, onChange }: { d: CoverDesign; film: Us; onChange: (d: CoverDesign) => void }) {
  const t = useT();
  const store = useStore();
  const project = useEd((s) => s.project)!;
  const playhead = useEd((s) => s.playhead);
  const bg = d.background;
  const [at, setAt] = React.useState(bg.type === 'frame' ? bg.at : playhead);
  React.useEffect(() => setAt(bg.type === 'frame' ? bg.at : playhead), [bg, playhead]);
  const fps = project.stage.fps.num / project.stage.fps.den;
  const pick = async () => {
    try {
      const path = await store.backend.pickFile?.(['jpg', 'jpeg', 'png', 'webp', 'heic', 'bmp']);
      if (path) onChange(withBackground(d, { type: 'image', path }));
    } catch (e) { store.say(msg(e)); }
  };
  const color = bg.type === 'color' ? bg.color.slice(0, 7).toLowerCase() : null;
  return (
    <>
      <h4>{t('editor.cover.moment')}</h4>
      <div className="ed-cover-moment">
        <Frame project={project} at={at} />
        <input type="range" min={0} max={Math.max(0, film - 1)} step={frameUs(project)} value={Math.min(at, film)} aria-label={t('editor.cover.frame')} data-testid="cover-at"
          onChange={(e) => setAt(Number(e.target.value))} onPointerUp={() => onChange(withBackground(d, { type: 'frame', at }))} onKeyUp={() => onChange(withBackground(d, { type: 'frame', at }))} />
        <span className="ed-cover-num">{timecode(at, fps)}</span>
        <div className="ed-cover-row">
          <button type="button" className="ed-chip" aria-pressed={bg.type === 'frame' && bg.at === at} onClick={() => onChange(withBackground(d, { type: 'frame', at }))} data-testid="cover-use-moment">{t('editor.cover.useMoment')}</button>
          <button type="button" className="ed-chip" onClick={() => { setAt(playhead); onChange(withBackground(d, { type: 'frame', at: playhead })); }}>{t('editor.cover.usePlayhead')}</button>
        </div>
      </div>
      <h4>{t('editor.cover.local')}</h4>
      <button type="button" className="ed-chip" disabled={!store.backend.pickFile} onClick={() => void pick()} data-testid="cover-local"><ImageIcon size={13} />{t('editor.cover.localGo')}</button>
      {bg.type === 'image' && <p className="ed-cover-hint">{bg.path.split('/').pop()}</p>}
      <h4>{t('editor.cover.color')}</h4>
      <div className="ed-cover-swatches" data-testid="cover-colors">
        {SWATCHES.map((c) => <button key={c} type="button" aria-label={c} aria-pressed={color === c} style={{ background: c }} onClick={() => onChange(withBackground(d, { type: 'color', color: c }))} data-color={c} />)}
        <label className="ed-cover-swatch-pick" title={t('editor.cover.colorPick')}>
          <input type="color" value={color ?? SWATCHES[0]} aria-label={t('editor.cover.colorPick')} onChange={(e) => onChange(withBackground(d, { type: 'color', color: e.target.value }))} />
          <Plus size={13} />
        </label>
      </div>
      <h4>{t('editor.cover.gradients')}</h4>
      <div className="ed-cover-swatches ed-cover-gradients" data-testid="cover-gradients">
        {GRADIENTS.map((background, preset) => <button key={preset} type="button" aria-label={t('editor.cover.gradient', { n: preset + 1 })} aria-pressed={bg.type === 'gradient' && bg.preset === preset} style={{ background }} onClick={() => onChange(withBackground(d, { type: 'gradient', preset }))} />)}
      </div>
    </>
  );
}

function AutoTab({ d, onChange }: { d: CoverDesign; onChange: (d: CoverDesign) => void }) {
  const t = useT();
  const store = useStore();
  const project = useEd((s) => s.project)!;
  const running = useEd((s) => s.running);
  const note = useEd((s) => s.notes['cover:auto']);
  const [got, setGot] = React.useState<{ frames: { at: Us; why?: string }[]; designs: { title: string; sub?: string; style?: string; why?: string }[]; ai: boolean } | null>(null);
  const fps = project.stage.fps.num / project.stage.fps.den;
  const go = async () => {
    const r = await store.runFeature(AUTO, { save: false }, t('editor.cover.autoLabel'), 'cover:auto');
    const data = r?.data as { candidates?: { at: Us; why?: string }[]; designs?: { title: string; sub?: string; style?: string; why?: string }[]; ai?: boolean } | null;
    if (!data) return;
    setGot({ frames: data.candidates ?? [], designs: data.designs ?? [], ai: !!data.ai });
    const best = data.candidates?.[0], words = data.designs?.[0];
    let next = best ? withBackground(d, { type: 'frame', at: best.at }) : d;
    if (words) next = withAiWords(next, words);
    onChange(next);
  };
  const at = d.background.type === 'frame' ? d.background.at : null;
  return (
    <>
      <p className="ed-cover-hint">{t('editor.cover.autoTip')}</p>
      <button type="button" className="ed-chip" disabled={!!running} onClick={() => void go()} data-testid="cover-auto"><Sparkles size={13} />{running?.name === AUTO ? t('editor.cover.saving') : t('editor.cover.auto')}</button>
      {note && note.tone !== 'ok' && <p className="ed-cover-error" role="alert">{note.lines.join(' ')}</p>}
      {got && got.frames.length > 0 && (
        <>
          <h4>{t('editor.cover.aiFrames')}</h4>
          <div className="ed-cover-picks" data-testid="cover-frames">
            {got.frames.map((f) => (
              <button key={f.at} type="button" aria-pressed={at === f.at} title={f.why ?? ''} onClick={() => onChange(withBackground(d, { type: 'frame', at: f.at }))}>
                <Frame project={project} at={f.at} /><span>{timecode(f.at, fps)}</span>
              </button>
            ))}
          </div>
        </>
      )}
      {got && got.designs.length > 0 && (
        <>
          <h4>{got.ai ? t('editor.cover.aiDesigns') : t('editor.cover.plainDesigns')}</h4>
          <div className="ed-cover-designs" data-testid="cover-designs">
            {got.designs.map((w, i) => (
              <button key={i} type="button" title={w.why ?? ''} onClick={() => onChange(withAiWords(d, w))}>
                <b>{w.title}</b>{w.sub ? <span>{w.sub}</span> : null}
              </button>
            ))}
          </div>
        </>
      )}
    </>
  );
}


const fillOf = (s?: TextStyle): string => { const f = s?.fill as { solid?: string } | undefined; return f?.solid?.slice(0, 7).toLowerCase() ?? SWATCHES[2]!; };

function WordsPanel({ d, i, onChange }: { d: CoverDesign; i: number; onChange: (d: CoverDesign) => void }) {
  const t = useT();
  const fonts = useFonts();
  const l = d.layers[i]!;
  const src = l.source as Extract<CoverLayer['source'], { type: 'text' }>;
  const art = src.word_art ? LIB.word_art.find((w) => w.id === src.word_art) : undefined;
  const own = (patch: Partial<TextStyle>) => onChange(setWords(d, i, { word_art: null, style: { ...(art ? (art.style as Partial<TextStyle>) : {}), ...patch } }));
  const st = { ...(art?.style as Partial<TextStyle> | undefined), ...src.style };

  const stroke = st.strokes?.[0];
  return (
    <section className="ed-cover-sec" data-testid="cover-words">
      <h3>{t('editor.cover.words')}</h3>
      <textarea value={src.text} rows={2} maxLength={60} aria-label={t('editor.cover.words')} data-testid="cover-text"
        onChange={(e) => onChange(setWords(d, i, { text: e.target.value }))}
        onKeyDown={(e) => { if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); (e.target as HTMLTextAreaElement).blur(); } }} />
      <label>{t('editor.cover.font')}
        <select value={st.font ?? ''} onChange={(e) => own({ font: e.target.value })} data-testid="cover-font">
          <option value="">{t('editor.cover.fontDefault')}</option>
          {fonts.map((f) => <option key={f.family} value={f.family}>{f.name}</option>)}
        </select>
      </label>
      <div className="ed-cover-row">
        <label className="ed-cover-color">{t('editor.cover.fill')}
          <input type="color" value={fillOf(st as TextStyle)} onChange={(e) => own({ fill: { solid: e.target.value } } as Partial<TextStyle>)} data-testid="cover-fill" />
        </label>
        <button type="button" className="ed-chip" aria-pressed={(st.weight ?? 400) >= 700} onClick={() => own({ weight: (st.weight ?? 400) >= 700 ? 400 : 900 })} data-testid="cover-bold">{t('editor.cover.bold')}</button>
        <label className="ed-cover-color">{t('editor.cover.stroke')}
          <input type="color" value={stroke?.color?.slice(0, 7).toLowerCase() ?? INK} onChange={(e) => own({ strokes: [{ color: e.target.value, width: stroke?.width || 0.08 }] })} />
        </label>
      </div>
      <Slider label={t('editor.cover.strokeWidth')} value={Math.round((stroke?.width ?? 0) * 100)} min={0} max={30} onCommit={(v) => own({ strokes: v ? [{ color: stroke?.color ?? INK, width: v / 100 }] : [] })} />
      <Slider label={t('editor.cover.scale')} value={Math.round(l.scale * 100)} min={10} max={400} unit="%" onCommit={(v) => onChange(setLayer(d, i, { scale: v / 100 }))} />
      <p className="ed-cover-hint">{art ? t('editor.cover.artNow', { name: libName(art) }) : t('editor.cover.styleHint')}</p>
    </section>
  );
}

function PicturePanel({ d, drawn, onChange, onCrop, onLive }: { d: CoverDesign; drawn: CoverDrawn | null; onChange: (d: CoverDesign) => void; onCrop: () => void; onLive: (d: CoverDesign | null) => void }) {
  const t = useT();
  const store = useStore();
  const project = useEd((s) => s.project)!;
  const running = useEd((s) => s.running);
  const note = useEd((s) => s.notes['cover:subject']);
  const bg = d.background, a = d.adjust ?? {};
  const fps = project.stage.fps.num / project.stage.fps.den;
  const from = bg.type === 'frame' ? t('editor.cover.fromFrame', { t: timecode(bg.at, fps) }) : bg.type === 'image' ? t('editor.cover.fromImage', { name: bg.path.split('/').pop() ?? bg.path }) : bg.type === 'gradient' ? t('editor.cover.gradient', { n: bg.preset + 1 }) : t('editor.cover.fromColor', { color: bg.color });
  const adj = (k: keyof typeof a, v: number) => ({ ...d, adjust: { ...a, [k]: v } });
  const cut = async () => {
    const r = await store.runFeature(SUBJECT, { background: bg }, t('editor.cover.cutout'), 'cover:subject');
    const m = (r?.data as { subject?: string } | null)?.subject;
    if (m) onChange(withSubject(d, m));
  };
  const sliders: [keyof typeof a, Key, number, number, number][] = [['brightness', 'editor.cover.brightness', -100, 100, 100], ['contrast', 'editor.cover.contrast', -100, 100, 100], ['saturation', 'editor.cover.saturation', -100, 100, 100], ['blur', 'editor.cover.blur', 0, 40, 1]];
  return (
    <section className="ed-cover-sec" data-testid="cover-picture">
      <h3>{t('editor.cover.picture')}</h3>
      <p className="ed-cover-hint">{from}</p>
      {bg.type !== 'color' && bg.type !== 'gradient' && (
        <div className="ed-cover-row">
          <button type="button" className="ed-chip" disabled={!drawn?.picture} onClick={onCrop} data-testid="cover-crop-go"><Crop size={13} />{t('editor.cover.crop')}</button>
          <button type="button" className="ed-chip" disabled={!d.crop} onClick={() => onChange({ ...d, crop: null })}>{t('editor.cover.cropReset')}</button>
          <button type="button" className="ed-chip" disabled={!!running} title={t('editor.cover.cutoutTip')} onClick={() => void cut()} data-testid="cover-cutout">
            <Scissors size={13} />{running?.name === SUBJECT ? t('editor.cover.saving') : t('editor.cover.cutout')}
          </button>
        </div>
      )}
      {note && note.tone !== 'ok' && <p className="ed-cover-error" role="alert">{note.lines.join(' ')}</p>}
      {bg.type !== 'color' && bg.type !== 'gradient' && sliders.map(([k, label, min, max, per]) => (
        <Slider key={k} label={t(label)} value={Math.round((a[k] ?? 0) * per)} min={min} max={max} signed={min < 0} testid={`cover-${k}`}
          onLive={(v) => onLive(adj(k, v / per))} onCommit={(v) => onChange(adj(k, v / per))} />
      ))}
    </section>
  );
}

function Slider({ label, value, min, max, unit = '', signed, testid, onLive, onCommit }: { label: string; value: number; min: number; max: number; unit?: string; signed?: boolean; testid?: string; onLive?: (v: number) => void; onCommit: (v: number) => void }) {
  const [now, setNow] = React.useState(value);
  const held = React.useRef(false);
  React.useEffect(() => { if (!held.current) setNow(value); }, [value]);
  const commit = () => { if (!held.current) return; held.current = false; if (now !== value) onCommit(now); };
  return (
    <label className="ed-cover-slider" onDoubleClick={() => { held.current = false; const z = clamp(0, min, max); setNow(z); onCommit(z); }}>
      <span>{label}</span>
      <input type="range" min={min} max={max} value={now} aria-label={label} data-testid={testid}
        onPointerDown={() => { held.current = true; }} onKeyDown={() => { held.current = true; }}
        onChange={(e) => { held.current = true; const v = Number(e.target.value); setNow(v); onLive?.(v); }}
        onPointerUp={commit} onPointerCancel={commit} onKeyUp={commit} onBlur={commit} />
      <span className="ed-cover-num">{signed && now > 0 ? `+${now}` : now}{unit}</span>
    </label>
  );
}

function Frame({ project, at }: { project: Project; at: Us }) {
  const main = project.tracks.find((tr) => tr.main);
  const c = main?.clips.find((x) => x.start <= at && at < clipEnd(x));
  const path = c && (c.source.type === 'video' || c.source.type === 'image') ? c.source.path : null;
  const strip = useFilmstrip(path, c?.source.type === 'image' ? 1 : 64);
  if (!c || !strip?.times.length) return <i className="ed-cover-frame" />;
  const speed = c.speed && 'constant' in c.speed ? c.speed.constant : 1;
  const src = (c.src_in + (at - c.start) * speed) / 1e6;
  const idx = strip.times.reduce((b, x, i) => (Math.abs(x - src) < Math.abs(strip.times[b]! - src) ? i : b), 0);
  const h = 54, k = h / strip.thumbH, w = strip.thumbW * k;
  return <i className="ed-cover-frame" style={{ width: w, height: h, backgroundImage: `url("${strip.src}")`, backgroundSize: `${strip.times.length * w}px ${h}px`, backgroundPosition: `${-idx * w}px 0` }} />;
}
