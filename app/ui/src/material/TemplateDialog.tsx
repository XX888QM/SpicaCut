import React from 'react';
import { FolderOpen, LayoutTemplate, Loader2, Play, Volume2, VolumeX } from 'lucide-react';
import { slotPicks } from './slots';
import { parseTimed } from './timedLines';
import { call, fileSrc, on, type LibraryItem, type MediaItem, type TemplateFill, type TemplateSpec } from '../api';
import { usDuration } from '../lib/format';
import { addPicks, togglePick } from '../lib/pick';
import { useApp } from '../App';
import { brandShopName } from '../studio/brandKit';
import { Btn, Dialog } from '../ui/kit';
import { useLang, useT, type Key } from '../i18n';
import { libText } from './tabs';
import { StartRow } from '../editor/props/TemplatePage';
import { startMax, startOf, stretches, tplById, withStart, type Params } from '../editor/props/templateFill';

const field = 'w-full rounded-md border border-transparent bg-well px-2.5 py-1.5 text-body text-fg outline-none placeholder:text-faint focus:border-accent';
const KIND = { photo: 'material.tpl.kindPhoto', video: 'material.tpl.kindVideo', any: 'material.tpl.kindAny' } as const satisfies Record<string, Key>;
const bare = (n: string) => n.replace(/\.[^./]{1,5}$/, '');
const err = (e: unknown) => (e as { message: string }).message;

type Field = TemplateSpec['fields'][number];

