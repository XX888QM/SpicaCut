import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  addSticker, addWords, blank, copyLayer, copyTo, fillBox, history, inQuad, kept, moveLayer, moved, openDoc, push, ratioOf, redo, removeLayer, scaled,
  setWords, shapeFor, undo, withAiWords, withBackground, withSubject, zoomAbout, type CoverDesign,
} from './doc.ts';

const tall = (): CoverDesign => blank({ w: 1080, h: 1440 }, { type: 'frame', at: 2_000_000 });

test('加标题、副标题、正文：字号照短边、位置照现版', () => {
  let d = addWords(tall(), 'title', '标题');
  d = addWords(d, 'subtitle', '副标题', 'pop');
  d = addWords(d, 'body', '正文');
  const [t, s, b] = d.layers;
  assert.equal(t!.source?.type, 'text');
  assert.equal((t!.source as { style: { size: number } }).style.size, Math.round(1080 * 0.26 * 0.62 * 10) / 10);
  assert.deepEqual([t!.y, s!.y, b!.y], [0.4, 0.6, 0.7]);
  assert.equal((s!.source as { word_art?: string }).word_art, 'pop', '花字样式记在 word_art');
  assert.ok(!(t!.source as { word_art?: string }).word_art && (t!.source as { style: { strokes: unknown[] } }).style.strokes.length === 1, '经典是白字黑边');
});

test('拖、缩放：换成封面比例，中心不出封面，缩放 0.05–20', () => {
  const d = addWords(tall(), 'title', 'x');
  const l = d.layers[0]!;
  assert.deepEqual(moved(l, 108, -144, d), { x: 0.6, y: 0.3 });
  assert.deepEqual(moved(l, 99999, 99999, d), { x: 1, y: 1 });
  assert.equal(scaled(l, 100, 200), 2);
  assert.equal(scaled(l, 100, 0), 0.05);
});

test('层上下、复制（错开一点、放在上面）、删除；主体换掉旧的、放最上面', () => {
  let d = addSticker(addWords(tall(), 'title', 'a'), 'check');
  const [up, at] = moveLayer(d, 0, 1);
  assert.equal(at, 1);
  assert.equal(up.layers[1]!.source?.type, 'text');
  assert.deepEqual(moveLayer(d, 1, 1)[1], 1, '顶上的不能再往上');
  const [two, j] = copyLayer(d, 0);
  assert.equal(j, 1);
  assert.equal(two.layers.length, 3);
  assert.ok(two.layers[1]!.x > d.layers[0]!.x && two.layers[1]!.y > d.layers[0]!.y);
  assert.equal(removeLayer(two, 1).layers.length, 2);
  d = withSubject(withSubject(d, 'a.png'), 'b.png');
  assert.deepEqual(d.layers.filter((l) => l.subject).map((l) => l.subject), ['b.png']);
  assert.equal(d.layers.at(-1)!.subject, 'b.png');
  assert.deepEqual(copyLayer(d, d.layers.length - 1)[0], d, '主体不复制');
  const swapped = withBackground({ ...d, crop: [0, 0, 10, 10], adjust: { brightness: 0.3 } }, { type: 'color', color: '#ffffff' });
  assert.equal(swapped.crop, null);
  assert.ok(!swapped.layers.some((l) => l.subject), '换了底，旧的主体不对了');
  assert.equal(swapped.adjust?.brightness, 0.3, '调节留着');
});

test('改字、花字、颜色', () => {
  let d = addWords(tall(), 'title', 'a', 'pop');
  d = setWords(d, 0, { text: 'b', word_art: null, style: { fill: { solid: '#ff0000' } } as never });
  const s = d.layers[0]!.source as { text: string; word_art?: string; style: { fill: unknown; size: number } };
  assert.equal(s.text, 'b');
  assert.equal(s.word_art, undefined);
  assert.deepEqual(s.style.fill, { solid: '#ff0000' });
  assert.ok(s.style.size > 100, '别的样式留着');
});

