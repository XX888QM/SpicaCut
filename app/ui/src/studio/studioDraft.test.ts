import { test } from 'node:test';
import assert from 'node:assert/strict';
import { keepStudioDraft, readStudioDraft, studioDraftKey, type BatchDraft, type BrandDraft, type BrollDraft, type HighlightsDraft, type PublishDraft } from './studioDraft.ts';
import { emptyRow, fillDetails, fillMedia, groupMedia, parseBatchInstruction, parseBatchTable } from './batchPlan.ts';
import { suggest } from './highlightsPlan.ts';
import { generatePublication, readPublishDraft } from './publish-copy.ts';
import { newBrand } from './brandKit.ts';
import type { Clip } from '../api/types.ts';

const box = () => {
  const m = new Map<string, string>();
  return { m, getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v), removeItem: (k: string) => void m.delete(k) };
};
const roundTrip = <T extends object>(key: string, value: T) => {
  const b = box();
  keepStudioDraft(key, value, b);
  return { got: readStudioDraft<T>(key, undefined, b), want: JSON.parse(JSON.stringify(value)) as T, raw: b.m.get(key) ?? '' };
};

function batch(): BatchDraft {
  const instruction = '十台车剪成十条抖音，每条30秒，价格放在最后';
  const plan = parseBatchInstruction(instruction);
  const csv = '车型,价格,卖点\n汉兰达,399元/天,七座 大空间 keywords: 家用\n凯美瑞,259元/天,省油 keyframe 开头给车头';
  const rows = fillDetails(fillMedia([emptyRow()], groupMedia(['/素材/1/车头.jpg', '/素材/1/内饰.mp4', '/素材/2/侧面.png'], '/素材')), parseBatchTable(csv)!);
  rows[0] = { ...rows[0]!, custom: '关键帧：开头三秒给车头特写\nkey point：七座' };
  rows[1] = { ...rows[1]!, draft: 'p1797018385314', error: '配音没成：网络断了' };
  return { instruction, prompt: instruction + '，关键词：自驾', applied: instruction, template: plan.template, seconds: 30, priceLast: true, keepFrame: true, useBrand: true,
    shop: '星河租车 · 高新店', contact: '029-88886666', voice: 'say:Tingting', music: '/音乐/轻快.m4a', table: true, csv, rows, selected: 1 };
}
const broll = (): BrollDraft => ({ instruction: '', input: '第 3 秒 关键词：门店外景\n00:08 keyframe 车内', rows: [
  { at: 3_000_000, seconds: '2.5', selected: false, media: '/Users/me/素材/门店.mp4' }, { at: 8_000_000, seconds: '1.2', selected: true, media: '/Users/me/素材/车内.mov' }] });
function highlights(): HighlightsDraft {
  const rows = [['今天说说租车怎么省钱', 0], ['第一个办法提前三天订', 4], ['第二个办法还车加满油', 12], ['关键词就是提前和加满', 22], ['最后说说取车先拍照', 34]]
    .map(([text, at]) => ({ start: Number(at) * 1e6, end: (Number(at) + 3.5) * 1e6, text: String(text) }));
  const shot = { id: 'v1', name: '口播', start: 0, src_in: 0, src_out: 60e6, source: { type: 'video', path: 'a.mp4', duration: 60e6 } } as Clip;
  const picks = suggest(rows, [shot], 60e6, 'mix', 3).map((p, i) => ({ ...p, title: i ? `关键帧 ${i}` : '取车先拍照这一段' }));
  assert.ok(picks.length > 0);
  return { mode: 'mix', count: 3, music: false, useBrand: true, rows, picks, index: picks.length - 1 };
}
function publish(): PublishDraft {
  const source = readPublishDraft({ name: '周末自驾租车', tracks: [] } as never);
  const modified = generatePublication(source, { subject: '周末自驾租车', points: '提前三天订\n关键词：自驾', category: 'auto' }, 'zh')!;
  assert.ok(modified);
  return { instruction: '', subject: '周末自驾租车', points: '提前三天订\n关键词：自驾', category: 'auto', useBrand: false, modified, platform: 'xiaohongshu', edited: true };
}
const brand = (): BrandDraft => ({ base: 'b1', form: { ...newBrand(), id: 'b1', company: '星河租车', contact: '高新路 88 号', sellingPoints: '准新车\n关键词：不限里程', scripts: '开头：欢迎来云鑫\nkeyframe：门店' } });

