import test from 'node:test';
import assert from 'node:assert/strict';
import { maskedClips } from './maskedClips.ts';
import type { Clip, Track } from '../editor/types';

const clip = (id: string, extra: Partial<Clip> = {}): Clip => ({ id, source: { type: 'solid', color: [0, 0, 0, 255] } as unknown as Clip['source'], start: 0, src_in: 0, src_out: 1_000_000, ...extra });
const track = (clips: Clip[]): Track => ({ id: 't', kind: 'video', clips });

test('导工程前点名打了码的片段：复合片段里的也算，别的时间线勾了才算，重名只留一个', () => {
  const inner = track([clip('in1', { name: '路人', face_mask: { faces: true } })]);
  const tracks = [track([
    clip('a', { name: '街拍', face_mask: { faces: true, frames: [] } }),
    clip('b', { name: '本人' }),
    clip('box', { source: { type: 'compound', tracks: [inner] } }),
    clip('c', { face_mask: { faces: false, picks: [{}] } }),
    clip('d', { name: '街拍', face_mask: { faces: true } }),
  ])];
  assert.deepEqual(maskedClips(tracks), ['街拍', '路人', 'c']);
  const other = [[track([clip('o', { name: '别的时间线', face_mask: null }), clip('p', { name: '另一条', face_mask: {} })])]];
  assert.deepEqual(maskedClips(tracks, other), ['街拍', '路人', 'c', '另一条']);
  const unnamed = clip('v9', { source: { type: 'video', path: 'assets/街口.mp4' } as unknown as Clip['source'], face_mask: { faces: true } });
  assert.deepEqual(maskedClips([track([unnamed])]), ['街口.mp4'], '没起名用素材文件名，不显示一串 id');
  assert.deepEqual(maskedClips([track([clip('x')])]), [], '没打码的不问');
});
