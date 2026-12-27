import { t, type Key } from '../i18n/index.ts';

export type MakeKind = 'koubo' | 'product' | 'promo';
const words = (name: Key, hint: Key) => ({ get name() { return t(name); }, get hint() { return t(hint); } });
export const FIELDS: Record<MakeKind, { id: string; name: string; hint: string; must?: boolean; lines?: boolean }[]> = {
  koubo: [
    { id: 'title', ...words('talk.make.title', 'talk.make.titleHint') },
    { id: 'brand', ...words('talk.make.brand', 'talk.make.brandHint') },
  ],
  product: [
    { id: 'name', ...words('talk.make.name', 'talk.make.nameHint'), must: true },
    { id: 'points', ...words('talk.make.points', 'talk.make.pointsHint'), lines: true },
    { id: 'price', ...words('talk.make.price', 'talk.make.priceHint') },
    { id: 'cta', ...words('talk.make.cta', 'talk.make.ctaHint') },
    { id: 'brand', ...words('talk.make.brand', 'talk.make.optional') },
  ],
  promo: [
    { id: 'title', ...words('talk.make.promoTitle', 'talk.make.promoTitleHint'), must: true },
    { id: 'offers', ...words('talk.make.offers', 'talk.make.offersHint'), lines: true },
    { id: 'now', ...words('talk.make.now', 'talk.make.optional') },
    { id: 'was', ...words('talk.make.was', 'talk.make.optional') },
    { id: 'deadline', ...words('talk.make.deadline', 'talk.make.deadlineHint') },
    { id: 'brand', ...words('talk.make.brand', 'talk.make.optional') },
    { id: 'phone', ...words('talk.make.phone', 'talk.make.optional') },
  ],
};
export const MOST: Record<MakeKind, number> = { koubo: 99, product: 9, promo: 4 };

export const lacking = (kind: MakeKind, vals: Record<string, string>) => FIELDS[kind].find((f) => f.must && !vals[f.id]?.trim())?.name ?? '';

export function oneClickInput(kind: MakeKind, vals: Record<string, string>, files: string[], opts: { voice: boolean; music: boolean; shape?: 'portrait' | 'landscape' | null; mode?: 'replace' | 'append' | '' }): Record<string, unknown> {
  const fields: Record<string, unknown> = {};
  for (const f of FIELDS[kind]) {
    const v = vals[f.id]?.trim();
    if (v) fields[f.id] = f.lines ? v.split('\n').map((s) => s.trim()).filter(Boolean) : v;
  }
  if (!opts.music) fields.music = false;
  if (kind !== 'koubo' && !opts.voice) fields.voice = false;
  if (kind !== 'koubo' && opts.shape) fields.shape = opts.shape;
  if (kind !== 'koubo' && opts.mode) fields.mode = opts.mode;
  return { kind, files, fields, ask: false };
}

const base = (p: string) => p.split(/[\\/]/).pop()!.replace(/\.[^.]{1,5}$/, '');
export function usedLine(kind: MakeKind, files: string[], data: { film?: { photos?: string[] } } | null, isVideo: (p: string) => boolean): string {
  if (!files.length) return '';
  const used = kind === 'koubo' ? files.filter(isVideo) : data?.film?.photos ?? files.slice(0, MOST[kind]);
  const left = files.filter((f) => !used.includes(f));
  const sep = t('talk.make.sep');
  return t('talk.make.used', { n: used.length, names: used.map(base).join(sep) || t('talk.make.none') }) + (left.length ? t('talk.make.unused', { n: left.length, names: left.map(base).join(sep) }) : '');
}
