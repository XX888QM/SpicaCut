import { Blocks, ChevronDown, Clapperboard, FilePenLine, Film, Layers, ListVideo, PanelsTopLeft, ScanLine, SwatchBook } from 'lucide-react';
import { useT } from '../i18n';
import { Menu, MenuItem } from '../ui/kit';
import { openStudio, type StudioProps } from './tools';

export const studioTools = [
  { id: 'highlights', title: 'home.start.highlights', icon: Clapperboard },
  { id: 'batch', title: 'home.start.batch', icon: Layers },
  { id: 'broll', title: 'studio.broll', icon: Film },
  { id: 'brand', title: 'studio.brand', icon: SwatchBook },
  { id: 'platforms', title: 'studio.platforms', icon: PanelsTopLeft },
  { id: 'preflight', title: 'studio.preflight', icon: ScanLine },
  { id: 'publish', title: 'studio.publish', icon: FilePenLine },
  { id: 'jobs', title: 'home.nav.jobs', icon: ListVideo },
] as const;

export function StudioMenu({ draftId, store }: Pick<StudioProps, 'draftId' | 'store'>) {
  const t = useT();
  return (
    <Menu align="right" className="min-w-48" button={({ ref, open, toggle }) => (
      <button type="button" ref={ref} aria-label={t('studio.tools')} title={t('studio.tools')}
        aria-haspopup="menu" aria-expanded={open} onClick={toggle}
        className={draftId ? 'flex h-8 shrink-0 items-center gap-1.5 rounded-md px-2.5 text-body text-fg hover:bg-hover aria-expanded:bg-pressed' : 'yx-launch-item'}>
        <Blocks size={draftId ? 16 : 21} strokeWidth={1.75} aria-hidden />
        <span className={draftId ? 'max-[1010px]:sr-only' : 'inline-flex items-center gap-0.5'}>{t('studio.tools')}{!draftId && <ChevronDown size={12} aria-hidden />}</span>
        {draftId && <ChevronDown size={14} aria-hidden />}
      </button>
    )}>
      {(close) => studioTools.map(({ id, icon, title }) => (
        <MenuItem key={id} icon={icon} data-studio-tool={id} onClick={() => { close(); openStudio(id, { draftId, store }); }}>
          {t(title)}
        </MenuItem>
      ))}
    </Menu>
  );
}
