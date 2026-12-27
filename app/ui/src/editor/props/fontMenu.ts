import type { Font } from './fonts';

export interface FontRow extends Font {
  draftFile?: string;
  gone?: boolean;
}
export type GroupId = 'inDraft' | 'recent' | 'cjk' | 'latin';
export interface FontGroup { id: GroupId; rows: FontRow[] }

export function usedFonts(project: { tracks?: unknown; timelines?: unknown } | null | undefined): string[] {
  const out = new Set<string>();
  const walk = (v: unknown, key: string) => {
    if (Array.isArray(v)) { for (const x of v) walk(x, key); return; }
    if (!v || typeof v !== 'object') return;
    for (const [k, x] of Object.entries(v)) {
      if (k === 'font' && (key === 'style' || key === 'runs')) { if (typeof x === 'string' && x.trim()) out.add(x); }
      else if (k !== 'params') walk(x, k);
    }
  };
  walk(project?.tracks, 'tracks');
  walk(project?.timelines, 'timelines');
  return [...out];
}

export function matchScore(f: Pick<Font, 'family' | 'name'>, query: string): number {
  const q = query.trim().toLowerCase();
  if (!q) return 1;
  const one = (s: string) => {
    const n = s.toLowerCase();
    if (n === q) return 4;
    if (n.startsWith(q)) return 3;
    if (n.split(/[\s\-_]+/).some((w) => w.startsWith(q))) return 2;
    return n.includes(q) ? 1 : 0;
  };
  return Math.max(one(f.family), one(f.name));
}

export function fontMenu({ fonts, own, used, recent, query = '' }: {
   fonts: readonly Font[];
   own: readonly { family: string; file?: string }[];
   used: readonly string[];
   recent: readonly string[];
  query?: string;
}): FontGroup[] {
  const byFamily = new Map(fonts.map((f) => [f.family, f]));
  const ownOf = (family: string) => own.find((o) => o.family === family);
  const rowOf = (family: string): FontRow => {
    const f = byFamily.get(family), o = ownOf(family);
    if (o) return { ...(f ?? { family, name: family }), ...(o.file ? { draftFile: o.file } : {}) };
    return f ?? { family, name: family, gone: true };
  };
  const inDraft = [...new Set([...own.map((o) => o.family), ...used])].filter(Boolean).map(rowOf);
  const groups: FontGroup[] = [
    { id: 'inDraft', rows: inDraft },
    ...(query.trim() ? [] : [{ id: 'recent' as const, rows: recent.filter((f) => byFamily.has(f) || ownOf(f)).map(rowOf) }]),
    { id: 'cjk', rows: fonts.filter((f) => f.cjk !== false) },
    { id: 'latin', rows: fonts.filter((f) => f.cjk === false) },
  ];
  return groups
    .map((g) => {
      if (!query.trim()) return g;
      const scored = g.rows.map((row, i) => ({ row, i, s: matchScore(row, query) })).filter((x) => x.s > 0);
      return { ...g, rows: scored.sort((a, b) => b.s - a.s || a.i - b.i).map((x) => x.row) };
    })
    .filter((g) => g.rows.length > 0);
}

export const RECENT_MAX = 8;
export function pushRecent(list: readonly string[], family: string): string[] {
  return family ? [family, ...list.filter((f) => f !== family)].slice(0, RECENT_MAX) : [...list];
}

export function latest<T>(send: (v: T) => Promise<unknown>, first: T): (v: T) => void {
  let busy = false, last = first, next: { v: T } | null = null;
  const go = (v: T) => {
    if (v === last) return;
    busy = true;
    last = v;
    void send(v).catch(() => {}).finally(() => {
      busy = false;
      const n = next;
      next = null;
      if (n) go(n.v);
    });
  };
  return (v: T) => { if (busy) next = { v }; else go(v); };
}
