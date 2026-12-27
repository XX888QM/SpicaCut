import React from 'react';
import { Check, Copy, FolderOpen, Loader2, RotateCcw, Trash2 } from 'lucide-react';
import { call, inTauri, on, type AppInfo, type UpdateInfo, type ModelPack, type ModelProgress, type Settings } from '../api';
import { useApp } from '../App';
import { bytes, eta } from '../lib/format';
import { Btn, Dialog, Logo, Segmented, Switch } from '../ui/kit';
import { useLang, useT, type LangChoice } from '../i18n';
import { setLang } from '../i18n/settings';
import { useTheme, type ThemeChoice } from '../theme';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { dropScale, zoomInterface, zoomPercent, ZOOM_LEVELS } from '../shell/interfaceZoom';
import { needsFiles, useFromFile } from './FromFile';
import { AiFolders, AiFoldersNotice } from './AiFolders';
import { modelSettings } from './modelSettings';

const err = (e: unknown) => (e as { message: string }).message;

function Group({ title, note, children }: { title?: string; note?: React.ReactNode; children: React.ReactNode }) {
  return (
    <section className="mb-5">
      {title ? <h4 className="m-0 mb-2 text-body font-semibold text-fg">{title}</h4> : null}
      <div className="divide-y divide-[var(--border)] rounded-lg bg-raised">{children}</div>
      {note ? <p className="m-0 mt-2 text-cap text-faint">{note}</p> : null}
    </section>
  );
}
function Item({ title, desc, right, children }: { title: React.ReactNode; desc?: React.ReactNode; right?: React.ReactNode; children?: React.ReactNode }) {
  return (
    <div className="px-4 py-3">
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
        <div className="min-w-0 flex-[1_1_164px]">
          <div className="text-body">{title}</div>
          {desc ? <div className="mt-0.5 text-cap text-muted">{desc}</div> : null}
        </div>
        {right ? <div className="flex max-w-full flex-wrap items-center gap-2">{right}</div> : null}
      </div>
      {children}
    </div>
  );
}
function Badge({ tone = 'muted', children }: { tone?: 'ok' | 'muted' | 'warn'; children: React.ReactNode }) {
  const look = { ok: 'bg-[color-mix(in_srgb,var(--ok)_16%,transparent)] text-ok', muted: 'bg-field text-muted', warn: 'bg-[color-mix(in_srgb,var(--warn)_16%,transparent)] text-warn' }[tone];
  return <span className={`ml-2 inline-block rounded px-1.5 align-[1px] text-[11px] leading-[18px] ${look}`}>{children}</span>;
}
const Failed = ({ text }: { text: string }) => (text ? <p role="alert" className="m-0 mb-4 rounded-md bg-[color-mix(in_srgb,var(--err)_14%,transparent)] px-3 py-2 text-err-text">{text}</p> : null);

function useSettings() {
  const [s, setS] = React.useState<Settings | null>(null);
  const [trouble, setTrouble] = React.useState('');
  React.useEffect(() => { call('settings_get').then(setS, (e) => setTrouble(err(e))); return on('settings:changed', setS); }, []);
  const patch = (p: Parameters<typeof call<'settings_set'>>[1]['patch']) => call('settings_set', { patch: p }).then((v) => { setS(v); setTrouble(''); return v; }, (e) => { setTrouble(err(e)); return null; });
  return { s, patch, trouble };
}

