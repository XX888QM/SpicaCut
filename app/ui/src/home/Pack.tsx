import React from 'react';
import { CircleCheck, FileArchive, Folder, FolderOpen, Loader2 } from 'lucide-react';
import { call, on, toError, type PackOpened, type PackPlan, type Packed, type ProjectInfo } from '../api';
import { useApp } from '../App';
import { useT } from '../i18n';
import { bytes } from '../lib/format';
import { Btn, Check2, Dialog, Segmented } from '../ui/kit';

function Progress({ label }: { label: string }) {
  const t = useT();
  const [p, setP] = React.useState(0);
  React.useEffect(() => on('pack:progress', ({ done, total }) => setP(total ? done / total : 0)), []);
  return (
    <div className="flex items-center gap-3">
      <div className="yx-blade flex-1" data-part="" style={{ '--yx-part': p } as React.CSSProperties} role="progressbar" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(p * 100)} />
      <span className="w-10 text-right text-cap text-muted tabular-nums">{Math.round(p * 100)}%</span>
      <Btn onClick={() => void call('pack_cancel')}>{t('home.pack.stop')}</Btn>
    </div>
  );
}

const bold = (s: string) => s.split('**').map((x, i) => (i % 2 ? <strong key={i}>{x}</strong> : x));

const List = ({ label, items }: { label: string; items: string[] }) => (
  <ul aria-label={label} className="m-0 max-h-28 list-disc overflow-y-auto pl-5 text-cap text-muted">{items.map((t) => <li key={t} className="break-all">{t}</li>)}</ul>
);

export function PackDialog({ d, onClose }: { d: ProjectInfo; onClose: () => void }) {
  const t = useT();
  const [plan, setPlan] = React.useState<PackPlan | null>(null);
  const [history, setHistory] = React.useState(false);
  const [fonts, setFonts] = React.useState(false);
  const [masksOk, setMasksOk] = React.useState(false);
  const [zip, setZip] = React.useState(true);
  const [state, setState] = React.useState<'ready' | 'packing' | 'done'>('ready');
  const [done, setDone] = React.useState<Packed | null>(null);
  const [trouble, setTrouble] = React.useState('');
  React.useEffect(() => {
    let current = true;
    setPlan(null); setTrouble(''); setMasksOk(false);
    call('pack_plan', { id: d.id, history, fonts }).then((p) => { if (current) setPlan(p); }, (e) => { if (current) setTrouble(toError(e).message); });
    return () => { current = false; };
  }, [d.id, history, fonts]);
  const start = async () => {
    setTrouble('');
    const dir = await call('dialog_pick_folder').catch(() => null);
    if (!dir) return;
    setState('packing');
    try { setDone(await call('pack_start', { id: d.id, dir, zip, history, fonts, ...(masksOk ? { masksOk } : {}) })); setState('done'); } catch (e) { setTrouble(toError(e).message); setState('ready'); }
  };
  return (
    <Dialog title={t('home.pack.title', { name: d.name })} onClose={() => { if (state === 'packing') void call('pack_cancel'); onClose(); }} className="w-[min(520px,94vw)]">
      <div className="flex flex-col gap-3 p-5">
        {done ? (
          <>
            <p className="m-0 flex items-center gap-2 text-sub font-semibold"><CircleCheck size={20} aria-hidden className="text-ok" />{t('home.pack.done', { size: bytes(done.bytes) })}</p>
            <p className="m-0 break-all text-muted" data-testid="pack-path">{done.path}</p>
            <p className="m-0 text-muted">{t('home.pack.copyHint')}</p>
            {done.fonts.length ? <p className="m-0 text-muted">{t('home.pack.fonts', { list: done.fonts.join(t('home.pack.sep')) })}</p> : null}
            {done.missing.length ? <><p className="m-0 text-warn">{t('home.pack.leftOut')}</p><List label={t('home.pack.leftOutList')} items={done.missing} /></> : null}
            <div className="flex justify-end gap-2">
              <Btn onClick={() => void call('app_reveal', { path: done.path })}><FolderOpen size={14} aria-hidden />{t('home.pack.reveal')}</Btn>
              <Btn tone="primary" onClick={onClose}>{t('home.pack.ok')}</Btn>
            </div>
          </>
        ) : (
          <>
            {state === 'ready' && <Check2 on={history} onChange={setHistory}>{t('home.pack.history')}</Check2>}
            {!plan && !trouble ? <p className="m-0 flex items-center gap-2 text-muted"><Loader2 size={14} aria-hidden className="animate-spin" />{t('home.pack.sizing')}</p> : null}
            {plan ? (
              <div data-testid="pack-plan" className="flex flex-col gap-2">
                <p className="m-0">{bold(t('home.pack.summary', { files: plan.files, size: bytes(plan.bytes), outside: plan.outside ? t('home.pack.outside', { n: plan.outside }) : '' }))}</p>
                {plan.fonts.length ? <p className="m-0 text-muted">{t('home.pack.fontsLocal', { list: plan.fonts.join(t('home.pack.sep')) })}</p> : null}
                {plan.fonts.length && state === 'ready' ? <Check2 on={fonts} onChange={setFonts}>{t('home.pack.withFonts')}</Check2> : null}
                {plan.masked.length ? <>
                  <p role="alert" className="m-0 text-warn" data-testid="pack-masked">{t('home.pack.masked', { list: plan.masked.join(t('home.pack.sep')) })}</p>
                  {state === 'ready' && <Check2 on={masksOk} onChange={setMasksOk}>{t('home.pack.maskedOk')}</Check2>}
                </> : null}
                {plan.missing.length ? <><p className="m-0 text-warn">{t('home.pack.missingPlan')}</p><List label={t('home.pack.missingList')} items={plan.missing} /></> : null}
              </div>
            ) : null}
            {trouble ? <p role="alert" className="m-0 text-err-text">{trouble}</p> : null}
            {state === 'packing' ? <Progress label={t('home.pack.progress')} /> : (
              <div className="flex items-center justify-between gap-3">
                <Segmented label={t('home.pack.packAs')} value={zip ? 'zip' : 'dir'} onChange={(v) => setZip(v === 'zip')}
                  options={[{ value: 'zip', label: t('home.pack.zip') }, { value: 'dir', label: t('home.pack.dir') }]} />
                <Btn tone="primary" disabled={!plan || (plan.masked.length > 0 && !masksOk)} onClick={() => void start()}>{t('home.pack.start')}</Btn>
              </div>
            )}
          </>
        )}
      </div>
    </Dialog>
  );
}

