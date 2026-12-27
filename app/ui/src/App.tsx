import React from 'react';
import { ActivityProvider } from './chat/Activity';
import { Home } from './home/Home';
import { EditorPage } from './shell/EditorPage';
import { SettingsDialog, type SettingsSection } from './settings/SettingsDialog';
import { useToast } from './ui/kit';
import { call, on, toError } from './api';
import { askInstallPack, openMissingModels, PackPrompt } from './settings/askInstallPack';
import { setModelsOpener } from './editor';
import { ExportNotice } from './shell/ExportNotice';
import { HelpDialog } from './shell/HelpDialog';
import { QuickSearch } from './shell/QuickSearch';
import { zoomInterface, zoomPercent } from './shell/interfaceZoom';
import { actionFor } from './editor/timeline/keymap';
import { t, useLang } from './i18n';
import { Studio } from './studio/Studio';
import { configureBrandScope, loadBrands } from './studio/brandKit';

if (import.meta.env.DEV) Object.assign(window, { __yx: { askInstallPack, openMissingModels } });

export async function newDraft(query = ''): Promise<string> {
  const p = await call('project_create', { temporary: true });
  return `#/edit/${p.id}${query ? `?${query}` : ''}`;
}

export interface Route { screen: 'home' | 'edit'; draft?: string; page?: string; params: URLSearchParams }

function readHash(): Route {
  const [path = '', query = ''] = location.hash.replace(/^#\/?/, '').split('?');
  const [screen, arg] = path.split('/');
  const params = new URLSearchParams(query);
  return screen === 'edit' && arg ? { screen: 'edit', draft: arg, params } : { screen: 'home', page: arg || screen || undefined, params };
}

interface AppCtx {
  go: (hash: string, initialChatText?: string) => void;
  initialChatText?: string;
  openSettings: (section?: SettingsSection) => void;
  toast: (text: string, bad?: boolean) => void;
}
const Ctx = React.createContext<AppCtx>(null!);
export const useApp = () => React.useContext(Ctx);

export function App() {
  const [route, setRoute] = React.useState<Route & { initialChatText?: string }>(readHash);
  const pendingChat = React.useRef<{ hash: string; text: string } | null>(null);
  const [settings, setSettings] = React.useState<SettingsSection | null>(() => (readHash().params.get('settings') as SettingsSection) || null);
  const [search, setSearch] = React.useState(false);
  const [help, setHelp] = React.useState(false);
  const [reason, setReason] = React.useState<string | undefined>();
  const { toast, node } = useToast();
  React.useEffect(() => {
    void call('app_info').then((info) => { configureBrandScope(info); return loadBrands(call); }, () => {});
  }, []);
  React.useEffect(() => {
    let previous = readHash().draft;
    const on = () => {
      const r = readHash();
      if (previous && previous !== r.draft) {
        const id = previous;
        const target = location.hash;
        void call('project_finish_start', { id }).then(
          () => dispatchEvent(new Event('yx-projects-changed')),
          e => {
            toast(toError(e).message || t('studio.discardFailed'), true);
            if (location.hash === target) location.hash = '#/edit/' + id;
          },
        );
      }
      previous = r.draft;
      const pending = pendingChat.current;
      pendingChat.current = null;
      setRoute(pending?.hash === location.hash ? { ...r, initialChatText: pending.text } : r);
      const s = r.params.get('settings');
      if (s) setSettings(s as SettingsSection);
    };
    addEventListener('hashchange', on);
    return () => removeEventListener('hashchange', on);
  }, [toast]);
  const { lang } = useLang();
  React.useEffect(() => { if (route.screen === 'home') document.title = t('home.product'); }, [route.screen, lang]);
  const ctx = React.useMemo<AppCtx>(() => ({
    go: (hash, text) => {
      pendingChat.current = text ? { hash, text } : null;
      location.hash = hash;
    },
    initialChatText: route.initialChatText,
    openSettings: (s = 'general') => setSettings(s),
    toast,
  }), [toast, route.initialChatText]);
  const zoom = React.useCallback((percent: number) => {
    void zoomInterface(percent).catch((e) => toast(String(e), true));
  }, [toast]);
  React.useEffect(() => {
    const saved = Number(localStorage.getItem('yx.interfaceZoom'));
    if (saved && saved !== 100) zoom(saved);
  }, [zoom]);
  React.useEffect(() => {
    const open = () => { if (!document.querySelector('[aria-modal=true]')) setSearch(true); };
    addEventListener('yx-open-search', open);
    return () => removeEventListener('yx-open-search', open);
  }, []);
  React.useEffect(() => on('menu', ({ action }) => {
    if (document.querySelector('[aria-modal=true]') && !action.startsWith('ui_')) return;
    if (action === 'search' && !document.querySelector('[role=dialog]')) setSearch(true);
    else if (action === 'ui_larger') zoom(zoomPercent() + 10);
    else if (action === 'ui_smaller') zoom(zoomPercent() - 10);
    else if (action === 'ui_actual') zoom(100);
    else if (action === 'settings') setSettings('general');
    else if (action === 'connect_ai') setSettings('connect');
    else if (action === 'help') setHelp(true);
    else if (action === 'open_project_folder' && !document.querySelector('[aria-modal=true]')) {
      void call('dialog_pick_folder').then(async (path) => {
        if (!path) return;
        const local = (await call('project_list', { covers: false })).find((d) => d.dir === path);
        const draft = local ?? await call('pack_open', { path });
        location.hash = `#/edit/${draft.id}`;
      }).catch((e: { message: string }) => toast(e.message, true));
    }
    else if (action === 'open_home') location.hash = '#/home';
    else if (action === 'new_project') void newDraft().then((h) => { location.hash = h; }, (e: { message: string }) => toast(e.message, true));
  }), [toast, zoom]);
  React.useEffect(() => on('settings:open', ({ page, reason: why }) => { setSettings(page); setReason(why); }), []);
  React.useEffect(() => { setModelsOpener((need) => void openMissingModels(need.message, () => setSettings('models'))); return () => setModelsOpener(null); }, []);
  React.useEffect(() => on('project:focus', ({ id }) => {
    if (readHash().draft !== id) location.hash = `#/edit/${id}?chat=1&activity=1`;
  }), []);
  React.useEffect(() => {
    const on = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.isComposing || !(e.metaKey || e.ctrlKey) || e.altKey || e.shiftKey) return;
      if (e.key === ',' && !document.querySelector('[aria-modal=true]')) { e.preventDefault(); setSearch(false); setSettings('general'); }
      if (e.code === 'KeyK' && !(route.screen === 'edit' && actionFor(e)) && !document.querySelector('[role=dialog]')) {
        e.preventDefault(); setSearch(true);
      }
    };
    addEventListener('keydown', on);
    return () => removeEventListener('keydown', on);
  }, [route.screen]);
  return (
    <Ctx.Provider value={ctx}>
      <ActivityProvider project={route.draft}>
        {route.screen === 'edit' && route.draft ? <EditorPage key={route.draft} draftId={route.draft} params={route.params} /> : <Home page={route.page} />}
      </ActivityProvider>
      {search && <QuickSearch editing={route.screen === 'edit'} close={() => setSearch(false)} />}
      {settings ? <SettingsDialog section={settings} reason={reason} onSection={(s) => { setReason(undefined); setSettings(s); }} onClose={() => { setReason(undefined); setSettings(null); }} /> : null}
      <PackPrompt />
      <ExportNotice />
      <Studio disabled={false} />
      {help ? <HelpDialog onClose={() => setHelp(false)} /> : null}
      {node}
    </Ctx.Provider>
  );
}
