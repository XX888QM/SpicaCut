import { syntax } from '../i18n/zh/batch.ts';
import type { BrandProfile } from './brandKit.ts';

export type Template = 'car' | 'shop' | 'product';
export interface BatchSpec {
  name: string; paths: string[]; seconds: number; template: Template; keepFrame?: boolean;
  shop: string; contact: string; music: string; script: string; voice: boolean; voiceId: string;
  logo?: string; intro?: string; outro?: string; font?: string; color?: string; subtitleStyle?: string;
}
type Details = { name: string; price: string; features: string; code?: string; folder?: string };
type Media = { paths: string[]; source?: string };
export type BatchRow = Details & Media & { custom?: string; draft?: string; error?: string; review?: boolean; checkCopy?: boolean };
export const emptyRow = (): BatchRow => ({ name: '', price: '', features: '', paths: [] });
export const fileName = (path: string) => path.split(/[\\/]/).at(-1) ?? '';
export const isVisual = (p: string) => /\.(?:mp4|mov|m4v|mkv|avi|webm|mts|m2ts|ogv|jpe?g|png|heic|webp|gif|bmp|tiff|avif|svg)$/i.test(p);

function numeral(s?: string): number | undefined {
  if (!s) return;
  if (/^\d+$/.test(s)) return Number.isSafeInteger(Number(s)) ? Number(s) : undefined;
  let n = 0, unit: number | undefined;
  for (const c of s.replaceAll(syntax.two, syntax.digits[2]!)) {
    if (c === syntax.ten || c === syntax.hundred) {
      n += (unit ?? 1) * (c === syntax.ten ? 10 : 100);
      unit = undefined;
    } else {
      unit = syntax.digits.indexOf(c);
      if (unit < 0) return;
    }
  }
  return n + (unit ?? 0);
}

export function isBatchRequest(input: string) {
  const text = input.normalize('NFKC').trim();
  if (text.length > 1000 || !syntax.intent.test(text)) return false;
  const count = parseBatchInstruction(text).count;
  return count !== undefined && count >= 2 && count <= 100;
}

export function parseBatchInstruction(input: string) {
  const text = input.normalize('NFKC').replace(/\s+/g, '');
  const count = numeral([...text.matchAll(syntax.count)].at(-1)?.[1]);
  const template: Template = syntax.product.test(text) ? 'product' : syntax.store.test(text) ? 'shop' : 'car';
  const options = [...text.matchAll(syntax.option)];
  const enabled: Partial<Record<'shop' | 'price' | 'voice' | 'music', boolean>> = {};
  for (let i = 0; i < options.length;) {
    const begin = options[i]!.index;
    let j = i, end = begin + options[i]![0].length;
    while (options[j + 1] && syntax.joined.test(text.slice(end, options[j + 1]!.index))) {
      const next = options[++j]!;
      end = next.index + next[0].length;
    }
    const include = !syntax.omitBefore.test(text.slice(Math.max(0, begin - 16), begin)) && !syntax.omitAfter.test(text.slice(end));
    for (; i <= j; i++) {
      if (options[i]!.groups?.caption) enabled.voice = !include;
      for (const key of ['shop', 'price', 'voice', 'music'] as const) if (options[i]!.groups?.[key]) enabled[key] = include;
    }
  }
  return {
    count, seconds: numeral(syntax.seconds.exec(text)?.[1]), template,
    needShop: enabled.shop === true, needPrice: enabled.price === true,
    omitShop: enabled.shop === false, omitPrice: enabled.price === false,
    voice: enabled.voice ?? true, music: enabled.music ?? true,
    priceLast: !syntax.priceFirst.test(text), exportAll: syntax.exportAll.test(text),
    douyin: syntax.douyin.test(text),
  };
}

export function batchDetails(plan: ReturnType<typeof parseBatchInstruction>, shop: string, contact: string, price: string) {
  return {
    shop: plan.omitShop ? '' : shop.trim(),
    contact: plan.omitShop ? '' : contact.trim(),
    price: plan.omitPrice ? '' : price.trim(),
  };
}

const quoteText = (text: string) => text.normalize('NFKC').replace(/\s+/g, ' ').replace(syntax.measure, ' ');

export function quoteIssue(plan: ReturnType<typeof parseBatchInstruction>, price: string, body: string) {
  const amount = plan.omitPrice ? '' : price.normalize('NFKC').trim();
  if (plan.needPrice && !amount) return 'batch.needPrice';
  if (amount) {
    if (amount.length > 600 || /[\r\n\t]/.test(amount)) return 'batch.needUnit';
    const units = syntax.amount.exec(amount)?.slice(1).filter(Boolean);
    if (!units?.length || !syntax.currencies.some(currency => units.every(unit => currency.test(unit)))) return 'batch.needUnit';
  }
  if ((amount || plan.omitPrice) && syntax.quoted.test(quoteText(body))) return 'batch.duplicate';
  return '';
}

