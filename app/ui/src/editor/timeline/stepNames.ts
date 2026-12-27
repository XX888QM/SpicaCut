import type { EditStep } from '../types';
import { OPS } from '../../chat/toolCard.ts';
import { TABLES, t, type Key } from '../../i18n/index.ts';

const ENGINE = Object.entries(TABLES.zh).filter(([k]) => k.startsWith('editor.step.')).map(([k, zh]) => ({
  key: k as Key,
  names: [...zh.matchAll(/\{(\w+)\}/g)].map((m) => m[1]!),
  re: new RegExp(`^${zh.replace(/[.*+?^$()[\]\\|]/g, '\\$&').replace(/\{\w+\}/g, '(.+)')}$`),
}));

export const DONE: Record<string, Key> = {
  move_keyframe: 'editor.steps.moveKeyframe',
  change_keyframe: 'editor.steps.changeKeyframe',
  add_volume_point: 'editor.steps.addVolumePoint',
  change_volume_point: 'editor.steps.changeVolumePoint',
  move_volume_point: 'editor.steps.moveVolumePoint',
  remove_volume_point: 'editor.steps.removeVolumePoint',
  set_volume: 'editor.steps.setVolume',
  mute_clip: 'editor.steps.muteClip',
  unmute_clip: 'editor.steps.unmuteClip',
  set_fade: 'editor.steps.setFade',
  rename_clip: 'editor.steps.renameClip',
};

export function stepName(s: EditStep): string {
  if (s.op) {
    const name = t(DONE[s.op] ?? OPS[s.op] ?? 'chat.tool.timeline');
    return s.count > 1 ? t('chat.tool.opCount', { op: name, n: s.count }) : name;
  }
  for (const e of ENGINE) {
    const m = e.re.exec(s.label);
    if (m) return t(e.key, Object.fromEntries(e.names.map((n, i) => [n, m[i + 1]!])));
  }
  return s.label || t('editor.steps.edit');
}
