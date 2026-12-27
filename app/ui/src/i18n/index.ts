import React from 'react';
import zhCommon from './zh/common.ts';
import zhHome from './zh/home.ts';
import zhShell from './zh/shell.ts';
import zhSettings from './zh/settings.ts';
import zhMaterial from './zh/material.ts';
import zhChat from './zh/chat.ts';
import zhEditor from './zh/editor.ts';
import zhTalk from './zh/talk.ts';
import zhStudio from './zh/studio.ts';
import zhAudition from './zh/audition.ts';
import zhBatch from './zh/batch.ts';
import zhBrand from './zh/brand.ts';
import zhBroll from './zh/broll.ts';
import zhHighlights from './zh/highlights.ts';
import zhJobs from './zh/jobs.ts';
import zhPlatforms from './zh/platforms.ts';
import zhPreflight from './zh/preflight.ts';
import zhPublish from './zh/publish.ts';
import enCommon from './en/common.ts';
import enHome from './en/home.ts';
import enShell from './en/shell.ts';
import enSettings from './en/settings.ts';
import enMaterial from './en/material.ts';
import enChat from './en/chat.ts';
import enEditor from './en/editor.ts';
import enTalk from './en/talk.ts';
import enStudio from './en/studio.ts';
import enAudition from './en/audition.ts';
import enBatch from './en/batch.ts';
import enBrand from './en/brand.ts';
import enBroll from './en/broll.ts';
import enHighlights from './en/highlights.ts';
import enJobs from './en/jobs.ts';
import enPlatforms from './en/platforms.ts';
import enPreflight from './en/preflight.ts';
import enPublish from './en/publish.ts';

export const ZH_PARTS = { common: zhCommon, home: zhHome, shell: zhShell, settings: zhSettings, material: zhMaterial, chat: zhChat, editor: zhEditor, talk: zhTalk,
  studio: zhStudio, audition: zhAudition, batch: zhBatch, brand: zhBrand, broll: zhBroll, highlights: zhHighlights, jobs: zhJobs, platforms: zhPlatforms, preflight: zhPreflight, publish: zhPublish,
};
export const EN_PARTS: Record<keyof typeof ZH_PARTS, Record<string, string>> = { common: enCommon, home: enHome, shell: enShell, settings: enSettings, material: enMaterial, chat: enChat, editor: enEditor, talk: enTalk,
  studio: enStudio, audition: enAudition, batch: enBatch, brand: enBrand, broll: enBroll, highlights: enHighlights, jobs: enJobs, platforms: enPlatforms, preflight: enPreflight, publish: enPublish,
};

const zh = { ...zhCommon, ...zhHome, ...zhShell, ...zhSettings, ...zhMaterial, ...zhChat, ...zhEditor, ...zhTalk,
  ...zhStudio, ...zhAudition, ...zhBatch, ...zhBrand, ...zhBroll, ...zhHighlights, ...zhJobs, ...zhPlatforms, ...zhPreflight, ...zhPublish,
};
const en: Partial<Record<Key, string>> = { ...enCommon, ...enHome, ...enShell, ...enSettings, ...enMaterial, ...enChat, ...enEditor, ...enTalk,
  ...enStudio, ...enAudition, ...enBatch, ...enBrand, ...enBroll, ...enHighlights, ...enJobs, ...enPlatforms, ...enPreflight, ...enPublish,
};

export type Key = keyof typeof zh;
export type Lang = 'zh' | 'en';
export type LangChoice = Lang | 'system';
export type Params = Record<string, string | number>;

export const TABLES: { zh: Record<Key, string>; en: Partial<Record<Key, string>> } = { zh, en };
export const isLangChoice = (v: unknown): v is LangChoice => v === 'zh' || v === 'en' || v === 'system';
export const LOCALE: Record<Lang, string> = { zh: 'zh-CN', en: 'en-US' };

export function langFor(asked: readonly string[]): Lang {
  for (const tag of asked) {
    const l = tag.toLowerCase();
    if (l.startsWith('zh')) return 'zh';
    if (l.startsWith('en')) return 'en';
  }
  return 'en';
}
const systemLang = (): Lang => (typeof navigator === 'undefined' ? 'zh' : langFor(navigator.languages?.length ? navigator.languages : [navigator.language]));
export const resolveLang = (c: LangChoice): Lang => (c === 'system' ? systemLang() : c);

let choice: LangChoice = (() => {
  if (typeof document === 'undefined') return 'zh';
  try { const v = localStorage.getItem('yx.lang'); return isLangChoice(v) ? v : 'zh'; } catch { return 'zh'; }
})();
let lang: Lang = resolveLang(choice);

export const currentLang = (): Lang => lang;
export const langChoice = (): LangChoice => choice;

export function t(key: Key, params?: Params): string {
  const said = (lang === 'en' ? en[key] : undefined) ?? zh[key] ?? key;
  return params ? said.replace(/\{(\w+)\}/g, (m, k: string) => (k in params ? String(params[k]) : m)) : said;
}

const listeners = new Set<() => void>();
export function applyLang(c: LangChoice): void {
  choice = c;
  lang = resolveLang(c);
  if (typeof document !== 'undefined') {
    try { localStorage.setItem('yx.lang', c); } catch {  }
    document.documentElement.lang = LOCALE[lang];
  }
  for (const fn of listeners) fn();
}
export function onLang(fn: () => void): () => void { listeners.add(fn); return () => { listeners.delete(fn); }; }

export function useT(): typeof t {
  React.useSyncExternalStore(onLang, currentLang, currentLang);
  return t;
}
export function useLang(): { choice: LangChoice; lang: Lang } {
  const key = React.useSyncExternalStore(onLang, () => `${choice}:${lang}`, () => `${choice}:${lang}`);
  const [c, l] = key.split(':') as [LangChoice, Lang];
  return { choice: c, lang: l };
}

export * from './format.ts';
