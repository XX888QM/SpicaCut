import type { EditorBackend, FeatureControl, PreviewControl, Project, VoiceControl } from '../types';

type Args<F> = F extends (...a: infer A) => unknown ? A : never;
type Samples<T> = { [K in keyof T]-?: Args<NonNullable<T[K]>> };

const project = { tracks: [] } as unknown as Project;
const noop = () => {};

export const TOP: Omit<Samples<EditorBackend>, 'preview' | 'feature' | 'voice' | 'record'> = {
  open: [],
  apply: [[{ op: 'add_marker', at: 1_000_000 }], 'drag-1'],
  undo: [],
  redo: [],
  snapPoints: [project, ['c1']],
  thumbs: ['media/a.mp4', 5, 160, 90],
  waveform: ['media/a.mp4', 50],
  onChanged: [noop],
  onMenu: [noop],
  exportCover: [{ at: 1_500_000, title: '封面字', platform: 'douyin', sub: '副标题', style: 'pop' } satisfies Required<Args<NonNullable<EditorBackend['exportCover']>>[0]>],
  coverWarnings: [],
  coverDoc: [],
  coverPreview: [{ width: 1080, height: 1440, background: { type: 'frame', at: 0 }, layers: [] }],
  reveal: ['/tmp/x.mp4'],
  pickMedia: [],
  pickVideo: [],
  importMedia: ['/Users/x/Movies/新拍的.mp4'],
  pickFile: [['cube']],
  uiGet: ['keys'],
  uiSet: ['keys', { scheme: 'premiere', own: [] }],
  menuKeys: [{ split: 'CmdOrCtrl+KeyK', zoom_in: null }],
  docsImport: ['/Users/x/门店介绍.pdf', 3_000_000],
  mediaSrc: ['assets/样片.mp4'],
  editSteps: [],
  editStepsGo: [2],
  draftId: [],
};
export const PREVIEW: Samples<PreviewControl> = {
  seek: [1_400_000.4], play: [], pause: [], toggle: [], scrub: [1_000_000], scrubEnd: [], rate: [2], peek: [1_000_000], peekEnd: [],
  layersAt: [1_000_000], loop: [true, [1_000_000, 2_000_000]], compare: [true, 'c1'], onState: [noop],
  volume: [0.4, true], uncrop: ['c1'], fullscreen: [true], trial: [[{ op: 'set', clip: 'c1', path: '/source/style/font', value: 'Songti SC' }]],
} as Samples<PreviewControl>;
export const FEATURE: Samples<FeatureControl> = {
  list: [], run: ['yunxin.beats', { clip: 'a1', every: 2 }], cancel: [], onProgress: [noop],
} as Samples<FeatureControl>;
export const VOICE: Samples<VoiceControl> = {
  list: [], speak: [{ text: '你好', voice: 'yun:xiaoyun', at: 1_000_000, captions: true, hold: true } satisfies Required<Args<VoiceControl['speak']>[0]>], sampleSrc: ['/tmp/a.wav'], onProgress: [noop],
} as Samples<VoiceControl>;
export const RECORD: { start: []; stop: [] } = { start: [], stop: [] };
