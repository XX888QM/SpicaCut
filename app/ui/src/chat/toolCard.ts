
import { t, type Key } from '../i18n/index.ts';

export interface Card { title: string; detail?: string }

export const OPS: Record<string, Key> = {
  cut_range: 'chat.tool.op.cutRange',
  split: 'chat.tool.op.split',
  delete: 'chat.tool.op.delete',
  trim: 'chat.tool.op.trim',
  move: 'chat.tool.op.move',
  set_speed: 'chat.tool.op.speed',
  set: 'chat.tool.op.set',
  reverse: 'chat.tool.op.reverse',
  mirror: 'chat.tool.op.mirror',
  rotate: 'chat.tool.op.rotate',
  crop: 'chat.tool.op.crop',
  freeze: 'chat.tool.op.freeze',
  set_keyframe: 'chat.tool.op.addKeyframe',
  remove_keyframe: 'chat.tool.op.removeKeyframe',
  add_transition: 'chat.tool.op.addTransition',
  remove_transition: 'chat.tool.op.removeTransition',
  add_clip: 'chat.tool.op.addClip',
  insert_clip: 'chat.tool.op.addClip',
  overwrite_clip: 'chat.tool.op.overwriteClip',
  set_marker: 'chat.tool.op.setMarker',
  replace_source: 'chat.tool.op.replaceSource',
  add_track: 'chat.tool.op.addTrack',
  remove_track: 'chat.tool.op.removeTrack',
  move_track: 'chat.tool.op.moveTrack',
  set_track: 'chat.tool.op.setTrack',
  add_cue: 'chat.tool.op.addCue',
  edit_cue: 'chat.tool.op.editCue',
  set_cues: 'chat.tool.op.setCues',
  link: 'chat.tool.op.link',
  unlink: 'chat.tool.op.unlink',
  make_compound: 'chat.tool.op.makeCompound',
  break_compound: 'chat.tool.op.breakCompound',
  open_compound: 'chat.tool.op.openCompound',
  set_project: 'chat.tool.op.setProject',
  add_marker: 'chat.tool.op.addMarker',
  remove_marker: 'chat.tool.op.removeMarker',
  rename_marker: 'chat.tool.op.renameMarker',
  duplicate: 'chat.tool.op.duplicate',
  paste: 'chat.tool.op.paste',
  detach_audio: 'chat.tool.op.detachAudio',
  slip: 'chat.tool.op.slip',
  add_timeline: 'chat.tool.op.addTimeline',
  duplicate_timeline: 'chat.tool.op.duplicateTimeline',
  rename_timeline: 'chat.tool.op.renameTimeline',
  remove_timeline: 'chat.tool.op.removeTimeline',
  switch_timeline: 'chat.tool.op.switchTimeline',
  move_timeline: 'chat.tool.op.moveTimeline',
  nest_timeline: 'chat.tool.op.nestTimeline',
};

const KIND: Record<string, Key> = { koubo: 'chat.tool.kind.koubo', product: 'chat.tool.kind.product', promo: 'chat.tool.kind.promo' };
const str = (v: unknown) => (typeof v === 'string' ? v.trim() : '');
const cut = (t: string, n: number) => (t.length > n ? `${t.slice(0, n)}…` : t);

function opsLine(ops: unknown[]): string {
  const n = new Map<string, number>();
  for (const o of ops) { const k = t(OPS[str((o as { op?: unknown })?.op)] ?? 'chat.tool.timeline'); n.set(k, (n.get(k) ?? 0) + 1); }
  return [...n].map(([k, c]) => (c > 1 ? t('chat.tool.opCount', { op: k, n: c }) : k)).join(t('chat.tool.sep'));
}

export function describeTool(name: string, args: unknown, feature?: (id: string) => string | undefined): Card {
  const a = (args && typeof args === 'object' ? args : {}) as Record<string, unknown>;
  switch (name) {
    case 'jianji_projects': return { title: t('chat.tool.projects') };
    case 'jianji_open': {
      const files = Array.isArray(a.files) ? a.files.length : 0;
      return { title: a.new_name ? t('chat.tool.newProject', { name: cut(str(a.new_name), 16) }) : t('chat.tool.openProject'), detail: files ? t('chat.tool.importCount', { n: files }) : undefined };
    }
    case 'jianji_brief': return { title: t('chat.tool.brief') };
    case 'jianji_one_click': return { title: t('chat.tool.oneClick', { kind: t(KIND[str(a.kind)] ?? 'chat.tool.oneClickFallback') }), detail: a.answer ? t('chat.tool.oneClickDetail') : undefined };
    case 'jianji_timeline': {
      const ops = Array.isArray(a.ops) ? a.ops : [];
      const notes = [...new Set((Array.isArray(a.notes) ? a.notes : []).map(str).filter(Boolean))];
      return { title: ops.length ? t('chat.tool.timelineOps', { ops: opsLine(ops) }) : t('chat.tool.timeline'), detail: notes.length ? cut(notes.slice(0, 6).join(t('chat.tool.sep')), 40) : undefined };
    }
    case 'jianji_transcript': return { title: a.again ? t('chat.tool.transcriptAgain') : t('chat.tool.transcript') };
    case 'jianji_cut_talk': return { title: a.apply ? t('chat.tool.cutTalk') : t('chat.tool.cutTalkDry'), detail: typeof a.pause_to === 'number' ? t('chat.tool.pauseTo', { n: a.pause_to }) : undefined };
    case 'jianji_captions': return { title: a.fix ? t('chat.tool.captionsFix') : t('chat.tool.captions') };
    case 'jianji_music': return { title: a.off ? t('chat.tool.musicOff') : t('chat.tool.music'), detail: a.off ? undefined : t('chat.tool.musicDetail') };
    case 'jianji_voice': return str(a.text) ? { title: t('chat.tool.voice'), detail: cut(str(a.text), 24) } : { title: t('chat.tool.voices') };
    case 'jianji_look': return { title: t('chat.tool.look') };
    case 'jianji_undo': return { title: a.what === 'one_click' ? t('chat.tool.undoAll') : t('chat.tool.undo') };
    case 'jianji_export': return { title: t('chat.tool.export'), detail: a.from !== undefined || a.to !== undefined ? t('chat.tool.exportPart') : undefined };
    case 'jianji_job': return { title: t('chat.tool.job') };
    case 'jianji_actions': { const f = str(a.name); return { title: f ? t('chat.tool.actionNamed', { name: feature?.(f) ?? t('chat.tool.thisFeature') }) : t('chat.tool.actions') }; }
    case 'jianji_run': { const f = str(a.name); return { title: t('chat.tool.run', { name: feature?.(f) ?? t('chat.tool.aFeature') }) }; }
    default: return { title: t('chat.tool.other') };
  }
}