export function TemplateDialog({ it, draftId, media, videoSecs, onMedia, onUse, onClose }: {
  it: LibraryItem; draftId: string; media: MediaItem[]; videoSecs?: number; onMedia: () => void;
  onUse: (fill: TemplateFill | undefined) => void; onClose: () => void;
}) {
  const { toast } = useApp();
  const t = useT();
  const { lang } = useLang();
  const shown = libText(it, lang);
  const spec = it.template;
  const make = spec?.make;
  const [theme, setTheme] = React.useState(0);
  const [picks, setPicks] = React.useState<string[]>(() => (make ? [] : spec?.slots.map(() => '') ?? []));
  const [texts, setTexts] = React.useState<Record<string, string>>(() => Object.fromEntries(spec?.fields.filter((f) => f.kind !== 'photos' && f.kind !== 'photo').map((f) => [f.id, f.default]) ?? []));
  const [files, setFiles] = React.useState<Record<string, string[]>>({});
  const [trouble, setTrouble] = React.useState('');
  const [busy, setBusy] = React.useState<string | null>(null);
  const [ask, setAsk] = React.useState<{ again: boolean } | null>(null);
  const [said, setSaid] = React.useState<string[] | null>(null);
  const [starts, setStarts] = React.useState<Record<number, { path: string; at: number }>>({});
  const tpl = !make && spec ? tplById(it.ref) : undefined;
  React.useEffect(() => setStarts((all) => {
    const kept = Object.entries(all).filter(([i, s]) => picks[Number(i)] === s.path);
    return kept.length === Object.keys(all).length ? all : Object.fromEntries(kept);
  }), [picks]);
  const startFill = (chosen: MediaItem[]): Params => {
    let p: Params = { fill: { media: chosen.map((m) => ({ path: m.path, video: m.kind === 'video', ...(m.duration ? { secs: m.duration / 1e6 } : {}) })) } };
    if (tpl) for (const [i, s] of Object.entries(starts)) if (picks[Number(i)] === s.path) p = withStart(p, tpl, Number(i), s.at);
    return p;
  };
  React.useEffect(() => {
    if (!make || !spec) return;
    void call('settings_get').then((s) => {
      const shop = brandShopName() || s.shop?.name?.trim();
      if (!shop) return;
      const ids = spec.fields.filter((f) => f.kind !== 'photos' && f.kind !== 'photo' && (f.id === 'brand' || f.id === 'shop' || f.name === '店名')).map((f) => f.id);
      setTexts((t) => ({ ...t, ...Object.fromEntries(ids.filter((id) => !t[id]?.trim()).map((id) => [id, shop])) }));
    }, () => {});
  }, [make, spec]);

  const fromDisk = async (many: boolean): Promise<string[]> => {
    try {
      const paths = await call('dialog_pick_media');
      if (!paths.length) return [];
      const got = await call('media_import', { id: draftId, paths: many ? paths : paths.slice(0, 1) });
      onMedia();
      if (!got.length) setTrouble(t('material.tpl.unreadable'));
      return got.map((m) => m.path);
    } catch (e) { setTrouble(err(e)); return []; }
  };

  const run = async (mode?: 'append' | 'replace' | 'again') => {
    if (!spec || !make) return;
    setTrouble(''); setAsk(null); setBusy(t('material.tpl.working'));
    const input: Record<string, unknown> = { template: make, ...(spec.themes[theme]?.id ? { theme: spec.themes[theme]!.id } : {}), ...(mode ? { mode } : {}) };
    for (const f of spec.fields) {
      if (f.kind === 'times') {
        const got = parseTimed(texts[f.id] ?? '', f.id === 'keywords', spec.talk ? videoSecs : undefined);
        if (got.errors.length) { setBusy(null); setTrouble(t('material.tpl.badLines', { name: f.name, n: got.errors.length })); return; }
        if (got.items.length) input[f.id] = got.items;
        continue;
      }
      if (f.kind === 'photos') { if (files[f.id]?.length) input[f.id] = files[f.id]; }
      else if (f.kind === 'photo') { if (files[f.id]?.[0]) input[f.id] = files[f.id]![0]; }
      else if (texts[f.id]?.trim()) input[f.id] = texts[f.id]!.trim();
    }
    if (import.meta.env.DEV) console.info('[make-film] input', input);
    const off = on('feature:progress', (p) => { if (p.id === draftId) setBusy(p.total ? t('material.tpl.progressPct', { what: p.message || p.task, pct: Math.round((p.done / p.total) * 100) }) : t('material.tpl.progress', { what: p.message || p.task })); });
    try {
      const r = await call('feature_run', { id: draftId, name: 'yunxin.make-film', input });
      if (r.data?.ask === true) setAsk({ again: !!r.data.again });
      else {
        setSaid(r.lines);
        const used = r.lines.filter((l) => /用了|没用上/.test(l));
        if (used.length) toast(used.join(t('material.tpl.sep')));
      }
    } catch (e) { setTrouble(err(e)); } finally { off(); setBusy(null); }
  };

  const useNormal = () => {
    if (!spec) return onUse(undefined);
    const chosen = slotPicks(picks.map((p) => media.find((m) => m.path === p)));
    onUse({
      media: chosen.map((m) => ({ path: m.path, video: m.kind === 'video', ...(m.duration ? { secs: m.duration / 1e6 } : {}) })),
      texts: Object.fromEntries(Object.entries(texts).filter(([k, v]) => v !== spec.fields.find((f) => f.id === k)?.default)),
      theme,
      ...(startFill(chosen).fill?.starts ? { starts: startFill(chosen).fill!.starts } : {}),
    });
  };

  const visual = media.filter((m) => m.kind !== 'audio');
  const empty = picks.filter((x) => !x).length;
  return (
    <Dialog title={make ? t('material.tpl.titleMake', { name: shown.name }) : t('material.tpl.titleUse', { name: shown.name })} onClose={() => { if (!busy) onClose(); }} className="w-[min(760px,94vw)]">
      <div className="grid min-h-0 grid-cols-[180px_1fr] gap-5 overflow-y-auto p-5">
        <div className="flex flex-col gap-2">
          <Sample it={it} />
          <p className="m-0 text-cap text-muted">{shown.group}{it.duration ? ` · ${usDuration(it.duration)}` : ''}</p>
          {shown.about ? <p className="m-0 text-cap text-faint">{shown.about}</p> : null}
        </div>

        {said ? (
          <div className="flex flex-col gap-3" role="status">
            {said.map((l, i) => <p key={i} className={`m-0 ${i ? 'text-muted' : 'text-sub font-semibold'}`}>{l}</p>)}
            <div className="mt-auto flex justify-end border-t border-line pt-4"><Btn tone="primary" onClick={onClose}>{t('material.tpl.ok')}</Btn></div>
          </div>
        ) : (
          <form className="flex min-w-0 flex-col gap-4" onSubmit={(e) => { e.preventDefault(); if (make) void run(); else useNormal(); }}>
            {!spec ? <p className="m-0 text-muted">{t('material.tpl.noSpec')}</p> : (
              <>
                {spec.themes.length > 1 ? (
                  <div className="flex flex-col gap-1.5">
                    <span className="text-cap text-muted">{t('material.tpl.theme')}</span>
                    <div role="radiogroup" aria-label={t('material.tpl.theme')} className="flex flex-wrap gap-1.5">
                      {spec.themes.map((t, i) => (
                        <button key={i} type="button" role="radio" aria-checked={i === theme} onClick={() => setTheme(i)}
                          className={`flex h-7 items-center gap-1.5 rounded-full px-2.5 text-cap ${i === theme ? 'bg-selected font-semibold text-accent' : 'bg-field text-muted hover:text-fg'}`}>
                          {t.color ? <span aria-hidden className="size-3 rounded-full ring-1 ring-swatch-ring" style={{ background: t.color }} /> : null}{t.name}
                        </button>
                      ))}
                    </div>
                  </div>
                ) : null}

                {make && spec.talk ? <p className="m-0 rounded-md bg-well px-3 py-2 text-cap text-muted">{t('material.tpl.talkNote')}{spec.slots[0] ? t('material.tpl.paren', { name: spec.slots[0].name }) : ''}</p> : null}

                {!make && spec.slots.length ? (
                  <fieldset className="m-0 flex flex-col gap-2 border-0 p-0">
                    <legend className="mb-1.5 text-cap text-muted">{empty ? t('material.tpl.slotsEmpty', { n: spec.slots.length, empty }) : t('material.tpl.slots', { n: spec.slots.length })}</legend>
                    {spec.slots.map((slot, i) => {
                      const fits = visual.filter((m) => slot.kind === 'any' || (slot.kind === 'photo' ? m.kind === 'image' : m.kind === 'video'));
                      return (
                        <div key={i} className="grid grid-cols-[1fr_auto] items-center gap-2">
                          <select aria-label={t('material.tpl.slotAria', { i: i + 1, name: slot.name })} value={picks[i]} onChange={(e) => setPicks((p) => p.map((x, j) => (j === i ? e.target.value : x)))} className={`${field} h-8 py-0`}>
                            <option value="">{t('material.tpl.slotOption', { i: i + 1, name: slot.name, secs: slot.secs, kind: t(KIND[slot.kind]) })}</option>
                            {fits.map((m) => <option key={m.path} value={m.path}>{bare(m.name)}{m.duration ? t(m.duration / 1e6 < slot.secs ? 'material.tpl.optDurShort' : 'material.tpl.optDur', { dur: usDuration(m.duration) }) : ''}</option>)}
                          </select>
                          <Btn onClick={() => void fromDisk(false).then(([p]) => { if (p) setPicks((x) => x.map((v, j) => (j === i ? p : v))); })} aria-label={t('material.tpl.slotDiskAria', { i: i + 1 })}><FolderOpen size={14} aria-hidden />{t('material.tpl.fromDisk')}</Btn>
                          {tpl && !stretches(tpl) && media.find((m) => m.path === picks[i])?.kind === 'video' ? (() => {
                            const now = startFill(slotPicks(picks.map((x) => media.find((m) => m.path === x))));
                            return <div className="ed-tpl-start-box col-span-2"><StartRow n={i} at={startOf(now, i)} max={startMax(now, tpl, i)} set={(v) => setStarts((all) => ({ ...all, [i]: { path: picks[i]!, at: v } }))} /></div>;
                          })() : null}
                        </div>
                      );
                    })}
                  </fieldset>
                ) : null}

                {spec.fields.map((f) => f.kind === 'photos' || f.kind === 'photo'
                  ? <PickMedia key={f.id} f={f} media={visual} value={files[f.id] ?? []} onChange={(upd) => setFiles((all) => ({ ...all, [f.id]: upd(all[f.id] ?? []) }))} fromDisk={fromDisk} />
                  : <TextField key={f.id} f={f} max={spec.talk ? videoSecs : undefined} value={texts[f.id] ?? ''} onChange={(v) => setTexts((all) => ({ ...all, [f.id]: v }))} />)}
              </>
            )}
            {trouble ? <p role="alert" className="m-0 text-err-text">{trouble}</p> : null}
            <div className="mt-auto flex items-center justify-end gap-2 border-t border-line pt-4">
              {busy ? <span role="status" className="mr-auto flex items-center gap-1.5 text-cap text-muted"><Loader2 size={14} aria-hidden className="animate-spin" />{busy}</span> : null}
              {busy && make ? <Btn onClick={() => void call('feature_cancel', { id: draftId })}>{t('material.tpl.stop')}</Btn> : <Btn onClick={onClose}>{t('material.tpl.cancel')}</Btn>}
              <Btn tone="primary" type="submit" className="px-5" disabled={!!busy}>{make ? t('material.tpl.makeGo') : t('material.tpl.useGo')}</Btn>
            </div>
          </form>
        )}
      </div>

      {ask ? (
        <Dialog title={t('material.tpl.askTitle')} onClose={() => setAsk(null)} className="w-[400px]">
          <p className="m-0 p-4 text-muted">{t('material.tpl.askBody')}</p>
          <div className="flex flex-col gap-2 px-4 pb-4">
            <Btn tone="primary" onClick={() => void run('append')}>{t('material.tpl.askAppend')}</Btn>
            <Btn onClick={() => void run('replace')}>{t('material.tpl.askReplace')}</Btn>
            {ask.again ? <Btn onClick={() => void run('again')}>{t('material.tpl.askAgain')}</Btn> : null}
            <Btn tone="quiet" onClick={() => setAsk(null)}>{t('material.tpl.askNever')}</Btn>
          </div>
        </Dialog>
      ) : null}
    </Dialog>
  );
}

