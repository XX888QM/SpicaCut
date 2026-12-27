import type { Clip } from '../api/types.ts';
import en, { publishWords as enWords, contactLead as enContactLead } from '../i18n/en/publish.ts';
import zh, { publishWords as zhWords, contactLead as zhContactLead } from '../i18n/zh/publish.ts';
import { clipLen } from '../lib/ops.ts';
import { hasPrivateValue } from './publicText.ts';

export const publishPlatforms = ['douyin', 'xiaohongshu', 'channels'] as const;
export type PublishPlatform = (typeof publishPlatforms)[number];
const categories = ['mobility', 'food', 'tutorial', 'product', 'service', 'lifestyle'] as const;
export const publishCategories = ['auto', 'general', ...categories] as const;
type Category = (typeof publishCategories)[number];
type ActiveCategory = Exclude<Category, 'auto'>;
type Language = 'en' | 'zh';

type DraftClip = Pick<Clip, 'id' | 'start' | 'src_in' | 'src_out' | 'speed'> & {
  len?: unknown;
  disabled?: unknown;
  source: { type: string; text?: unknown; second?: unknown; params?: unknown };
};
type DraftTrack = { id?: string; kind?: string; hidden?: unknown; clips: readonly DraftClip[] };
export type PublishDraft = {
  name: string;
  tracks: readonly DraftTrack[];
  cover?: unknown;
  meta?: unknown;
};
type DraftText = { subject: string; lines: string[]; titles: string[]; category: string; skipped?: number };
type BrandText = { company: string; sellingPoints: string; scripts: string };
type Input = { subject: string; points: string; category: Category; brand?: BrandText };
export type PlatformCopy = { titleIndex: number; caption: string; tags: string; coverTitle: string; coverNote: string };
export type Publication = { subject: string; titles: string[]; category: ActiveCategory; platforms: Record<PublishPlatform, PlatformCopy> };

const privacyPatterns = [
  /(?:https?:\/\/|www\.|\b(?:t\.me|wa\.me)\/)\S+/iu,
  /(?<![\p{L}\p{N}_])(?:~\/|[a-z]:[\\/]|\\\\|\/[^/\s]+\/)\S+/iu,
  /[\p{L}\p{N}._%+-]+@[\p{L}\p{N}.-]+\.[\p{L}]{2,}/u,
  /(?:^|[^A-Za-z0-9])@[\p{L}\p{N}._-]+/u,
  enWords.contact,
  enWords.contactValue,
  zhWords.contact,
  zhWords.contactValue,
  zhWords.licensePlate,
  zhWords.spokenDigits,
];
const privateTemplateField = /(?:address|contact|email|mailbox|phone|mobile|passport|wechat|whatsapp|telegram|account|password|passcode|token|secret|api[_ -]?key|license[_ -]?plate|^qq$|^wx$|^person$)/i;
const templateHeadline = /^(?:title|headline|name|topic)$/i;

const normalize = (s: string) => s.normalize('NFKC').replace(/\p{Cf}/gu, '').trim();
const keyOf = (s: string) => normalize(s).toLowerCase().replace(/[^\p{L}\p{N}]/gu, '');
const record = (value: unknown): Record<string, unknown> => value && typeof value === 'object' ? value as Record<string, unknown> : {};
const stringOf = (value: unknown) => typeof value === 'string' ? value : '';

function unique(items: readonly string[]) {
  const seen = new Set<string>();
  return items.filter((item) => {
    const key = keyOf(item);
    if (!key || seen.has(key)) return false;
    seen.add(key);
    return true;
  });
}

const date = /(?:19|20)\d\d[-./](?:1[0-2]|0?[1-9])[-./](?:3[01]|[12]\d|0?[1-9])/g;
const maskNumbers = (text: string) => text.replace(/\p{Nd}(?:[\s().·・•\p{Pd}]*\p{Nd}){6,}/gu,
  run => (run.replace(date, '').match(/\p{Nd}/gu)?.length ?? 0) < 7 ? run : run.replace(/\p{Nd}/gu, '*'));
