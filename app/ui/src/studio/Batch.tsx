import React from 'react';
import { Clapperboard, FileSpreadsheet, FolderOpen, Images, Music, Plus, X } from 'lucide-react';
import { call, toError, type LibraryItem } from '../api';
import { useLang, useT } from '../i18n';
import { Btn, Check2, IconBtn, Segmented } from '../ui/kit';
import { brandFile, getActiveBrand, getSavedBrand, limits, type BrandProfile } from './brandKit';
import { batchBrand, batchDetails, batchQueue, confirmMedia, editBatchRow, emptyRow, fileName, fillDetails, fillMedia, groupMedia, isVisual, mediaLabel, parseBatchInstruction, parseBatchTable, quoteIssue, resolveBatchVoice, withQuote,
  type BatchRow, type BatchSpec, type Template } from './batchPlan.ts';
import { jumpTo, openStudio, type StudioProps } from './tools';
import { readStudioDraft, studioDraftKey, useKeepStudioDraft, type BatchDraft } from './studioDraft';

const field = 'h-8 min-w-0 rounded-md border border-line bg-field px-2 text-body text-fg placeholder:text-muted hover:border-line-strong';
const templates = ['car', 'shop', 'product'] as const;
const initialRows = (n?: number) => Array.from({ length: n && n >= 1 && n <= 100 ? n : 1 }, emptyRow);
const DRAFT = studioDraftKey('batch');
type Saved = BatchDraft;

