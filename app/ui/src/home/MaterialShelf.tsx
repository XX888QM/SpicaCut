import React from 'react';
import { useLang, useT } from '../i18n';
import { Btn } from '../ui/kit';
import { call, toError, type LibraryItem, type LibraryTab } from '../api';
import { LibraryCard } from '../material/Cards';
import { libText, TAB_NAMES } from '../material/tabs';

export function MaterialShelf({ tabs, title, hint, onPick }: { tabs: LibraryTab[]; title: string; hint: string; onPick?: (it: LibraryItem) => void }) {
  const t = useT();
  const { lang } = useLang();
  const [tab, setTab] = React.useState(tabs[0]!);
  const [items, setItems] = React.useState<LibraryItem[] | null>(null);
  const [group, setGroup] = React.useState('');
  const [query, setQuery] = React.useState('');
  const [error, setError] = React.useState('');
  const [reload, setReload] = React.useState(0);
  React.useEffect(() => {
    let live = true;
    setItems(null);
    setError('');
    call('library_list', { tab }).then((v) => { if (live) { setItems(v); setGroup(''); } }, (e) => { if (live) setError(toError(e).message); });
    return () => { live = false; };
  }, [tab, reload]);
  const groups = new Map(items?.filter((i) => i.group).map((i) => [i.group, libText(i, lang).group]));
  const q = query.trim().toLowerCase();
  const shown = items?.filter((i) => {
    if (group && i.group !== group) return false;
    const text = libText(i, lang);
    return !q || [text.name, text.group, i.name].some((v) => v.toLowerCase().includes(q));
  }) ?? [];
  return (
    <section aria-labelledby="shelf-title">
      <div className="mb-3 flex flex-wrap items-center gap-3">
        {onPick ? <h1 id="shelf-title" className="m-0 mr-auto text-title font-semibold">{title}</h1> : <>
          <h2 id="shelf-title" className="sr-only">{title}</h2>
          <p className="m-0 min-w-48 flex-1 text-muted">{hint}</p>
        </>}
        <input type="search" aria-label={t('home.shelf.search')} placeholder={t('home.shelf.search')} value={query}
          onChange={(e) => setQuery(e.target.value)} className="h-8 w-56 rounded-md border border-line bg-well px-2 placeholder:text-muted" />
      </div>
      {onPick && <p className="mb-4 border-b border-line pb-3 text-muted">{hint}</p>}
      {tabs.length > 1 ? (
        <div role="group" aria-label={t('home.shelf.category')} className="mb-3 flex flex-wrap gap-1">
          {tabs.map((k) => (
            <button key={k} type="button" aria-pressed={k === tab} onClick={() => { setGroup(''); setTab(k); }}
              className={`h-8 rounded-md px-3 text-body ${k === tab ? 'bg-[var(--nav-selected)] font-semibold text-fg' : 'text-muted hover:bg-hover hover:text-fg'}`}>{t(TAB_NAMES[k])}</button>
          ))}
        </div>
      ) : null}
      <div className="mb-4 flex flex-wrap gap-1.5" role="group" aria-label={t('home.shelf.subcategory')}>
        {['', ...groups.keys()].map((g) => (
          <button key={g || 'all'} type="button" aria-pressed={g === group} onClick={() => setGroup(g)}
            className={`h-7 rounded-md px-2.5 text-cap ${g === group ? 'bg-selected font-semibold text-accent' : 'bg-field text-muted hover:text-fg'}`}>{g ? groups.get(g) : t('home.shelf.all')}</button>
        ))}
      </div>
      {error ? <div role="alert" className="flex flex-wrap items-center gap-3 break-all text-err-text">{error}<Btn onClick={() => setReload((v) => v + 1)}>{t('common.retry')}</Btn></div>
        : !items ? <p role="status" className="text-muted">{t('common.loading')}</p>
        : !shown.length && <div className="flex flex-col items-center gap-3 py-14 text-muted">
          {t(q ? 'home.shelf.noMatch' : 'home.shelf.empty')}
          {(q || group) && <Btn onClick={() => { setQuery(''); setGroup(''); }}>{t('home.library.reset')}</Btn>}
        </div>}
      <ul className="m-0 grid list-none grid-cols-[repeat(auto-fill,minmax(132px,1fr))] gap-3 p-0" onClick={(e) => {
        const li = (e.target as HTMLElement).closest('li');
        if (!onPick || !li || (e.target as HTMLElement).closest('button')) return;
        const it = shown[[...li.parentElement!.children].indexOf(li)];
        if (it) onPick(it);
      }}>
        {shown.map((it) => <LibraryCard key={it.id} it={it} onAdd={onPick ? () => onPick(it) : undefined} addLabel={t('home.shelf.useForNew')} />)}
      </ul>
    </section>
  );
}
