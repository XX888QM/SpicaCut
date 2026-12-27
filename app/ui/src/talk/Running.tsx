import { useEd, useStore } from '../editor';
import { Btn } from '../ui/kit';
import { useT } from '../i18n/index.ts';

export function Running({ label }: { label?: string }) {
  const store = useStore();
  const t = useT();
  const r = useEd((s) => s.running) ?? (label ? { label, progress: null } : null);
  if (!r) return null;
  const p = r.progress, pct = p && p.total > 0 ? Math.round((p.done / p.total) * 100) : null;
  return (
    <div className="flex items-center gap-2" data-testid="talk-running">
      <div role="progressbar" aria-label={t('talk.run.running', { label: r.label })} aria-valuemin={0} aria-valuemax={100} aria-valuenow={pct ?? undefined}
        className="relative h-8 min-w-0 flex-1 overflow-hidden rounded-md bg-well">
        <i className={`absolute inset-y-0 left-0 bg-[color-mix(in_srgb,var(--accent)_35%,transparent)] transition-[width] ${pct === null ? 'w-full opacity-40 motion-safe:animate-pulse' : ''}`} style={pct === null ? undefined : { width: `${pct}%` }} />
        <span className="relative block truncate px-2 text-center text-cap leading-8">{t('talk.run.running', { label: r.label })}{pct !== null ? ` ${pct}%` : ''}{p?.message ? ` · ${p.message}` : ''}</span>
      </div>
      <Btn onClick={store.stopFeature}>{t('common.stop')}</Btn>
    </div>
  );
}