function Look({ onFail }: { onFail: (text: string) => void }) {
  const t = useT();
  const theme = useTheme();
  const [percent, setPercent] = React.useState(zoomPercent);
  React.useEffect(() => {
    const update = () => setPercent(zoomPercent());
    addEventListener('yx-interface-zoom', update);
    return () => removeEventListener('yx-interface-zoom', update);
  }, []);
  const { choice } = useLang();
  const zoom = (n: number) => void zoomInterface(n).catch((e) => onFail(String(e)));
  const fail = (e: unknown) => onFail(err(e));
  return (
    <Group title={t('settings.general.look')} note={t('settings.general.langNote')}>
      <Item title={t('settings.general.theme')} desc={t('settings.general.themeDesc')} right={(
        <Segmented<ThemeChoice> label={t('settings.general.theme')} value={theme.choice} onChange={(v) => void theme.set(v).catch(fail)}
          options={[{ value: 'dark', label: t('settings.general.dark') }, { value: 'light', label: t('settings.general.light') }, { value: 'system', label: t('settings.general.system') }]} />
      )} />
      <Item title={t('settings.general.interfaceZoom')} right={(
        <>
          <Btn tone="quiet" disabled={percent === 100} onClick={() => zoom(100)}><RotateCcw size={14} aria-hidden />{t('settings.general.resetZoom')}</Btn>
          <select aria-label={t('settings.general.interfaceZoom')} value={percent} className="h-8 rounded-md bg-well px-2 text-body text-fg tabular-nums"
            onChange={(e) => zoom(Number(e.target.value))}>
            {ZOOM_LEVELS.map((n) => <option key={n} value={n}>{n}%</option>)}
          </select>
        </>
      )} />
      <Item title={t('settings.general.lang')} desc={t('settings.general.langDesc')} right={(
        <Segmented<LangChoice> label={t('settings.general.lang')} value={choice} onChange={(v) => void setLang(v).catch(fail)}
          options={[{ value: 'zh', label: '中文' }, { value: 'en', label: 'English' }, { value: 'system', label: t('settings.general.system') }]} />
      )} />
    </Group>
  );
}

function RenderControls() {
  const t = useT();
  const [status, setStatus] = React.useState<Awaited<ReturnType<typeof call<'preview_render'>>>>();
  const [error, setError] = React.useState('');
  const request = React.useRef(0);
  const run = React.useCallback(async (action: 'render' | 'status' | 'cancel' | 'clear') => {
    const n = ++request.current;
    try {
      const next = await call('preview_render', { action });
      if (n === request.current) { setStatus(next); setError(next.error ?? ''); }
    } catch (e) { if (n === request.current) setError(err(e)); }
  }, []);
  React.useEffect(() => { void run('status'); }, [run]);
  const busy = status?.state === 'making';
  React.useEffect(() => {
    if (!busy) return;
    const timer = setTimeout(() => void run('status'), 400);
    return () => clearTimeout(timer);
  }, [busy, status, run]);
  return <>
    {status?.available && <div className="mt-2 flex flex-wrap items-center gap-2">
      <Btn onClick={() => void run(busy ? 'cancel' : 'render')}>{busy && <Loader2 size={14} className="motion-safe:animate-spin" aria-hidden />}{t(busy ? 'common.cancel' : 'settings.general.render')}</Btn>
      <Btn disabled={status.state === 'idle'} onClick={() => void run('clear')}><Trash2 size={14} aria-hidden />{t('settings.general.clearRender')}</Btn>
      {status.total > 0 && <span role="status" className="text-cap text-muted">{t('settings.general.renderProgress', { ready: status.ready, total: status.total })}</span>}
    </div>}
    <Failed text={error} />
  </>;
}