export function batchBrand(brand: BrandProfile | null, plan: ReturnType<typeof parseBatchInstruction>, row: BatchRow, shop: string) {
  const identity = !!brand && !plan.omitShop && !!shop.trim();
  const line = (text: string) => text.split('\n').map(s => s.trim()).find(s => {
    const normalized = quoteText(s);
    return s && !syntax.priced.test(normalized) && !syntax.quoted.test(normalized)
      && !(row.price.trim() && normalized.includes(row.price.trim()))
      && !(brand && shop.trim() !== brand.company && s.includes(brand.company));
  }) ?? '';
  const intro = identity ? line(brand.intro) : '';
  const outro = identity ? line(brand.outro) : '';
  const global = identity ? line(brand.sellingPoints) : '';
  const features = row.features.trim() || ([intro, outro].includes(global) ? '' : global);
  const closing = identity ? line(brand.scripts) : '';
  return {
    visual: brand ? { logo: identity ? brand.logo : '', intro, outro, font: brand.font, color: brand.color, subtitleStyle: brand.subtitleStyle } : {},
    features, closing: [intro, outro, features].includes(closing) ? '' : closing,
  };
}

export function resolveBatchVoice(selected: string, voices: { id: string }[] | null) {
  const requested = selected.startsWith('say:') ? selected : '';
  const voiceId = requested && voices?.some(v => 'say:' + v.id === requested) ? requested : '';
  return {
    voiceId, voice: !!selected, fallback: !!requested && !!voices?.length && !voiceId,
    issue: !selected ? '' : !voices ? 'common.loading' : !voices.length ? 'brand.noVoice' : '',
  } as const;
}

export function parseBatchTable(input: string): Details[] | null {
  const text = input.replace(/^\uFEFF/, '').replace(/\r\n?/g, '\n');
  if (!text.trim() || text.length > 1_000_000 || text.includes('\uFFFD')) return null;
  const sep = text.split('\n', 1)[0]!.includes('\t') ? '\t' : ',';
  const rows: string[][] = [];
  let row: string[] = [], cell = '', quoted = false, closed = false;
  for (let i = 0; i <= text.length; i++) {
    const ch = text[i] ?? '\n';
    if (quoted) {
      if (ch !== '"') cell += ch;
      else if (text[i + 1] === '"') { cell += ch; i++; }
      else { quoted = false; closed = true; }
    } else if (ch === sep || ch === '\n') {
      row.push(cell.trim()); cell = ''; closed = false;
      if (row.length > 5) return null;
      if (ch === '\n') {
        if (row.some(Boolean)) rows.push(row);
        if (rows.length > 101) return null;
        row = [];
      }
    } else if (closed) {
      if (!/\s/.test(ch)) return null;
    } else if (ch === '"' && !cell) quoted = true;
    else cell += ch;
  }
  if (quoted || !rows.length) return null;
  const first = rows[0]!;
  const columns = [syntax.name, syntax.money, syntax.points, syntax.code, syntax.folder].map(re => first.findIndex(c => re.test(c)));
  const found = columns.filter(n => n >= 0).length;
  const header = found >= 2;
  if (header ? found !== first.length || columns[0] === -1 : first.length !== 3) return null;
  if (header) rows.shift();
  if (!rows.length || rows.length > 100 || rows.some(r => r.length !== first.length)) return null;
  const [name, price, features, code, folder] = header ? columns : [0, 1, 2, -1, -1];
  return rows.map(r => ({
    name: r[name!]!, price: r[price!] ?? '', features: r[features!] ?? '',
    ...(r[code!] && { code: r[code!] }), ...(r[folder!] && { folder: r[folder!] }),
  }));
}

export function groupMedia(paths: string[], folder?: string) {
  const grouped = new Map<string, string[]>();
  const prefix = folder ? folder.replaceAll('\\', '/').replace(/\/+$/, '') + '/' : '';
  for (const path of paths.filter(isVisual).sort((a, b) => a.localeCompare(b, undefined, { numeric: true }))) {
    const normalized = path.replaceAll('\\', '/');
    if (folder && (!normalized.startsWith(prefix) || normalized.split('/').some(part => part.startsWith('.')))) continue;
    const key = folder ? normalized.slice(prefix.length).split('/')[0]! : path;
    const list = grouped.get(key) ?? [];
    list.push(path);
    grouped.set(key, list);
  }
  return [...grouped.values()];
}

const key = (value = '') => value.normalize('NFKC').trim().toLowerCase();
const stem = (path: string) => fileName(path).replace(/\.[^.]+$/, '');
export const mediaLabel = (row: Media) => [row.source, fileName(row.paths[0] ?? '')].filter(Boolean).join(' / ');

