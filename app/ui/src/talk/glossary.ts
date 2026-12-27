export interface GlossaryEntry { from: string; to: string }
const KEY = 'yx.captionGlossary';
export const TERM_LIMIT = 100;
export const GLOSSARY_LIMIT = 200;

function valid(entries: unknown): entries is GlossaryEntry[] {
  return Array.isArray(entries) && entries.length <= GLOSSARY_LIMIT && entries.every((e) =>
    typeof e?.from === 'string' && e.from.trim() && e.from.length <= TERM_LIMIT &&
    typeof e.to === 'string' && e.to.trim() && e.to.length <= TERM_LIMIT && e.from !== e.to) &&
    new Set(entries.map((e) => e.from)).size === entries.length;
}

export function readGlossary(): GlossaryEntry[] {
  const entries: unknown = JSON.parse(localStorage.getItem(KEY) ?? '[]');
  if (!valid(entries)) throw new Error(KEY);
  return entries;
}

export function saveGlossary(prev: GlossaryEntry[], next: GlossaryEntry[]) {
  if (!valid(next) || JSON.stringify(prev) !== JSON.stringify(readGlossary())) throw new Error(KEY);
  localStorage.setItem(KEY, JSON.stringify(next));
}

export function replacer(entries: GlossaryEntry[]) {
  const words = new Map(entries.filter((e) => e.from).map((e) => [e.from, e.to]));
  if (!words.size) return (text: string) => text;
  const keys = [...words.keys()].sort((a, b) => b.length - a.length);
  const re = new RegExp(keys.map((key) => key.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('|'), 'gu');
  return (text: string) => text.replace(re, (word) => words.get(word)!);
}

export const correctText = (text: string, entries: GlossaryEntry[]) => replacer(entries)(text);
