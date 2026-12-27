import React from 'react';
import { FileUp } from 'lucide-react';
import { call, type ModelPack } from '../api';
import { bytes } from '../lib/format';
import { Btn } from '../ui/kit';
import { useLang, useT } from '../i18n';

export async function installFromFiles(id: string, paths?: string[]): Promise<boolean> {
  const files = paths ?? (await call('dialog_pick_files'));
  if (!files.length) return false;
  await call('models_install_file', { id, paths: files });
  return true;
}

export const skippedOf = (p: ModelPack) => (p.files ?? []).filter((f) => f.optional && f.noUrl && !f.installed && f.title);
export const needsFiles = (p: ModelPack) => (p.noUrl && p.status !== 'installed') || skippedOf(p).length > 0;

export function useFromFile(p: ModelPack, onDone: () => void, primary?: boolean) {
  const t = useT();
  const { lang } = useLang();
  const [busy, setBusy] = React.useState(false);
  const [said, setSaid] = React.useState<{ text: string; bad: boolean } | null>(null);
  const [found, setFound] = React.useState<string[]>([]);
  const skipped = skippedOf(p);
  const want = needsFiles(p);
  React.useEffect(() => {
    if (want) call('models_locate', { id: p.id }).then(setFound, () => setFound([]));
    else setFound([]);
  }, [p.id, want, p.status]);
  const go = async (paths?: string[]) => {
    setBusy(true); setSaid(null);
    try {
      if (await installFromFiles(p.id, paths)) { setSaid({ text: t('settings.models.fromFileDone', { name: p.name }), bad: false }); onDone(); }
    } catch (e) { setSaid({ text: (e as { message: string }).message, bad: true }); }
    setBusy(false);
  };
  const sep = t('settings.sep');
  const names = skipped.map((f) => (lang === 'en' ? f.titleEn ?? f.name : f.title)).join(sep);
  const needed = (p.files ?? []).filter((f) => (p.noUrl && p.status !== 'installed' ? !f.optional : f.optional && f.noUrl && !f.installed));
  return {
    button: <Btn tone={primary ? 'primary' : 'plain'} disabled={busy} onClick={() => void go()} data-testid={`from-file-${p.id}`}><FileUp size={14} aria-hidden />{busy ? t('settings.models.installing') : t('settings.models.fromFile')}</Btn>,
    note: !want && !said ? null : (
      <div className="mt-2 flex flex-col gap-1 text-cap" data-testid={`pack-note-${p.id}`}>
        {p.noUrl && p.status !== 'installed' ? <p className="m-0 text-warn">{t('settings.models.noUrl')}</p> : null}
        {skipped.length && p.status === 'installed' ? <p className="m-0 text-warn">{t('settings.models.skippedAfter', { names })}</p> : null}
        {skipped.length && p.status !== 'installed' && !p.noUrl ? <p className="m-0 text-muted">{t('settings.models.skippedBefore', { names })}</p> : null}
        {want && needed.length ? <p className="m-0 text-muted">{t('settings.models.needFiles', { files: needed.map((f) => t('settings.models.fileSize', { name: f.name, size: bytes(f.size) })).join(sep) })}</p> : null}
        {found.length ? (
          <div className="flex items-center gap-2">
            <p className="m-0 min-w-0 flex-1 break-all text-muted">{t('settings.models.foundHere', { paths: found.join(sep) })}</p>
            <Btn className="h-7 shrink-0 px-2.5" disabled={busy} onClick={() => void go(found)}>{t('settings.models.useFound')}</Btn>
          </div>
        ) : null}
        {said ? <p role={said.bad ? 'alert' : 'status'} className={`m-0 ${said.bad ? 'text-err-text' : 'text-ok'}`}>{said.text}</p> : null}
      </div>
    ),
    go,
  };
}