test('裁剪：铺满居中；挪、放大以后还是盖满封面、最多 5 倍', () => {
  const d = { width: 1080, height: 1440 };
  const fill = fillBox(d, 16 / 9);
  assert.deepEqual(fill.map(Math.round), [Math.round((1080 - 1440 * 16 / 9) / 2), 0, 2560, 1440]);
  const left = kept([500, 300, fill[2], fill[3]], d, fill);
  assert.deepEqual([left[0], left[1]], [0, 0], '往右下挪出界了，拉回来');
  const big = kept(zoomAbout(fill, 10, 540, 720), d, fill);
  assert.equal(Math.round(big[2] / fill[2]), 5);
  const small = kept(zoomAbout(fill, 0.2, 540, 720), d, fill);
  assert.equal(small[2], fill[2], '不比铺满小');
});

test('换比例：位置照比例，字号按短边换算，裁剪重新铺满', () => {
  const d = { ...addWords(tall(), 'title', 'a'), crop: [1, 2, 3, 4] as [number, number, number, number] };
  const wide = copyTo(d, { w: 1920, h: 1080 });
  assert.deepEqual([wide.width, wide.height, wide.crop], [1920, 1080, null]);
  assert.equal((wide.layers[0]!.source as { style: { size: number } }).style.size, (d.layers[0]!.source as { style: { size: number } }).style.size);
  const small = copyTo(d, { w: 540, h: 720 });
  assert.equal((small.layers[0]!.source as { style: { size: number } }).style.size, Math.round((d.layers[0]!.source as { style: { size: number } }).style.size / 2 * 100) / 100);
  assert.equal(ratioOf(wide), '16:9');
  assert.equal(ratioOf({ width: 720, height: 1280 }), '9:16');
  assert.equal(ratioOf({ width: 1000, height: 700 }), '1000×700');
  assert.equal(shapeFor({ width: 1080, height: 1920 }).id, '9:16');
  assert.equal(shapeFor({ width: 1920, height: 1080 }).id, '16:9');
});

test('AI 写的字：最大的当标题、第二大的当副标题；没有就加', () => {
  const empty = withAiWords(tall(), { title: '押金怎么退', sub: '一天88块', style: 'pop' });
  assert.deepEqual(empty.layers.map((l) => (l.source as { text: string }).text), ['押金怎么退', '一天88块']);
  let d = addWords(addWords(tall(), 'subtitle', '小'), 'title', '大');
  d = withAiWords(d, { title: '新标题', sub: '新副', style: 'classic' });
  assert.deepEqual(d.layers.map((l) => (l.source as { text: string }).text), ['新副', '新标题'], '位置、大小不动，只换字');
  assert.equal((d.layers[1]!.source as { word_art?: string }).word_art, undefined);
});

test('框：点在不在里面（转了也算）', () => {
  const q: [[number, number], [number, number], [number, number], [number, number]] = [[50, 0], [100, 50], [50, 100], [0, 50]];
  assert.ok(inQuad(q, 50, 50));
  assert.ok(!inQuad(q, 5, 5));
});

test('撤销重做：存之前每一步都能退', () => {
  let h = history(1);
  h = push(push(h, 2), 3);
  h = undo(h);
  assert.equal(h.now, 2);
  h = redo(h);
  assert.equal(h.now, 3);
  h = push(undo(h), 9);
  assert.deepEqual([h.now, h.future.length], [9, 0]);
  assert.equal(push(h, h.now), h, '没变不记');
});

test('底图不加字也能重新打开、加字、复制到其他比例，切换后保留渐变', () => {
  const bare = { width: 1080, height: 1440, background: { type: 'gradient', preset: 5 } } as CoverDesign;
  const doc = openDoc({ designs: [bare], main: 2 });
  assert.equal(doc.main, 0);
  const d = doc.designs[doc.main]!;
  assert.deepEqual(d.layers, []);
  const c = copyTo(addWords(d, 'body', '提示'), { w: 1080, h: 1080 });
  assert.deepEqual(c.background, bare.background);
  assert.equal(c.layers.length, 1);
  assert.equal(d.layers.length, 0);
});
