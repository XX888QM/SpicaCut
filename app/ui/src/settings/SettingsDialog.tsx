import React from 'react';
import { Bot, Download, HardDrive, Info, Plug, Search, SlidersHorizontal, X, type LucideIcon } from 'lucide-react';
import { Dialog, IconBtn } from '../ui/kit';
import { About, AiKeys, Connect, General, Models } from './sections';
import { TABLES, useT, type Key } from '../i18n';
import { Storage } from './Storage';

export type SettingsSection = 'general' | 'models' | 'storage' | 'ai' | 'connect' | 'about';

const SECTIONS: { id: SettingsSection; name: Key; icon: LucideIcon; words: Key; group: 'settings' | 'help'; page: React.FC }[] = [
  { id: 'general', name: 'settings.section.general', icon: SlidersHorizontal, words: 'settings.words.general', group: 'settings', page: General },
  { id: 'models', name: 'settings.section.models', icon: Download, words: 'settings.words.models', group: 'settings', page: Models },
  { id: 'storage', name: 'settings.section.storage', icon: HardDrive, words: 'settings.words.storage', group: 'settings', page: Storage },
  { id: 'ai', name: 'settings.section.ai', icon: Bot, words: 'settings.words.ai', group: 'settings', page: AiKeys },
  { id: 'connect', name: 'settings.section.connect', icon: Plug, words: 'settings.words.connect', group: 'settings', page: Connect },
  { id: 'about', name: 'settings.section.about', icon: Info, words: 'settings.words.about', group: 'help', page: About },
];
const GROUPS = [['settings', 'settings.group.settings'], ['help', 'settings.group.help']] as const;
const hay = (t: ReturnType<typeof useT>, s: { name: Key; words: Key }) => [t(s.name), t(s.words), TABLES.zh[s.name], TABLES.zh[s.words], TABLES.en[s.name], TABLES.en[s.words]].join(' ').toLowerCase();

export function SettingsDialog({ section, reason, onSection, onClose }: { section: SettingsSection; reason?: string; onSection: (s: SettingsSection) => void; onClose: () => void }) {
  const t = useT();
  const [q, setQ] = React.useState('');
  const now = SECTIONS.find((s) => s.id === section) ?? SECTIONS[0]!;
  const hit = SECTIONS.filter((s) => !q.trim() || hay(t, s).includes(q.trim().toLowerCase()));
  const Page = now.page;
  return (
    <Dialog title={t('settings.title')} onClose={onClose} bare className="h-[min(720px,90vh)] w-[min(1000px,94vw)]">
      <div className="flex min-h-0 flex-1">
        <nav aria-label={t('settings.nav.label')} className="flex w-[clamp(176px,22vw,212px)] shrink-0 flex-col gap-0.5 overflow-y-auto border-r border-line bg-[var(--dialog-side)] p-2.5">
          <h2 className="m-0 mb-2 px-2 pt-1.5 text-sub font-semibold">{t('settings.title')}</h2>
          <label className="mb-2 flex h-8 shrink-0 items-center gap-2 rounded-md border border-line bg-well px-2.5 text-faint focus-within:outline-2 focus-within:outline-accent">
            <Search size={14} aria-hidden />
            <input type="search" value={q} onChange={(e) => setQ(e.target.value)}
              onKeyDown={(e) => {
                if (e.nativeEvent.isComposing) return;
                if (e.key === 'Escape' && q) { e.preventDefault(); setQ(''); }
                if (e.key === 'Enter' && hit[0]) { e.preventDefault(); onSection(hit[0].id); }
                if (e.key === 'ArrowDown') { e.preventDefault(); e.currentTarget.closest('nav')?.querySelector('button')?.focus(); }
              }}
              placeholder={t('settings.search.placeholder')} aria-label={t('settings.search.label')} className="min-w-0 flex-1 bg-transparent text-body text-fg outline-none placeholder:text-faint" />
          </label>
          {GROUPS.map(([g, gName]) => hit.some((s) => s.group === g) ? (
            <React.Fragment key={g}>
              {g === 'help' && <p className="m-0 mt-3 mb-1 border-t border-line px-2 pt-3 text-cap text-muted">{t(gName)}</p>}
              {hit.filter((s) => s.group === g).map(({ id, name, icon: Icon }) => (
                <button key={id} type="button" data-autofocus={id === now.id || undefined} aria-current={id === now.id ? 'page' : undefined} onClick={() => onSection(id)}
                  className={`flex min-h-8 shrink-0 items-center gap-2.5 rounded-md px-2 py-1 text-left text-body ${id === now.id ? 'bg-selected font-medium text-fg' : 'text-muted hover:bg-hover hover:text-fg'}`}>
                  <Icon size={16} strokeWidth={1.75} aria-hidden className={id === now.id ? 'shrink-0 text-accent' : 'shrink-0'} />{t(name)}
                </button>
              ))}
            </React.Fragment>
          ) : null)}
          {!hit.length ? <p role="status" className="m-0 px-2 text-cap text-faint">{t('settings.search.none')}</p> : null}
        </nav>
        <div className="flex min-w-0 flex-1 flex-col bg-panel">
          <header className="flex h-12 shrink-0 items-center justify-between border-b border-line pr-2 pl-5">
            <h3 className="m-0 text-sub font-semibold">{t(now.name)}</h3>
            <IconBtn icon={X} label={t('settings.close')} onClick={onClose} />
          </header>
          <div key={now.id} className="min-h-0 flex-1 overflow-y-auto px-5 py-4 wrap-anywhere">
            {reason ? <p role="alert" className="m-0 mb-4 rounded-md bg-[color-mix(in_srgb,var(--warn)_14%,transparent)] px-3 py-2 text-warn">{reason}</p> : null}
            <Page />
          </div>
        </div>
      </div>
    </Dialog>
  );
}