export function editBatchRow(row: BatchRow, patch: Partial<BatchRow>): BatchRow {
  const next = { ...row, error: undefined, ...patch };
  if ('custom' in patch) next.checkCopy = false;
  else if (row.custom && ('name' in patch || 'price' in patch || 'features' in patch)) next.checkCopy = true;
  if (patch.paths) {
    next.source = undefined;
    if (row.review !== undefined || row.paths.length) next.review = true;
  }
  return next;
}

function matchGroups(groups: (Media & Partial<BatchRow>)[], table: Details[]) {
  const parents = groups.map(g => g.paths[0]?.split(/[\\/]/).at(-2));
  const keys = groups.map((group, i) => {
    if (group.draft) return [key(group.folder || group.code || group.name)];
    const labels = group.source ? [group.source] : [stem(group.paths[0] ?? '')];
    const parent = parents[i];
    if (!group.source && parent && parents.indexOf(parent) === parents.lastIndexOf(parent)) labels.push(parent);
    return labels.map(key).filter(Boolean);
  });
  const hits = table.map(({ folder, code, name }) => {
    const id = key(code), label = key(folder || name);
    const exact = keys.flatMap((names, i) => {
      const row = groups[i]!;
      const byName = !folder && !id && !row.review && label && key(row.name) === label;
      return names.includes(label) || byName ? [i] : [];
    });
    if (!id) return exact;
    const byCode = keys.flatMap((names, i) => names.some(n =>
      n === id || n.startsWith(id + '-') || n.startsWith(id + '_') || n.startsWith(id + ' ')) ? [i] : []);
    if (folder) return byCode.some(i => !exact.includes(i)) ? [] : exact;
    return byCode;
  });
  const matches = new Map<number, number>();
  hits.forEach((positions, j) => {
    const i = positions[0];
    if (positions.length === 1 && i !== undefined && hits.filter(set => set.includes(i)).length === 1) matches.set(i, j);
  });
  return matches;
}

export function fillMedia(rows: BatchRow[], groups: string[][], folder?: string): BatchRow[] {
  const media = groups.map(paths => {
    const path = paths[0] ?? '';
    const parts = folder && path.slice(folder.replace(/[\\/]+$/, '').length + 1).split(/[\\/]/);
    return { paths, source: parts && parts.length > 1 ? parts[0] : folder ? stem(path) : undefined };
  });
  const matches = matchGroups(media, rows);
  const result = rows.slice();
  for (const [i, j] of matches) {
    const row = rows[j]!;
    if (row.draft || row.paths.length) matches.delete(i);
    else result[j] = { ...row, ...media[i]!, review: row.review ?? false, error: undefined };
  }
  const remaining = media.filter((_, i) => !matches.has(i));
  const imported = rows.some(row => row.review !== undefined);
  for (let i = 0; remaining.length; i++) {
    const row = result[i] ?? emptyRow();
    if (row.draft || row.paths.length) continue;
    const review = imported || !!(row.name || row.price || row.custom);
    result[i] = { ...row, ...remaining.shift()!, review: review || undefined, error: undefined };
  }
  return result;
}

export function fillDetails(rows: BatchRow[], table: Details[]): BatchRow[] {
  const matches = matchGroups(rows, table);
  const used = new Set(matches.values());
  const remaining = table.filter((_, i) => !used.has(i));
  const result = rows.map((row, i) => {
    if (row.draft) return row;
    const index = matches.get(i);
    const details = index === undefined ? remaining.shift() : table[index];
    const same = details && (['name', 'price', 'features', 'code', 'folder'] as const).every(k => details[k] === row[k]);
    return { ...emptyRow(), ...details, paths: row.paths, source: row.source, review: row.review || (!!row.paths.length && index === undefined),
      custom: same ? row.custom : undefined, checkCopy: same ? row.checkCopy : undefined, error: same ? row.error : undefined };
  });
  for (const details of remaining) result.push({ ...emptyRow(), ...details, review: false });
  return result;
}

export function confirmMedia(rows: BatchRow[], selected: number, source: number): BatchRow[] {
  const row = rows[selected], other = rows[source];
  if (!row || !other?.paths.length || row.draft || other.draft) return rows;
  const result = rows.slice();
  result[source] = { ...other, paths: row.paths, source: row.source, review: true, error: undefined };
  result[selected] = { ...row, paths: other.paths, source: other.source, review: false, error: undefined };
  return result;
}

export function batchQueue(rows: BatchRow[]) {
  const pending = rows.flatMap((r, i) => r.draft ? [] : [i]);
  return pending.length === rows.length ? pending.slice(0, 1) : pending;
}

export function withQuote(body: string, quote: string, last: boolean) {
  return (last ? [body, quote] : [quote, body]).map(s => s.trim()).filter(Boolean).join('\n');
}