export function Batch({ instruction = '', setBusy, setDirty }: StudioProps) {
  const t = useT();
  const { lang } = useLang();
  const [saved] = React.useState(() => readStudioDraft<Saved>(DRAFT, (d) => d.instruction === instruction && Array.isArray(d.rows) && d.rows.length > 0));
  const [prompt, setPrompt] = React.useState(saved?.prompt ?? instruction);
  const [applied, setApplied] = React.useState(saved?.applied ?? instruction);
  const [plan, setPlan] = React.useState(() => parseBatchInstruction(saved?.applied ?? instruction));
  const [template, setTemplate] = React.useState<Template>(saved?.template ?? plan.template);
  const [seconds, setSeconds] = React.useState(saved?.seconds ?? plan.seconds ?? 30);
  const [priceLast, setPriceLast] = React.useState(saved?.priceLast ?? plan.priceLast);
  const [keepFrame, setKeepFrame] = React.useState(saved?.keepFrame ?? false);
  const [brand, setBrand] = React.useState<BrandProfile | null>(() => saved?.useBrand ? getSavedBrand(saved.brandId) : null);
  const [missingBrand, setMissingBrand] = React.useState(!!saved?.useBrand && !brand);
  const activeBrand = getActiveBrand();
  const [shopInput, setShop] = React.useState<string | undefined>(saved?.shop);
  const [contactInput, setContact] = React.useState<string | undefined>(saved?.contact);
  const [voiceInput, setVoice] = React.useState<string | undefined>(saved?.voice);
  const shop = shopInput ?? brand?.company ?? '';
  const contact = contactInput ?? (shop.trim() === brand?.company ? brand.contact : '');
  const voice = plan.voice ? voiceInput ?? (brand?.voiceId || 'default') : '';
  const [voices, setVoices] = React.useState<{ id: string; name: string }[] | null>(null);
  const narration = resolveBatchVoice(voice, voices);
  const [songs, setSongs] = React.useState<LibraryItem[]>([]);
  const [music, setMusic] = React.useState<string | undefined>(saved?.music);
  const soundtrack = plan.music ? music ?? (brand?.music || songs[0]?.ref || '') : '';
  const [table, showTable] = React.useState(saved?.table ?? false);
  const [csv, setCsv] = React.useState(saved?.csv ?? '');
  const [tableEdited, setTableEdited] = React.useState(saved?.tableEdited ?? false);
  const parsed = React.useMemo(() => parseBatchTable(csv), [csv]);
  const [rows, setRows] = React.useState<BatchRow[]>(() => saved?.rows.map(r =>
    saved.tableEdited === undefined && saved.csv && !r.draft && r.paths.length ? { ...r, review: true } : r) ?? initialRows(plan.count));
  const [selected, select] = React.useState(() => (saved ? Math.max(0, Math.min(saved.selected, saved.rows.length - 1)) : 0));
  const [running, setRunning] = React.useState(-1);
  const [pending, setPending] = React.useState(false);
  const [message, setMessage] = React.useState('');
  const [preview, setPreview] = React.useState<{ key: string; image: string }>();
  const [stopping, setStopping] = React.useState(false);
  const stop = React.useRef(false);
  const lock = React.useRef(false);
  const fileInput = React.useRef<HTMLInputElement>(null);
  const list = React.useRef<HTMLDivElement>(null);
  const current = rows[selected]!;
  const doneIds = rows.flatMap(r => r.draft ? [r.draft] : []);
  const incomplete = rows.length - doneIds.length;
  const failed = rows.filter(r => r.error).length;
  const count = plan.count;
  const dirty = incomplete > 0 && !!(keepFrame || prompt !== instruction || applied !== instruction || brand || missingBrand
    || template !== plan.template || priceLast !== plan.priceLast || seconds !== (plan.seconds ?? 30)
    || shopInput || contactInput || music !== undefined || voiceInput !== undefined || csv.trim() || doneIds.length
    || rows.some(r => !r.draft && (r.paths.length || r.name || r.price || r.features || r.custom || r.error)));
  React.useLayoutEffect(() => { setDirty(dirty); }, [dirty, setDirty]);
  useKeepStudioDraft(DRAFT, dirty ? { instruction, prompt, applied, template, seconds, priceLast, keepFrame, useBrand: !!brand || missingBrand,
    brandId: missingBrand ? saved?.brandId : brand?.id,
    shop: shopInput, contact: contactInput, voice: voiceInput, music, table, csv, tableEdited, rows, selected } satisfies Saved : null);

  React.useEffect(() => {
    let live = true;
    void call('brand_voices').then(v => { if (live) setVoices(v); }, () => { if (live) setVoices([]); });
    void call('library_list', { tab: 'audio' }).then(items => {
      if (live) setSongs(items.filter(a => a.group_en === 'Music' && a.ref));
    }, () => {});
    return () => { live = false; stop.current = true; };
  }, []);
  React.useEffect(() => {
    list.current?.children[selected]?.scrollIntoView({ block: 'nearest' });
  }, [selected]);

  function parse() {
    const p = parseBatchInstruction(prompt);
    setPlan(p); setTemplate(p.template); setSeconds(p.seconds ?? 30); setPriceLast(p.priceLast);
    setMessage(''); setApplied(prompt);
    if (p.count && p.count >= 1 && p.count <= 100) {
      const next = [...rows];
      while (next.length > p.count) {
        const r = next[next.length - 1]!;
        if (r.paths.length || r.name || r.features || r.price || r.custom || r.draft) break;
        next.pop();
      }
      while (next.length < p.count) next.push(emptyRow());
      setRows(next); select(Math.min(selected, next.length - 1));
    }
  }

  function change(i: number, patch: Partial<BatchRow>) {
    setRows(old => old.map((r, k) => i === k ? editBatchRow(r, patch) : r));
  }

  function editTable(text: string) {
    setCsv(text); setTableEdited(!!text.trim());
  }

  function applyTable() {
    if (!parsed) return;
    const next = fillDetails(rows, parsed);
    if (next.length > 100) return setMessage(t('batch.tooMany'));
    const first = next.findIndex(r => !r.draft && missing(r));
    setRows(next); select(first < 0 ? 0 : first);
    setTableEdited(false); showTable(false); setMessage('');
  }

  function script(row: BatchRow) {
    const name = row.name.trim();
    const details = batchDetails(plan, shop, contact, row.price);
    const intro = t(template === 'car' ? 'batch.carIntro' : template === 'shop' ? 'batch.shopIntro' : 'batch.productIntro', { name });
    const end = t(template === 'car' ? 'batch.carEnd' : template === 'shop' ? 'batch.shopEnd' : 'batch.productEnd');
    const { visual, features, closing } = batchBrand(brand, plan, row, details.shop);
    const lines = [intro, features, details.shop && details.shop !== name ? t('batch.from', { shop: details.shop }) : '', closing || end];
    const body = row.custom ?? (name ? [...new Set(lines.filter(Boolean))].join('\n') : '');
    const quote = details.price ? t('batch.quote', { price: details.price }) : '';
    return { body, quote, full: withQuote(body, quote, priceLast), details, visual };
  }

  function spec(row: BatchRow): BatchSpec {
    const { full, details, visual } = script(row);
    return { name: row.name.trim(), paths: row.paths, seconds, template, keepFrame, shop: details.shop, contact: details.contact, music: soundtrack,
      script: full, voice: narration.voice, voiceId: narration.voiceId, ...visual };
  }
  const activeSpec = spec(current);
  const previewKey = JSON.stringify(activeSpec);
  const image = preview?.key === previewKey ? preview.image : undefined;

  function missing(row: BatchRow) {
    if (!row.paths.length || row.paths.some(p => !p)) return t('batch.needMedia');
    if (row.review) return t('batch.needMatch');
    if (!row.name.trim() || row.name.length > 80 || /[\r\n\t]/.test(row.name)) return t('batch.needTitle');
    if (row.checkCopy) return t('batch.checkCopy');
    const { body, full } = script(row);
    const quoteError = quoteIssue(plan, row.price, body);
    if (quoteError) return t(quoteError);
    if (!body.trim() || full.length > 600) return t('batch.needScript');
    return '';
  }
  const issue = prompt !== applied ? t('batch.applyFirst')
    : tableEdited ? t('batch.applyTable')
    : !Number.isInteger(seconds) || seconds < 10 || seconds > 120 ? t('batch.needDuration')
    : count !== undefined && (count < 1 || count > 100) ? t('batch.tooMany')
    : count !== undefined && count !== rows.length ? t('batch.needCount', { n: count })
    : plan.needShop && !shop.trim() ? t('batch.needShop') : '';
  const firstInvalid = rows.findIndex(r => !r.draft && missing(r));

  async function work(action: () => Promise<void>) {
    if (lock.current) return;
    lock.current = true; setPending(true); setBusy(true); setMessage('');
    try { await action(); } catch (e) { setMessage(toError(e).message); }
    finally { lock.current = false; setPending(false); setBusy(false); setRunning(-1); }
  }

  function pick(mode: 'audio' | 'attach' | 'files' | 'folder') {
    void work(async () => {
      let paths: string[], folder: string | undefined;
      if (mode === 'folder') {
        folder = await call('dialog_pick_folder') ?? undefined;
        if (!folder) return;
        paths = await call('batch_folder', { path: folder });
      } else {
        paths = await call('dialog_pick_media');
        if (!paths.length) return;
      }
      if (mode === 'audio') {
        if (paths.length !== 1 || !brandFile('music', paths[0]!)) return setMessage(t('batch.pickAudio'));
        setMusic(paths[0]); return;
      }
      if (!folder && !paths.every(isVisual)) return setMessage(t('batch.pickVisual'));
      if (mode === 'attach') {
        const added = [...new Set([...current.paths, ...paths])];
        if (added.length > 100) return setMessage(t('batch.pickVisual'));
        change(selected, { paths: added }); return;
      }
      const groups = groupMedia(paths, folder);
      if (!groups.length || groups.some(g => g.length > 100)) return setMessage(t('batch.pickVisual'));
      if (groups.length > 100) return setMessage(t('batch.tooMany'));
      const next = fillMedia(rows, groups, folder);
      if (next.length > 100) return setMessage(t('batch.tooMany'));
      setRows(next); select(next.findIndex((r, i) => r !== rows[i]));
    });
  }

  function create() {
    if (issue || narration.issue || firstInvalid >= 0 || !incomplete) return;
    void work(async () => {
      stop.current = false; setStopping(false); showTable(false);
      let firstFailed = -1;
      for (const i of batchQueue(rows)) {
        if (stop.current) break;
        const row = rows[i]!;
        setRunning(i); select(i);
        try {
          const input = spec(row);
          const draft = await call('batch_create', { spec: input });
          change(i, { draft: draft.id, custom: input.script, price: plan.omitPrice ? '' : row.price.trim() });
        } catch (e) {
          if (firstFailed < 0) firstFailed = i;
          change(i, { error: toError(e).message });
        }
      }
      if (firstFailed >= 0) select(firstFailed);
    });
  }

  const { body, quote } = script(current);
  const quoteLine = quote && <p className="break-words text-cap text-muted">{quote}</p>;
  const voiceLabel = t('batch.local');
  const trial = !doneIds.length && rows.length > 1;
  const remaining = !!doneIds.length && !!incomplete;
  const label = (row: BatchRow) => [row.code, row.name, (row.draft || !plan.omitPrice) && row.price].filter(Boolean).join(' · ');
  return <div className="space-y-3 p-5 text-body" data-testid="batch">
    {saved && <p role="status" data-testid="batch-restored" className="text-cap text-muted">{t('batch.restored')}</p>}
    <fieldset disabled={pending || !incomplete} className="min-w-0 space-y-2">
      <div className="flex gap-2">
        <input className={field + ' flex-1'} data-autofocus aria-label={t('batch.instruction')} placeholder={t('batch.example')} value={prompt}
          onChange={e => setPrompt(e.target.value)} onKeyDown={e => { if (e.key === 'Enter' && !e.nativeEvent.isComposing) parse(); }} />
        <Btn data-batch="parse" onClick={parse}>{t('batch.parse')}</Btn>
      </div>
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
        <Segmented value={template} options={templates.map(value => ({ value, label: t(('batch.' + value) as 'batch.car' | 'batch.shop' | 'batch.product') }))}
          label={t('batch.template')} onChange={setTemplate} />
        <span className="text-cap text-muted">{t(plan.douyin ? 'batch.douyin' : 'batch.format')}</span>
        <label className="flex items-center gap-2"><input type="number" min="10" max="120" className={field + ' w-16 tabular-nums'} value={seconds || ''}
          onChange={e => setSeconds(Number(e.target.value))} />{t('batch.seconds')}</label>
        {!plan.omitPrice && <Check2 on={priceLast} onChange={setPriceLast}>{t('batch.priceLast')}</Check2>}
        <Check2 data-batch="keep-frame" title={t('batch.keepFrameHelp')} on={keepFrame} onChange={setKeepFrame}>
          {t('batch.keepFrame')}
        </Check2>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <input className={field + ' flex-1 basis-36'} aria-label={t('batch.shopName')} disabled={plan.omitShop} placeholder={t(plan.omitShop ? 'batch.excluded' : 'batch.shopName')} value={plan.omitShop ? '' : shop}
          maxLength={limits.company} onChange={e => setShop(e.target.value)} />
        <input className={field + ' flex-1 basis-36'} aria-label={t('batch.contact')} disabled={plan.omitShop} placeholder={t(plan.omitShop ? 'batch.excluded' : 'batch.contact')} value={plan.omitShop ? '' : contact}
          maxLength={limits.contact} onChange={e => setContact(e.target.value)} />
        {(activeBrand || brand) && <Btn data-batch="brand" aria-pressed={!!brand} title={t('batch.brandHelp')}
          onClick={() => { setMissingBrand(false); setBrand(brand ? null : activeBrand); }}>{t(brand ? 'batch.undoBrand' : 'batch.brand')}</Btn>}
      </div>
      {missingBrand && <p role="alert" className="text-cap text-warn">{t('studio.brandChanged')}</p>}
      {brand && <p className="text-cap text-muted">{brand.company} · {t('batch.brandApplied')}</p>}
      <div className="flex flex-wrap items-center gap-2">
        <select aria-label={voiceLabel} disabled={!plan.voice} className={field + ' flex-1 basis-36'} value={narration.voice ? narration.voiceId || 'default' : ''} onChange={e => setVoice(e.target.value)}>
          <option value="default">{narration.issue ? t(narration.issue) : voiceLabel}</option>
          {voices?.map(v => <option key={v.id} value={'say:' + v.id}>{lang === 'en' ? v.id.split(' ')[0] : v.name}</option>)}
          <option value="">{t('batch.mute')}</option>
        </select>
        <select aria-label={t('batch.music')} disabled={!plan.music} className={field + ' flex-1 basis-36'} value={soundtrack} onChange={e => setMusic(e.target.value)}>
          <option value="">{t('batch.noMusic')}</option>
          {soundtrack && !songs.some(s => s.ref === soundtrack) && <option value={soundtrack}>{fileName(soundtrack)}</option>}
          {songs.map(s => <option key={s.id} value={s.ref}>{lang === 'en' ? s.name_en || s.name : s.name}</option>)}
        </select>
        <IconBtn icon={Music} disabled={!plan.music} label={t('batch.pickMusic')} onClick={() => pick('audio')} />
      </div>
      {narration.fallback && <p role="status" className="text-cap text-muted">{t('brand.voiceMissing')}</p>}
      {narration.issue === 'brand.noVoice' && <p role="alert" className="text-cap text-err-text">{t('batch.voiceHelp')}</p>}
    </fieldset>
    <fieldset disabled={pending} className="min-w-0 space-y-2 border-t border-line pt-3">
      <div className="flex flex-wrap items-center gap-2">
        <Btn data-batch="files" onClick={() => pick('files')}><Images size={15} />{t('batch.media')}</Btn>
        <Btn data-batch="folder" onClick={() => pick('folder')}><FolderOpen size={15} />{t('batch.folders')}</Btn>
        <Btn data-batch="table" aria-expanded={table} onClick={() => showTable(!table)}><FileSpreadsheet size={15} />{t('batch.table')}</Btn>
        <Btn tone="quiet" disabled={rows.length >= 100} onClick={() => { select(rows.length); setRows([...rows, emptyRow()]); }}><Plus size={15} />{t('batch.oneGroup')}</Btn>
      </div>
      {table ? <div className="space-y-2">
        <p className="text-cap text-muted">{t('batch.formatHelp')}</p>
        <textarea data-batch="csv" aria-label={t('batch.paste')} value={csv} className={field + ' block h-20 w-full py-1.5'} placeholder={t('batch.placeholder')}
          onChange={e => editTable(e.target.value)} />
        {rows.some(r => !r.draft && r.custom) && <p className="text-cap text-warn">{t('batch.replaceCopy')}</p>}
        <div className="flex flex-wrap items-center gap-2">
          <input ref={fileInput} type="file" accept=".csv,.tsv,.txt" hidden onChange={e => {
            const file = e.currentTarget.files?.[0]; e.currentTarget.value = '';
            if (!file) return;
            void work(async () => {
              if (file.size > 1_000_000) return setMessage(t('batch.fileError'));
              editTable(await file.text());
            });
          }} />
          <Btn onClick={() => fileInput.current?.click()}>{t('batch.file')}</Btn>
          <Btn data-batch="fill" disabled={!parsed} onClick={applyTable}>
            {t('batch.load', { n: parsed?.length ?? 0 })}
          </Btn>
          {csv && !parsed && <span role="alert" className="text-cap text-err-text">{t('batch.tableInvalid')}</span>}
        </div>
      </div> : <p className="text-cap text-muted">{t(rows.some(r => r.paths.length) ? 'batch.order' : 'batch.empty')}</p>}
    </fieldset>
    <div className="grid min-w-0 gap-3 sm:grid-cols-[minmax(170px,2fr)_minmax(0,5fr)]">
      <div className="max-h-60 min-w-0 overflow-y-auto rounded-md bg-well p-1" ref={list}>
        {rows.map((r, i) => <button type="button" key={i} data-batch-row={i} data-draft-id={r.draft} aria-pressed={i === selected} onClick={() => select(i)} disabled={pending}
          className={'block w-full rounded-md px-2 py-1.5 text-left hover:bg-hover ' + (selected === i ? 'bg-selected' : '')}>
          <span className="line-clamp-2 wrap-anywhere tabular-nums" title={label(r)}>{i + 1}. {label(r) || t('batch.title')}</span>
          {!!r.paths.length && <span className="block truncate text-cap text-muted" title={r.paths[0]}>{mediaLabel(r)}</span>}
          <span className={'block truncate text-cap ' + (r.error ? 'text-err-text' : r.draft ? 'text-ok' : r.review ? 'text-warn' : 'text-muted')}>
            {t(running === i ? 'batch.running' : r.draft ? 'batch.done' : r.error ? 'batch.failed' : r.review ? 'batch.review' : missing(r) ? 'batch.missing' : 'batch.ready')}
            {' · '}{t('batch.images', { n: r.paths.length })}
          </span>
        </button>)}
      </div>
      <div className="min-w-0 space-y-2">
        {current.draft ? <div className="space-y-3">
          <strong className="wrap-anywhere">{label(current)}</strong>
          <p className="whitespace-pre-line break-words text-muted">{current.custom}</p>
          <Btn disabled={pending} title={t('batch.keep')} onClick={() => jumpTo(current.draft!, 0)}>{t('batch.open')}</Btn>
        </div> : <fieldset disabled={pending} className="min-w-0 space-y-2">
          {(current.review !== undefined || rows.some(r => r.review)) && <div className="flex flex-wrap items-center gap-2">
            <span className="wrap-anywhere text-cap text-muted">{[current.code, current.folder].filter(Boolean).join(' · ') || t('batch.group')}</span>
            <select data-batch="match" className={field + ' flex-1 basis-48'} aria-label={t('batch.group')}
              value={current.review || !current.paths.length ? '' : selected} onChange={e => setRows(confirmMedia(rows, selected, Number(e.target.value)))}>
              <option value="" disabled>{t('batch.chooseGroup')}</option>
              {rows.map((r, i) => !r.draft && !!r.paths.length && <option key={i} value={i}>
                {i + 1}. {mediaLabel(r)} · {t('batch.images', { n: r.paths.length })}
              </option>)}
            </select>
          </div>}
          <div className="flex items-center gap-2">
            <input aria-label={t('batch.title')} className={field + ' flex-[2]'} value={current.name} maxLength={80} placeholder={t('batch.title')} onChange={e => change(selected, { name: e.target.value })} />
            <input aria-label={t('batch.price')} className={field + ' flex-1'} disabled={plan.omitPrice} value={plan.omitPrice ? '' : current.price} placeholder={t(plan.omitPrice ? 'batch.excluded' : 'batch.price')} onChange={e => change(selected, { price: e.target.value })} />
            <IconBtn icon={X} label={t('batch.remove')} disabled={rows.length <= 1} onClick={() => {
              setRows(rows.filter((_, i) => selected !== i)); select(Math.min(selected, rows.length - 2));
            }} />
          </div>
          <input aria-label={t('batch.features')} className={field + ' w-full'} value={current.features} placeholder={t('batch.features')} onChange={e => change(selected, { features: e.target.value })} />
          <div className="flex max-h-24 flex-wrap items-center gap-1 overflow-y-auto">
            <Btn onClick={() => pick('attach')}><Plus size={14} />{t('batch.attach')}</Btn>
            {current.paths.map((p, i) => <button type="button" className="inline-flex h-8 max-w-40 items-center gap-1 rounded-md bg-well px-2 text-cap hover:bg-hover"
              title={p} key={p} aria-label={t('batch.removeFile', { name: fileName(p) })} onClick={() => change(selected, { paths: current.paths.filter((_, k) => i !== k) })}>
              <span className="truncate">{fileName(p)}</span><X size={14} className="shrink-0" />
            </button>)}
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <span className="mr-auto font-medium">{t('batch.copy')}</span>
            {current.custom !== undefined && <Btn tone="quiet" onClick={() => change(selected, { custom: undefined })}>{t('batch.reset')}</Btn>}
            <Btn data-batch="preview" disabled={!!missing(current) || !!issue} onClick={() => void work(async () => {
              const image = await call('batch_preview', { spec: activeSpec });
              if (image) setPreview({ key: previewKey, image }); else setMessage(t('batch.previewError'));
            })}><Clapperboard size={14} />{t('batch.preview')}</Btn>
          </div>
          <div className="flex items-start gap-3">
            <div className="min-w-0 flex-1 space-y-1">
              {!priceLast && quoteLine}
              <textarea aria-label={t('batch.copy')} className={field + ' block h-24 w-full py-1.5'} maxLength={600} value={body} onChange={e => change(selected, { custom: e.target.value })} />
              {priceLast && quoteLine}
              {current.custom !== undefined && <p className="text-cap text-muted">{t('batch.custom')}</p>}
            </div>
            {image && <img src={image} alt={t('batch.preview')} className="aspect-[9/16] w-32 rounded-md bg-viewer object-contain" />}
          </div>
          {current.error && <p role="alert" className="break-words text-err-text">{current.error}</p>}
          {!current.error && missing(current) && <p role="status" className="text-cap text-warn">{missing(current)}</p>}
        </fieldset>}
      </div>
    </div>
    {message && <p role="alert" className="break-words text-err-text">{message}</p>}
    {!!incomplete && issue && <p role="alert" className="text-err-text">{issue}</p>}
    {remaining && !pending && <p role="status">{t('batch.trialReady', { name: rows.find(r => r.draft)!.name })}</p>}
    <p className="text-cap text-muted">{t(plan.exportAll ? 'batch.confirm' : doneIds.length ? 'batch.keep' : keepFrame ? 'batch.keepFrameHelp' : 'batch.notice')}</p>
    <footer className="sticky bottom-0 flex flex-wrap items-center gap-2 border-t border-line bg-raised py-2">
      <span className="mr-auto tabular-nums" role="status">{t('batch.status', { all: rows.length, done: doneIds.length, failed })}</span>
      {running >= 0 ? <Btn disabled={stopping} onClick={() => { stop.current = true; setStopping(true); }}>{t(stopping ? 'batch.stopping' : 'batch.stop')}</Btn> : <>
        {doneIds.length > 0 && <Btn data-batch="export" tone={!incomplete ? 'primary' : undefined} disabled={pending} onClick={() => openStudio('jobs', { draftIds: doneIds })}>{t('batch.export', { n: doneIds.length })}</Btn>}
        {!!incomplete && (firstInvalid >= 0 && firstInvalid !== selected
          ? <Btn disabled={pending} onClick={() => select(firstInvalid)}>{t('batch.fix', { n: firstInvalid + 1 })}</Btn>
          : <Btn data-batch={remaining ? 'continue' : 'create'} tone="primary" disabled={pending || !!issue || !!narration.issue || firstInvalid >= 0} onClick={create}>
            {t(trial ? 'batch.trial' : remaining ? 'batch.createRest' : 'batch.create', { n: incomplete })}
          </Btn>)}
      </>}
    </footer>
  </div>;
}
