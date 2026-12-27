import type { EditorStore } from '../editor/store';

export type StudioTool = 'highlights' | 'batch' | 'broll' | 'brand' | 'platforms' | 'preflight' | 'publish' | 'jobs';
export interface StudioProps {
  draftId?: string;
  draftIds: string[];
  store?: EditorStore;
  instruction?: string;
  close: () => void;
  setBusy: (busy: boolean) => void;
  setDirty: (dirty: boolean) => void;
}
type Options = Partial<Omit<StudioProps, 'close' | 'setBusy' | 'setDirty'>>;
export type StudioRequest = Options & { tool: StudioTool };
export const STUDIO_OPEN = 'yx-studio-open';
export const STUDIO_JUMP = 'yx-studio-jump';

let active: { draftId: string; store: EditorStore } | undefined;
export function bindEditor(draftId: string, store: EditorStore) {
  active = { draftId, store };
  return () => { if (active?.store === store) active = undefined; };
}

export type LeaveGuard = (proceed: () => void) => boolean;
let leaveGuard: LeaveGuard | undefined;
export function bindStudioLeave(guard: LeaveGuard) {
  leaveGuard = guard;
  return () => { if (leaveGuard === guard) leaveGuard = undefined; };
}

export function leaveStudio(proceed: () => void) {
  if (leaveGuard) leaveGuard(proceed);
  else proceed();
}

export function openStudio(tool: StudioTool, options: Options = {}) {
  const draftId = options.draftId ?? active?.draftId;
  const store = active?.draftId === draftId ? active?.store : undefined;
  const fire = () => {
    dispatchEvent(new CustomEvent<StudioRequest>(STUDIO_OPEN, { detail: { ...options, tool, draftId, store }, cancelable: true }));
  };
  leaveStudio(fire);
}

let pending: { id: string; at: number } | undefined;

export function consumeSeek(id: string) {
  if (pending?.id !== id) return;
  const at = pending.at;
  pending = undefined;
  return at;
}

export function jumpTo(id: string, us: number, tab?: 'caption') {
  if (!id || !Number.isFinite(us)) return;
  const at = Math.max(0, Math.round(us));
  const go = () => {
    if (!dispatchEvent(new CustomEvent(STUDIO_JUMP, { cancelable: true }))) return;
    if (active?.draftId === id && location.hash.split('?')[0] === '#/edit/' + encodeURIComponent(id)) {
      active.store.pause();
      active.store.seek(at);
      if (tab) dispatchEvent(new CustomEvent('yx-open-tab', { detail: tab }));
      return;
    }
    pending = { id, at };
    location.hash = '#/edit/' + encodeURIComponent(id) + (tab ? '?tab=' + tab : '');
  };
  leaveStudio(go);
}
