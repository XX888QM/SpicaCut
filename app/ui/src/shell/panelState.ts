import type { PanelTab } from '../material/tabs';
import type { Workspace } from '../theme/workspace';

export const isTextSource = (type: string | undefined) => type === 'text' || type === 'cue';

export type Shown = { clip: string | undefined; text: boolean };

export function pinnedClip(held: Shown | null, live: Shown): string | null | undefined {
  if (!held?.clip) return undefined;
  if (!live.clip) return null;
  return held.text === live.text ? undefined : held.clip;
}

export type TabNav = { tab: PanelTab; back: PanelTab | null };

export const pickTab = (nav: TabNav, tab: PanelTab): TabNav => (tab === nav.tab ? nav : { tab, back: null });
export const followText = (nav: TabNav): TabNav => (nav.tab === 'text' ? nav : { tab: 'text', back: nav.tab });
export const leaveText = (nav: TabNav): TabNav => (nav.back ? { tab: nav.back, back: null } : nav);

export function mediaReveal(textSelected: boolean, fit: { showMedia: boolean; canMedia: boolean; pair: boolean }, props: Workspace['props']): 'text-pane' | Partial<Workspace> | null {
  if (textSelected) return 'text-pane';
  if (fit.showMedia) return null;
  return { media: true, ...(!fit.canMedia && { chat: false }), ...(!fit.pair && props && { props: null }) };
}
