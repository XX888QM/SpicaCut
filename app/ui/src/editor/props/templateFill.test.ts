import { test } from 'node:test';
import assert from 'node:assert/strict';
import { frameOf, hiddenOf, mediaAt, setParams, startMax, startOf, stretches, textOf, tplById, tplOf, withFrame, withHidden, withMedia, withStart, withText, withTheme, withVar, varOf } from './templateFill.ts';
import type { Clip } from '../types';

const rail = { id: 'x', start: 0, src_in: 0, src_out: 4_000_000, source: { type: 'template', template: 'text:rail', params: { secs: 4 } } } as unknown as Clip;

test('文字模板：每句都有默认的字，改了写进 fill.texts，改回默认就去掉', () => {
  const tpl = tplOf(rail)!;
  assert.deepEqual(tpl.fields.map((f) => f.id), ['t.1', 't.2']);
  const p0 = (rail.source as { params: Record<string, unknown> }).params;
  assert.equal(textOf(p0, tpl, 't.1'), '标题写在这里');
  const p1 = withText(p0, tpl, 't.1', '新店开业');
  assert.deepEqual(p1, { secs: 4, fill: { texts: { 't.1': '新店开业' } } });
  assert.deepEqual(withText(p1, tpl, 't.1', '标题写在这里'), { secs: 4 }, '改回默认：不留空的 fill');
  assert.deepEqual(withText(p1, tpl, 't.1', '  '), { secs: 4 }, '空着：用模板自己的字');
  assert.equal(withText(p0, tpl, 't.1', '字'.repeat(40)).fill!.texts!['t.1']!.length, 13, '超字数截到最多几个字（模板模块会报错）');
  assert.deepEqual(setParams(rail, p1), { op: 'set', clip: 'x', path: '/source/params', value: p1 });
});

test('颜色：只给能改的，跟默认一样就去掉', () => {
  const tpl = tplOf(rail)!;
  assert.deepEqual(tpl.edit, ['accent']);
  const p = withVar({ secs: 4 }, tpl, 'accent', '#ff0000');
  assert.deepEqual(p.fill, { vars: { accent: '#ff0000' } });
  assert.deepEqual(withVar(p, tpl, 'accent', '#A8D52B'), { secs: 4 });
});

test('30 套模板：换第 2 个空位，别的空位还是原来轮着用的那个', () => {
  const burn = { ...rail, source: { type: 'template', template: 'burn', params: { fill: { media: [{ path: 'a.jpg', video: false }] } } } } as unknown as Clip;
  const tpl = tplOf(burn)!;
  assert.equal(tpl.slots.length, 9);
  assert.ok(['a', 'b', 'bg', 'ink'].every((k) => tpl.edit.includes(k)) && !tpl.edit.includes('font'));
  const p = withMedia((burn.source as { params: Record<string, unknown> }).params, tpl, 1, { path: 'b.mp4', video: true, secs: 3 });
  assert.equal(p.fill!.media!.length, 9);
  assert.deepEqual([mediaAt(p, 0)?.path, mediaAt(p, 1)?.path, mediaAt(p, 8)?.path], ['a.jpg', 'b.mp4', 'a.jpg']);
  const q = withMedia({}, tpl, 2, { path: 'c.jpg', video: false });
  assert.ok(q.fill!.media!.every((m) => m.path === 'c.jpg'));
  assert.equal(tplOf({ ...rail, source: { type: 'template', template: 'make:product' } } as unknown as Clip), undefined, '一键成片的不在这里改');
});

test('新版和旧格式模板编号读同一份配色，切换保留素材和文字，默认颜色按当前方案重置', () => {
  const tpl = tplOf({ ...rail, source: { type: 'template', template: 'templates/yx-burn' } })!;
  const palette = { ...tpl, themes: [{ a: '#102030' }, { a: '#405060' }] };
  const p = { fill: { theme: 0, vars: { a: '#000000', font: 'hei' }, texts: { 'p1.1': '开业' }, media: [{ path: 'pic', video: false }] } };
  const next = withTheme(p, palette, 1);
  assert.deepEqual(next.fill, { ...p.fill, vars: { font: 'hei' }, theme: 1 });
  assert.equal(varOf(next, palette, 'a'), '#405060');
  assert.deepEqual(withVar(next, palette, 'a', '#405060'), next);
  assert.equal(varOf(withVar(next, palette, 'a', '#102030'), palette, 'a'), '#102030');
  assert.equal(tplOf({ ...rail, source: { type: 'template', template: 'constructor' } }), undefined);
});

