import { currentLang } from '../../i18n/index.ts';

type Field = 'name' | 'about' | 'group_name' | 'label';
export function libName<T extends Partial<Record<Field | `${Field}_en`, string>>>(x: T, field: Field = 'name'): string {
  const en = currentLang() === 'en' ? x[`${field}_en`] : undefined;
  return en || x[field] || '';
}
export function enumLabel(p: { labels?: Record<string, string>; labels_en?: Record<string, string> } | undefined, v: string): string {
  return (currentLang() === 'en' ? p?.labels_en?.[v] : undefined) ?? p?.labels?.[v] ?? v;
}