export function General() {
  const t = useT();
  const { s, patch, trouble } = useSettings();
  const [app, setApp] = React.useState<AppInfo | null>(null);
  React.useEffect(() => { call('app_info').then(setApp, () => {}); }, []);
  const [failed, setFailed] = React.useState('');
  const setPreview = async (k: 'keepPitch' | 'scrubAudio', on: boolean) => {
    try { await call(k === 'keepPitch' ? 'preview_keep_pitch' : 'preview_scrub_audio', { on }); setFailed(''); await patch({}); } catch (e) { setFailed(err(e)); }
  };
  const exportDir = s?.export.dir ?? app?.exportsDir ?? '';
  return (
    <>
      <Failed text={trouble || failed} />
      <Look onFail={setFailed} />
      {s && <Group title={t('editor.page.timeline')}>
        <Item title={t('settings.general.horizontalScroll')} right={(
          <Segmented label={t('settings.general.horizontalScroll')} value={s.ui.horizontalScroll === 'alt' ? 'alt' : 'shift'}
            options={[{ value: 'shift', label: 'Shift' }, { value: 'alt', label: 'Option' }]}
            onChange={(horizontalScroll) => void patch({ ui: { horizontalScroll } })} />
        )} />
      </Group>}
      <Group title={t('settings.general.shop')}>
        <Item title={t('settings.general.shopName')} desc={t('settings.general.shopNameDesc')}>
          {s ? <input key={s.shop?.name ?? ''} defaultValue={s.shop?.name ?? ''} placeholder={t('settings.general.shopNameHint')} aria-label={t('settings.general.shopName')} maxLength={30}
            onBlur={(e) => { const v = e.target.value.trim(); if (v !== (s.shop?.name ?? '')) void patch({ shop: { name: v || null } }); }}
            onKeyDown={(e) => { if (e.key === 'Enter') e.currentTarget.blur(); }}
            className="mt-2 h-8 w-full max-w-80 rounded-md border border-transparent bg-well px-2.5 text-body text-fg outline-none placeholder:text-faint focus:border-accent" /> : null}
        </Item>
      </Group>
      <Group title={t('settings.general.store')}>
        <Item title={t('settings.general.draftsAt')} desc={app?.projectsDir ?? '…'} right={<Btn onClick={() => app && void call('app_reveal', { path: app.projectsDir })}><FolderOpen size={14} aria-hidden />{t('settings.general.open')}</Btn>} />
        <Item title={t('settings.general.exportTo')} desc={exportDir} right={(
          <Btn onClick={() => void call('dialog_pick_folder').then((d) => { if (d) void patch({ export: { dir: d } }); })}><FolderOpen size={14} aria-hidden />{t('settings.general.changeFolder')}</Btn>
        )} />
        {s ? <Item title={t('settings.general.copyOnImport')} desc={t('settings.general.copyOnImportDesc')} right={<Switch label={t('settings.general.copyOnImport')} on={!!s.media?.copyOnImport} onChange={(on) => void patch({ media: { copyOnImport: on } })} />} /> : null}
      </Group>
      {s?.preview ? (
        <Group title={t('settings.general.playback')}>
          <Item title={t('settings.general.keepPitch')} desc={t('settings.general.keepPitchDesc')} right={<Switch label={t('settings.general.keepPitch')} on={s.preview.keepPitch} onChange={(on) => void setPreview('keepPitch', on)} />} />
          <Item title={t('settings.general.scrubAudio')} desc={t('settings.general.scrubAudioDesc')} right={<Switch label={t('settings.general.scrubAudio')} on={s.preview.scrubAudio} onChange={(on) => void setPreview('scrubAudio', on)} />} />
          <Item title={t('settings.general.proxyOn')} desc={t('settings.general.proxyOnDesc')} right={<Switch label={t('settings.general.proxyOn')} on={s.preview.proxyOn ?? true} onChange={(proxyOn) => void patch({ preview: { proxyOn } })} />} />
          {s.preview.proxyOn !== false && <Item title={t('settings.general.proxySize')} desc={t('settings.general.proxySizeDesc')} right={(
            <Segmented<540 | 720 | 1080> label={t('settings.general.proxySize')} value={s.preview.proxySize ?? 540} onChange={(proxySize) => void patch({ preview: { proxySize } })}
              options={[{ value: 540, label: '540p' }, { value: 720, label: '720p' }, { value: 1080, label: '1080p' }]} />
          )} />}
          <Item title={t('settings.general.fine')} desc={t('settings.general.fineDesc')} right={<Switch label={t('settings.general.fine')} on={s.preview.finePreview ?? true} onChange={(finePreview) => void patch({ preview: { finePreview } })} />}>
            {s.preview.finePreview !== false && <RenderControls />}
          </Item>
        </Group>
      ) : null}
      <Group title={t('settings.general.exportDefaults')} note={t('settings.general.exportDefaultsNote')}>
        <Item title={t('settings.general.codec')} desc={t('settings.general.codecDesc')} right={s ? <Segmented label={t('settings.general.codec')} value={s.export.codec} onChange={(v) => void patch({ export: { codec: v } })} options={[{ value: 'h264', label: 'H.264' }, { value: 'hevc', label: 'HEVC' }]} /> : null} />
        <Item title={t('settings.general.bitrate')} desc={t('settings.general.bitrateDesc')} right={s ? <Segmented label={t('settings.general.bitrate')} value={s.export.quality} onChange={(v) => void patch({ export: { quality: v } })} options={[{ value: 'normal', label: t('settings.general.recommended') }, { value: 'high', label: t('settings.general.higher') }, { value: 'master', label: t('shell.export.q.master') }]} /> : null} />
      </Group>
    </>
  );
}

