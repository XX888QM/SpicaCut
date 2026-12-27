import type { ProjectInfo } from '../api/types.ts';
import { currentLang, fmtDate, LOCALE, t } from '../i18n/index.ts';

export function duration(sec: number): string {
  const s = Math.max(0, Math.round(sec));
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), r = String(s % 60).padStart(2, '0');
  return h ? `${h}:${String(m).padStart(2, '0')}:${r}` : `${m}:${r}`;
}

export function when(ms: number, now = Date.now()): string {
  const diff = now - ms;
  if (diff < 60_000) return t('common.when.justNow');
  if (diff < 3600_000) return t('common.when.minutesAgo', { n: Math.floor(diff / 60_000) });
  const d = new Date(ms), n = new Date(now);
  const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const days = Math.round((day(n) - day(d)) / 86400_000);
  if (days === 0) return t('common.when.today', { time: `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}` });
  if (days === 1) return t('common.when.yesterday');
  return fmtDate(ms, d.getFullYear() === n.getFullYear() ? 'month-day' : 'day');
}

export function bytes(n: number): string {
  const kb = Math.round(n / 1024), mb = Math.round(n / 1024 ** 2);
  if (kb < 1024) return `${Math.max(1, kb)} KB`;
  if (mb < 1024) return `${mb} MB`;
  return `${(n / 1024 ** 3).toFixed(1)} GB`;
}

export function eta(sec: number): string {
  const s = Math.max(0, Math.round(sec));
  return s >= 60 ? t('common.eta.minSec', { m: Math.floor(s / 60), s: s % 60 }) : t('common.eta.sec', { s });
}

export const usDuration = (us = 0) => duration(us / 1_000_000);

export type DraftSort = 'updated' | 'created' | 'name';

export function pickDrafts<T extends ProjectInfo>(list: T[], search: string, sort: DraftSort): T[] {
  const q = search.trim().toLowerCase();
  const hit = q ? list.filter((d) => d.name.toLowerCase().includes(q)) : list.slice();
  if (sort === 'name') return hit.sort((a, b) => a.name.localeCompare(b.name, LOCALE[currentLang()]));
  const key = sort === 'created' ? 'createdAt' : 'modifiedAt';
  return hit.sort((a, b) => b[key] - a[key]);
}

export const RESOLUTIONS = { '480p': 480, '720p': 720, '1080p': 1080, '2k': 1440, '4k': 2160 } as const;
export type Resolution = keyof typeof RESOLUTIONS;

export function exportSizeOf(canvasW: number, canvasH: number, res: Resolution): { width: number; height: number } {
  const short = RESOLUTIONS[res], k = short / Math.min(canvasW, canvasH);
  const even = (n: number) => Math.max(2, Math.round(n / 2) * 2);
  return { width: even(canvasW * k), height: even(canvasH * k) };
}

export function exportBytes(o: { width: number; height: number; fps: number; codec: 'h264' | 'hevc' | 'prores422hq'; quality: 'normal' | 'high' | 'master'; audio?: boolean; alpha?: 'prores4444' | 'hevc_alpha' | 'vp9' | 'png' }, seconds: number): number {
  const px = (o.width * o.height) / (1080 * 1920);
  if (o.alpha === 'prores4444') return Math.round(((330 * px * (o.fps / 30) * 1.1 + 1.536) * 1e6 / 8) * seconds);
  if (o.alpha === 'png') return Math.round(4e6 * px * o.fps * seconds);
  if (!o.alpha && o.codec === 'prores422hq') return Math.round(((220 * px * (o.fps / 30) * 1.1 + 1.536) * 1e6 / 8) * seconds);
  const k = o.alpha === 'hevc_alpha' ? 0.8 : o.alpha === 'vp9' ? 0.7 : o.codec === 'hevc' ? 0.6 : 1;
  const mbps = 10 * px * (o.fps / 30) ** 0.6 * k * (o.quality === 'master' ? 2.8 : o.quality === 'high' ? 1.6 : 1) + (o.audio === false ? 0 : o.alpha === 'vp9' ? 0.16 : 0.192);
  return Math.round((mbps * 1e6 / 8) * seconds);
}
