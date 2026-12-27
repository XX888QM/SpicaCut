import { test } from 'node:test';
import assert from 'node:assert/strict';
import { fanOut } from './batch.ts';
import type { Clip, Op } from '../types';

const clip = (id: string, visual: Record<string, unknown> = {}, source: Record<string, unknown> = { type: 'video', path: 'a.mp4' }) =>
  ({ id, start: 0, src_in: 0, src_out: 1_000_000, source, visual }) as unknown as Clip;

test('一般的值几段写成一样的，位置一起挪同样的距离', () => {
  const a = clip('a', { transform: { x: 100 } }), b = clip('b', { transform: { x: -50 } }), c = clip('c');
  const ops = fanOut(a, [b, c], [{ op: 'set', clip: 'a', path: '/visual/opacity', value: 0.5 }, { op: 'set', clip: 'a', path: '/visual/transform/x', value: 130 }] as Op[]);
  assert.deepEqual(ops.map((o) => [(o as { clip: string }).clip, (o as { value: unknown }).value]), [['a', 0.5], ['a', 130], ['b', 0.5], ['c', 0.5], ['b', -20], ['c', 30]]);
});

test('效果表按名字合进各段自己的，别的效果不动', () => {
  const a = clip('a', { effects: [{ name: 'beauty', params: { smooth: 0.2 } }] });
  const b = clip('b', { effects: [{ name: 'chroma_key', params: { similarity: 0.4 } }] });
  const [, ob] = fanOut(a, [b], [{ op: 'set', clip: 'a', path: '/visual/effects', value: [{ name: 'beauty', params: { smooth: 0.6 } }] }] as Op[]) as { value: unknown }[];
  assert.deepEqual(ob!.value, [{ name: 'chroma_key', params: { similarity: 0.4 } }, { name: 'beauty', params: { smooth: 0.6 } }]);
  const b2 = clip('b', { effects: [{ name: 'chroma_key' }, { name: 'beauty', params: { smooth: 0.1 } }] });
  const [, gone] = fanOut(a, [b2], [{ op: 'set', clip: 'a', path: '/visual/effects', value: [] }] as Op[]) as { value: unknown }[];
  assert.deepEqual(gone!.value, [{ name: 'chroma_key' }]);
});

test('镜像写成第一段翻完的样子；关键帧、转场只对第一段；/source 下的只给同一种素材', () => {
  const a = clip('a'), b = clip('b', { transform: { flip_h: true } }), d = clip('d');
  const m = fanOut(a, [b, d], [{ op: 'mirror', clip: 'a' }] as Op[]);
  assert.deepEqual(m.slice(1), [{ op: 'set', clip: 'd', path: '/visual/transform/flip_h', value: true }]);
  assert.equal(fanOut(a, [b], [{ op: 'set_keyframe', clip: 'a', prop: 'opacity', at: 0, value: 1 }, { op: 'add_transition', clip: 'a', kind: 'fade', duration: 1 }] as Op[]).length, 2);
  const t1 = clip('t1', {}, { type: 'template', template: 'text:rail' }), t2 = clip('t2', {}, { type: 'template', template: 'text:rail' }), t3 = clip('t3', {}, { type: 'template', template: 'text:key' }), img = clip('i', {}, { type: 'image', path: 'x.png' });
  const p = fanOut(t1, [t2, t3, img], [{ op: 'set', clip: 't1', path: '/source/params', value: { fill: { texts: { 't.1': '新' } } } }] as Op[]);
  assert.deepEqual(p.map((o) => (o as { clip: string }).clip), ['t1'], '模板参数包含每段独有的文案和素材');
  assert.equal(fanOut(a, [b], [{ op: 'set_speed', clip: 'a', speed: { constant: 2 } }] as Op[]).length, 2);
});

test('多选淡入不超过目标时长，未装滤镜和蒙版的目标先写完整对象', () => {
  const a = clip('a', { filter: { name: 'ink', intensity: 1 }, mask: { shape: 'ellipse', w: 0.5 } });
  const b = { ...clip('b'), len: 250000 };
  const result = fanOut(a, [b], [
    { op: 'set', clip: 'a', path: '/audio/fade_in', value: 1_000_000 },
    { op: 'set', clip: 'a', path: '/visual/filter/intensity', value: 0.4 },
    { op: 'set', clip: 'a', path: '/visual/mask/w', value: 0.7 },
  ]);
  assert.deepEqual(result.slice(3), [
    { op: 'set', clip: 'b', path: '/audio/fade_in', value: 250000 },
    { op: 'set', clip: 'b', path: '/visual/filter', value: { name: 'ink', intensity: 0.4 } },
    { op: 'set', clip: 'b', path: '/visual/mask', value: { shape: 'ellipse', w: 0.7 } },
  ]);
});

test('多选改文字、局部样式或清空选区，不会抹掉其他文案；整段字体仍能一起改', () => {
  const a = clip('a', {}, { type: 'text', text: '第一行' });
  const b = clip('b', {}, { type: 'text', text: '其他文案', runs: [{ from: 0, to: 1, weight: 900 }] });
  const ops: Op[] = [
    { op: 'set', clip: 'a', path: '/source/text', value: '标题' },
    { op: 'set', clip: 'a', path: '/source/runs', value: [{ from: 0, to: 1, weight: 700 }] },
    { op: 'set', clip: 'a', path: '/source/runs/0/weight', value: 400 },
    { op: 'set', clip: 'a', path: '/source/runs', value: [] },
    { op: 'set', clip: 'a', path: '/source/style/font', value: 'Test' },
  ];
  assert.deepEqual(fanOut(a, [b], ops), [...ops, { op: 'set', clip: 'b', path: '/source/style/font', value: 'Test' }]);
});