export function Models() {
  const t = useT();
  const [packs, setPacks] = React.useState<ModelPack[] | null>(null);
  const [trouble, setTrouble] = React.useState('');
  const [removing, setRemoving] = React.useState<ModelPack | null>(null);
  const load = React.useCallback(() => call('models_list').then(setPacks, (e) => setTrouble(err(e))), []);
  React.useEffect(() => {
    void load();
    return on('model:progress', (p: ModelProgress) => {
      setPacks((all) => all?.map((x) => (x.id === p.id ? { ...x, job: p.phase === 'done' || p.phase === 'cancelled' || p.phase === 'failed' ? undefined : p } : x)) ?? all);
      if (p.phase === 'done' || p.phase === 'cancelled') void load();
      if (p.phase === 'failed') setTrouble(p.error ?? t('settings.models.failed'));
    });
  }, [load, t]);
  const act = (f: Promise<unknown>) => { setTrouble(''); void f.then(load, (e) => setTrouble(err(e))); };
  const used = packs?.reduce((n, p) => n + p.sizeOnDisk, 0) ?? 0;
  const [over, setOver] = React.useState('');
  const [dropped, setDropped] = React.useState<{ id: string; paths: string[]; n: number } | null>(null);
  React.useEffect(() => {
    if (!inTauri) return;
    const rowAt = (x: number, y: number) => (document.elementFromPoint(x / dropScale(), y / dropScale())?.closest('[data-pack]') as HTMLElement | null)?.dataset.pack ?? '';
    const un = getCurrentWebview().onDragDropEvent((e) => {
      const d = e.payload;
      if (d.type === 'over') setOver(rowAt(d.position.x, d.position.y));
      else if (d.type === 'drop') {
        setOver('');
        const id = rowAt(d.position.x, d.position.y);
        if (id) setDropped((o) => ({ id, paths: d.paths, n: (o?.n ?? 0) + 1 })); else setTrouble(t('settings.models.dropHere'));
      } else setOver('');
    });
    return () => { void un.then((f) => f()); };
  }, [t]);
  return (
    <>
      <p className="m-0 mb-2 text-muted">{t('settings.models.intro')}</p>
      <p className="m-0 mb-4 text-cap text-faint">{t('settings.models.fromFileNote')}</p>
      <Failed text={trouble} />
      <Group note={packs ? t('settings.models.total', { size: bytes(used) }) : undefined}>
        {!packs ? <Item title={t('settings.models.loading')} /> : packs.map((p) => (
          <PackRow key={p.id} p={p} over={over === p.id} dropped={dropped?.id === p.id ? dropped : null} onAct={act} onRemove={() => setRemoving(p)} onDone={() => void load()} />
        ))}
      </Group>
      {removing ? (
        <Dialog title={t('settings.models.removeTitle', { name: removing.name })} onClose={() => setRemoving(null)} className="w-[400px]">
          <p className="m-0 p-4 text-muted">{t('settings.models.removeBody', { size: bytes(removing.sizeOnDisk), features: removing.features.join(t('settings.sep')) })}</p>
          <div className="flex justify-end gap-2 px-4 pb-4">
            <Btn onClick={() => setRemoving(null)}>{t('settings.cancel')}</Btn>
            <Btn tone="danger" onClick={() => { act(call('models_remove', { id: removing.id })); setRemoving(null); }}>{t('settings.delete')}</Btn>
          </div>
        </Dialog>
      ) : null}
    </>
  );
}

