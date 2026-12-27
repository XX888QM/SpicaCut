import React from 'react';
import { FolderLock, FolderPlus, X } from 'lucide-react';
import { call, toError } from '../api';
import { useT } from '../i18n';
import { Btn, IconBtn } from '../ui/kit';

export function AiFoldersNotice() {
  const t = useT();
  const go = () => {
    const box = document.getElementById('ai-folders');
    box?.scrollIntoView({ block: 'start' });
    box?.querySelector<HTMLButtonElement>('[data-testid=ai-folders-add]')?.focus({ preventScroll: true });
  };
  return (
    <div className="mb-4 flex flex-wrap items-center gap-x-3 gap-y-2 rounded-md bg-raised px-3 py-2" data-testid="ai-folders-rule">
      <FolderLock size={16} aria-hidden className="shrink-0 text-accent" />
      <p className="m-0 min-w-0 flex-[1_1_220px] text-body text-fg">{t('settings.connect.foldersRule')}</p>
      <Btn tone="quiet" onClick={go}>{t('settings.connect.foldersGo')}</Btn>
    </div>
  );
}

export function AiFolders() {
  const t = useT();
  const [list, setList] = React.useState<string[] | null>(null);
  const [trouble, setTrouble] = React.useState('');
  React.useEffect(() => { call('ai_folders_list').then(setList, (e) => setTrouble(toError(e).message)); }, []);
  const run = async (p: Promise<string[] | null>) => {
    setTrouble('');
    try { const got = await p; if (got) setList(got); } catch (e) { setTrouble(toError(e).message); }
  };
  return (
    <section id="ai-folders" className="mb-5 scroll-mt-2" data-testid="ai-folders">
      <h4 className="m-0 mb-2 text-body font-semibold text-fg">{t('settings.connect.folders')}</h4>
      <div className="divide-y divide-[var(--border)] rounded-lg bg-raised">
        {list?.length ? list.map((f) => (
          <div key={f} className="flex items-center gap-3 px-4 py-2">
            <span className="min-w-0 flex-1 break-all text-body">{f}</span>
            <IconBtn icon={X} label={t('settings.connect.removeFolderNamed', { path: f })} onClick={() => void run(call('ai_folders_remove', { path: f }))} />
          </div>
        )) : <p className="m-0 px-4 py-3 text-cap text-muted">{t('settings.connect.foldersNone')}</p>}
        <div className="px-4 py-3">
          <Btn data-testid="ai-folders-add" onClick={() => void run(call('ai_folders_add'))}><FolderPlus size={14} aria-hidden />{t('settings.connect.addFolder')}</Btn>
        </div>
      </div>
      {trouble ? <p role="alert" className="m-0 mt-2 text-cap text-err-text">{trouble}</p> : null}
      <p className="m-0 mt-2 text-cap text-faint">{t('settings.connect.foldersNote')}</p>
    </section>
  );
}
