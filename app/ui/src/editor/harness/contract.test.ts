import { test } from 'node:test';
import assert from 'node:assert/strict';
import { check, checkFeature, checkOp } from './contract.ts';
import { LIB } from '../props/library.gen.ts';
import { NOT_DRAWN } from './contract.gen.ts';

const text = { id: 'x', source: { type: 'text', text: '字', style: { size: 64 } }, visual: {} };
const video = { id: 'v', source: { type: 'video', path: 'a.mp4' }, visual: {} };
const cap = { id: 't', kind: 'caption', clips: [], caption_style: { text: { size: 56 } } };

test('追平清单点名的错写法都不收', () => {
  const bad: [unknown, string, unknown][] = [
    [text, '/source/style/color', '#FFFFFF'],
    [text, '/source/style/bold', true],
    [text, '/source/style/stroke', { color: '#000000', width: 4 }],
    [text, '/source/style/shadow', null],
    [text, '/source/style/line_spacing', 1.2],
    [text, '/source/style/background', { color: '#000000', padding: 12, radius: 8 }],
    [text, '/source/style/letter_spacing', 10],
    [text, '/source/style/strokes', [{ color: '#000000', width: 4 }]],
    [text, '/source/style/fill', '#FFFFFF'],
    [text, '/source/word_art', 'fire'],
    [video, '/visual/corner_radius', 20],
    [video, '/visual/adjust/brightness', 50],
    [video, '/visual/anim/in', { name: 'fade', duration: 500000 }],
    [video, '/visual/effects', [{ name: 'cutout', params: { edge: 0.2 } }]],
    [video, '/visual/effects', [{ name: 'chroma_key', params: { tolerance: 50 } }]],
    [video, '/visual/effects', [{ name: 'beauty', params: { strength: 0.5 } }]],
    [video, '/visual/blend', 'glow'],
    [video, '/source/style/size', 64],
    [video, '/visual/filter', { name: 'nope', intensity: 1 }],
    [video, '/visual/filter/intensity', 100],
    [video, '/visual/lut', 'look.png'],
  ];
  for (const [cur, path, v] of bad) assert.ok(check('clip', cur, path, v), `${path} = ${JSON.stringify(v)} 应该不收`);
  assert.ok(check('track', cap, '/caption_style/text/color', '#FFFFFF'));
  assert.ok(check('project', {}, '/stage/background', { type: 'blur', amount: 0.5 }), '模糊铺底低于 0.8 画面不认');
  assert.ok(checkOp({ tracks: [{ id: 't', kind: 'video', clips: [video] }] } as never, { op: 'set', clip: 'v', path: '/visual/mask/x', value: 0 }));
  assert.ok(checkOp({ tracks: [] } as never, { op: 'add_transition', clip: 'v', kind: 'fade', duration: 500000 }));
});

test('对的写法都收', () => {
  const good: [unknown, string, unknown][] = [
    [text, '/source/style/fill', { solid: '#FFCC00' }],
    [text, '/source/style/strokes', [{ color: '#000000', width: 0.08 }]],
    [text, '/source/style/strokes/0/width', 0.1],
    [text, '/source/style/background', { paint: { solid: '#000000' }, opacity: 0.6, radius: 0.15, pad_x: 0.3, pad_y: 0.12 }],
    [text, '/source/word_art', 'gold'],
    [text, '/source/word_art', null],
    [video, '/visual/adjust/brightness', 0.5],
    [video, '/visual/corner_radius', 0.2],
    [video, '/visual/anim/in', { name: 'in-fade', duration: 500000 }],
    [video, '/visual/effects', [{ name: 'chroma_key', params: { color_rgb: 65280, tolerance: 0.5, softness: 0.3, spill: 0.8 } }]],
    [video, '/visual/mask', { shape: 'ellipse', x: 0.2, y: 0, w: 0.5, h: 0.5, rotation: 0, feather: 0.1, radius: 0, invert: false }],
    [video, '/visual/filter', { name: 'cream', intensity: 0.5 }],
    [video, '/visual/lut', 'assets/暖色.cube'],
    [video, '/visual/lut', null],
  ];
  for (const [cur, path, v] of good) assert.equal(check('clip', cur, path, v), null, `${path} = ${JSON.stringify(v)}`);
  assert.equal(check('project', {}, '/stage/background', { type: 'blur', amount: 1 }), null);
  assert.equal(check('track', cap, '/caption_style/highlight', '#FFD400'), null);
  assert.equal(check('track', cap, '/caption_style/karaoke', 'word'), null);
});