function PackRow({ p, over, dropped, onAct, onRemove, onDone }: { p: ModelPack; over: boolean; dropped: { paths: string[]; n: number } | null; onAct: (f: Promise<unknown>) => void; onRemove: () => void; onDone: () => void }) {
  const t = useT();
  const job = p.job, part = job && job.total ? job.downloaded / job.total : 0;
  const file = useFromFile(p, onDone, p.noUrl);
  const go = file.go;
  React.useEffect(() => { if (dropped) void go(dropped.paths); }, [dropped?.n]); // eslint-disable-line react-hooks/exhaustive-deps
  const canDownload = p.status !== 'installed' && !p.noUrl;
  return (
    <div data-pack={p.id} className={over ? 'rounded-lg outline-2 -outline-offset-2 outline-accent' : undefined}>
      <Item
        title={<>{p.name}{p.status === 'installed' ? <Badge tone="ok">{t('settings.models.downloaded')}</Badge> : p.status === 'outdated' ? <Badge tone="warn">{t('settings.models.outdated')}</Badge> : null}</>}
        desc={t('settings.models.desc', { about: p.description, features: p.features.join(t('settings.sep')), size: p.status === 'missing' ? (p.noUrl ? t('settings.models.fileTotal', { size: bytes(p.downloadSize) }) : t('settings.models.toDownload', { size: bytes(p.downloadSize) })) : t('settings.models.onDisk', { size: bytes(p.sizeOnDisk) }) })}
        right={job ? <Btn onClick={() => onAct(call('models_cancel', { id: p.id }))}>{t('settings.models.pause')}</Btn> : (
          <>
            {canDownload ? <Btn tone="primary" onClick={() => onAct(call('models_download', { id: p.id }))}>{t(p.status === 'outdated' ? 'settings.models.update' : 'settings.models.download')}</Btn> : null}
            {p.status !== 'installed' || needsFiles(p) ? file.button : null}
            {p.status !== 'missing' ? <Btn tone="quiet" aria-label={t('settings.models.removeLabel', { name: p.name })} title={t('settings.delete')} onClick={onRemove}><Trash2 size={14} aria-hidden /></Btn> : null}
          </>
        )}>
        {job ? (
          <div className="mt-2.5 flex items-center gap-3">
            <div className="yx-blade flex-1" data-part="" style={{ '--yx-part': part } as React.CSSProperties} role="progressbar" aria-label={t('settings.models.progressLabel', { name: p.name })} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(part * 100)} />
            <span className="w-60 shrink-0 text-right text-cap text-muted tabular-nums">
              {job.phase === 'verifying' ? t('settings.models.verifying') : job.phase === 'extracting' ? t('settings.models.extracting') : t(job.etaSec != null ? 'settings.models.progressEta' : 'settings.models.progress', { pct: Math.round(part * 100), speed: bytes(job.speedBps), eta: job.etaSec != null ? eta(job.etaSec) : '' })}
            </span>
          </div>
        ) : file.note}
      </Item>
    </div>
  );
}

const input = 'h-8 w-full rounded-md border border-transparent bg-well px-2.5 text-body text-fg outline-none placeholder:text-faint focus:border-accent';

