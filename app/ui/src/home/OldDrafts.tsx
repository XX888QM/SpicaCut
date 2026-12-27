import React from 'react';
import { CircleCheck, Loader2 } from 'lucide-react';
import { call, toError, type OldDraft, type OldDraftImported } from '../api';
import { useApp } from '../App';
import { useT } from '../i18n';
import { usDuration, when } from '../lib/format';
import { Btn, Dialog } from '../ui/kit';

export function OldDrafts({ onClose, onImported }: { onClose: () => void; onImported: () => void }) {
  const t = useT();
  const { go } = useApp();
  const [list, setList] = React.useState<OldDraft[] | null>(null);
  const [trouble, setTrouble] = React.useState('');
  const [busy, setBusy] = React.useState('');
  const [done, setDone] = React.useState<{ from: OldDraft; got: OldDraftImported } | null>(null);
  React.useEffect(() => { call('old_drafts_list').then(setList, (e) => { setList([]); setTrouble(toError(e).message); }); }, []);

  const pick = async (d: OldDraft) => {
    setBusy(d.path); setTrouble('');
    try { const got = await call('old_draft_import', { path: d.path }); setDone({ from: d, got }); onImported(); } catch (e) { setTrouble(toError(e).message); }
    setBusy('');
  };

  return (
    <Dialog title={t('home.drafts.openOld')} onClose={onClose} className="w-[min(560px,94vw)]">
      <div className="flex max-h-[70vh] flex-col gap-3 overflow-y-auto p-5">
        {done ? (
          <>
            <p className="m-0 flex items-center gap-2 text-sub font-semibold"><CircleCheck size={20} aria-hidden className="text-ok" />{t('home.old.imported', { name: done.got.name ?? done.from.name })}</p>
            {done.got.notCarried.length ? (
              <>
                <p className="m-0 text-muted">{t('home.old.notCarriedHint')}</p>
                <ul className="m-0 list-disc pl-5 text-body" aria-label={t('home.old.notCarried')}>{done.got.notCarried.map((s, i) => <li key={i}>{s}</li>)}</ul>
              </>
            ) : <p className="m-0 text-muted">{t('home.old.allCarried')}</p>}
            {done.got.changed.length ? (
              <>
                <p className="m-0 text-muted">{t('home.old.changedHint')}</p>
                <ul className="m-0 list-disc pl-5 text-body text-muted" aria-label={t('home.old.changed')}>{done.got.changed.map((s, i) => <li key={i}>{s}</li>)}</ul>
              </>
            ) : null}
            <div className="flex justify-end gap-2">
              <Btn onClick={onClose}>{t('home.old.notNow')}</Btn>
              <Btn tone="primary" onClick={() => { onClose(); go(`#/edit/${done.got.id}`); }}>{t('home.old.openThis')}</Btn>
            </div>
          </>
        ) : (
          <>
            <p className="m-0 text-muted">{t('home.old.intro')}</p>
            {trouble ? <p role="alert" className="m-0 text-err-text">{trouble}</p> : null}
            {!list ? <p className="m-0 flex items-center gap-2 text-muted"><Loader2 size={14} aria-hidden className="animate-spin" />{t('home.old.searching')}</p>
              : !list.length && !trouble ? <p className="m-0 py-6 text-center text-muted">{t('home.old.none')}</p>
                : (
                  <ul className="m-0 flex list-none flex-col gap-1 p-0">
                    {list.map((d) => (
                      <li key={d.path} className="flex items-center gap-3 rounded-lg bg-well px-3 py-2">
                        <div className="min-w-0 flex-1">
                          <p className="m-0 truncate text-body">{d.name}</p>
                          <p className="m-0 text-cap text-faint">{[d.duration ? usDuration(d.duration) : '', d.modifiedAt ? t('home.old.editedAt', { when: when(d.modifiedAt) }) : ''].filter(Boolean).join(' · ')}</p>
                        </div>
                        <Btn tone="primary" disabled={!!busy} onClick={() => void pick(d)} aria-label={t('home.old.importNamed', { name: d.name })}>{busy === d.path ? t('home.old.importing') : t('home.old.import')}</Btn>
                      </li>
                    ))}
                  </ul>
                )}
          </>
        )}
      </div>
    </Dialog>
  );
}