const isPrivate = (text: string) => privacyPatterns.some((pattern) => pattern.test(text));

function screen(items: readonly string[]) {
  const rows: { line: string; checked: string; blocked: boolean }[] = [];
  let skipped = 0;
  const parts = items.filter(item => normalize(item));
  const paragraphs = parts.map(item => item.split(/[\r\n]+/u));
  const masked = maskNumbers(paragraphs.map(ps => ps.map(normalize).join('\n')).join('\r')).split('\r');
  let continuation = false;
  for (const [i, item] of parts.entries()) {
    const next = parts[i + 1];
    const hasSecret = hasPrivateValue(item);
    const blockedItem = continuation || hasSecret;
    continuation = !!next && !hasSecret && !hasPrivateValue(next) && hasPrivateValue(item + ' ' + next);
    if (continuation || blockedItem) { skipped++; continue; }
    const checkedRows = masked[i]!.split('\n');
    for (const [index, paragraph] of paragraphs[i]!.entries()) {
      const checkedParagraph = normalize(paragraph);
      const blocked = checkedRows[index] !== checkedParagraph || isPrivate(checkedParagraph);
      for (const raw of paragraph.split(/[;\uFF1B]+|(?<=[!?\u3002\uFF01\uFF1F])\s*|(?<=\.)\s+/u)) {
        const line = raw.replace(/\p{Cf}/gu, '').replace(/\s+/g, ' ').trim();
        if (!line) continue;
        const checked = normalize(line).replace(/[.!?\u3002\uFF01\uFF1F]+$/u, '').trimEnd();
        rows.push({ line, checked, blocked });
      }
    }
  }
  for (const [i, row] of rows.entries()) {
    const next = rows[i + 1];
    if (next && (enContactLead.test(row.checked) || zhContactLead.test(row.checked)) && isPrivate(row.checked + ' ' + next.checked)) {
      row.blocked = next.blocked = true;
    }
  }
  skipped += rows.filter(row => row.blocked).length;
  return { lines: unique(rows.filter(row => !row.blocked && /\p{L}/u.test(row.line)).map(row => row.line)), skipped };
}

export function safeLines(items: readonly string[]): string[] {
  return screen(items).lines;
}

export function privacyKind(text: string): 'secret' | 'contact' | null {
  if (hasPrivateValue(text)) return 'secret';
  return screen([text]).skipped ? 'contact' : null;
}

export function skippedCount(draft: DraftText, input: Input): number {
  const notes = screen([input.points]);
  return notes.skipped + screen([input.brand?.sellingPoints ?? '', input.brand?.scripts ?? '']).skipped
    + (notes.lines.length ? 0 : draft.skipped ?? 0);
}

function visibleText(tracks: readonly DraftTrack[]) {
  let end = 0;
  for (const track of tracks) {
    if (track.kind === 'caption') continue;
    for (const clip of track.clips) {
      if (clip.source.type === 'cue') continue;
      const len = clipLen(clip);
      if (Number.isFinite(len) && len > 0) end = Math.max(end, clip.start + len);
    }
  }
  const items: { at: number; title: boolean; text: string }[] = [];
  for (const track of tracks) {
    if (track.hidden || track.id?.startsWith('yx-brand-') || track.id === 'shop') continue;
    for (const clip of track.clips) {
      if (clip.disabled || (clip.start >= end && (track.kind === 'caption' || clip.source.type === 'cue'))) continue;
      const { source } = clip;
      const fields = record(source);
      if (source.type === 'text' || source.type === 'cue') {
        const text = stringOf(fields.text) || stringOf(fields.second);
        if (text) items.push({ at: clip.start, title: source.type === 'text', text });
      } else if (source.type === 'template') {
        const fill = record(record(fields.params).fill);
        for (const [key, value] of Object.entries(record(fill.texts))) {
          if (typeof value === 'string' && !privateTemplateField.test(key)) items.push({ at: clip.start, title: templateHeadline.test(key), text: value });
        }
      }
    }
  }
  return items.sort((a, b) => a.at - b.at);
}

