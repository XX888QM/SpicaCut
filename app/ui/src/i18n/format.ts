import { currentLang, LOCALE } from './index.ts';

export const fmtNum = (n: number, opts?: Intl.NumberFormatOptions): string => new Intl.NumberFormat(LOCALE[currentLang()], opts).format(n);

export function fmtDate(ms: number, style: 'day' | 'month-day' | 'time' | 'full' = 'day'): string {
  const opts: Intl.DateTimeFormatOptions =
    style === 'time' ? { hour: '2-digit', minute: '2-digit', hour12: false }
    : style === 'month-day' ? { month: currentLang() === 'en' ? 'short' : 'long', day: 'numeric' }
    : style === 'full' ? { year: 'numeric', month: currentLang() === 'en' ? 'short' : 'numeric', day: 'numeric', hour: 'numeric', minute: '2-digit' }
    : { year: 'numeric', month: currentLang() === 'en' ? 'short' : 'long', day: 'numeric' };
  return new Intl.DateTimeFormat(LOCALE[currentLang()], opts).format(ms);
}