export function AiKeys() {
  const t = useT();
  const { s, patch, trouble } = useSettings();
  const [key, setKey] = React.useState('');
  const [model, setModel] = React.useState('');
  const [base, setBase] = React.useState('');
  const [busy, setBusy] = React.useState(false);
  const [result, setResult] = React.useState<{ ok?: boolean; message: string } | null>(null);
  React.useEffect(() => {
    setModel(s?.ai.model ?? '');
    setBase(s?.ai.baseUrl ?? '');
    setKey('');
  }, [s?.ai.model, s?.ai.baseUrl]);
  if (!s) return <Failed text={trouble} />;
  const { savedKey, canSave, canAllow, patch: changes } = modelSettings(s.ai, base, model, key);
  const save = async (test: boolean) => {
    if (busy || !canSave) return;
    setBusy(true);
    setResult(null);
    try {
      if (!await patch({ ai: changes })) return;
      setKey('');
      if (test) {
        setResult({ message: t('settings.ai.testing') });
        setResult(await call('ai_test'));
      } else setResult({ ok: true, message: t('settings.ai.saved') });
    } catch (e) { setResult({ ok: false, message: err(e) }); }
    finally { setBusy(false); }
  };
  const update = async (ai: NonNullable<Parameters<typeof patch>[0]['ai']>) => {
    setBusy(true);
    setResult(null);
    if (await patch({ ai }) && ai.keys) setKey('');
    setBusy(false);
  };
  return (
    <>
      <p className="m-0 mb-4 text-muted">{t('settings.ai.intro')}</p>
      <Failed text={trouble} />
      <form onSubmit={(e) => { e.preventDefault(); void save(false); }}>
        <fieldset disabled={busy} className="m-0 min-w-0 border-0 p-0">
          <Group>
            <Item title={t('settings.ai.baseUrl')} desc={t('settings.ai.baseUrlDesc')}>
              <input type="url" required autoComplete="off" spellCheck={false} value={base}
                onChange={(e) => { setBase(e.target.value); setKey(''); setResult(null); }}
                placeholder="https://…/v1" aria-label={t('settings.ai.baseUrl')} className={`${input} mt-2`} />
            </Item>
            <Item title={t('settings.ai.modelName')}>
              <input required spellCheck={false} value={model} onChange={(e) => { setModel(e.target.value); setResult(null); }}
                placeholder={t('settings.ai.modelNameHint')} aria-label={t('settings.ai.modelName')} className={`${input} mt-2`} />
            </Item>
            <Item title={<>{t('settings.ai.key')}{savedKey ? <Badge tone="ok">{t('settings.ai.keyFilled')}</Badge> : null}</>}>
              <div className="mt-2 flex gap-2">
                <input type="password" autoComplete="off" required={!savedKey} value={key} onChange={(e) => { setKey(e.target.value); setResult(null); }}
                  placeholder={t(savedKey ? 'settings.ai.keyHave' : 'settings.ai.keyHint')} aria-label={t('settings.ai.key')} className={input} />
                {savedKey ? <Btn tone="quiet" onClick={() => void update({ keys: { custom: null }, vision: false })}>{t('settings.ai.keyDelete')}</Btn> : null}
              </div>
            </Item>
          </Group>
          <div className="mb-5 flex flex-wrap items-center justify-end gap-3">
            {result ? <span role="status" className={`mr-auto text-cap ${result.ok === undefined ? 'text-muted' : result.ok ? 'text-ok' : 'text-err-text'}`}>{result.message}</span> : null}
            <Btn disabled={!canSave} onClick={(e) => { if (e.currentTarget.form?.reportValidity()) void save(true); }}>{t('settings.ai.saveTest')}</Btn>
            <Btn tone="primary" type="submit" disabled={!canSave}>{t('settings.ai.save')}</Btn>
          </div>
          <Group title={t('settings.ai.vision')} note={!canAllow ? t('settings.ai.saveFirst') : undefined}>
            <Item title={t('settings.ai.consent')} desc={t('settings.ai.privacy')} right={(
              <fieldset disabled={!canAllow && !s.ai.vision} className="m-0 flex border-0 p-0 disabled:opacity-50">
                <Switch label={t('settings.ai.consent')} on={s.ai.vision === true} onChange={(vision) => void update(vision ? { vision, baseUrl: s.ai.baseUrl, model: s.ai.model } : { vision })} />
              </fieldset>
            )} />
          </Group>
        </fieldset>
      </form>
      <CloneVoice s={s} patch={patch} />
    </>
  );
}

