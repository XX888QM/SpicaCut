import type { ExportJob, Project } from '../api/types.ts';
import { replacer, type GlossaryEntry } from '../talk/glossary.ts';

export type Finding = { kind: string; at: number; end?: number; boxes?: number[][]; note?: string };
export type Result = { issues: Finding[]; samples: number; visionSamples?: number; fps: number; aspect: number };

export function canReviewVideo(job: ExportJob) {
  return job.state === 'done' && job.kind === 'video' && !job.restored && /^(?:\/|[a-z]:[\\/]).+\.(mp4|mov|webm)$/i.test(job.output);
}

export function timelineLength(p: Project) {
  let end = 0;
  for (const track of p.tracks) {
    if (track.kind === 'caption') continue;
    for (const c of track.clips) {
      const len = typeof c.len === 'number' ? c.len : (c.src_out - (c.src_in ?? 0)) / (c.speed && 'constant' in c.speed ? c.speed.constant : 1);
      end = Math.max(end, c.start + len);
    }
  }
  return end;
}

export function glossaryIssues(p: Project, entries: GlossaryEntry[]): Finding[] {
  const correct = replacer(entries);
  const end = timelineLength(p);
  const issues: Finding[] = [];
  for (const track of p.tracks) {
    if (track.hidden) continue;
    for (const { source, start, disabled } of track.clips) {
      if (disabled || start >= end || !['text', 'cue'].includes(source.type)) continue;
      if ([source.text, source.second].some((s) => typeof s === 'string' && correct(s) !== s)) {
        issues.push({ kind: 'glossary', at: start });
      }
    }
  }
  return issues;
}

export const groupOf = {
  missing: 'media', duplicate: 'media', gap: 'media', black: 'media', clipping: 'media', silence: 'media',
  noAudio: 'media', allSilent: 'media',
  unsafe: 'text', typo: 'text', typoAi: 'text', glossary: 'text', captionTail: 'text', captionMismatch: 'text',
  phone: 'privacy', plate: 'privacy', face: 'privacy',
  quoteMismatch: 'copy', title: 'copy', price: 'copy', contact: 'copy',
  noCaptions: 'manual', textUnknown: 'manual', captionCompare: 'manual', sidecarFailed: 'manual', verifyQuote: 'manual', visionSkipped: 'manual',
  unavailable: 'manual', nested: 'manual', moving: 'manual', frameFailed: 'manual', audioFailed: 'manual',
  visionFailed: 'manual', noPicture: 'manual', renderWarning: 'manual', glossaryFailed: 'manual', typoAiFailed: 'manual',
} as const;
export type Kind = keyof typeof groupOf;

export function groupIssues(issues: Finding[]) {
  const grouped = new Map<Kind, Finding[]>();
  const seen = new Set<string>();
  for (const issue of issues) {
    const kind = Object.hasOwn(groupOf, issue.kind) ? issue.kind as Kind : 'unavailable';
    const key = kind + '/' + issue.at;
    if (seen.has(key)) continue;
    seen.add(key);
    const list = grouped.get(kind) ?? [];
    list.push(issue);
    grouped.set(kind, list);
  }
  return (Object.keys(groupOf) as Kind[]).flatMap((kind) => {
    const list = grouped.get(kind);
    return list ? [{ kind, group: groupOf[kind], list: list.sort((a, b) => a.at - b.at) }] : [];
  });
}