test('每个接上自动存的面板：按真实的样子存进去、读出来一字不差（keywords、keyframe、关键词这类不误伤）', () => {
  for (const [key, value] of [
    [studioDraftKey('batch'), batch()], [studioDraftKey('broll', 'd1'), broll()], [studioDraftKey('highlights', 'd1'), highlights()],
    [studioDraftKey('publish', 'd1'), publish()], [studioDraftKey('brand'), brand()],
    [studioDraftKey('later', 'd1'), { keywords: ['省油', '大空间'], keyframes: [{ at: 1_000_000, value: 1.2 }], hotkey: 'K', tokens: 3, passwordHint: '' }],
  ] as const) {
    const { got, want } = roundTrip(key, value);
    assert.deepEqual(got, want, `${key} 存进去、读出来不一样（有字段被悄悄滤掉了）`);
  }
});

test('真正的钥匙、口令不落盘（跟品牌库同一套 hasPrivateValue）：那一格记成空的，别的照记', () => {
  const secrets = ['sk-abcdefghij1234567890', 'Bearer eyJhbGciOiJIUzI1NiJ9.abc', 'password: hunter2', 'api_key=9f8e7d6c5b4a', '密码：123456', '-----BEGIN PRIVATE KEY-----'];
  const b = batch();
  b.rows[0] = { ...b.rows[0]!, features: secrets[0]!, custom: secrets[1]! };
  b.contact = secrets[2]!;
  b.csv = secrets[3]!;
  const br = brand();
  br.form = { ...br.form, scripts: secrets[4]!, outro: secrets[5]! };
  for (const [key, value] of [[studioDraftKey('batch'), b], [studioDraftKey('brand'), br]] as const) {
    const { got, raw } = roundTrip(key, value);
    for (const s of secrets) assert.ok(!raw.includes(s.slice(0, 12)), `${s} 落盘了`);
    assert.ok(got);
  }
  const back = roundTrip(studioDraftKey('batch'), b).got!;
  assert.deepEqual([back.rows[0]!.features, back.rows[0]!.custom, back.contact, back.csv], ['', '', '', '']);
  assert.equal(back.rows[0]!.name, b.rows[0]!.name, '同一组别的格子照记');
  assert.equal(roundTrip(studioDraftKey('brand'), br).got!.form.company, '星河租车');
});

test('按功能、按草稿分开记，不串；null 删掉；不认的、坏了的当没有', () => {
  const b = box();
  keepStudioDraft(studioDraftKey('broll', 'd1'), { input: '第 3 秒放门店' }, b);
  assert.notEqual(studioDraftKey('broll', 'd1'), studioDraftKey('broll', 'd2'));
  assert.notEqual(studioDraftKey('broll', 'd1'), studioDraftKey('publish', 'd1'));
  assert.equal(readStudioDraft(studioDraftKey('broll', 'd2'), undefined, b), null, '别的草稿不该串过来');
  assert.equal(readStudioDraft(studioDraftKey('publish', 'd1'), undefined, b), null, '别的功能不该串过来');
  assert.equal(readStudioDraft<{ input: string }>(studioDraftKey('broll', 'd1'), (d) => d.input === '别的', b), null, '这回带着别的话打开，不用旧的');
  keepStudioDraft(studioDraftKey('broll', 'd1'), null, b);
  assert.equal(b.m.size, 0, '做完、放弃、清空后要删掉');
  b.m.set(studioDraftKey('batch'), '{坏了');
  assert.equal(readStudioDraft(studioDraftKey('batch'), undefined, b), null);
});

test('只有读回相同内容或确认已删除才算保存成功，失败保留旧记录并可重试', () => {
  const b = box(), key = studioDraftKey('batch');
  const previous = { name: '上次' }, next = { name: '本次' };
  assert.equal(keepStudioDraft(key, previous, b), true);
  const full = { ...b, setItem() { throw new Error('quota'); }, removeItem() {} };
  assert.equal(keepStudioDraft(key, next, full), false);
  assert.equal(keepStudioDraft(key, null, full), false);
  assert.equal(keepStudioDraft(key, next, null), false);
  assert.deepEqual(readStudioDraft(key, undefined, b), previous);
  assert.equal(keepStudioDraft(key, next, b), true);
  assert.deepEqual(readStudioDraft(key, undefined, b), next);
  assert.equal(keepStudioDraft(key, null, b), true);
});
