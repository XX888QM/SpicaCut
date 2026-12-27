import React from 'react';
import { Clapperboard, FilePlus, FolderOpen, House, Search, Settings, Upload, type LucideIcon } from 'lucide-react';
import { call, toError, type ProjectInfo } from '../api';
import { newDraft, useApp } from '../App';
import { TABLES, useT, type Key } from '../i18n';
import { TABS } from '../material/tabs';
import { studioTools } from '../studio/StudioMenu';
import { openStudio } from '../studio/tools';
import { isBatchRequest } from '../studio/batchPlan';
import { Dialog } from '../ui/kit';

export function QuickSearch({ editing, close }: { editing: boolean; close: () => void }) {
  const t = useT();
  const { go, openSettings, toast } = useApp();
  const [projects, setProjects] = React.useState<ProjectInfo[]>();
  const [query, setQuery] = React.useState('');
  const [index, setIndex] = React.useState(0);
  React.useEffect(() => {
    let live = true;
    void call('project_list', { covers: false }).then((p) => { if (live) setProjects(p); }, (e) => { if (live) { setProjects([]); toast(toError(e).message, true); } });
    return () => { live = false; };
  }, [toast]);

  const rows: { label: string; icon: LucideIcon; run: () => void }[] = [];
  const q = query.trim().toLowerCase();
  if (isBatchRequest(query)) {
    rows.push({ label: t('batch.fromPrompt'), icon: Clapperboard, run: () => openStudio('batch', { instruction: query.trim() }) });
  }
  const add = (key: Key, icon: LucideIcon, run: () => void) => {
    if ([TABLES.zh[key], TABLES.en[key]].some((s) => s?.toLowerCase().includes(q))) rows.push({ label: t(key), icon, run });
  };
  const create = (params = '') => void newDraft(params).then(go, (e) => toast(toError(e).message, true));
  add('home.start.begin', FilePlus, () => create());
  if (editing) {
    add('shell.top.home', House, () => go('#/home'));
    add('shell.top.export', Upload, () => dispatchEvent(new CustomEvent('yx-editor-action', { detail: { kind: 'export' } })));
    for (const tab of TABS) add(tab.name, tab.icon, () => dispatchEvent(new CustomEvent('yx-open-tab', { detail: tab.id })));
  } else {
    add('home.start.card.auto', Clapperboard, () => create('tab=ai&make=auto'));
    add('home.start.card.talk', Clapperboard, () => create('tab=ai&make=talk'));
    add('home.start.card.captions', Clapperboard, () => create('tab=caption'));
    add('home.nav.library', FolderOpen, () => go('#/library'));
    add('home.nav.templates', FolderOpen, () => go('#/templates'));
    add('home.nav.trash', FolderOpen, () => go('#/trash'));
  }
  for (const item of studioTools) add(item.title, item.icon, () => openStudio(item.id));
  add('settings.title', Settings, () => openSettings());
  for (const section of ['models', 'storage', 'connect', 'about'] as const) add(`settings.section.${section}`, Settings, () => openSettings(section));
  const actions = rows.length;
  for (const p of projects ?? []) {
    if (p.name.toLowerCase().includes(q)) rows.push({ label: p.name, icon: Clapperboard, run: () => go(`#/edit/${p.id}`) });
  }

  const pick = (i: number) => { if (rows[i]) { close(); rows[i].run(); } };
  return (
    <Dialog title={t('shell.search.title')} onClose={close} className="w-[min(540px,90vw)]">
      <label className="m-3 flex shrink-0 items-center gap-2 rounded-md bg-well px-3 text-muted focus-within:outline-2 focus-within:outline-accent">
        <Search size={16} aria-hidden />
        <input data-autofocus type="search" value={query} className="h-9 min-w-0 flex-1 bg-transparent text-fg outline-none placeholder:text-faint"
          placeholder={t('shell.search.title')} aria-label={t('shell.search.title')} role="combobox" aria-expanded aria-controls="quick-results"
          aria-activedescendant={rows.length ? 'quick-' + index : undefined}
          onChange={(e) => { setQuery(e.target.value); setIndex(0); }}
          onKeyDown={(e) => {
            if (e.nativeEvent.isComposing || !rows.length) return;
            if (e.key === 'Enter') { e.preventDefault(); if (!e.repeat) pick(index); }
            if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
              e.preventDefault();
              const next = (index + (e.key === 'ArrowDown' ? 1 : -1) + rows.length) % rows.length;
              setIndex(next);
              document.getElementById('quick-' + next)?.scrollIntoView({ block: 'nearest' });
            }
          }} />
      </label>
      <div role="listbox" id="quick-results" aria-label={t('shell.search.title')} className="max-h-[52vh] overflow-y-auto px-2 pb-2">
        {rows.map(({ label, icon: Icon }, i) => (
          <button key={i} id={'quick-' + i} type="button" role="option" aria-selected={index === i} tabIndex={-1}
            title={label} onMouseMove={() => setIndex(i)} onClick={() => pick(i)}
            className={`flex h-9 w-full items-center gap-2 rounded-md px-3 text-left text-body ${index === i ? 'bg-selected text-fg' : 'text-muted'}`}>
            <Icon size={15} aria-hidden className={index === i ? 'shrink-0 text-accent' : 'shrink-0'} /><span className="min-w-0 flex-1 truncate">{label}</span>
            <span className="text-cap text-muted">{t(i < actions ? 'shell.search.action' : 'home.drafts.list')}</span>
          </button>
        ))}
      </div>
      {!rows.length && <p role="status" className="mb-6 text-center text-muted">{t(projects ? 'shell.search.empty' : 'common.loading')}</p>}
    </Dialog>
  );
}
