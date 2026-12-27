import { useEffect, useId, useMemo, useRef, useState } from 'react';
import { Check, ClipboardCopy, Copy, FileText, RotateCw } from 'lucide-react';
import { call } from '../api';
import { useLang, useT } from '../i18n';
import { Btn, Check2, IconBtn, Segmented } from '../ui/kit';
import { getActiveBrand } from './brandKit';
import {
  generatePublication, mergeWritten, publicationFacts, publicationText, publishCategories, publishPlatforms, privacyKind, readPublishDraft, safeLines, skippedCount,
  type PlatformCopy, type Publication, type PublishPlatform,
} from './publish-copy';
import type { StudioProps } from './tools';
import { readStudioDraft, studioDraftKey, useKeepStudioDraft, type PublishDraft } from './studioDraft';
import { toError } from '../api';

type Written = { by: 'ai' | 'template'; reason: string };
const emptyDraft = readPublishDraft({ name: '', tracks: [] });
const field = 'w-full min-w-0 rounded-md border border-line bg-well px-2.5 text-body text-fg placeholder:text-muted';
const disabled = 'disabled:opacity-45 disabled:pointer-events-none';

async function writeCopy(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const buffer = document.createElement('textarea');
    buffer.value = text;
    buffer.readOnly = true;
    buffer.tabIndex = -1;
    buffer.style.cssText = 'position:fixed;opacity:0;top:0;left:0';
    document.body.append(buffer);
    try {
      buffer.select();
      buffer.setSelectionRange(0, text.length);
      return document.execCommand('copy');
    } finally {
      buffer.remove();
      previous?.focus({ preventScroll: true });
    }
  }
}

export function Publish({ draftId, store, instruction, setBusy, copyId }: StudioProps & { copyId?: string }) {
  const t = useT();
  const [source, setSource] = useState<(ReturnType<typeof readPublishDraft> & { name: string }) | 'pending' | 'error'>('pending');
  const [confirmed, setConfirmed] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const [retrying, setRetrying] = useState(false);

  useEffect(() => {
    const project = store?.state.project;
    if (project) {
      setSource({ ...readPublishDraft(project), name: project.name });
      return;
    }
    if (!draftId) {
      setSource('error');
      return;
    }
    let active = true;
    void call('project_snapshot', { id: draftId }).then(({ project }) => {
      if (active) setSource({ ...readPublishDraft(project), name: project.name });
    }).catch(() => {
      if (active) setSource('error');
    }).finally(() => {
      if (active) setRetrying(false);
    });
    return () => { active = false; };
  }, [draftId, store, attempt]);

  if (source === 'pending') return <p role="status" className="p-5 text-body text-muted">{t('publish.load')}</p>;
  return (
    <div className="@container p-5">
      {source === 'error' && (
        <div className="mb-4 flex flex-wrap items-center justify-between gap-2 rounded-md border border-line bg-well px-3 py-2">
          <span role="status" className="text-body text-err-text">{retrying ? t('publish.load') : t(copyId ? 'jobs.copyMissing' : 'publish.loadError')}</span>
          <Btn disabled={retrying} className={disabled} onClick={() => { setRetrying(true); setAttempt((n) => n + 1); }}>{t('publish.retry')}</Btn>
        </div>
      )}
      {copyId && source !== 'error' && <div className="mb-4 space-y-2 border-b border-line pb-3" data-testid="jobs-copy-source">
        <strong className="block break-words">{t('jobs.copySource', { name: source.name })}</strong>
        <p className="text-body text-warn">{t('jobs.copyWarning')}</p>
        {!confirmed && <Btn data-testid="jobs-copy-confirm" tone="primary" onClick={() => setConfirmed(true)}>{t('jobs.copyConfirm')}</Btn>}
      </div>}
      {(!copyId || confirmed) && <PublishWorkspace draft={source === 'error' ? emptyDraft : source} instruction={instruction} draftId={copyId ?? draftId} setBusy={setBusy} />}
    </div>
  );
}

