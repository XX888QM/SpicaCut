import type { Settings } from '../api/types.ts';

export function modelSettings(ai: Settings['ai'], address: string, name: string, key: string) {
  const baseUrl = address.trim();
  const model = name.trim();
  const sameAddress = baseUrl === ai.baseUrl;
  const sameModel = sameAddress && model === ai.model;
  const savedKey = sameAddress && !!ai.keys?.custom;
  const newKey = key.trim();
  return {
    savedKey,
    canSave: !!(baseUrl && model && (savedKey || newKey)),
    canAllow: !!(sameModel && baseUrl && model && savedKey && !newKey),
    patch: {
      baseUrl, model,
      ...(!sameModel ? { vision: false } : {}),
      ...(newKey ? { keys: { custom: newKey } } : {}),
    },
  };
}
