import { test } from 'node:test';
import assert from 'node:assert/strict';
import { assets, chooseMedia, matchShots, maxLength, mediaBatches, overlayOps } from './brollPlan.ts';
import type { Project, MediaItem, ShelfEntry } from '../api/types.ts';

const S = 1e6;
const picture = (name: string): MediaItem => ({ name, path: '/' + name, kind: 'image', addedAt: 1, size: 1, hasAudio: false });
const project: Project = {
  name: 'test', stage: { width: 720, height: 1280, fps: { num: 30, den: 1 } },
  tracks: [
    { id: 'main', kind: 'video', main: true, clips: [{ id: 'v', start: 0, src_out: 13*S, source: { type: 'video', path: '/门店口播.mp4' } }] },
    { id: 'sub', kind: 'caption', clips: ['欢迎到店', '这台奔驰', '来看看车内', '我们的地址', '这里有一段视频'].map((text,i) => ({
      id: 's' + i, start: i*2*S, src_out: 2*S, source: { type: 'cue', text, words: i === 1 ? [{ text: '这台', start: 0 }, { text: '奔驰', start: 400000 }] : [] },
    })) },
  ],
};
const local = ['门店口播.mp4','门头.png', 'Mercedes-benz.jpg', '车辆内饰.jpg','其他视频.mp4'].map(picture);
const SYN = '到店=门头=门店\n奔驰=mercedes\n内饰=车内\n地址=导航=地图';
const entries = [{ name: '001.png', path: '/001.png' } as ShelfEntry];
const files = assets(project, local, entries, {details: { '/001.png': { tags: '导航' } }});

test('中英文同义词、个人库标签、逐字时间。主轨、缺失和无关素材不能兜底', () => {
  const { rows } = matchShots(project, files, SYN);
  assert.deepEqual(rows.map(r => r.choices[0]!.name), ['门头.png','Mercedes-benz.jpg','车辆内饰.jpg','001.png']);
  assert.deepEqual(rows.map(r => r.at), [0,2.4*S,4*S,6*S]);
  assert.equal(rows[1]!.limit, 1.6*S);
  assert.equal(matchShots(project, assets(project, [local[0]!, {...local[1]!, missing:true}, {...local[3]!, kind:'audio'}], [], {}), '').rows.length, 0);
  assert.equal(matchShots(project, [files[3]!], '').rows.length, 0);
});

test('关键词约束及无字幕时间点，错误时间不可应用，后一个时间点截断前一个', () => {
  assert.deepEqual(matchShots(project, files, SYN + '\n奔驰、地址').rows.map(r => r.at), [2.4*S,6*S]);
  const without = { ...project, tracks: project.tracks.slice(0,1) };
  assert.equal(matchShots(without, files, '门店').rows.length, 0);
  const { rows } = matchShots(without, files, SYN + '\n0:02 门店\n0:03 内饰\n0:12 地图');
  assert.deepEqual(rows.map(r => r.suggested), [S,3*S,S]);
  assert.deepEqual(rows.map(r => r.limit), [S,9*S,S]);
  assert.equal(matchShots(without, files, '0:03 门店\n0:13 奔驰').badLine, 2);
  assert.equal(matchShots(without, files, '0:80 门店').badLine, 1);
});

test('相关性优先。自定义产品词和素材原路径标签也能匹配', () => {
  const copied = {...picture('IMG01.png'), from:'/tagged.jpg'};
  const set = assets(project, [picture('奔驰.png'), copied], [], {details:{'/tagged.jpg':{tags:'奔驰 跑车'}}});
  assert.equal(matchShots(project,set,'0:04 奔驰跑车').rows[0]!.choices[0]!.path, copied.path);
  assert.equal(matchShots(project,set,'0:04 跑车').rows[0]!.choices[0]!.path, copied.path);
});

test('一批操作只加一条主轨上方的静音叠加轨，边界与错误输入', () => {
  const { rows } = matchShots(project, files, SYN);
  const video: MediaItem = { ...picture('interior.mov'), kind: 'video', duration: 1.5*S, hasAudio: true };
  assert.equal(maxLength(rows[0]!, video), 1.5*S);
  const shots = [{at:0, media:video, length:S}, {at:S, media:local[1]!, length:S}];
  const ops = overlayOps(project, shots, 'roll', 'B-roll');
  assert.deepEqual(ops[0], {op:'add_track', id:'roll', kind:'video', at:1, name:'B-roll'});
  assert.equal(ops.length, 3);
  assert.deepEqual(ops[1]!.clip, {name:video.name, start:0, src_in:0, src_out:S, source:{type:'video', path:video.path, duration:1.5*S}, audio:{muted:true}, visual:{fill:{type:'cover'}}});
  assert.equal(project.tracks.length, 2);
  for (const list of [[], [...shots].reverse(), [{ ...shots[0]!, length:2*S }], [{...shots[1]!, length:0}], [{...shots[1]!, media:{...video,missing:true}}]]) assert.deepEqual(overlayOps(project,list,'new',''), []);
});