function Sample({ it }: { it: LibraryItem }) {
  const t = useT();
  const [play, setPlay] = React.useState(false);
  const [sound, setSound] = React.useState(false);
  const [pinned, setPinned] = React.useState(false);
  const calm = matchMedia('(prefers-reduced-motion: reduce)').matches;
  const src = it.preview && /\.(mp4|mov|webm)$/i.test(it.preview) ? fileSrc(it.preview) : undefined;
  return (
    <>
    <button type="button" aria-label={play ? t('material.tpl.sampleStop') : t('material.tpl.samplePlay')} aria-pressed={play} disabled={!src}
      onMouseEnter={() => { if (!calm) setPlay(true); }} onMouseLeave={() => { if (!pinned) setPlay(false); }} onClick={() => { setPinned(!pinned); setPlay(!pinned); setSound(false); }}
      className="group relative grid aspect-[9/16] place-items-center overflow-hidden rounded-lg bg-well disabled:opacity-100">
      {play && src ? <video src={src} poster={fileSrc(it.thumb)} muted={!sound} autoPlay loop playsInline className="size-full object-cover" />
        : it.thumb ? <img src={fileSrc(it.thumb)} alt="" className="size-full object-cover" />
          : <LayoutTemplate size={28} aria-hidden className="text-faint" />}
      {src && !play ? <span aria-hidden className="absolute grid size-10 place-items-center rounded-full bg-scrim/55 text-on-scrim"><Play size={18} className="translate-x-px" /></span> : null}
    </button>
    {src && pinned ? <Btn tone="quiet" className="w-full" aria-pressed={sound} onClick={() => { setPlay(true); setSound(!sound); }}>
      {sound ? <Volume2 size={14} aria-hidden /> : <VolumeX size={14} aria-hidden />}{t(sound ? 'material.tpl.silent' : 'material.tpl.sound')}
    </Btn> : null}
    </>
  );
}

