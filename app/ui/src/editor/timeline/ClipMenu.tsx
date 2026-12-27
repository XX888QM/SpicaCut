import * as React from 'react';
import { Floating } from './Floating';
import type { Commands } from '../commands';
import { clipLen, findClip } from '../geom';
import { gapsOf, hasSound } from '../commands';
import { SECOND, type Op } from '../types';
import { call, type MediaItem } from '../../api';
import { useEd, useStore } from '../store';
import { useFeatures } from './Popups';
import { useKeymap } from './keys';
import { hint } from './keymap';
import { canReselect } from './Reselect';
import { saveClip } from './SavedClips';
import { useT } from '../../i18n/index.ts';

export interface MenuAt { x: number; y: number; clip: string }

export function ClipMenu({ at, cmd, enter, onClose }: { at: MenuAt; cmd: Commands; enter: (clipId: string) => Promise<void>; onClose: () => void }) {
  const store = useStore();
  const project = useEd((s) => s.project);
  const selection = useEd((s) => s.selection);
  const many = selection.length > 1;
  const [choices, setChoices] = React.useState<MediaItem[]>([]);
  const draftId = store.backend.draftId?.();
  React.useEffect(() => {
    if (!draftId) return;
    let active = true;
    void call('media_list', { id: draftId }).then((ms) => { if (active) setChoices(ms); }, () => {});
    return () => { active = false; };
  }, [draftId]);
  const hit = project ? findClip(project, at.clip) : undefined;
  const can = useFeatures();
  const t = useT();
  useKeymap();

  if (!hit) return null;
  const { clip, track } = hit;
  const video = clip.source.type === 'video';
  const locked = !!track.locked;
  const overClip = clip.start <= store.state.playhead && store.state.playhead < clip.start + clipLen(clip);
  const media = clip.source.type === 'video' || clip.source.type === 'image' || clip.source.type === 'audio';
  const picked = selection.map((id) => findClip(project!, id)).filter((h) => !!h && !h.track.locked);
  const pics = picked.filter((h) => h!.clip.source.type === 'video' || h!.clip.source.type === 'image').map((h) => h!.clip);
  const vids = pics.filter((c) => c.source.type === 'video');
  const pop = (name: string) => store.set({ popup: { kind: 'feature', name, clips: pics.map((c) => c.id), x: at.x, y: at.y } });
  type Item = [string, () => unknown, string?, boolean?];
  const sound = hasSound(clip) && !track.locked;
  const path = 'path' in clip.source ? clip.source.path : '';
  const streams = choices.find((m) => m.path === path)?.audioStreams ?? 0;
  const addStreams = () => {
    if (clip.source.type !== 'video') return;
    const ops: Op[] = [], ids = [clip.id];
    for (let stream = 1; stream < streams; stream++) {
      if (project?.tracks.some((tr) => tr.clips.some((c) => c.source.type === 'audio' && c.source.path === path && c.source.stream === stream && c.start === clip.start && c.src_in === clip.src_in))) continue;
      const id = crypto.randomUUID(), track = crypto.randomUUID();
      ids.push(id);
      ops.push({ op: 'add_track', kind: 'audio', id: track }, { op: 'add_clip', track, clip: {
        id, name: t('editor.menu.streamName', { n: stream + 1 }), start: clip.start, src_in: clip.src_in, src_out: clip.src_out,
        speed: clip.speed, reverse: clip.reverse, source: { type: 'audio', path, duration: clip.source.duration, stream },
      } });
    }
    if (!ops.length) return store.say(t('editor.menu.alreadyAdded'));
    void store.apply([...ops, { op: 'link', clips: ids }]);
  };
  const fadeOps = (edge: 'fade_in' | 'fade_out') => {
    const len = clipLen(clip), other = clip.audio?.[edge === 'fade_in' ? 'fade_out' : 'fade_in'] ?? 0;
    const on = (clip.audio?.[edge] ?? 0) > 0;
    return () => store.apply([{ op: 'set', clip: clip.id, path: `/audio/${edge}`, value: on ? 0 : Math.max(0, Math.min(SECOND, Math.floor(len / 2), len - other)) }]);
  };
  const items: Item[] = [
    [t('editor.menu.split'), () => cmd.splitAt(), hint('split'), locked],
    ...(clip.source.type === 'cue' ? [[t('editor.menu.splitCue'), () => cmd.splitCue(clip.id), '', locked] as Item] : []),
    [t('common.delete'), () => cmd.remove(), hint('remove'), locked],
    [t('editor.menu.rippleDelete'), () => cmd.remove(true), hint('ripple-delete'), locked],
    [t('editor.menu.cut'), () => cmd.cutClips(), hint('cut-clips'), locked],
    [t('editor.menu.copy'), cmd.copy, hint('copy')],
    [t('editor.tb.paste'), cmd.paste, hint('paste'), !cmd.canPaste()],
    [t('editor.menu.duplicate'), cmd.duplicate, hint('duplicate'), locked],
    [t('editor.tb.freeze'), cmd.freeze, '', locked || !video || !overClip],
    [t('editor.tb.reverse'), cmd.reverse, '', locked || !(video || clip.source.type === 'audio')],
    [t('editor.tb.mirror'), cmd.mirror, '', locked || track.kind === 'audio'],
    [t('editor.tb.refer'), cmd.refer],
    ...(video && !track.locked && streams > 1 ? [[t('editor.menu.extraStreams'), addStreams] as Item] : []),
    ...(video ? [[t('editor.menu.detachAudio'), cmd.detachAudio, '', locked] as Item] : []),
    ...(media && (clip.face_mask ? store.backend.pickVideo && store.backend.importMedia : store.backend.pickMedia) ? [[t('editor.menu.replace'), () => cmd.replace(clip.id, { x: at.x, y: at.y }), '', locked] as Item] : []),
    ...(media && !track.locked ? choices.filter((m) => !m.missing && m.path !== path && (clip.source.type === 'audio' ? m.kind !== 'image' : m.kind !== 'audio')).map((m): Item => [
      t('editor.menu.replaceWith', { name: m.name }),
      () => store.set({ popup: { kind: 'replace', clip: clip.id, source: m.kind === 'image' ? { type: 'image', path: m.path } : { type: clip.source.type === 'audio' ? 'audio' : 'video', path: m.path, duration: m.duration }, x: at.x, y: at.y } }),
    ]) : []),
    ...(canReselect(clip, !!track.locked) ? [[t('editor.reselect.title'), () => store.set({ popup: { kind: 'reselect', clip: clip.id, x: at.x, y: at.y } })] as Item] : []),
    ...(cmd.canCompound() ? [[t(many ? 'editor.menu.compoundMany' : 'editor.menu.compoundOne'), cmd.compound] as [string, () => unknown]] : []),
    ...(clip.source.type === 'compound' ? [
      [t(clip.timeline ? 'editor.menu.enterTimeline' : 'editor.menu.enterCompound'), () => enter(clip.id), '', !clip.timeline && !!track.locked] as Item,
      [t('editor.menu.breakCompound'), cmd.breakCompound, '', locked] as Item,
    ] : []),
    [t('editor.menu.rotate90'), cmd.rotate, '', locked || track.kind === 'audio'],
    [t(clip.disabled ? 'editor.menu.enable' : 'editor.menu.disable'), cmd.toggleDisabled, hint('toggle-clip'), locked],
    ...(sound ? [
      [t(clip.audio?.muted ? 'editor.menu.unmute' : 'editor.menu.mute'), () => cmd.toggleMute()] as Item,
      [`${(clip.audio?.fade_in ?? 0) > 0 ? '✓ ' : ''}${t('editor.menu.fadeIn')}`, fadeOps('fade_in')] as Item,
      [`${(clip.audio?.fade_out ?? 0) > 0 ? '✓ ' : ''}${t('editor.menu.fadeOut')}`, fadeOps('fade_out')] as Item,
      ...(clip.keyframes?.volume?.length ? [[t('editor.menu.clearVolume'), () => cmd.clearVolumeKeys()] as Item] : []),
    ] : []),
    [t('editor.menu.rename'), () => store.set({ popup: { kind: 'rename', clip: clip.id, x: at.x, y: at.y } }), '', !!track.locked],
    [t('editor.menu.markClip'), () => cmd.markClip(clip.id)],
    ...(cmd.canFill() ? [[t('editor.menu.fillGaps'), () => cmd.fillGaps()] as Item] : []),
    ...(path ? [[t('editor.menu.locate'), () => window.dispatchEvent(new CustomEvent('yx-locate-media', { detail: path }))] as Item] : []),
    ...(path.startsWith('/') && store.backend.reveal ? [[t('editor.menu.reveal'), () => store.backend.reveal!(path).catch((e: unknown) => store.say(String((e as { message?: string })?.message ?? e)))] as Item] : []),
    ...(many ? [[t('editor.tb.group'), cmd.link, '', locked || picked.length < 2] as Item] : []),
    ...(clip.link ? [[t('editor.tb.ungroup'), cmd.unlink, '', locked] as Item] : []),
    [t(track.solo ? 'editor.menu.unsolo' : 'editor.menu.solo'), () => store.apply([{ op: 'set_track', track: track.id, path: '/solo', value: !track.solo }]), '', locked],
    ...(store.backend.uiSet && !many ? [[t('editor.saved.save'), () => saveClip(store, clip)] as Item] : []),
    [t('editor.menu.copyLook'), cmd.copyLook, hint('copy-look')],
    ...(cmd.lookChoices().length ? [[t('editor.menu.pasteLook'), () => cmd.openLook(at.x, at.y), hint('paste-look')] as Item] : []),
    ...(can.has('yunxin.pic-shots') && vids.length ? [[t('editor.menu.shots'), () => cmd.feature('yunxin.pic-shots', { clips: vids.map((c) => c.id) }, t('editor.menu.shots'))] as Item] : []),
    ...(can.has('yunxin.pic-split') && pics.length >= 2 && pics.length <= 4 ? [[t('editor.menu.splitScreen'), () => pop('yunxin.pic-split')] as Item] : []),
    ...(can.get('yunxin.pic-split')?.input?.properties?.kind?.enum?.includes('off') && pics.length ? [[t('editor.step.clearSplit'), () => cmd.feature('yunxin.pic-split', { clips: pics.map((c) => c.id), kind: 'off' }, t('editor.step.clearSplit'))] as Item] : []),
    ...(can.has('yunxin.speed-all') ? [[t('editor.menu.speedAll'), () => store.set({ popup: { kind: 'feature', name: 'yunxin.speed-all', x: at.x, y: at.y } })] as Item] : []),
  ];
  return (
    <Floating at={at} onClose={onClose} data-testid="clip-menu">
      {items.map(([label, run, keys, off], i) => (
        <button key={i} type="button" role="menuitem" disabled={off} title={off && locked ? t('editor.store.locked') : label} onClick={() => { run(); onClose(); }}>
          <span>{label}</span>{keys ? <kbd>{keys}</kbd> : null}
        </button>
      ))}
    </Floating>
  );
}

