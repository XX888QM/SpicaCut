import { Captions, Clapperboard, Film, MoveUpRight, Music, Palette, Smile, Sparkles, Star, Type, WandSparkles, Blend, type LucideIcon } from 'lucide-react';
import type { LibraryItem, LibraryTab } from '../api';
import type { Key } from '../i18n';

export type PanelTab = 'fav' | 'media' | LibraryTab | 'caption' | 'ai';

export const TABS: { id: PanelTab; name: Key; icon: LucideIcon }[] = [
  { id: 'fav', name: 'material.tab.fav', icon: Star },
  { id: 'media', name: 'material.tab.media', icon: Film },
  { id: 'audio', name: 'material.tab.audio', icon: Music },
  { id: 'text', name: 'material.tab.text', icon: Type },
  { id: 'sticker', name: 'material.tab.sticker', icon: Smile },
  { id: 'effect', name: 'material.tab.effect', icon: Sparkles },
  { id: 'transition', name: 'material.tab.transition', icon: Blend },
  { id: 'caption', name: 'material.tab.caption', icon: Captions },
  { id: 'filter', name: 'material.tab.filter', icon: Palette },
  { id: 'animation', name: 'material.tab.animation', icon: MoveUpRight },
  { id: 'template', name: 'material.tab.template', icon: Clapperboard },
  { id: 'ai', name: 'material.tab.ai', icon: WandSparkles },
];

export const groupName = (g: string) => g.replace(/^剪映/, '') || g;

export const libText = (it: LibraryItem, lang: 'zh' | 'en') => lang === 'en'
  ? { name: it.name_en || it.name, group: it.group_en || groupName(it.group), about: it.about_en }
  : { name: it.name, group: groupName(it.group), about: it.about };

export const TAB_NAMES = Object.fromEntries(TABS.map((t) => [t.id, t.name])) as Record<PanelTab, Key>;