function CloneVoice({ s, patch }: { s: Settings; patch: ReturnType<typeof useSettings>['patch'] }) {
  const t = useT();
  const cv = s.localVoice ?? {};
  const [pending, setPending] = React.useState(false);
  const save = async (localVoice: NonNullable<Parameters<typeof patch>[0]['localVoice']>) => {
    if (pending) return;
    setPending(true);
    try { await patch({ localVoice }); } finally { setPending(false); }
  };
  const path = (k: 'home' | 'voices', v: string) => {
    if (v !== (cv[k] ?? '')) void save({ [k]: v || null });
  };
  const row = (k: 'home' | 'voices', title: string, hint: string) => (
    <Item title={title}>
      <div className="mt-2 flex gap-2">
        <input key={cv[k] ?? ''} defaultValue={cv[k] ?? ''} placeholder={hint} aria-label={title} className={input}
          onBlur={(e) => path(k, e.target.value.trim())} onKeyDown={(e) => { if (e.key === 'Enter') e.currentTarget.blur(); }} />
        <Btn onClick={() => void call('dialog_pick_folder').then((d) => { if (d) path(k, d); })}><FolderOpen size={14} aria-hidden />{t('settings.clone.pick')}</Btn>
      </div>
    </Item>
  );
  return (
    <fieldset className="m-0 mt-5 min-w-0 border-0 p-0" disabled={pending} data-testid="clone-voice">
      <Group title={t('settings.clone.title')} note={t('settings.clone.note')}>
        {row('home', t('settings.clone.home'), t('settings.clone.homeHint'))}
        {row('voices', t('settings.clone.voices'), t('settings.clone.voicesHint'))}
        <Item title={t('settings.clone.enable')} desc={t('settings.clone.permission')} right={(
          <fieldset className="m-0 flex border-0 p-0 disabled:opacity-50" disabled={!cv.enabled && (!cv.home || !cv.voices)}>
            <Switch label={t('settings.clone.enable')} on={cv.enabled === true}
              onChange={(enabled) => void save(enabled ? { home: cv.home, voices: cv.voices, enabled } : { enabled })} />
          </fieldset>
        )} />
      </Group>
    </fieldset>
  );
}

function CopyBtn({ text, name }: { text: string; name: string }) {
  const t = useT();
  const [done, setDone] = React.useState<'' | 'ok' | 'bad'>('');
  React.useEffect(() => { if (!done) return; const h = setTimeout(() => setDone(''), 2000); return () => clearTimeout(h); }, [done]);
  return (
    <Btn onClick={async () => {
      try { await navigator.clipboard.writeText(text); setDone('ok'); }
      catch { setDone('bad'); }
    }}>
      {done === 'ok' ? <Check size={14} aria-hidden /> : <Copy size={14} aria-hidden />}<span aria-live="polite">{done ? t(done === 'ok' ? 'settings.connect.copied' : 'settings.connect.copyFailed') : t('settings.connect.copyLabel', { name })}</span>
    </Btn>
  );
}

export function Connect() {
  const t = useT();
  const [said, setSaid] = React.useState<Awaited<ReturnType<typeof call<'ai_clients_list'>>> | null>(null);
  const [trouble, setTrouble] = React.useState('');
  const load = React.useCallback(() => { void call('ai_clients_list').then((v) => { setSaid(v); setTrouble(''); }, (e) => setTrouble(err(e))); }, []);
  React.useEffect(() => { load(); addEventListener('focus', load); return () => removeEventListener('focus', load); }, [load]);
  if (!said) return trouble ? <Failed text={trouble} /> : <p className="m-0 text-muted">{t('settings.connect.looking')}</p>;
  const config = said.clients[0]?.config;
  return (
    <>
      <AiFoldersNotice />
      <Failed text={trouble} />
      {said.ready && config ? (
        <Group title={t('settings.connect.config')}>
          <Item title={t('settings.connect.intro')} right={<CopyBtn text={config} name={t('settings.connect.config')} />}>
            <pre tabIndex={0} aria-label={t('settings.connect.config')} className="m-0 mt-3 overflow-x-auto rounded-md bg-well p-3 font-[var(--font-num)] text-cap text-fg select-text">{config}</pre>
          </Item>
          <Item title={t('settings.connect.launcher')} desc={t('settings.connect.byHand')} right={<CopyBtn text={said.launcher} name={t('settings.connect.launcher')} />}>
            <p className="m-0 mt-2 text-cap select-text">{said.launcher}</p>
          </Item>
        </Group>
      ) : <Failed text={t('settings.connect.notReady')} />}
      <AiFolders />
    </>
  );
}

