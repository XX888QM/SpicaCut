import type { AppInfo, MediaItem, Op, Project } from '../api/types.ts';
import { LIB } from '../editor/props/library.gen.ts';
import { paintColor } from '../editor/props/coreStyle.ts';
import { t } from '../i18n/index.ts';
import { hasPrivateValue } from './publicText.ts';
import { clipLen, STILL_LEN } from '../lib/ops.ts';

export const limits = {
  id: 64, company: 64, contact: 80, logo: 4096, music: 4096, intro: 80, outro: 80,
  font: 160, color: 7, subtitleStyle: 64, voiceId: 160, sellingPoints: 2000, scripts: 4000,
};
export type BrandProfile = Record<keyof typeof limits, string>;
export type BrandLibrary = { profiles: BrandProfile[]; active: string; hidden?: number };
const recovery = new WeakMap<BrandLibrary, { scope: string; raw: string; clean: BrandLibrary }>();

export function newBrand(): BrandProfile {
  return {
    id: crypto.randomUUID(), company: '', contact: '', logo: '', music: '', intro: '', outro: '',
    font: '', color: paintColor(undefined), subtitleStyle: 'outline', voiceId: '', sellingPoints: '', scripts: '',
  };
}

let scope = '';
type Call = typeof import('../api/index.ts').call;
let remote: Call | null = null;
const SETTING = 'brandLibrary';
const unsynced = () => scope + '.unsynced';
export function configureBrandScope({ edition, dataDir }: Pick<AppInfo, 'edition' | 'dataDir'>) {
  scope = dataDir ? 'yx.brands.v1.' + JSON.stringify([edition, dataDir]) : '';
}

function mirror(raw: string) {
  const call = remote;
  if (!call) return;
  try { localStorage.setItem(unsynced(), '1'); } catch {  }
  void call('settings_set', { patch: { ui: { [SETTING]: raw } } }).then(() => {
    try { if (localStorage.getItem(scope) === raw) localStorage.removeItem(unsynced()); } catch {  }
  }, () => {});
}

const wellFormed = (raw: unknown): raw is string => {
  try { return typeof raw === 'string' && Array.isArray(JSON.parse(raw).profiles); } catch { return false; }
};

export async function loadBrands(call: Call): Promise<void> {
  if (!scope) return;
  remote = call;
  try {
    const saved = (await call('settings_get')).ui?.[SETTING];
    const local = localStorage.getItem(scope);
    const pending = localStorage.getItem(unsynced()) !== null && wellFormed(local);
    if (wellFormed(saved) && !pending) {
      if (saved !== local) localStorage.setItem(scope, saved);
    } else if (wellFormed(local) && local !== saved) mirror(local);
  } catch {  }
}

export function brandFile(field: 'logo' | 'music', path: string) {
  const ext = field === 'logo' ? /\.(?:png|jpe?g|webp|heic|bmp|tiff|avif)$/i : /\.(?:mp3|wav|m4a|aac|flac|ogg|aiff?|caf|opus|oga|weba)$/i;
  return path.length <= limits[field] && /^(?:\/(?!\/)|[A-Za-z]:[\\/])/.test(path)
    && !/(?:^|[\\/])\.\.(?:[\\/]|$)|[\x00-\x1f]/.test(path) && ext.test(path);
}

