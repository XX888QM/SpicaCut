
import { t } from '../i18n/index.ts';

export interface Timed { at: number; text: string; sub?: string }
export interface LineError { line: number; why: string }

export function parseTime(s: string): number | null {
  const sec = /^(\d+(?:\.\d+)?)\s*(?:s|秒)?$/i.exec(s);
  if (sec) return Number(sec[1]);
  const clock = /^(?:(\d{1,2}):)?(\d{1,2}):(\d{2}(?:\.\d+)?)$/.exec(s);
  if (!clock) return null;
  const [h, m, ss] = [Number(clock[1] ?? 0), Number(clock[2]), Number(clock[3])];
  return ss < 60 && m < 60 ? h * 3600 + m * 60 + ss : null;
}

export function parseTimed(text: string, sub: boolean, max?: number): { items: Timed[]; errors: LineError[] } {
  const items: Timed[] = [], errors: LineError[] = [];
  text.split(/\r\n|[\r\n\u2028\u2029]/).forEach((raw, i) => {
    const line = raw.trim();
    if (!line) return;
    const n = i + 1, m = /^(\S+)\s*(.*)$/.exec(line)!;
    const at = parseTime(m[1]!);
    if (at === null) return void errors.push({ line: n, why: t('material.timed.badTime', { time: m[1]! }) });
    const [main = '', ...rest] = m[2]!.split(/[|｜]/);
    const word = main.trim(), small = rest.join('|').trim();
    if (!word) return void errors.push({ line: n, why: t('material.timed.noWord') });
    if (small && !sub) return void errors.push({ line: n, why: t('material.timed.noSub') });
    if (max !== undefined && at > max) return void errors.push({ line: n, why: t('material.timed.tooLate', { at, max: Math.floor(max * 10) / 10 }) });
    items.push({ at, text: word, ...(small ? { sub: small } : {}) });
  });
  return { items, errors };
}