function Diagnostics() {
  const t = useT();
  const [state, setState] = React.useState<{ busy?: boolean; path?: string; bad?: string }>({});
  const go = async () => {
    setState({ busy: true });
    try { const path = await call('app_diagnose'); setState({ path }); void call('app_reveal', { path }); } catch (e) { setState({ bad: err(e) }); }
  };
  return (
    <div className="flex items-center gap-4 border-t border-line px-4 py-3">
      <div className="min-w-0 flex-1">
        <p className="m-0 text-body">{t('settings.about.diagnose')}</p>
        <p className="m-0 text-cap text-muted" role="status">{state.path ? t('settings.about.diagnosed', { path: state.path }) : state.bad ? <span className="text-err-text">{state.bad}</span> : t('settings.about.diagnoseDesc')}</p>
      </div>
      <Btn disabled={state.busy} onClick={() => void go()}>{state.busy ? <Loader2 size={14} aria-hidden className="animate-spin" /> : null}{t('settings.about.diagnose')}</Btn>
    </div>
  );
}

function Updates() {
  const t = useT();
  const [info, setInfo] = React.useState<UpdateInfo | null>(null);
  const [trouble, setTrouble] = React.useState('');
  const [busy, setBusy] = React.useState(false);
  const check = async () => { setBusy(true); setTrouble(''); try { setInfo(await call('app_check_update')); } catch (e) { setTrouble(err(e)); } setBusy(false); };
  return (
    <div className="flex flex-col gap-2 px-4 py-3" data-testid="updates">
      <div className="flex items-center gap-3">
        <Btn onClick={() => void check()} disabled={busy}>{busy ? t('settings.about.checking') : t('settings.about.checkUpdate')}</Btn>
        {info?.checked && !info.newer ? <span className="text-cap text-muted">{t('settings.about.latest', { current: info.current })}</span> : null}
      </div>
      {info && !info.checked ? <p className="m-0 text-cap text-muted">{t('settings.about.noUpdateUrl')}</p> : null}
      {info?.newer ? (
        <div className="flex flex-col gap-1">
          <p className="m-0 font-semibold">{t('settings.about.newer', { latest: info.latest ?? '', current: info.current })}</p>
          {info.notes ? <p className="m-0 text-cap text-muted">{info.notes}</p> : null}
          {info.url ? <div><Btn tone="primary" onClick={() => void call('app_open_url', { url: info.url! })}>{t('settings.about.goDownload')}</Btn></div> : null}
        </div>
      ) : null}
      <Failed text={trouble} />
    </div>
  );
}

export function About() {
  const t = useT();
  const [app, setApp] = React.useState<AppInfo | null>(null);
  const { toast } = useApp();
  React.useEffect(() => { call('app_info').then(setApp, (e) => toast(err(e), true)); }, [toast]);
  return (
    <div className="overflow-hidden rounded-lg bg-raised">
      <div className="flex items-center gap-3 border-b border-line px-4 py-5">
        <div className="grid size-12 place-items-center rounded-xl bg-brand-tile"><Logo size={30} className="text-on-scrim" /></div>
        <div>
          <strong className="text-sub font-semibold text-fg">{t('home.product')}</strong>
          <p className="m-0 mt-0.5 text-cap text-muted">{t('settings.about.version', { v: app?.version ?? '…' })}</p>
        </div>
      </div>
      <Updates />
      <Diagnostics />
    </div>
  );
}
