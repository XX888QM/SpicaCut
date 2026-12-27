import { call, toError, type CmdError } from '../api';
import type { EditorStore } from '../editor';
import { needsModels } from '../editor/store';
import { askInstallPack, openMissingModels } from '../settings/askInstallPack';
import { t } from '../i18n/index.ts';

// eslint-disable-next-line @typescript-eslint/no-explicit-any
export interface Result { lines: string[]; data: any }

export async function runFeature(store: EditorStore, name: string, input: Record<string, unknown>, label: string): Promise<Result> {
  try { return await once(store, name, input, label); } catch (e) {
    const err = toError(e);
    if (!needsModels(err.message)) throw err;
    if (!(await openMissingModels(err.message, () => store.say(t('talk.run.getModels'))))) throw { code: 'cancelled', message: t('talk.run.noModels') } satisfies CmdError;
    return once(store, name, input, label);
  }
}

async function once(store: EditorStore, name: string, input: Record<string, unknown>, label: string): Promise<Result> {
  const fc = store.backend.feature;
  if (!fc) throw { code: 'not_ready', message: t('talk.run.appOnly') } satisfies CmdError;
  const busy = store.state.running;
  if (busy) throw { code: 'busy', message: t('talk.run.busy', { label: busy.label }) } satisfies CmdError;
  store.set({ running: { name, label, clip: typeof input.clip === 'string' ? input.clip : undefined, progress: null } });
  const off = fc.onProgress((p) => { const r = store.state.running; if (r && (r.name === p.name || !p.name)) store.set({ running: { ...r, progress: p } }); });
  try {
    const r = await fc.run(name, input);
    return { lines: r.lines ?? [], data: r.data ?? {} };
  } catch (e) { throw toError(e); } finally { off(); store.set({ running: null }); }
}

export async function peek(store: EditorStore, name: string, input: Record<string, unknown>): Promise<Result | null> {
  const fc = store.backend.feature;
  if (!fc || store.state.running) return null;
  return fc.run(name, input).then((r) => ({ lines: r.lines ?? [], data: r.data ?? {} }), () => null);
}

export async function haveAsr(): Promise<boolean> {
  const miss = await call('models_missing', { feature: 'asr' }).catch(() => [] as string[]);
  return !miss.length || askInstallPack(miss);
}

let names: Promise<Set<string>> | null = null;
export function hasFeature(store: EditorStore, name: string): Promise<boolean> {
  const fc = store.backend.feature;
  if (!fc) return Promise.resolve(false);
  names ??= fc.list().then((l) => new Set(l.map((f) => f.id)), () => { names = null; return new Set<string>(); });
  return names.then((s) => s.has(name));
}

export const errLine = (e: unknown) => {
  const x = toError(e);
  return x.code === 'cancelled' ? t('talk.run.stopped') : x.message;
};
