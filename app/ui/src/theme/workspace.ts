import type { LayoutKind } from '../editor/player/ViewerHeader';

export interface Workspace {
  viewerLayout: LayoutKind;
  materialW: number;
  propsW: number;
  timelineH: number;
  chatW: number;
  chat: boolean;
  media: boolean;
  props: boolean | null;
  swapped: boolean;
}

export function readWorkspace(storage: Pick<Storage, 'getItem'> | null, width: number): Workspace {
  const read = (key: keyof Workspace) => storage?.getItem('yx.' + key);
  const size = (key: keyof Workspace) => {
    const n = Number(read(key));
    return Number.isFinite(n) && n > 0 ? n : 0;
  };
  const flag = (key: keyof Workspace) => read(key) === '1' ? true : read(key) === '0' ? false : null;
  const kind = read('viewerLayout');
  return {
    viewerLayout: kind === 'portraitLeft' || kind === 'portraitRight' ? kind : 'standard',
    materialW: size('materialW'), propsW: size('propsW'), timelineH: size('timelineH'), chatW: size('chatW'),
    chat: flag('chat') ?? width >= 1700, media: flag('media') ?? true, props: flag('props'), swapped: flag('swapped') ?? false,
  };
}

export function saveWorkspace(storage: Pick<Storage, 'setItem' | 'removeItem'>, patch: Partial<Workspace>) {
  for (const [key, v] of Object.entries(patch)) {
    if (v == null || v === 0) storage.removeItem('yx.' + key);
    else storage.setItem('yx.' + key, typeof v === 'boolean' ? (v ? '1' : '0') : String(v));
  }
}

function size(n: number, min: number, max: number) {
  return { min, max, value: Math.min(max, Math.max(min, Math.round(n))) };
}

export function fitWorkspace(w: number, h: number, prefs: Workspace) {
  const gap = 4, stageMin = 340, mediaMin = 308, propsMin = 286;
  const chat = size(prefs.chatW || (w > 2000 ? 380 : 340), 300, Math.max(300, Math.min(560, w - stageMin - gap)));
  const room = w - (prefs.chat ? chat.value : 44) - gap;
  const pair = room >= stageMin + mediaMin + propsMin + 2 * gap;
  const canMedia = room >= stageMin + mediaMin + gap;
  const canProps = room >= stageMin + propsMin + gap;
  const showMedia = canMedia && prefs.media && (pair || !prefs.props);
  const showProps = canProps && (prefs.props ?? (pair || !showMedia));
  const kind = showMedia || showProps ? prefs.viewerLayout : 'standard';
  const available = room - stageMin - gap * (Number(showMedia) + Number(showProps));
  const single = kind !== 'standard' && !(showMedia && showProps);
  const inspector = size(prefs.propsW || (single ? room * 0.55 : w * 0.21), propsMin,
    Math.max(propsMin, Math.min(480, available - (showMedia ? mediaMin : 0))));
  const media = size(prefs.materialW || (single ? room * 0.55 : w * 0.30), mediaMin,
    Math.max(mediaMin, Math.min(860, available - (showProps ? inspector.value : 0))));
  if (showMedia && showProps) inspector.max = Math.min(inspector.max, available - media.value);
  const timeline = size(prefs.timelineH || h * 0.42, 190, Math.max(190, h - 230 - gap));

  const sides = [...(showMedia ? ['media'] : []), ...(showProps ? ['props'] : [])];
  if (prefs.swapped) sides.reverse();
  const stage = kind === 'portraitLeft' ? 0 : kind === 'portraitRight' ? sides.length : Number(prefs.swapped ? showProps : showMedia);
  sides.splice(stage, 0, 'stage');
  const columns = sides.map((s) => s === 'stage' ? 'minmax(0, 1fr)' : (s === 'media' ? media.value : inspector.value) + 'px');
  const bottom = sides.map((s) => s === 'stage' && kind !== 'standard' ? 'stage' : 'time');
  const gridTemplate = '"' + sides.join(' ') + '" minmax(0, 1fr) "' + bottom.join(' ') + '" ' + timeline.value + 'px / ' + columns.join(' ');
  return { kind, showMedia, showProps, canMedia, canProps, pair, gridTemplate, media, inspector, chat, timeline,
    mediaLeft: sides.indexOf('media') < stage, propsLeft: sides.indexOf('props') < stage };
}
