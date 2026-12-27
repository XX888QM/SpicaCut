import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { CmdError, Commands, EventMap } from './types.ts';
import { mock } from './mock.ts';
import { t } from '../i18n/index.ts';

export * from './types.ts';

const flag = typeof import.meta.env !== 'undefined' ? (import.meta.env.VITE_MOCK as string | undefined) : undefined;
export const inTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
export const usingMock = flag === '1' || (flag !== '0' && !inTauri);

type Args<K extends keyof Commands> = Commands[K][0] extends void ? []
  : undefined extends Commands[K][0] ? [args?: Commands[K][0]] : [Commands[K][0]];

export async function call<K extends keyof Commands>(cmd: K, ...args: Args<K>): Promise<Commands[K][1]> {
  try {
    return usingMock ? await mock.call(cmd, args[0]) : await invoke<Commands[K][1]>(cmd, args[0] as Record<string, unknown> | undefined);
  } catch (e) {
    const err = toError(e);
    throw err;
  }
}

export type Off = (() => void) & { ready?: Promise<void> };

export function bindAsyncListen<P>(
  subscribe: (handler: (payload: P) => void) => Promise<() => void>,
  cb: (payload: P) => void,
): Off {
  let off: (() => void) | null = null;
  let gone = false;
  let pending: Promise<() => void>;
  try {
    pending = subscribe((payload) => { if (!gone) cb(payload); });
  } catch (e) {
    pending = Promise.reject(e);
  }
  const ready = pending.then((un) => {
    if (gone) un();
    else off = un;
  });
  ready.catch(() => {});
  const stop = (() => {
    gone = true;
    const un = off;
    off = null;
    un?.();
  }) as Off;
  stop.ready = ready;
  return stop;
}

export function on<K extends keyof EventMap>(event: K, cb: (payload: EventMap[K]) => void): Off {
  if (usingMock) {
    const stop = mock.on(event, cb) as Off;
    stop.ready = Promise.resolve();
    return stop;
  }
  return bindAsyncListen<EventMap[K]>((handler) => listen<EventMap[K]>(event, (e) => handler(e.payload)), cb);
}

export function fileSrc(path?: string | null): string | undefined {
  if (!path) return undefined;
  if (/^(data:|https?:|blob:)/.test(path) || usingMock) return path;
  return convertFileSrc(path);
}

export function toError(e: unknown): CmdError {
  if (e && typeof e === 'object' && 'message' in e) return { code: String((e as CmdError).code ?? 'unknown'), message: String((e as CmdError).message) };
  if (typeof e === 'string') return { code: 'unknown', message: e };
  return { code: 'unknown', message: t('common.unknownError') };
}

const known = new Map<string, Promise<boolean>>();
export function commandExists(cmd: keyof Commands): Promise<boolean> {
  if (usingMock) return Promise.resolve(true);
  let p = known.get(cmd);
  if (!p) {
    p = invoke(cmd, {}).then(() => true, (e) => !/not found/i.test(typeof e === 'string' ? e : String((e as { message?: string })?.message ?? '')));
    known.set(cmd, p);
  }
  return p;
}
