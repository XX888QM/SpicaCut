import type { MediaItem } from '../api/types.ts';
import { bytes, usDuration } from '../lib/format.ts';
import { fmtDate, t } from '../i18n/index.ts';

export type DetailId = 'size' | 'resolution' | 'fps' | 'duration' | 'modified' | 'path';

export function mediaDetails(m: MediaItem): { id: DetailId; value: string }[] {
  const rows: { id: DetailId; value: string | false | undefined }[] = [
    { id: 'size', value: m.size > 0 && bytes(m.size) },
    { id: 'resolution', value: !!m.width && !!m.height && `${m.width}×${m.height}` },
    { id: 'fps', value: !!m.fps && m.kind === 'video' && t('material.cards.fps', { n: Math.round(m.fps * 100) / 100 }) },
    { id: 'duration', value: !!m.duration && m.kind !== 'image' && usDuration(m.duration) },
    { id: 'modified', value: !!m.modifiedAt && fmtDate(m.modifiedAt, 'full') },
    { id: 'path', value: m.path },
  ];
  return rows.filter((r): r is { id: DetailId; value: string } => !!r.value);
}
