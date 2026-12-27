import test from 'node:test';
import assert from 'node:assert/strict';
import { captions, directPreview, highlightSource, manualRange, pictureClips, S, suggest, transcript, validPick, within, type Cue } from './highlightsPlan.ts';
import type { Clip, Project } from '../api/types.ts';

const segment = (s: number, e: number, text: string) => ({ start: s * S, end: e * S, text });
const shot = (s: number, e: number, name: string): Clip => ({
  id: name, name, start: s * S, src_out: (e - s) * S, source: { type: 'video', path: '/a.mov' },
});
const topics = ['续航充电', '空间座椅', '定价优惠', '动力测试', '售后保养'];
test('拆条按当前时间线及内容恢复，重新打开版本号变化不影响识别', async () => {
  const clip = shot(0, 30, 'long');
  const project: Project = { name: 'draft', stage: { width: 720, height: 1280, fps: { num: 30, den: 1 } },
    timelines: [{ id: 't1' }, { id: 't2', body: {} }], tracks: [{ id: 'main', kind: 'video', clips: [clip] }] };
  const key = await highlightSource(project);
  assert.equal(await highlightSource({ ...structuredClone(project), revision: 0 }), key);
  assert.notEqual(await highlightSource({ ...project, timelines: [{ id: 't1', body: {} }, { id: 't2' }] }), key);
  clip.audio = { muted: true };
  assert.notEqual(await highlightSource(project), key);
  delete clip.audio;
  clip.source.path = '/replaced.mov';
  assert.notEqual(await highlightSource(project), key);
});
const lines: Cue[] = topics.flatMap((topic, i) => Array.from({length:12}, (_, n) =>
  segment(i * 68 + n * 5, i * 68 + n * 5 + 4.9, topic + (n === 0 ? '？' : '体验' + n))));

test('从不同话题中抽出引子、亮点和完整介绍，收在句尾，输入不变', () => {
  const before = structuredClone(lines);
  const got = suggest(lines, [], 340 * S, 'mix', 3);
  assert.deepEqual(got.map(p => p.target), [15, 30, 60]);
  assert.equal(new Set(got.map(p => p.title.slice(0,4))).size, 3);
  for (const p of got) {
    assert.ok(lines.some(l => l.start === p.start));
    assert.ok(lines.some(l => l.end === p.end));
    assert.ok(Math.abs(p.end - p.start - p.target * S) < S);
    assert.ok(got.every(q => p === q || p.end <= q.start || q.end <= p.start));
  }
  assert.deepEqual(before, lines);
});

test('最多取 5 段，重复话术不凑数，不把空白切成等份', () => {
  assert.equal(suggest(lines, [], 340 * S, 30, 5).length, 5);
  assert.equal(suggest(lines.map(l => ({...l, text:'欢迎关注'})), [], 340 * S, 15, 5).length, 1);
  assert.deepEqual(suggest([], [], 340 * S, 15, 3), []);
  const shots = [shot(4, 20, 'A'), shot(32, 47, 'B'), shot(79, 97, 'C')];
  assert.deepEqual(suggest([], shots, 97 * S, 15, 3).map(p => p.start / S), [4, 32, 79]);
  assert.deepEqual(suggest([segment(0,2,'太短')], [], 2 * S, 'mix', 3), []);
});

test('没有可用听写时，在单镜头内按时间选满 3–5 条并如实标记，不把片尾字幕算成画面', () => {
  for (const mode of ['mix',15,30,60] as const) for (const n of [3,4,5]) {
    const got = suggest([], [shot(8,908,'long')], 908*S, mode, n);
    assert.equal(got.length, n);
    assert.equal(new Set(got.map(x => x.title)).size, n);
    assert.equal(got[0]!.start, 8*S);
    assert.equal(got.at(-1)!.end, 908*S);
    if (mode === 'mix') assert.deepEqual(new Set(got.map(x => x.target)), new Set([15,30,60]));
    got.forEach((p,i) => {
      assert.equal(p.uniform, true);
      assert.equal(p.end - p.start, (mode === 'mix' ? p.target : mode)*S);
      assert.ok(!i || got[i - 1]!.end <= p.start);
    });
  }
  const long = suggest([segment(0,950,'一条超长字幕')], [shot(0,900,'long')],900*S,'mix',5);
  assert.equal(long.length,5);
  assert.ok(long.every(p => p.end <= 900*S && p.uniform));
  assert.equal(suggest([], [shot(0,18,'short')], 18*S, 'mix',5).length,1);
  const sparse = suggest([], [shot(0,48,'A'),shot(800,860,'B')],860*S,15,5);
  assert.equal(sparse.length,5);
  assert.ok(sparse.every(p => p.end <= 48*S || p.start >= 800*S));
  const video = [shot(0,900,'long')];
  const picks = suggest([], video,900*S,'mix',3);
  assert.deepEqual(manualRange(video,picks,15),{start:15*S,end:30*S});
  assert.deepEqual(manualRange(video,picks.map(p => ({...p, checked:false})),15),{start:0,end:15*S});
});

test('本地听写的秒转成微秒，交叠处保留前句，收在选区内', () => {
  const rows = transcript([{at:0, end:4.123, text:' 句子一 '}, {at:4, end:8, text:'句子二'}, {at:1, end:0, text:'坏'}]);
  assert.deepEqual(within(rows, S, 7*S), [segment(1,4.123,'句子一'),segment(4.123,7,'句子二')]);
  const p = suggest([], [shot(0,20,'素材')],20*S,15,3)[0]!;
  assert.ok(validPick(p, 20*S));
  for (const patch of [{title:' '}, {start:-1}, {start:NaN}, {end:S/2}, {end:21*S}]) assert.ok(!validPick({...p, ...patch},20*S));
});

test('忽略隐藏、停用的画面字幕，片段时长使用核心给出的实际值', () => {
  const clip = {...shot(1,11,'B'), len:2*S};
  const p = {tracks:[
    {kind:'video', main:true, clips:[{...clip, disabled:true},clip]},
    {kind:'caption', hidden:true, clips:[{...clip, source:{text:'忽略'}}]},
    {kind:'caption', clips:[{...clip, source:{text:'留下'}}]},
  ]} as unknown as Project;
  assert.deepEqual(pictureClips(p), [clip]);
  assert.deepEqual(captions(p), [segment(1,3,'留下')]);
});

test('静音、旁白、独奏和裁切过的画面不会用原素材播放器泄露原话', () => {
  const clip = shot(0,20,'original');
  clip.source.duration = 20*S;
  const project = {tracks:[{kind:'video',main:true,clips:[clip]}]} as unknown as Project;
  assert.equal(directPreview(project), clip);
  for (const change of [{audio:{muted:true}}, {audio:{volume:0}}, {disabled:true}, {src_in:S}, {keyframes:{volume:[{at:0,value:0}]}}]) {
    const p = structuredClone(project);
    Object.assign(p.tracks[0]!.clips[0]!,change);
    assert.equal(directPreview(p),undefined);
  }
  project.tracks[0]!.muted = true;
  assert.equal(directPreview(project),undefined);
  project.tracks[0]!.muted = false;
  project.tracks.push({id:'dub',kind:'audio',solo:true,clips:[]});
  assert.equal(directPreview(project),undefined);
  project.tracks[1]!.solo = false;
  project.tracks[1]!.clips.push({...clip,source:{type:'audio',path:'/new.wav'}});
  assert.equal(directPreview(project),undefined);
});