const TIMES_EXAMPLE: Record<string, Key> = { keywords: 'material.tpl.exampleKeywords', chapters: 'material.tpl.exampleChapters' };
const timedErrors = (f: Field, v: string, max?: number) => parseTimed(v, f.id === 'keywords', max).errors;

function TextField({ f, value, onChange, max }: { f: Field; value: string; onChange: (v: string) => void; max?: number }) {
  const t = useT();
  const many = f.lines || f.kind === 'lines' || f.kind === 'times';
  const id = React.useId();
  return (
    <div className="flex flex-col gap-1">
      <label htmlFor={id} className="flex items-baseline justify-between text-cap text-muted">
        {f.name}
        {f.maxLen ? <span className={`tabular-nums ${value.length > f.maxLen ? 'text-warn' : 'text-faint'}`}>{value.length}/{f.maxLen}</span> : null}
      </label>
      {many ? <textarea id={id} rows={3} value={value} placeholder={f.kind === 'times' ? (TIMES_EXAMPLE[f.id] ? t(TIMES_EXAMPLE[f.id]!) : f.hint) : f.hint} onChange={(e) => onChange(e.target.value)} className={`${field} resize-none`} />
        : <input id={id} value={value} placeholder={f.hint} maxLength={f.maxLen} onChange={(e) => onChange(e.target.value)} className={field} />}
      {f.kind === 'times' ? timedErrors(f, value, max).map((e) => <span key={e.line} role="alert" className="text-cap text-err-text">{t('material.tpl.lineErr', { line: e.line, why: e.why })}</span>) : null}
      {f.hint && many ? <span className="text-cap text-faint">{f.hint}</span> : null}
    </div>
  );
}