function PublishWorkspace({ draft, instruction, draftId, setBusy }: { draft: ReturnType<typeof readPublishDraft>; instruction?: string; draftId?: string; setBusy: (busy: boolean) => void }) {
  const t = useT();
  const { lang } = useLang();
  const id = useId();
  const draftKey = studioDraftKey('publish', draftId);
  const [saved] = useState(() => readStudioDraft<PublishDraft>(draftKey, (d) => d.instruction === (instruction ?? '')));
  const [subjectOverride, setSubject] = useState<string | undefined>(saved?.subject);
  const [points, setPoints] = useState(saved?.points ?? instruction ?? '');
  const [category, setCategory] = useState<(typeof publishCategories)[number]>(saved?.category ?? 'auto');
  const [brand] = useState(getActiveBrand);
  const brandChanged = saved?.useBrand && (!brand || saved.brandId !== brand.id);
  const [useBrand, setUseBrand] = useState(!!saved?.useBrand && !brandChanged);
  const [modified, setModified] = useState<Publication | undefined>(saved?.modified);
  const [platform, setPlatform] = useState<PublishPlatform>(saved?.platform ?? 'douyin');
  const [dirty, setDirty] = useState(saved?.edited ?? false);
  useKeepStudioDraft(draftKey, subjectOverride !== undefined || points !== (instruction ?? '') || category !== 'auto' || useBrand || modified
    ? { instruction: instruction ?? '', subject: subjectOverride, points, category, useBrand, brandId: useBrand ? brand?.id : undefined, modified, platform, edited: dirty } satisfies PublishDraft : null);
  const [proposed, setProposed] = useState<{ next: Publication; how: Written } | null>(null);
  const [showEmpty, setShowEmpty] = useState(false);
  const [feedback, setFeedback] = useState<{ id: string; ok: boolean } | null>(null);
  const [copying, setCopying] = useState(false);
  const [writing, setWriting] = useState(false);
  const [written, setWritten] = useState<Written | null>(null);
  const pending = useRef<{ edited: boolean; stale: boolean } | null>(null);
  const pendingCopy = useRef(false);

  const automatic = useMemo(() => generatePublication(draft, { subject: '', points: instruction ?? '', category: 'auto' }, lang), [draft, instruction, lang]);
  const subject = subjectOverride ?? automatic?.subject ?? '';
  const result = modified ?? automatic;
  const active = result?.platforms[platform];
  const subjectPrivacy = subjectOverride === undefined ? null : privacyKind(subjectOverride);
  const skipped = skippedCount(draft, { subject, points, category, brand: useBrand ? brand ?? undefined : undefined });

  function inputsChanged() {
    if (pending.current) pending.current.stale = true;
    setProposed(null);
    setShowEmpty(false);
  }

  useEffect(() => {
    inputsChanged();
    return () => { if (pending.current) pending.current.stale = true; };
  }, [draft, instruction, lang]);

  useEffect(() => () => setBusy(false), [setBusy]);

  function edited(next: Publication) {
    if (pending.current) pending.current.edited = true;
    setModified(next);
    setDirty(true);
    setProposed(null);
    setFeedback(null);
  }

  function replace(next: Publication, how: Written) {
    setModified(next);
    setWritten(how);
    setDirty(false);
    setProposed(null);
    setShowEmpty(false);
    setFeedback(null);
  }

  async function generate() {
    const input = { subject, points, category, brand: useBrand ? brand ?? undefined : undefined };
    const template = generatePublication(draft, input, lang);
    const facts = publicationFacts(draft, input);
    if (!template || !facts || pending.current) {
      if (!template) setShowEmpty(true);
      return;
    }
    const run = { edited: dirty, stale: false };
    pending.current = run;
    setProposed(null);
    setWriting(true);
    setBusy(true);
    let next = template, how: Written = { by: 'template', reason: '' };
    try {
      const ai = await call('ai_publish_copy', { ask: {
        subject: facts.subject, points: facts.points.slice(0, 30), brand: facts.brand, category: facts.category, lang,
        avoid: safeLines(result?.titles ?? []),
      } });
      next = mergeWritten(template, ai, lang);
      how = { by: 'ai', reason: '' };
    } catch (e) {
      how = { by: 'template', reason: toError(e).message };
    } finally {
      pending.current = null;
      setWriting(false);
      setBusy(false);
    }
    if (run.stale) return;
    if (run.edited) setProposed({ next, how });
    else replace(next, how);
  }

  function editActive(values: Partial<PlatformCopy>) {
    if (!result || !active) return;
    edited({ ...result, platforms: { ...result.platforms, [platform]: { ...active, ...values } } });
  }

  async function copy(value: string, copyId: string) {
    const text = value.trim();
    if (!text || pendingCopy.current) return;
    pendingCopy.current = true;
    setCopying(true);
    setFeedback(null);
    try {
      setFeedback({ id: copyId, ok: await writeCopy(text) });
    } catch {
      setFeedback({ id: copyId, ok: false });
    } finally {
      pendingCopy.current = false;
      setCopying(false);
    }
  }

  function copyButton(value: string, label: string, copyId: string) {
    const copied = feedback?.id === copyId && feedback.ok;
    return <IconBtn icon={copied ? Check : Copy} size={15} disabled={copying || !value.trim()} label={t('publish.copy', { field: label })}
      className={`${disabled} ${copied ? 'text-accent' : ''}`} onClick={() => void copy(value, copyId)} />;
  }

  function fieldGroup(key: 'caption' | 'tags' | 'coverTitle' | 'coverNote', lines?: number) {
    if (!active) return null;
    const label = t(`publish.${key}`);
    const props = {
      id: `${id}-${key}`, value: active[key], 'data-testid': `publish-${key}`,
      className: `${field} ${lines ? 'resize-y py-1.5' : 'h-8'}`,
      onChange: (e: React.ChangeEvent<HTMLInputElement | HTMLTextAreaElement>) => editActive({ [key]: e.target.value }),
    };
    return (
      <div>
        <div className="mb-0.5 flex min-h-8 items-center justify-between gap-2">
          <label htmlFor={props.id} className="text-body font-semibold">{label}</label>
          {copyButton(active[key], label, key)}
        </div>
        {lines ? <textarea rows={lines} {...props} /> : <input {...props} />}
      </div>
    );
  }

  return (
    <div className="grid gap-5 @min-[640px]:grid-cols-[minmax(210px,1fr)_minmax(0,2.25fr)]">
      <div className="min-w-0 space-y-3 border-b border-line pb-4 @min-[640px]:border-r @min-[640px]:border-b-0 @min-[640px]:pr-4">
        <form className="grid gap-3" onSubmit={(e) => { e.preventDefault(); void generate(); }}>
          <label className="grid gap-1.5 text-body font-semibold">
            {t('publish.topic')}
            <input className={`${field} h-8 font-normal`} data-testid="publish-topic" maxLength={200} value={subject}
              placeholder={t('publish.topicPlaceholder')} onChange={(e) => { setSubject(e.target.value); inputsChanged(); }} />
          </label>
          {subjectPrivacy && <p role="status" data-testid="publish-subject-private" className="text-cap text-err-text">
            {t(subjectPrivacy === 'secret' ? 'publish.subjectSecret' : 'publish.subjectContact')}
          </p>}
          <label className="grid gap-1.5 text-body font-semibold">
            {t('publish.points')}
            <textarea className={`${field} resize-y py-1.5 font-normal`} data-testid="publish-points" rows={4} maxLength={4000} value={points}
              placeholder={t('publish.pointsPlaceholder')} onChange={(e) => { setPoints(e.target.value); inputsChanged(); }} />
          </label>
          <label className="grid gap-1.5 text-body font-semibold">
            {t('publish.category')}
            <select className={`${field} h-8 font-normal`} value={category} onChange={(e) => {
              setCategory(e.target.value as typeof category);
              inputsChanged();
            }}>
              {publishCategories.map((value) => <option key={value} value={value}>{t(`publish.${value}`)}</option>)}
            </select>
          </label>
          {brandChanged && !useBrand && <p role="status" className="text-cap text-muted">{t('studio.brandChanged')}</p>}
          {brand && <Check2 on={useBrand} onChange={(enabled) => { setUseBrand(enabled); inputsChanged(); }}>{t('publish.brand')}</Check2>}
          <Btn type="submit" tone="primary" disabled={writing} className="justify-self-start">
            <RotateCw size={14} aria-hidden />{t(writing ? 'publish.writing' : written?.by === 'ai' ? 'publish.regenerate' : 'publish.generate')}
          </Btn>
          <p role="status" data-testid="publish-source" className="text-cap text-muted">
            {dirty ? t('publish.edited') : written?.by === 'ai' ? t('publish.byAi') : !written && modified ? t('publish.restored') : t('publish.byTemplate')}
            {!dirty && written?.by === 'template' && written.reason && ` ${t('publish.aiFailed', { reason: written.reason })}`}
          </p>
        </form>
        {proposed && (
          <div className="space-y-2 rounded-md border border-line bg-well p-2.5" role="status">
            <p className="text-body">{proposed.how.by === 'template' && t('publish.aiFailed', { reason: proposed.how.reason })} {t('publish.resultEdit')}</p>
            <div className="flex flex-wrap gap-1.5">
              <Btn onClick={() => replace(proposed.next, proposed.how)}>{t('publish.replace')}</Btn>
              <Btn tone="quiet" onClick={() => setProposed(null)}>{t('publish.cancel')}</Btn>
            </div>
          </div>
        )}
        {showEmpty && result && <p role="status" className="text-body text-muted">{t('publish.empty')}</p>}
        <p className="border-t border-line pt-2.5 text-cap text-muted">
          {draft.lines.length ? t('publish.sources', { count: draft.lines.length }) : t('publish.noSource')}
        </p>
        {skipped > 0 && <p role="status" data-testid="publish-skipped" className="text-cap text-err-text">{t('publish.skipped', { n: skipped })}</p>}
        <p className="text-cap text-muted">{t('publish.privacy')}</p>
      </div>

      {result && active ? (
        <section className="min-w-0 space-y-3" aria-label={t('publish.platform')}>
          <div className="flex flex-wrap items-center justify-between gap-2 border-b border-line pb-2.5">
            <Segmented value={platform} onChange={(next) => { setPlatform(next); setFeedback(null); }} label={t('publish.platform')}
              options={publishPlatforms.map((value) => ({ value, label: t(`publish.${value}`) }))} />
            <Btn data-testid="publish-copy-all" disabled={copying || !publicationText(result, platform, lang)} className={disabled}
              onClick={() => void copy(publicationText(result, platform, lang), 'all')}>
              <ClipboardCopy size={14} aria-hidden />{t('publish.copyAll')}
            </Btn>
          </div>

          <fieldset className="m-0 min-w-0 space-y-1 border-0 p-0">
            <legend className="mb-1.5 text-body font-semibold">{t('publish.titles')}</legend>
            {result.titles.map((value, index) => (
              <div key={index} className="flex min-w-0 items-center gap-1.5">
                <label className="grid size-7 shrink-0 place-items-center rounded-md hover:bg-hover" title={t('publish.useTitle', { number: index + 1 })}>
                  <input type="radio" name={`${id}-title`} className="size-3.5 accent-accent" checked={active.titleIndex === index}
                    aria-label={t('publish.useTitle', { number: index + 1 })} onChange={() => editActive({ titleIndex: index })} />
                </label>
                <input className={`${field} h-8`} value={value} aria-label={t('publish.titleNumber', { number: index + 1 })}
                  onChange={(e) => {
                    const title = e.target.value;
                    edited({ ...result, titles: result.titles.map((existing, i) => i === index ? title : existing) });
                  }} />
                {copyButton(value, t('publish.titleNumber', { number: index + 1 }), `title-${index}`)}
              </div>
            ))}
          </fieldset>

          {fieldGroup('caption', 4)}
          {fieldGroup('tags')}
          <div className="grid grid-cols-1 gap-3 border-t border-line pt-2">
            {fieldGroup('coverTitle')}
            {fieldGroup('coverNote', 2)}
          </div>
          <div role="status" aria-live="polite" className={`sticky bottom-0 rounded-md bg-raised text-cap ${feedback ? 'px-2 py-1.5' : ''} ${feedback?.ok ? 'text-accent' : 'text-err-text'}`}>
            {feedback && t(feedback.ok ? 'publish.copied' : 'publish.copyError')}
          </div>
        </section>
      ) : (
        <div role={showEmpty ? 'status' : undefined} className="flex min-h-40 flex-col items-center justify-center gap-2 rounded-lg border border-dashed border-line px-4 py-5 text-center">
          <FileText size={23} strokeWidth={1.5} className="text-muted" aria-hidden />
          <p className="text-body text-muted">{t('publish.empty')}</p>
        </div>
      )}
    </div>
  );
}