export function OpenPackDialog({ onClose, onOpened }: { onClose: () => void; onOpened: () => void }) {
  const t = useT();
  const { go } = useApp();
  const [name, setName] = React.useState('');
  const [busy, setBusy] = React.useState(false);
  const [got, setGot] = React.useState<PackOpened | null>(null);
  const [trouble, setTrouble] = React.useState('');
  const open = async (pick: 'dialog_pick_zip' | 'dialog_pick_folder') => {
    setTrouble('');
    const path = await call(pick).catch(() => null);
    if (!path) return;
    setBusy(true);
    try { setGot(await call('pack_open', { path, ...(name.trim() ? { name: name.trim() } : {}) })); onOpened(); } catch (e) { setTrouble(toError(e).message); }
    setBusy(false);
  };
  return (
    <Dialog title={t('home.drafts.openPack')} onClose={() => { if (busy) void call('pack_cancel'); onClose(); }} className="w-[min(520px,94vw)]">
      <div className="flex flex-col gap-3 p-5">
        {got ? (
          <>
            <p className="m-0 flex items-center gap-2 text-sub font-semibold"><CircleCheck size={20} aria-hidden className="text-ok" />{t('home.pack.opened', { name: got.name })}</p>
            {got.fonts.length ? <p className="m-0 text-muted">{t('home.pack.fontsDraftOnly', { list: got.fonts.join(t('home.pack.sep')) })}</p> : null}
            {got.missing.length ? <><p className="m-0 text-warn">{t('home.pack.stillMissing')}</p><List label={t('home.pack.missingList')} items={got.missing} /></> : <p className="m-0 text-muted">{t('home.pack.allHere')}</p>}
            <div className="flex justify-end gap-2">
              <Btn onClick={onClose}>{t('home.pack.notNow')}</Btn>
              <Btn tone="primary" onClick={() => { onClose(); go(`#/edit/${got.id}`); }}>{t('home.pack.openThis')}</Btn>
            </div>
          </>
        ) : (
          <>
            <p className="m-0 text-muted">{t('home.pack.openHint')}</p>
            <label className="flex flex-col gap-1.5 text-cap text-muted">{t('home.pack.rename')}
              <input value={name} onChange={(e) => setName(e.target.value)} maxLength={60} aria-label={t('home.pack.newName')}
                className="h-8 rounded-md border border-transparent bg-well px-2.5 text-body text-fg outline-none placeholder:text-faint focus:border-accent" />
            </label>
            {trouble ? <p role="alert" className="m-0 text-err-text">{trouble}</p> : null}
            {busy ? <Progress label={t('home.pack.openProgress')} /> : (
              <div className="flex justify-end gap-2">
                <Btn onClick={() => void open('dialog_pick_folder')}><Folder size={14} aria-hidden />{t('home.pack.pickFolder')}</Btn>
                <Btn tone="primary" onClick={() => void open('dialog_pick_zip')}><FileArchive size={14} aria-hidden />{t('home.pack.pickZip')}</Btn>
              </div>
            )}
          </>
        )}
      </div>
    </Dialog>
  );
}