export function readPublishDraft(draft: PublishDraft): DraftText {
  const items = visibleText(draft.tracks);
  const cover = record(draft.cover);
  const meta = record(draft.meta);
  const designs = Array.isArray(cover.designs) ? cover.designs : [];
  const index = typeof cover.main === 'number' && Number.isInteger(cover.main) ? Math.max(0, Math.min(cover.main, designs.length - 1)) : 0;
  const design = record(designs[index]);
  const layers = Array.isArray(design.layers) ? design.layers : [];
  const coverText = layers.map((layer: unknown) => {
    const source = record(record(layer).source);
    return source.type === 'text' ? stringOf(source.text) : '';
  });
  const name = draft.name.trim();
  const titleName = enWords.defaults.test(name) || zhWords.defaults.test(name) || /[\\/]|\.(?:mov|mp4|mkv|mp3|srt|ass|png|jpg|jpeg|json|vtt)$/i.test(name) ? '' : name;
  const visibleCover = designs.length ? coverText : [stringOf(cover.text)];
  const [subject = ''] = safeLines([stringOf(meta.topic), ...visibleCover, titleName]);
  const { lines, skipped } = screen(items.map((item) => item.text));
  const titles = new Set(safeLines(items.filter((item) => item.title).map((item) => item.text)));
  return { subject, lines, skipped, titles: lines.filter((line) => titles.has(line)), category: safeLines([stringOf(meta.category)])[0] ?? '' };
}