function PickMedia({ f, media, value, onChange, fromDisk }: { f: Field; media: MediaItem[]; value: string[]; onChange: (upd: (v: string[]) => string[]) => void; fromDisk: (many: boolean) => Promise<string[]> }) {
  const t = useT();
  const many = f.kind === 'photos';
  const pool = media.filter((m) => many || m.kind === 'image');
  const flip = (p: string) => onChange((v) => togglePick(v, p, many));
  return (
    <fieldset className="m-0 flex flex-col gap-1.5 border-0 p-0">
      <legend className="mb-1 text-cap text-muted">{f.name}{value.length ? t('material.tpl.picked', { n: value.length }) : ''}{f.hint ? <span className="ml-2 text-faint">{f.hint}</span> : null}</legend>
      <div className="flex flex-wrap gap-1.5">
        {pool.map((m) => (
          <button key={m.path} type="button" aria-pressed={value.includes(m.path)} onClick={() => flip(m.path)}
            className={`h-7 max-w-40 truncate rounded-md px-2.5 text-cap ${value.includes(m.path) ? 'bg-selected font-semibold text-accent' : 'bg-field text-muted hover:text-fg'}`}>
            {value.includes(m.path) && many ? `${value.indexOf(m.path) + 1}. ` : ''}{bare(m.name)}
          </button>
        ))}
        <Btn className="h-7" onClick={() => void fromDisk(many).then((ps) => { if (ps.length) onChange((v) => addPicks(v, ps, many)); })}><FolderOpen size={13} aria-hidden />{t('material.tpl.fromDisk')}</Btn>
      </div>
    </fieldset>
  );
}
