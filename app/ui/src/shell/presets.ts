import type { Resolution } from '../lib/format.ts';
import type { Key } from '../i18n/index.ts';

export interface Preset { id: string;  nameKey: Key; res: Resolution; fps: number;  frame: string; quality: 'normal'; maxDurationSec?: number }

export const PRESETS: readonly Preset[] = [
  { id: 'douyin', nameKey: 'shell.preset.douyin', res: '1080p', fps: 30, frame: '9:16', quality: 'normal' },
  { id: 'channels', nameKey: 'shell.preset.channels', res: '1080p', fps: 30, frame: '9:16', quality: 'normal' },
  { id: 'xiaohongshu', nameKey: 'shell.preset.xiaohongshu', res: '1080p', fps: 30, frame: '3:4', quality: 'normal' },
  { id: 'bilibili', nameKey: 'shell.preset.bilibili', res: '1080p', fps: 60, frame: '16:9', quality: 'normal' },
  { id: 'kuaishou', nameKey: 'shell.preset.kuaishou', res: '1080p', fps: 30, frame: '9:16', quality: 'normal' },
  { id: 'youtube', nameKey: 'shell.preset.youtube', res: '1080p', fps: 60, frame: '16:9', quality: 'normal' },
  { id: 'youtube-4k', nameKey: 'shell.preset.youtube-4k', res: '4k', fps: 60, frame: '16:9', quality: 'normal' },
  { id: 'x', nameKey: 'shell.preset.x', res: '1080p', fps: 30, frame: '16:9', quality: 'normal', maxDurationSec: 140 },
  { id: 'shorts', nameKey: 'shell.preset.shorts', res: '1080p', fps: 30, frame: '9:16', quality: 'normal', maxDurationSec: 180 },
  { id: 'tiktok', nameKey: 'shell.preset.tiktok', res: '1080p', fps: 30, frame: '9:16', quality: 'normal' },
  { id: 'reels', nameKey: 'shell.preset.reels', res: '1080p', fps: 30, frame: '9:16', quality: 'normal' },
  { id: 'instagram', nameKey: 'shell.preset.instagram', res: '1080p', fps: 30, frame: '4:5', quality: 'normal' },
  { id: 'square', nameKey: 'shell.preset.square', res: '1080p', fps: 30, frame: '1:1', quality: 'normal' },
];

export function presetFps(p: Preset, filmFps: number, steps: readonly number[]): number {
  const want = filmFps > 0 ? Math.min(p.fps, filmFps) : p.fps;
  return [...steps].filter((s) => s <= want + 0.01).pop() ?? steps[0]!;
}

export function frameMatches(frame: string, w: number, h: number): boolean {
  const [a, b] = frame.split(':').map(Number);
  return Math.abs(w / h - a! / b!) / (a! / b!) < 0.05;
}