export interface SpaceAt { x: number; y: number; at: number; track: string | null }

export function SpaceMenu({ at, cmd, onClose }: { at: SpaceAt; cmd: Commands; onClose: () => void }) {
  const t = useT();
  const project = useEd((s) => s.project);
  const store = useStore();
  const track = project?.tracks.find((x) => x.id === at.track);
  const gaps = track && !track.locked ? gapsOf(track) : [];
  const inGap = gaps.some(([a, b]) => at.at >= a && at.at < b);
  const items: [string, () => unknown, string?][] = [
    ...(cmd.canPaste() && !track?.locked ? [[t('editor.space.paste'), () => cmd.pasteAt(at.at, at.track ?? undefined), hint('paste')] as [string, () => unknown, string]] : []),
    [t('editor.space.addCue'), () => cmd.addCaption(at.at)],
    [t('editor.space.markIn'), () => { store.seek(at.at); store.setIn(); }],
    [t('editor.space.markOut'), () => { store.seek(at.at); store.setOut(); }],
    ...(store.state.range ? [[t('editor.space.clearRange'), () => store.clearRange()] as [string, () => unknown]] : []),
    ...(inGap ? [[t('editor.space.closeGap'), () => cmd.closeGaps(track!.id, at.at), hint('remove')] as [string, () => unknown, string]] : []),
    ...(gaps.length ? [[t('editor.space.closeAll'), () => cmd.closeGaps(track!.id)] as [string, () => unknown]] : []),
  ];
  return (
    <Floating at={at} onClose={onClose} data-testid="space-menu">
      {items.map(([label, run, keys]) => (
        <button key={label} type="button" role="menuitem" onClick={() => { onClose(); void run(); }}><span>{label}</span>{keys ? <kbd>{keys}</kbd> : null}</button>
      ))}
    </Floating>
  );
}

export interface ItemsAt { x: number; y: number; testid: string; items: [string, () => unknown][] }
export function ItemsMenu({ at, onClose }: { at: ItemsAt; onClose: () => void }) {
  return (
    <Floating at={at} onClose={onClose} data-testid={at.testid}>
      {at.items.map(([label, run]) => <button key={label} type="button" role="menuitem" onClick={() => { onClose(); void run(); }}>{label}</button>)}
    </Floating>
  );
}
