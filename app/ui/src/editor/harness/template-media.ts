import type { MediaItem } from '../../api/types';

const S = 1_000_000;
export const MEDIA: MediaItem[] = [
  { path: 'media/照片1.png', name: '照片1.png', kind: 'image', width: 1080, height: 1440, hasAudio: false, size: 1, addedAt: 1 },
  { path: 'media/照片2.png', name: '照片2.png', kind: 'image', width: 1440, height: 1080, hasAudio: false, size: 1, addedAt: 2 },
  { path: 'media/照片3.png', name: '照片3.png', kind: 'image', width: 1080, height: 1080, hasAudio: false, size: 1, addedAt: 3 },
  { path: 'media/门头.png', name: '门头.png', kind: 'image', width: 1080, height: 1920, hasAudio: false, size: 1, addedAt: 4 },
  { path: 'media/走一圈.mp4', name: '走一圈.mp4', kind: 'video', duration: 6 * S, width: 1080, height: 1920, fps: 30, hasAudio: true, size: 1, addedAt: 5 },
];