function compact(text: string, max: number) {
  const cleaned = text.replace(/^[\s#]+|[\s.!?;:,\u2026\u3002\uFF01\uFF1F\uFF1B\uFF1A\uFF0C]+$/gu, '');
  const chars = Array.from(cleaned);
  if (chars.length <= max) return cleaned;
  const clipped = chars.slice(0, max).join('');
  return (/\p{Script=Han}/u.test(clipped) ? clipped : clipped.replace(/\s+\S*$/u, '') || clipped) + '\u2026';
}

function inferCategory(subject: string, details: string[]): ActiveCategory {
  let best: ActiveCategory = 'general';
  let bestScore = 0;
  for (const category of categories) {
    const matches = (value: string) => enWords.categories[category].test(value) || zhWords.categories[category].test(value);
    const score = Number(matches(subject)) * 3 + details.filter(matches).length;
    if (score > bestScore) {
      best = category;
      bestScore = score;
    }
  }
  return best;
}

const tagText = (text: string) => text.trim().replace(/\s+([\p{L}\p{N}])/gu, (_, first: string) => first.toUpperCase()).replace(/[^\p{L}\p{N}_]/gu, '');
function topics(forced: readonly string[], candidates: readonly string[]) {
  const kept = candidates.flatMap((s) => Array.from(s.matchAll(/(?:^|\s)#([\p{L}\p{N}_]+)/gu), (match) => match[1] ?? ''));
  return unique([...forced, ...kept].map(tagText))
    .filter((tag) => Array.from(tag).length <= 28 && /\p{L}/u.test(tag))
    .slice(0, 6)
    .map((tag) => '#' + tag).join(' ');
}

export function publicationFacts(draft: DraftText, input: Input) {
  const brand = safeLines([input.brand?.company ?? ''])[0] ?? '';
  const notes = safeLines([input.points]);
  const brandPoints = safeLines([input.brand?.sellingPoints ?? '', input.brand?.scripts ?? '']);
  const subject = compact(safeLines([input.subject])[0] || draft.subject || draft.titles[0] || notes[0] || draft.lines[0] || brand || brandPoints[0] || '', 48);
  if (!subject) return null;

  const points = unique([...notes, ...brandPoints, ...(notes.length ? [] : draft.lines)])
    .filter((line) => Array.from(line).length <= 180 && keyOf(line) !== keyOf(subject));
  const category = input.category === 'auto'
    ? inferCategory(subject, [draft.category, ...points.slice(0, 14)])
    : input.category;
  return { subject, points, notes, category, brand };
}

export function generatePublication(draft: DraftText, input: Input, lang: Language): Publication | null {
  const strings = lang === 'zh' ? zh : en;
  function say(key: keyof typeof zh, params: Record<string, string>) {
    return strings[key].replace(/\{(\w+)\}/g, (_, field: string) => params[field] ?? '');
  }
  const facts = publicationFacts(draft, input);
  if (!facts) return null;
  const { subject, points, notes, category, brand } = facts;
  const detail = points.find((s) => Array.from(s).length <= 40);
  const context = { topic: subject, angle: strings[`publish.angle.${category}`], point: compact(detail ?? '', 34), brand };
  const titles = [
    say('publish.title.direct', context),
    say(detail ? 'publish.title.detail' : 'publish.title.detailEmpty', context),
    say('publish.title.question', context),
    say('publish.title.audience', context),
    say('publish.title.review', context),
  ];
  const categoryTags = category === 'general' ? [] : strings[`publish.tag.${category}`].split('|');
  const tags = topics([subject, brand, ...categoryTags], [...notes, ...points]);
  const caption = (parts: string[]) => [...parts, brand ? say('publish.credit', context) : ''].filter(Boolean).join('\n\n');
  const coverTitle = compact(subject, lang === 'zh' ? 18 : 34);
  const quick = points[0] ?? '';
  const notesList = points.slice(0, 4).map((s) => '- ' + s).join('\n');
  const recap = points.slice(0, 2).join(lang === 'zh' ? '\n' : ' ');
  const cover = (platform: PublishPlatform, text: string) => ({ coverTitle: text, coverNote: say(`publish.cover.${platform}`, { text }) });
  return { subject, titles, category, platforms: {
    douyin: { titleIndex: 0, caption: caption([say('publish.douyin.hook', context), quick, say('publish.douyin.end', context)]),
      tags, ...cover('douyin', coverTitle) },
    xiaohongshu: { titleIndex: 1, caption: caption([say(notesList ? 'publish.xiaohongshu.hook' : 'publish.xiaohongshu.hookEmpty', context),
      notesList, say('publish.xiaohongshu.end', context)]), tags, ...cover('xiaohongshu', detail ? compact(detail, lang === 'zh' ? 18 : 34) : coverTitle) },
    channels: { titleIndex: 3, caption: caption([say('publish.channels.hook', context), recap, say('publish.channels.end', context)]),
      tags, ...cover('channels', coverTitle) },
  } };
}

export function publicationText(copy: Publication, platform: PublishPlatform, lang: Language) {
  const strings = lang === 'zh' ? zh : en;
  const { titleIndex, caption, tags, coverTitle, coverNote } = copy.platforms[platform];
  return [copy.titles[titleIndex], caption, tags, coverTitle.trim() && strings['publish.coverTitle'] + '\n' + coverTitle,
    coverNote.trim() && strings['publish.coverNote'] + '\n' + coverNote].map((value) => value?.trim()).filter(Boolean).join('\n\n');
}

export type Written = { titles: string[]; platforms: Record<PublishPlatform, { caption: string; tags: string[]; coverTitle: string }> };

export function mergeWritten(base: Publication, fresh: Written, lang: Language): Publication {
  const strings = lang === 'zh' ? zh : en;
  const platforms = { ...base.platforms };
  for (const key of publishPlatforms) {
    const w = fresh.platforms[key];
    platforms[key] = { ...base.platforms[key], caption: w.caption, tags: topics([], w.tags.map((t) => '#' + t)), coverTitle: w.coverTitle,
      coverNote: strings[`publish.cover.${key}`].replace('{text}', w.coverTitle) };
  }
  return { ...base, titles: fresh.titles, platforms };
}
