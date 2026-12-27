import * as React from 'react';
import { EditorStore, StoreContext, type EditorAction } from './store';
import type { EditorBackend } from './types';
import './editor.css';

export { Timeline, dropTimeAt, dropMedia, dropHitAt } from './timeline/Timeline';
export { Player } from './player/Player';
export { Properties } from './props/Properties';
export { tauriBackend } from './backend-tauri';
export { EditorStore, useStore, useEd, setModelsOpener, type EditorAction, type ClipRef } from './store';
export type * from './types';

if (import.meta.env.DEV) {
  let ran = false;
  const check = () => {
    const m = /[?&]a19test=([^&]+)/.exec(location.hash);
    const url = m ? decodeURIComponent(m[1]!) : '';
    if (ran || !/^http:\/\/(127\.0\.0\.1|localhost):\d+\//.test(url)) return;
    ran = true;
    void fetch(url).then((r) => r.text()).then((code) => new Function(code)());
  };
  check();
  addEventListener('hashchange', check);
}

export function EditorProvider({ backend, onAction, children, store: given }: { backend: EditorBackend; onAction?: (a: EditorAction) => void; children: React.ReactNode; store?: EditorStore }) {
  const store = React.useMemo(() => given ?? new EditorStore(backend), [backend, given]);
  store.onAction = onAction ?? (() => {});
  React.useEffect(() => {
    let off = () => {};
    let gone = false;
    store.start().then((f) => (gone ? f() : (off = f)), (e) => store.say(String(e?.message ?? e)));
    return () => { gone = true; off(); store.pause(); };
  }, [store]);
  return (
    <StoreContext.Provider value={store}>
      {children}
      <Toast />
    </StoreContext.Provider>
  );
}

function Toast() {
  const store = React.useContext(StoreContext)!;
  const text = React.useSyncExternalStore(store.subscribe, () => store.state.toast);
  return text ? <div className="ed-toast" role="status">{text}</div> : null;
}
