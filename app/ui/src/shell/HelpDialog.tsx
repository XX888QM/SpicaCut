import { SHORTCUTS, useKeymap } from '../editor/timeline/keys';
import { useT } from '../i18n';
import { Dialog } from '../ui/kit';

const FLOWS = ['drag', 'workspace', 'auto', 'speech', 'mask', 'export'] as const;

export function HelpDialog({ onClose }: { onClose: () => void }) {
  const t = useT();
  useKeymap();
  const groups = [...new Set(SHORTCUTS.map((k) => k.group))];
  return (
    <Dialog title={t('shell.help.title')} onClose={onClose} className="h-[min(680px,90vh)] w-[min(720px,94vw)]">
      <div className="min-h-0 flex-1 overflow-y-auto p-5">
        {FLOWS.map((f) => (
          <section key={f} className="mb-4">
            <h3 className="m-0 mb-1 text-body font-semibold">{t(`shell.help.${f}.title`)}</h3>
            <p className="m-0 max-w-[72ch] text-muted">{t(`shell.help.${f}.steps`)}</p>
          </section>
        ))}
        <h3 className="m-0 mt-6 mb-2 border-t border-line pt-4 text-body font-semibold">{t('shell.help.shortcuts')}</h3>
        {groups.map((g) => (
          <section key={g} className="mb-3">
            <h4 className="m-0 mb-1 text-cap font-semibold text-muted">{g}</h4>
            <dl className="m-0 grid grid-cols-[minmax(110px,auto)_1fr] gap-x-4 gap-y-1.5">
              {SHORTCUTS.filter((k) => k.group === g).map((k) => (
                <div key={k.keys + k.does} className="contents">
                  <dt className="font-mono text-cap text-fg">{k.keys}</dt>
                  <dd className="m-0 text-muted">{k.does}</dd>
                </div>
              ))}
            </dl>
          </section>
        ))}
      </div>
    </Dialog>
  );
}
