import * as React from 'react';
import { createRoot } from 'react-dom/client';
import { TEMPLATE_ITEMS } from './template-items.gen';
import { MEDIA } from './template-media';

type Rec = { used?: unknown; closed?: boolean; runs: { name: string; input: unknown }[]; toasts: string[]; calls: string[] };
const rec: Rec = { runs: [], toasts: [], calls: [] };
Object.assign(window, { __tpl: rec, __yxToast: (t: string) => rec.toasts.push(t) });
Object.assign(window, {
  __TAURI_INTERNALS__: {
    invoke: async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd.startsWith('plugin:event|')) return 1;
      rec.calls.push(cmd);
      if (cmd === 'settings_get') return { shop: { name: '星河租车' }, ai: {}, export: {}, preview: {}, ui: {} };
      if (cmd === 'feature_run') { rec.runs.push({ name: String(args?.name), input: args?.input }); return { lines: ['好了'], data: {} }; }
      if (cmd === 'dialog_pick_media') return [];
      return null;
    },
    transformCallback: () => 1,
    unregisterCallback() {},
    convertFileSrc: (p: string) => p,
  },
  __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
});

const id = new URLSearchParams(location.search).get('tpl') ?? 'road';
const it = TEMPLATE_ITEMS.find((x) => x.ref === id);
const { TemplateDialog } = await import('../../material/TemplateDialog');
createRoot(document.getElementById('root')!).render(
  it ? <TemplateDialog it={it as never} draftId="d1" media={MEDIA} onMedia={() => {}} onUse={(fill) => { rec.used = fill ?? null; }} onClose={() => { rec.closed = true; }} />
    : <p>没有模板 {id}</p>,
);