function checkedProfile(data: BrandProfile, onPrivate?: () => void): BrandProfile {
  const result = {} as BrandProfile;
  for (const field of Object.keys(limits) as (keyof BrandProfile)[]) {
    const value = data?.[field];
    if (typeof value !== 'string' || value.length > limits[field] || /[\x00-\x08\x0b-\x1f]/.test(value)
      || (field !== 'sellingPoints' && field !== 'scripts' && value.includes('\n'))) throw new Error(t('brand.invalid'));
    if (hasPrivateValue(value)) {
      if (!onPrivate) throw new Error(t('brand.secret'));
      onPrivate();
      result[field] = field === 'company' ? t('brand.unnamed') : newBrand()[field];
      continue;
    }
    result[field] = field === 'logo' || field === 'music' ? value : value.trim();
  }
  if (!result.company) throw new Error(t('brand.required'));
  if (!/^[\w-]+$/.test(result.id) || !/^#[a-f0-9]{6}$/i.test(result.color)
    || (result.voiceId && !/^say:.+/.test(result.voiceId))
    || !LIB.caption_looks.some((look) => look.id === result.subtitleStyle)) throw new Error(t('brand.invalid'));
  for (const field of ['logo', 'music'] as const) {
    if (result[field] && !brandFile(field, result[field])) throw new Error(t(field === 'logo' ? 'brand.badLogo' : 'brand.badMusic'));
  }
  return result;
}

export function readBrands(): BrandLibrary | null {
  if (!scope) return null;
  try {
    const raw = localStorage.getItem(scope);
    if (raw === null) return { profiles: [], active: '' };
    const data = JSON.parse(raw);
    const ids = new Set(data.profiles.map((p: BrandProfile) => p.id));
    if (ids.size !== data.profiles.length || (data.active !== '' && !ids.has(data.active))) return null;
    const profiles: BrandProfile[] = [];
    const restored = data.profiles.map((p: BrandProfile) => {
      let hidden = false;
      const brand = checkedProfile(p, () => { hidden = true; });
      if (!hidden) profiles.push({ ...brand });
      return brand;
    });
    const active = profiles.some((p) => p.id === data.active) ? data.active : '';
    const library: BrandLibrary = { profiles, active };
    if (restored.length > profiles.length) {
      library.hidden = restored.length - profiles.length;
      recovery.set(library, { scope, raw, clean: { profiles: restored, active } });
    }
    return library;
  } catch { return null; }
}

export function getActiveBrand(): BrandProfile | null {
  const library = readBrands();
  return library?.profiles.find((p) => p.id === library.active) ?? null;
}

export function getSavedBrand(id?: string): BrandProfile | null {
  return id ? readBrands()?.profiles.find(p => p.id === id) ?? null : null;
}

function writeBrands(previous: BrandLibrary, library: BrandLibrary): BrandLibrary {
  if (previous.hidden || JSON.stringify(readBrands()) !== JSON.stringify(previous)) throw new Error(t('brand.stale'));
  return storeBrands(library);
}

function storeBrands(library: BrandLibrary): BrandLibrary {
  const raw = JSON.stringify(library);
  try { localStorage.setItem(scope, raw); }
  catch { throw new Error(t('brand.writeFailed')); }
  mirror(raw);
  return library;
}

export function clearPrivateFields(previous: BrandLibrary): BrandLibrary {
  const plan = recovery.get(previous);
  if (!plan || scope !== plan.scope) throw new Error(t('brand.stale'));
  let current: string | null;
  try { current = localStorage.getItem(scope); }
  catch { throw new Error(t('brand.readFailed')); }
  if (current !== plan.raw) throw new Error(t('brand.stale'));
  const saved = storeBrands(plan.clean);
  recovery.delete(previous);
  return saved;
}

export function saveBrand(previous: BrandLibrary, data: BrandProfile): BrandLibrary {
  const brand = checkedProfile(data);
  const profiles = [...previous.profiles];
  const i = profiles.findIndex((p) => p.id === brand.id);
  profiles[i < 0 ? profiles.length : i] = brand;
  return writeBrands(previous, { profiles, active: brand.id });
}

export function removeBrand(previous: BrandLibrary, id: string): BrandLibrary {
  const profiles = previous.profiles.filter((p) => p.id !== id);
  return writeBrands(previous, { profiles, active: previous.active === id ? '' : previous.active });
}

function brandDuration(p: Project) {
  let end = 0;
  for (const track of p.tracks) {
    if (track.kind === 'caption') continue;
    if (track.id.startsWith('yx-brand-') && track.clips.length) throw new Error(t('brand.already'));
    for (const clip of track.clips) end = Math.max(end, clip.start + clipLen(clip));
  }
  if (!Number.isSafeInteger(end) || end < 2) throw new Error(t('brand.empty'));
  return end;
}

