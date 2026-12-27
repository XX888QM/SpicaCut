import React from 'react';
import { openStudio } from '../studio/tools';
import { House, LayoutTemplate, Library, Trash2, Settings, SwatchBook, ListVideo } from 'lucide-react';
import { newDraft, useApp } from '../App';
import { useT } from '../i18n';
import { call, toError } from '../api';
import { Logo } from '../ui/kit';
import { Start } from './Start';
import { Drafts } from './Drafts';
import { RecycleBin } from './RecycleBin';
import { PersonalLibrary } from './PersonalLibrary';
import { MaterialShelf } from './MaterialShelf';

const PAGES = [
  { id: 'home', name: 'home.nav.home', icon: House },
  { id: 'templates', name: 'home.nav.templates', icon: LayoutTemplate },
  { id: 'library', name: 'home.nav.library', icon: Library },
  { id: 'trash', name: 'home.nav.trash', icon: Trash2 },
] as const;

const navButton = 'flex h-9 shrink-0 items-center gap-2.5 rounded-md px-2.5 text-body text-muted hover:bg-[var(--nav-hover)] hover:text-fg';

export function Home({ page = 'home' }: { page?: string }) {
  const t = useT();
  const { go, openSettings, toast } = useApp();
  const now = PAGES.find((p) => p.id === page) ?? PAGES[0];
  const [directory, setDirectory] = React.useState(0);
  const [busy, setBusy] = React.useState(false);
  const creating = React.useRef(false);

  const begin = React.useCallback(async (query = '', paths: string[] = [], initialChatText?: string) => {
    if (creating.current) return;
    creating.current = true;
    setBusy(true);
    try {
      const hash = await newDraft(query);
      if (paths.length) {
        try {
          const imported = await call('media_import', { id: hash.split('/')[2]!.split('?')[0]!, paths });
          if (!imported.length) toast(t('home.library.failed'), true);
        } catch (e) { toast(toError(e).message, true); }
      }
      go(hash, initialChatText);
    } catch (e) {
      toast(toError(e).message, true);
      creating.current = false;
      setBusy(false);
    }
  }, [go, toast, t]);

  React.useEffect(() => {
    const moved = () => setDirectory((v) => v + 1);
    addEventListener('yx-projects-moved', moved);
    return () => removeEventListener('yx-projects-moved', moved);
  }, []);
  return (
    <div className="relative flex h-full bg-page pt-10" aria-busy={busy}>
      <div data-tauri-drag-region="" className="absolute inset-x-0 top-0 h-10" />
      <nav inert={busy} aria-label={t('home.nav.main')} className="relative flex w-[clamp(160px,14vw,216px)] shrink-0 flex-col overflow-y-auto border-r border-line px-3 pt-2 pb-4">
        <div className="mb-5 flex h-8 shrink-0 items-center gap-2.5 px-2.5">
          <Logo size={22} />
          <span className="flex min-w-0 flex-col leading-tight"><span className="text-sub font-semibold">{t('home.product').split(' ')[0]}</span>{t('home.product') !== 'SpicaCut' && <span className="text-cap text-muted">SpicaCut</span>}</span>
        </div>
        <ul className="m-0 flex list-none flex-col gap-1 p-0">
          {PAGES.map(({ id, name, icon: Icon }) => (
            <li key={id}>
              <a href={`#/${id}`} aria-current={now.id === id ? 'page' : undefined}
                className={`flex h-9 items-center gap-2.5 rounded-md px-2.5 text-body no-underline transition-colors ${now.id === id ? 'bg-[var(--nav-selected)] text-fg' : 'text-muted hover:bg-[var(--nav-hover)] hover:text-fg'}`}>
                <Icon size={16} strokeWidth={1.75} aria-hidden className={now.id === id ? 'text-accent' : ''} />{t(name)}
              </a>
            </li>
          ))}
        </ul>
        <div className="my-3 flex shrink-0 flex-col gap-1 border-t border-line pt-3">
          <button type="button" className={navButton} onClick={() => openStudio('brand')}><SwatchBook size={16} aria-hidden />{t('studio.brand')}</button>
          <button type="button" className={navButton} onClick={() => openStudio('jobs')}><ListVideo size={16} aria-hidden />{t('home.nav.jobs')}</button>
        </div>
        <button type="button" onClick={() => openSettings()} className={`mt-auto ${navButton}`}>
          <Settings size={16} strokeWidth={1.75} aria-hidden />{t('home.nav.settings')}
        </button>
      </nav>
      <main inert={busy} key={`${now.id}:${directory}`} className="relative min-w-0 flex-1 overflow-y-auto px-[clamp(18px,2.3vw,48px)] pt-2 pb-10">
        {now.id === 'home' ? <><Start begin={begin} busy={busy} /><Drafts onImport={async () => {
          try {
            const paths = await call('dialog_pick_media');
            if (paths.length) await begin('', paths);
          } catch (e) { toast(toError(e).message, true); }
        }} /></> : null}
        {now.id === 'templates' ? <MaterialShelf tabs={['template']} title={t('home.nav.templates')} hint={t('home.templates.hint')} onPick={(m) => void begin(`tab=template&pick=${encodeURIComponent(m.id)}`)} /> : null}
        {now.id === 'library' ? <PersonalLibrary creating={busy} onCreate={(path) => void begin('', [path])} /> : null}
        {now.id === 'trash' ? <RecycleBin /> : null}
      </main>
    </div>
  );
}
