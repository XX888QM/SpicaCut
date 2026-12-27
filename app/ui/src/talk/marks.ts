import { t } from '../i18n/index.ts';

export interface TalkPart { text: string; cut: boolean }
export interface TalkLine {
  line: number; at: number; end: number; text: string; heard?: string;
  parts: TalkPart[]; left: string; pause: number; pauseTo?: number;
  why: string[]; clues: string[]; rough: boolean; noisy: boolean;
}
export interface TalkScript {
  state: 'ready'; src: string; name: string; at: number;
  end: number; ranges: [number, number][]; planId: string; locked: boolean; lockedAudio: boolean;
  wordTicks?: { text: string; start: number }[];
  head: number; headNoisy: boolean; headTo?: number | null;
  unsure: { start: number; end: number; line: number; reason: string }[];
  length: number; cut: number; places: number;
  lines: TalkLine[];
  cuts: { line: number; kind: string; reason: string }[];
}
export type TalkView = TalkScript | { state: 'none'; src: string };
export interface Mark { line: number; kind: string; reason?: string; quote?: string; occurrence?: number; keep?: number; force?: boolean }

export const bare = (s: string) => s.replace(/[\s，。,.!！？?、：:；;“”"'…—-]/gu, '');
export const LONG = 0.8;
export const SQUEEZE = 0.7;

export function hits(text: string, q: string): number[] {
  const t = [...text], n = [...q].length, out: number[] = [];
  if (!n) return out;
  for (let i = 0; i + n <= t.length;) {
    if (t.slice(i, i + n).join('') === q) { out.push(i); i += n; } else i += 1;
  }
  return out;
}

export function marksOf(s: TalkScript): Mark[] {
  const out: Mark[] = [];
  if (s.headTo != null) out.push({ line: 0, kind: 'pause', reason: '开头空着', keep: s.headTo, ...(s.headNoisy ? { force: true } : {}) });
  for (const l of s.lines) {
    const cut = l.parts.filter((p) => p.cut && bare(p.text));
    if (cut.length) {
      const own = s.cuts.filter((c) => c.line === l.line && c.kind !== 'pause');
      const label = (i: number) => { const c = own.length === cut.length ? own[i] : own[0]; return { kind: c?.kind ?? 'aside', reason: c?.reason || l.why.join('；') || '手动划掉' }; };
      if (l.parts.every((p) => p.cut || !bare(p.text))) out.push({ line: l.line, ...label(0) });
      else {
        const text = bare(l.text);
        let off = 0, i = 0;
        for (const p of l.parts) {
          const q = bare(p.text);
          if (p.cut && q) {
            const at = hits(text, q);
            const n = at.indexOf(off);
            out.push({ line: l.line, quote: q, occurrence: n >= 0 ? n + 1 : Math.max(1, at.filter((x) => x <= off).length), ...label(i++) });
          }
          off += [...q].length;
        }
      }
    }
    if (l.pauseTo != null) out.push({ line: l.line, kind: 'pause', reason: '停顿太长', keep: l.pauseTo, ...(l.noisy ? { force: true } : {}) });
  }
  return out;
}

const withLine = (s: TalkScript, line: number, parts: (l: TalkLine) => TalkPart[]): TalkScript =>
  ({ ...s, lines: s.lines.map((l) => (l.line === line ? { ...l, parts: parts(l) } : l)) });

export const keepPart = (s: TalkScript, line: number, i: number) => marksOf(withLine(s, line, (l) => l.parts.map((p, j) => (j === i ? { ...p, cut: false } : p))));
export function cutLine(s: TalkScript, line: number): Mark[] {
  const next = withLine(s, line, (x) => [{ text: x.parts.map((p) => p.text).join(''), cut: true }]);
  return marksOf({ ...next, cuts: [...next.cuts.filter((c) => c.line !== line || c.kind === 'pause'), { line, kind: 'aside', reason: '手动划掉' }] });
}
export function strikePart(s: TalkScript, line: number, before: string, picked: string): Mark[] | null {
  const l = s.lines.find((x) => x.line === line);
  const quote = bare(picked);
  if (!l || !quote) return null;
  const from = [...bare(before)].length;
  const n = hits(bare(l.text), quote).indexOf(from) + 1;
  if (!n) return null;
  return [...marksOf(s), { line, quote, occurrence: n, kind: 'aside', reason: '手动划掉' }];
}
export const keepLine = (s: TalkScript, line: number) => marksOf(withLine(s, line, (l) => l.parts.map((p) => ({ ...p, cut: false }))));
export const setPause = (s: TalkScript, line: number, keep: number | null) =>
  marksOf(line === 0 ? { ...s, headTo: keep } : { ...s, lines: s.lines.map((l) => (l.line === line ? { ...l, pauseTo: keep ?? undefined } : l)) });

export const markInput = (src: string, marks: Mark[]): Record<string, unknown> => (marks.length ? { clip: src, cuts: marks } : { clip: src, clear: true });

export const cutSummary = (d: { cuts?: number; seconds?: number } | null | undefined) =>
  t('talk.cut.summary', { n: d?.cuts ?? 0, s: (d?.seconds ?? 0).toFixed(1) });

export const clock = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`;
