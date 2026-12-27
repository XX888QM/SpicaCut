import * as React from 'react';
import { hasPrivateValue } from './publicText.ts';
import type { BatchRow, Template } from './batchPlan.ts';
import type { Cue, Mode, Pick as Cut } from './highlightsPlan.ts';
import type { Publication, PublishPlatform, publishCategories } from './publish-copy.ts';
import type { BrandProfile } from './brandKit.ts';


export const studioDraftKey = (tool: string, draftId?: string) => `yx.studio.${tool}.${draftId || '-'}`;

function scrub(v: unknown): unknown {
  if (typeof v === 'string') return hasPrivateValue(v) ? '' : v;
  if (Array.isArray(v)) return v.map(scrub);
  if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, scrub(x)]));
  return v;
}

type Box = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;
const local = (): Box | null => { try { return localStorage; } catch { return null; } };

function write(key: string, text: string, box: Box | null) {
  try { if (text) box?.setItem(key, text); else box?.removeItem(key); } catch {  }
  try { return box?.getItem(key) === (text || null); } catch { return false; }
}

export function readStudioDraft<T>(key: string, fits: (saved: T) => boolean = () => true, box = local()): T | null {
  try {
    const raw = box?.getItem(key);
    const v = raw ? (JSON.parse(raw) as T) : null;
    return v && fits(v) ? v : null;
  } catch { return null; }
}

export function keepStudioDraft(key: string, value: object | null, box = local()) {
  return write(key, value ? JSON.stringify(scrub(value)) : '', box);
}

export type DraftFailure = { removing: boolean; retry: () => boolean };
export const DraftStatus = React.createContext<((failure: DraftFailure | null) => void) | undefined>(undefined);

export function useKeepStudioDraft(key: string, value: object | null | undefined) {
  const text = value === undefined ? undefined : value ? JSON.stringify(scrub(value)) : '';
  const report = React.useContext(DraftStatus);
  const started = React.useRef<string | undefined>(undefined);
  const save = React.useCallback((next: string) => {
    const retry = () => write(key, next, local());
    const ok = retry();
    report?.(ok ? null : { retry, removing: !next });
  }, [key, report]);
  React.useLayoutEffect(() => {
    if (text === undefined || (!text && started.current !== key)) return;
    started.current = key;
    save(text);
  }, [key, text, save]);
  return () => save('');
}


export type BatchDraft = { instruction: string; prompt: string; applied: string; template: Template; seconds: number; priceLast: boolean; keepFrame: boolean; useBrand: boolean; brandId?: string;
  shop?: string; contact?: string; voice?: string; music?: string; table: boolean; csv: string; tableEdited?: boolean; rows: BatchRow[]; selected: number };
export type BrollDraft = { instruction: string; input: string; rows?: { at: number; seconds: string; selected: boolean; media: string }[] };
export type HighlightsDraft = { mode: Mode; count: number; music: boolean; useBrand: boolean; brandId?: string; source?: string; rows: Cue[]; picks: Cut[]; index: number };
export type PublishDraft = { instruction: string; subject?: string; points: string; category: (typeof publishCategories)[number]; useBrand: boolean; brandId?: string; modified?: Publication; platform: PublishPlatform; edited: boolean };
export type BrandDraft = { base: string; form: BrandProfile };
