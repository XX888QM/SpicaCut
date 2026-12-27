import type { ClipRef } from '../editor';
import { t } from '../i18n/index.ts';

export function fmtTime(us: number): string {
  const cs = Math.floor((Math.abs(us) + 5_000) / 10_000);
  const m = Math.floor(cs / 6000), s = Math.floor(cs / 100) % 60, c = String(cs % 100).padStart(2, '0');
  return `${us < 0 ? '-' : ''}${m > 0 ? `${m}:${String(s).padStart(2, '0')}.${c}` : `${s}.${c}s`}`;
}
export const refLabel = (r: ClipRef) => t('chat.ref.label', { kind: r.kind, name: r.name, start: fmtTime(r.start), end: fmtTime(r.end) });