export function brandOps(p: Project, profile: BrandProfile, assets: MediaItem[]): Op[] {
  const b = checkedProfile(profile);
  const end = brandDuration(p);
  const { width, height } = p.stage;
  const ops: Op[] = [];
  const track = (kind: 'text' | 'video' | 'audio', name: string) => {
    const id = 'yx-brand-' + crypto.randomUUID();
    ops.push({ op: 'add_track', kind, id, name });
    return id;
  };
  const style = { ...LIB.caption_looks.find((look) => look.id === b.subtitleStyle)!.style, fill: { solid: b.color }, font: b.font };
  const titles = track('text', t('brand.titles'));
  const tail = [b.outro, b.contact].filter(Boolean).join('\n');
  const len = Math.min(STILL_LEN, tail ? Math.floor(end / 2) : end);
  function title(text: string, start: number, duration: number, y: number) {
    const size = Math.max(1, Math.round(Math.min(width, height) * Math.min(0.057, 0.4 / Math.sqrt(text.length))));
    ops.push({ op: 'add_clip', track: titles, clip: {
      start, src_in: 0, src_out: duration, visual: { transform: { y } },
      source: { type: 'text', text, style: { ...style, size }, max_width: 0.82 },
    } });
  }
  title([b.company, b.intro].filter(Boolean).join('\n'), 0, len, -height * 0.19);
  if (tail) title(tail, end - len, len, height * 0.08);

  const asset = (path: string, kind: MediaItem['kind']) => assets.find((m) => !m.missing && m.kind === kind && (m.path === path || m.from === path));
  if (b.logo) {
    const logo = asset(b.logo, 'image');
    if (!logo) throw new Error(t('brand.badLogo'));
    ops.push({ op: 'add_clip', track: track('video', t('brand.logo')), clip: {
      start: 0, src_in: 0, src_out: end, source: { type: 'image', path: logo.path },
      visual: { transform: { scale_x: 0.13, scale_y: 0.13, x: width * 0.24, y: -height * 0.32 } },
    } });
  }
  if (b.music) {
    const music = asset(b.music, 'audio');
    if (!music?.duration || !Number.isSafeInteger(music.duration) || music.duration < 1) throw new Error(t('brand.badMusic'));
    const duration = Math.min(end, music.duration);
    ops.push({ op: 'add_clip', track: track('audio', t('brand.music')), clip: {
      start: 0, src_in: 0, src_out: duration, source: { type: 'audio', path: music.path, duration: music.duration },
      audio: { volume: 0.16, fade_in: 0, fade_out: Math.min(600000, Math.floor(duration / 2)) },
    } });
  }
  for (const tr of p.tracks) {
    if (tr.kind !== 'caption' || tr.locked) continue;
    const current = tr.caption_style as { text?: { size?: number } } | undefined;
    ops.push({ op: 'set_track', track: tr.id, path: '/caption_style/text', value: { ...style, size: current?.text?.size ?? 56 } });
  }
  return ops;
}

export async function applyBrand(id: string, profile: BrandProfile, call: typeof import('../api/index.ts').call): Promise<void> {
  const b = checkedProfile(profile);
  const snapshot = await call('project_snapshot', { id });
  brandDuration(snapshot.project);
  const paths = [b.logo, b.music].filter(Boolean);
  const assets = paths.length ? await call('media_import', { id, paths }) : [];
  if (assets.length) dispatchEvent(new Event('yx-media-changed'));
  const ops = brandOps(snapshot.project, b, assets);
  try { await call('edit_apply', { id, ops, expectedRevision: snapshot.revision }); }
  catch (e) {
    if ((e as { code?: string })?.code === 'stale') throw new Error(t('brand.changed'));
    throw new Error(t('brand.applyFailed'));
  }
}

export const brandShopName = () => getActiveBrand()?.company ?? '';