test('手加字幕和节拍记账走合同，拒绝非字符串的记录', () => {
  const p = { tracks: [cap], settings: {} } as never;
  assert.equal(checkOp(p, { op: 'add_cue', track: cap.id, cue: { start: 0, end: 600_000, text: '一句字幕' } }), null);
  assert.equal(checkOp(p, { op: 'set_project', path: '/meta/beats', value: '{"marks":[]}' }), null);
  assert.ok(checkOp(p, { op: 'set_project', path: '/meta/beats', value: { marks: [] } }));
});

test('画面引擎自带的 18 花字、18 字幕样式都在范围里（范围没定歪）', () => {
  assert.equal(LIB.word_art.length, 18);
  assert.equal(LIB.caption_looks.length, 18);
  for (const l of [...LIB.word_art, ...LIB.caption_looks]) {
    assert.equal(check('track', cap, '/caption_style/text', { ...l.style, size: 56 }), null, l.id);
    assert.equal(check('clip', text, '/source/style', { ...l.style, size: 64 }), null, l.id);
  }
  for (const e of LIB.clip_effects) assert.equal(check('clip', video, '/visual/effects', [{ name: e.id, params: Object.fromEntries(e.params.map((p) => [p.key, p.default])) }]), null, e.id);
});

test('能写、画面还不画的字段（core 的 NOT_DRAWN）：写别的值不收，写回默认值（重置）收', () => {
  const had = NOT_DRAWN.clip!['/visual/adjust/hue'];
  NOT_DRAWN.clip!['/visual/adjust/hue'] = { why: '测试', default: 0 };
  try {
    for (const path of Object.keys(NOT_DRAWN.clip!)) {
      assert.match(check('clip', video, path, 0.5) ?? '', /画面还不画/, path);
      assert.equal(check('clip', video, path, NOT_DRAWN.clip![path]!.default), null, `${path} 写回默认值是重置`);
    }
    const p = { tracks: [{ id: 'tv', kind: 'video', clips: [{ ...video, start: 0, src_in: 0, src_out: 1e6 }] }], settings: {} } as never;
    assert.match(checkOp(p, { op: 'set_keyframe', clip: 'v', prop: 'hue', at: 0, value: 90 }) ?? '', /画面还不画/);
  } finally {
    if (had) NOT_DRAWN.clip!['/visual/adjust/hue'] = had; else delete NOT_DRAWN.clip!['/visual/adjust/hue'];
  }
  assert.equal(check('clip', video, '/visual/adjust/brightness', 0.5), null, '画了的照收');
});

test('每种操作都照 core 的操作一览查（不只是 set 类）：多写、少写、写错类型都不收', () => {
  const p = { tracks: [{ id: 'tv', kind: 'video', clips: [{ ...video, start: 0, src_in: 0, src_out: 1e6 }] }], settings: {} } as never;
  const bad: Record<string, unknown>[] = [
    { op: 'split', clip: 'v' },
    { op: 'split', clip: 'v', at: 1.5 },
    { op: 'delete', clips: ['v'], rippl: true },
    { op: 'trim', clip: 'v', edge: 'left', to: 0 },
    { op: 'move', clip: 'v', start: '0' },
    { op: 'freeze', clip: 'v', at: 0, length: 3e6 },
    { op: 'add_marker', at: 0, text: '看这里' },
    { op: 'set_marker', marker: 'm1', color: 'red' },
    { op: 'lock_track', track: 'tv' },
    { op: 'patch' },
    { op: 'add_clip', track: 'tv', clip: { start: 0, src_out: 1e6 } },
  ];
  for (const o of bad) assert.ok(checkOp(p, o as never), JSON.stringify(o));
  const good: Record<string, unknown>[] = [
    { op: 'split', clip: 'v', at: 500_000 },
    { op: 'delete', clips: ['v'], ripple: true },
    { op: 'trim', clip: 'v', edge: 'start', to: 0 },
    { op: 'freeze', clip: 'v', at: 0, duration: 3e6 },
    { op: 'add_marker', at: 0, label: '看这里' },
    { op: 'set_marker', marker: 'm1', color: '#abc' },
    { op: 'set_marker', marker: 'm1', color: '#aabbccdd' },
    { op: 'move', clip: 'v', start: 0, track: null },
    { op: 'set_track', track: 'tv', path: '/locked', value: true },
  ];
  for (const o of good) assert.equal(checkOp(p, o as never), null, JSON.stringify(o));
});

test('曲线位置和倍速分别按自己的范围校验', () => {
  const checkCurve = (curve: number[][]) => checkFeature('yunxin.motion-edit', { clip: 'c1', curve });
  assert.equal(checkCurve([[0, 0.1], [1, 10]]), null);
  assert.ok(checkCurve([[0, 1], [1.1, 1]]));
  assert.ok(checkCurve([[0, 0], [1, 1]]));
});
