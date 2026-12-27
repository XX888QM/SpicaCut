import * as React from 'react';
import { invoke } from '@tauri-apps/api/core';
import { LIB } from './library.gen';

export interface Font { family: string; name: string; cjk?: boolean; file?: string }
const DEFAULT_FAMILY = 'Noto Sans SC';
const PACK: Font[] = LIB.fonts.filter((f) => f.family !== DEFAULT_FAMILY);

function normalize(v: unknown): Font[] {
  const list = (Array.isArray(v) ? v : []).map((x): Font => {
    const o = (x ?? {}) as { family?: unknown; name?: unknown; cjk?: unknown; file?: unknown };
    const family = String(o.family ?? '');
    return { family, name: String(o.name ?? family), ...(o.cjk === false ? { cjk: false } : {}), ...(typeof o.file === 'string' && o.file ? { file: o.file } : {}) };
  }).filter((f) => f.family && f.family !== DEFAULT_FAMILY);
  return list.length ? list : PACK;
}

let loading: Promise<Font[]> | null = null;
const load = () => ('__TAURI_INTERNALS__' in window ? invoke<unknown>('fonts_list').then(normalize, () => PACK) : Promise.resolve(PACK));

export function useFonts(): Font[] {
  const [fonts, setFonts] = React.useState(PACK);
  React.useEffect(() => { let live = true; (loading ??= load()).then((f) => live && setFonts(f)); return () => { live = false; }; }, []);
  return fonts;
}