test('一句内的不同话题按逐词时间切换，不编造无时间码的词级定位', () => {
  const text = '门店，奔驰，内饰，地址';
  const words = ['门店','奔驰','内饰','地址'].map((text,i) => ({ text, start: i*S, end:i*S+S }));
  const p = structuredClone(project);
  p.tracks[1]!.clips = [{ id: 'multi', start: S, src_out: 4*S, source:{ type:'cue', text, words } }];
  const rows = matchShots(p, files, SYN).rows;
  assert.deepEqual(rows.map(r => r.at), [S,2*S,3*S,4*S]);
  assert.deepEqual(rows.map(r => r.suggested), [S,S,S,S]);
  p.tracks[1]!.clips[0]!.source.words = [];
  assert.deepEqual(matchShots(p, files, SYN).rows.map(r=>r.at),[S]);
  assert.deepEqual(overlayOps(p,[{at:0,media:local[1]!,length:1}],'id',''),[]);
});

test('超长字幕不延长成片，跨过片尾的推荐截短，应用时再次拒绝越界', () => {
  const p = structuredClone(project);
  p.tracks[0]!.clips[0]!.src_out = 10*S;
  p.tracks[1]!.clips = [
    { id: 'cross', start: 9*S, src_out: 4*S, source: { type: 'cue', text: '门店' } },
    { id: 'late', start: 15*S, src_out: 10*S, source: { type: 'cue', text: '内饰' } },
  ];
  const { end, rows } = matchShots(p, files, SYN);
  assert.equal(end, 10*S);
  assert.deepEqual(rows.map(r => [r.at, r.limit, r.suggested]), [[9*S, S, S]]);
  assert.equal(matchShots(p, files, '0:15 内饰').badLine, 1);
  const shot = { at: 9*S, length: S, media: local[1]! };
  assert.equal(overlayOps(p, [shot], 'roll', '').length, 2);
  assert.deepEqual(overlayOps(p, [{ ...shot, length: S+1 }], 'roll', ''), []);
  assert.deepEqual(overlayOps(p, [shot, { ...shot, at: 15*S }], 'roll', ''), []);
});

test('只有字幕时没有可补画面的时长，不允许从时间点或自建操作写入', () => {
  const p = { ...project, tracks: project.tracks.slice(1) };
  const { end, rows } = matchShots(p, files, SYN);
  assert.equal(end, 0);
  assert.deepEqual(rows, []);
  assert.equal(matchShots(p, files, '0:00 门店').badLine, 1);
  assert.deepEqual(overlayOps(p, [{ at: 0, length: S, media: local[1]! }], 'roll', ''), []);
});

test('100 个个人库首选合成一批，重复不重查，损坏项只查后备候选', async () => {
  const row = matchShots(project, files, SYN).rows[0]!;
  const pool = Array.from({ length: 101 }, (_, i) => picture(i + '.jpg'));
  const choices = pool.map(({ path, name }) => ({path, name, labels: ''}));
  const list = choices.slice(0,100).map((file, i) => ({...row, at: i*S, choices:[file, choices[100]!]}));
  list.push({...list[0]!, at: 100*S});
  const calls: string[][] = [];
  const result = await chooseMedia(list, async paths => {
    calls.push(paths);
    return pool.filter(m => paths.includes(m.path) && m.path !== pool[1]!.path).reverse();
  }, () => false);
  assert.deepEqual(calls.map(c => c.length), [100,1]);
  assert.equal(result!.chosen.size, list.length);
  assert.equal(result!.chosen.get(list[1]!)!.path, pool[100]!.path);
  assert.equal(result!.chosen.get(list[100]!)!.path, pool[0]!.path);
  assert.deepEqual(result!.failed, [choices[1]]);
});

test('分批核验及导入操作区分取消和失败，取消后不派发下一批或返回可写结果', async () => {
  const paths = Array.from({ length: 130 }, (_, i) => '/' + i + '.png');
  const calls: number[] = [];
  const got = await mediaBatches(paths, async batch => { calls.push(batch.length); return []; }, () => false);
  assert.deepEqual(calls, [128,2]);
  assert.deepEqual(got, []);
  const controller = new AbortController();
  const stopped = () => controller.signal.aborted;
  const sent: number[] = [];
  const result = await mediaBatches(paths, async batch => {
    sent.push(batch.length);
    controller.abort();
    return [picture('a.png')];
  }, stopped, 8);
  assert.equal(result, null);
  assert.deepEqual(sent, [8]);
  assert.equal(await mediaBatches(paths, async () => { throw new Error('unreachable'); }, stopped), null);
  await assert.rejects(mediaBatches(paths, async () => { throw new Error('invalid'); }, () => false), /invalid/);
});

test('不内置行业近义词：不写近义词就不会把「到店」当成「门头」，写了才算；字幕和文件名都含的词直接匹配', () => {
  assert.equal(matchShots(project, [files[0]!], '').rows.length, 0);
  assert.equal(matchShots(project, [files[0]!], '到店=门头').rows.length, 1);
  const same = assets(project, [picture('验收奔驰内饰.png')], [], {});
  const row = matchShots(project, same, '').rows.find(r => r.text.includes('奔驰'));
  assert.equal(row?.choices[0]?.name, '验收奔驰内饰.png');
});
