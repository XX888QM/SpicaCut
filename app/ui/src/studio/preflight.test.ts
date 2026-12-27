import { test } from 'node:test';
import assert from 'node:assert/strict';
import { canReviewVideo, glossaryIssues, groupIssues, timelineLength } from './preflight.ts';
import type { ExportJob, Project } from '../api/types.ts';

test('曲线片长按引擎快照，跳过停用、隐藏和片尾之外的字幕，检查第二语言且不返回原文', () => {
  const p: Project = {
    name: 'test', stage: { width: 1080, height: 1920, fps: { num: 30, den: 1 } },
    tracks: [
      { id: 'v', kind: 'video', clips: [{ id:'a', source: {type:'video'}, start:0, src_out:10, len:5 }] },
      { id: 's', kind: 'caption', clips: [0, 2, 5].map((start) => ({ id:String(start), start, src_out:3, disabled: !start, source:{ type:'cue', text:'OK', second:'拼写检查' } })) },
      { id: 'h', kind: 'text', hidden:true, clips:[{ id:'t',source:{type:'text', text:'拼写检查'}, start:1, src_out:1 }] },
    ],
  };
  assert.equal(timelineLength(p), 5);
  assert.deepEqual(glossaryIssues(p, [{ from:'拼写检查', to:'检查' }]), [{ kind:'glossary', at:2 }]);
});

test('同一时刻的同类风险去重，按时间定位，未知检查项不能视为通过', () => {
  const groups = groupIssues([{ kind: 'future', at: 0 }, { kind: 'phone', at: 2 }, { kind: 'phone', at: 1 }, { kind: 'phone', at: 1 }]);
  assert.deepEqual(groups.map((g) => g.group), ['privacy', 'manual']);
  assert.deepEqual(groups[0]?.list.map((i) => i.at), [1, 2]);
});

test('AI 查出的错别字归在「字幕与排版」，AI 没查成时归人工复查，不当作通过', () => {
  const groups = groupIssues([{ kind: 'typoAi', at: 1, note: '押今→押金' }, { kind: 'typoAiFailed', at: 0 }]);
  assert.deepEqual(groups.map((g) => [g.kind, g.group]), [['typoAi', 'text'], ['typoAiFailed', 'manual']]);
  assert.equal(groups[0]?.list[0]?.note, '押今→押金');
});

test('只能检查本次导出成功的本地视频，拒绝历史任务、压缩包和网络地址', () => {
  const job: ExportJob = { job: 'e1', id: 'sample', output: '/tmp/门店 1.MP4', kind: 'video', state: 'done', progress: 1 };
  assert.ok(canReviewVideo(job));
  for (const output of ['/tmp/1.mov', '/tmp/1.webm']) assert.ok(canReviewVideo({ ...job, output }));
  for (const bad of [{ restored: true }, { state: 'failed' }, { state: 'running' }, { kind: 'audio' }, { output: '/tmp/1.zip' },
    { output: 'https://invalid.local/1.mp4' }, { output: 'relative.mp4' }] as const) {
    assert.equal(canReviewVideo({ ...job, ...bad }), false);
  }
});

test('全静音、无音轨和局部静音分开，未识别、无报价依据和未对照口播单列人工复核', () => {
  const groups = groupIssues(['allSilent', 'noAudio', 'silence', 'captionTail', 'quoteMismatch', 'visionSkipped', 'verifyQuote',
    'textUnknown', 'captionCompare', 'frameFailed', 'audioFailed'].map((kind, i) => ({ kind, at: i })));
  const kinds = (group: string) => groups.filter(g => g.group === group).map(g => g.kind).sort();
  assert.deepEqual(kinds('media'), ['allSilent', 'noAudio', 'silence']);
  assert.deepEqual(kinds('text'), ['captionTail']);
  assert.deepEqual(kinds('copy'), ['quoteMismatch']);
  assert.deepEqual(kinds('manual'), ['audioFailed', 'captionCompare', 'frameFailed', 'textUnknown', 'verifyQuote', 'visionSkipped']);
});