test('取景：只记调过的格，调回铺满正中就去掉；超范围夹住（模板模块超了会报错）', () => {
  const p0 = { fill: { media: [{ path: 'a.jpg', video: false }] } };
  assert.deepEqual(frameOf(p0, 2), { fit: 'cover', x: 0.5, y: 0.5, zoom: 1 }, '没调过：铺满、看正中、不放大');
  const p1 = withFrame(p0, 2, { zoom: 2 });
  assert.deepEqual(p1.fill!.frames, { 2: { fit: 'cover', x: 0.5, y: 0.5, zoom: 2 } });
  const p2 = withFrame(p1, 2, { x: 0 });
  assert.deepEqual(frameOf(p2, 2), { fit: 'cover', x: 0, y: 0.5, zoom: 2 }, '改一样，别的留着');
  assert.deepEqual(withFrame(p2, 2, { x: 0.5, zoom: 1 }), p0, '调回默认：不留空的 frames');
  assert.deepEqual(withFrame(p2, 2, null), p0, '重置');
  assert.deepEqual(frameOf(withFrame(p0, 0, { x: -1, y: 7, zoom: 9 }), 0), { fit: 'cover', x: 0, y: 1, zoom: 3 });
  assert.equal(frameOf(withFrame(p0, 0, { fit: 'contain' }), 0).fit, 'contain');
  const burn = tplOf({ ...rail, source: { type: 'template', template: 'burn' } } as unknown as Clip)!;
  assert.deepEqual(withMedia(p1, burn, 2, { path: 'b.jpg', video: false }).fill!.frames, p1.fill!.frames);
});

test('藏层：序号从小到大记、不重复，全露出来就去掉；30 套模板每层都有名字和英文名', () => {
  const p1 = withHidden(withHidden({ secs: 4 }, 5, true), 2, true);
  assert.deepEqual(p1, { secs: 4, fill: { hide: [2, 5] } });
  assert.ok(hiddenOf(p1, 5) && !hiddenOf(p1, 3));
  assert.deepEqual(withHidden(p1, 5, true), p1, '再藏一次不重复');
  assert.deepEqual(withHidden(withHidden(p1, 2, false), 5, false), { secs: 4 }, '全露出来：不留空的 hide');
  const burn = tplOf({ ...rail, source: { type: 'template', template: 'burn' } } as unknown as Clip)!;
  assert.equal(burn.layers?.length, 18);
  assert.ok(burn.layers!.every((l) => l.name && l.name_en && l.to > l.from), '每层要有中英文名和时间');
  assert.equal(tplOf(rail)!.layers, undefined, '文字模板只有一层，不给藏');
});

test('视频起点：只给知道多长、比这一格长的视频；夹在剩下刚好放完以内；换素材回到从头放', () => {
  const burn = tplOf({ ...rail, source: { type: 'template', template: 'burn' } } as unknown as Clip)!;
  assert.equal(burn.slots[0]!.secs, 2.5);
  const p0 = { fill: { media: [{ path: 'v.mp4', video: true, secs: 10 }, { path: 'a.jpg', video: false }] } };
  assert.equal(startMax(p0, burn, 0), 7.5, '10 秒的视频放 2.5 秒：最多从第 7.5 秒开始');
  assert.equal(startMax(p0, burn, 1), null, '照片没有起点');
  assert.equal(startMax({ fill: { media: [{ path: 'v.mp4', video: true }] } }, burn, 0), null, '不知道多长的设不了');
  assert.equal(startMax({ fill: { media: [{ path: 'v.mp4', video: true, secs: 2.5 }] } }, burn, 0), null, '不比这一格长的只能从头放');
  const p1 = withStart(p0, burn, 0, 3.04);
  assert.deepEqual(p1.fill!.starts, { 0: 3 });
  assert.equal(startOf(p1, 0), 3);
  assert.deepEqual(withStart(p0, burn, 0, 99).fill!.starts, { 0: 7.5 }, '超了夹到最多');
  assert.deepEqual(withStart(p1, burn, 0, 0), p0, '回到 0：不留空的 starts');
  assert.deepEqual(withStart(p1, burn, 0, null), p0);
  assert.deepEqual(withStart(p0, burn, 1, 2), p0, '照片那格设了也不写');
  assert.equal(withMedia(p1, burn, 0, { path: 'w.mp4', video: true, secs: 4 }).fill!.starts, undefined, '换了素材回到从头放');
  assert.deepEqual(withMedia(p1, burn, 1, { path: 'b.jpg', video: false }).fill!.starts, { 0: 3 }, '换别的格不动这一格的起点');
  const talk = tplOf({ ...rail, source: { type: 'template', template: 'talk' } } as unknown as Clip)!;
  assert.equal(startMax({ fill: { media: [{ path: 'me.mp4', video: true, secs: 60 }] } }, talk, 0), null, '口播包装整套跟着视频伸缩，不给设');
});

test('「使用模板」对话框按模板编号找同一份：新旧编号写法都认，口播包装不给设起点，一键成片不在这里', () => {
  const burn = tplOf({ ...rail, source: { type: 'template', template: 'burn' } } as unknown as Clip)!;
  assert.equal(tplById('burn'), burn);
  assert.equal(tplById('templates/yx-burn'), burn);
  assert.equal(tplById('make:promo'), undefined);
  assert.ok(stretches(tplById('talk')!) && !stretches(burn));
});
