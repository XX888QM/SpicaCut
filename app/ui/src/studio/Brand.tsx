import React from 'react';
import { Check, ImagePlus, Music, Plus, Trash2, X } from 'lucide-react';
import { call } from '../api';
import { paintColor } from '../editor/props/coreStyle';
import { useFonts } from '../editor/props/fonts';
import { LIB } from '../editor/props/library.gen';
import { libName } from '../editor/props/libName';
import { useLang, useT } from '../i18n';
import { Btn, IconBtn, Segmented } from '../ui/kit';
import { applyBrand, brandFile, clearPrivateFields, limits, newBrand, readBrands, removeBrand, saveBrand, type BrandProfile } from './brandKit.ts';
import type { StudioProps } from './tools';
import { readStudioDraft, studioDraftKey, useKeepStudioDraft, type BrandDraft } from './studioDraft';

const input = 'h-8 w-full min-w-0 rounded-md border border-line bg-field px-2.5 text-body text-fg hover:border-line-strong placeholder:text-muted';
const label = 'grid min-w-0 gap-1 text-cap text-muted';
const tabs = ['identity', 'appearance', 'copy'] as const;
const DRAFT = studioDraftKey('brand');

export function Brand({ draftId, draftIds, setBusy, setDirty }: StudioProps) {
  const t = useT();
  const { lang } = useLang();
  const fonts = useFonts();
  const [library, setLibrary] = React.useState(readBrands);
  const active = library?.profiles.find((p) => p.id === library.active);
  const [start] = React.useState(() => {
    const fallback = active ?? library?.profiles[0] ?? newBrand();
    const back = readStudioDraft<BrandDraft>(DRAFT, (d) => typeof d.base === 'string' && !!d.form);
    if (!back) return { original: fallback, form: fallback };
    const base = library?.profiles.find((p) => p.id === back.base) ?? { ...newBrand(), id: back.base };
    return { original: base, form: { ...base, ...back.form } };
  });
  const [original, setOriginal] = React.useState(start.original);
  const [form, setForm] = React.useState(start.form);
  const [tab, setTab] = React.useState<typeof tabs[number]>('identity');
  const [voices, setVoices] = React.useState<{ id: string; name: string }[] | null>(null);
  const [status, setStatus] = React.useState('');
  const [error, setError] = React.useState('');
  const [pending, setPending] = React.useState(false);
  const [removing, setRemoving] = React.useState<'brand' | 'private' | null>(null);
  const dirty = Object.keys(limits).some((k) => form[k as keyof BrandProfile] !== original[k as keyof BrandProfile]);
  const target = draftId ?? (draftIds.length === 1 ? draftIds[0] : undefined);
  const selected = library?.profiles.some((p) => p.id === form.id);
  const current = active?.id === form.id && !dirty;

  React.useEffect(() => {
    setBusy(pending);
    return () => setBusy(false);
  }, [pending, setBusy]);
  React.useLayoutEffect(() => { setDirty(dirty); }, [dirty, setDirty]);
  useKeepStudioDraft(DRAFT, dirty ? { base: original.id, form } satisfies BrandDraft : null);
  React.useEffect(() => {
    let live = true;
    void call('brand_voices').then((v) => { if (live) setVoices(v); }, () => { if (live) setVoices([]); });
    return () => { live = false; };
  }, []);

  if (!library) return <div role="alert" className="p-5 text-body text-err-text">{t('brand.readFailed')}</div>;

  function load(p: BrandProfile) {
    setOriginal(p); setForm(p); setStatus(''); setError(''); setTab('identity');
  }
  function change(patch: Partial<BrandProfile>) {
    setForm((v) => ({ ...v, ...patch })); setError(''); setStatus('');
  }
  function persist() {
    if (!library) return;
    try {
      const updated = removing === 'private' ? clearPrivateFields(library)
        : removing === 'brand' ? removeBrand(library, form.id) : saveBrand(library, form);
      setLibrary(updated);
      load(updated.profiles.find((p) => p.id === updated.active) ?? updated.profiles[0] ?? newBrand());
      setStatus(t(removing === 'private' ? 'brand.cleaned' : removing ? 'brand.removed' : 'brand.saved'));
    } catch (e) {
      setError(e instanceof Error ? e.message : t('brand.writeFailed'));
    } finally { setRemoving(null); }
  }
  async function apply() {
    if (!target || !current || pending) return;
    setPending(true); setError(''); setStatus('');
    try {
      await applyBrand(target, form, call);
      setStatus(t('brand.applied'));
    } catch (e) {
      setError(e instanceof Error ? e.message : t('brand.applyFailed'));
    } finally { setPending(false); }
  }
  async function pick(field: 'logo' | 'music') {
    setPending(true); setError(''); setStatus('');
    try {
      const files = await call('dialog_pick_media');
      if (!files.length) return;
      if (files.length !== 1 || !brandFile(field, files[0]!)) {
        setError(t(field === 'logo' ? 'brand.badLogo' : 'brand.badMusic'));
      } else change({ [field]: files[0] });
    } catch { setError(t('brand.pickFailed')); }
    finally { setPending(false); }
  }
  function text(field: 'company' | 'contact' | 'intro' | 'outro') {
    const title = t(`brand.${field}`);
    return <label className={label}>{title}
      <input data-testid={'brand-' + field} data-autofocus={field === 'company' ? '' : undefined} className={input}
        autoComplete="off" required={field === 'company'} maxLength={limits[field]} value={form[field]} onChange={(e) => change({ [field]: e.target.value })} />
    </label>;
  }
  function file(field: 'logo' | 'music') {
    const Icon = field === 'logo' ? ImagePlus : Music;
    const name = form[field].split(/[\\/]/).pop();
    const title = t(field === 'logo' ? 'brand.logo' : 'brand.music');
    return <div className={label}>
      {title}
      <div className="flex min-w-0 gap-1">
        <Btn className="min-w-0 flex-1 justify-start" title={name || title} aria-label={title} data-testid={'brand-' + field} onClick={() => void pick(field)}>
          <Icon size={15} className="shrink-0" /><span className="truncate">{name || t(field === 'logo' ? 'brand.pickLogo' : 'brand.pickMusic')}</span>
        </Btn>
        {name && <IconBtn icon={X} label={t('brand.clear', { name: title })} onClick={() => change({ [field]: '' })} />}
      </div>
    </div>;
  }

  if (removing) return <div className="grid gap-4 p-5 text-body">
    <p role="alert" className="break-words">{removing === 'private'
      ? t('brand.confirmCleanup', { n: library.hidden! }) : t('brand.confirmRemoval', { name: form.company })}</p>
    <div className="flex justify-end gap-2">
      <Btn autoFocus onClick={() => setRemoving(null)}>{t('common.cancel')}</Btn>
      <Btn tone="danger" data-testid="brand-remove-confirm" onClick={persist}>{t(removing === 'private' ? 'brand.cleanup' : 'brand.remove')}</Btn>
    </div>
  </div>;

  const warning = library.hidden && <div className="flex flex-wrap items-center gap-2">
    <p role="alert" className="min-w-48 flex-1">{t('brand.hidden', { n: library.hidden })}</p>
    <Btn data-testid="brand-cleanup" onClick={() => setRemoving('private')}>{t('brand.cleanup')}</Btn>
  </div>;
  if (library.hidden && !library.profiles.length) return <div className="grid gap-3 p-5 text-body">
    {warning}
    {error && <p role="alert" className="text-err-text">{error}</p>}
  </div>;

  return <fieldset disabled={pending} aria-busy={pending} className="grid min-w-0 gap-4 p-5 text-body">
    {warning}
    <div className="flex min-w-0 items-center gap-2">
      <select aria-label={t('brand.savedList')} data-testid="brand-select" className={input + ' flex-1'} disabled={dirty || !library.profiles.length}
        value={form.id} onChange={(e) => { const next = library.profiles.find((p) => p.id === e.target.value); if (next) load(next); }}>
        {!selected && <option value={form.id}>{t('brand.untitled')}</option>}
        {library.profiles.map((p) => <option key={p.id} value={p.id}>{p.id === library.active ? t('brand.active', { name: p.company }) : p.company}</option>)}
      </select>
      {!library.hidden && <Btn data-testid="brand-new" disabled={dirty || !selected} onClick={() => load(newBrand())}><Plus size={15} />{t('brand.new')}</Btn>}
      {!library.hidden && selected && <IconBtn icon={Trash2} data-testid="brand-remove" label={t('brand.remove')} disabled={dirty} onClick={() => setRemoving('brand')} />}
    </div>
    <Segmented label={t('brand.section')} value={tab} options={tabs.map((value) => ({ value, label: t(`brand.${value}`) }))} onChange={setTab} />
    <fieldset disabled={!!library.hidden} className="grid min-w-0 grid-cols-1 gap-x-4 gap-y-3 sm:grid-cols-2">
      {tab === 'identity' && <>
        {text('company')}{text('contact')}
        {text('intro')}{text('outro')}
        {file('logo')}{file('music')}
      </>}
      {tab === 'appearance' && <>
        <label className={label}>{t('brand.font')}
          <select className={input} value={form.font} onChange={(e) => change({ font: e.target.value })}>
            <option value="">{t('brand.defaultFont')}</option>
            {form.font && !fonts.some((f) => f.family === form.font) && <option value={form.font}>{form.font}</option>}
            {fonts.map((f) => <option key={f.family} value={f.family}>{lang === 'en' ? f.family : f.name}</option>)}
          </select>
        </label>
        <label className={label}>{t('brand.style')}
          <select className={input} value={form.subtitleStyle} onChange={(e) => {
            const look = LIB.caption_looks.find((v) => v.id === e.target.value)!;
            change({ subtitleStyle: look.id, color: paintColor(look.style.fill) });
          }}>
            {LIB.caption_looks.map((look) => <option key={look.id} value={look.id}>{libName(look)}</option>)}
          </select>
        </label>
        <label className={label}>{t('brand.color')}
          <span className={input + ' flex items-center gap-2'}>
            <input type="color" className="h-6 w-10" value={form.color} onChange={(e) => change({ color: e.target.value })} />
            {form.color.toUpperCase()}
          </span>
        </label>
        <label className={label}>{t('brand.voice')}
          <select className={input} value={form.voiceId} onChange={(e) => change({ voiceId: e.target.value })}>
            <option value="">{t(!voices ? 'common.loading' : voices.length ? 'brand.autoVoice' : 'brand.noVoice')}</option>
            {form.voiceId && !voices?.some((v) => 'say:' + v.id === form.voiceId) && <option value={form.voiceId}>{t('brand.voiceMissing')}</option>}
            {voices?.map((v) => <option key={v.id} value={'say:' + v.id}>{lang === 'en' ? v.id.split(' ')[0] : v.name}</option>)}
          </select>
        </label>
        <p className="col-span-full text-cap text-muted">{t('brand.styleHint')}</p>
      </>}
      {tab === 'copy' && (['sellingPoints', 'scripts'] as const).map((field) =>
        <label key={field} className={label}>{t(`brand.${field}`)}
          <textarea className={input + ' min-h-32 resize-y py-2'} maxLength={limits[field]} autoComplete="off"
            data-testid={'brand-' + field} placeholder={t('brand.lines')} value={form[field]} onChange={(e) => change({ [field]: e.target.value })} />
        </label>)}
    </fieldset>
    <div className="flex flex-wrap items-center gap-2 border-t border-line pt-3">
      <div className="min-w-48 flex-1 text-cap text-muted">
        {pending ? <div role="progressbar" aria-label={t('common.loading')} className="yx-blade" /> :
          error ? <p role="alert" className="text-err-text">{error}</p> :
          <p role="status" className={status ? 'text-accent' : undefined}>{status || t(dirty ? 'brand.unsaved' : current && target ? 'brand.applyHint' : 'brand.private')}</p>}
      </div>
      {dirty && <Btn tone="quiet" onClick={() => load(original)}>{t('brand.discard')}</Btn>}
      {!current && !library.hidden && <Btn data-testid="brand-save" tone="primary" onClick={persist} disabled={!form.company.trim()}><Check size={15}/>{t('brand.save')}</Btn>}
      {target && current && <Btn data-testid="brand-apply" tone="primary" onClick={() => void apply()}>{t('brand.apply')}</Btn>}
    </div>
  </fieldset>;
}
