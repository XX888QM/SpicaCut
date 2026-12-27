import { test } from 'node:test';
import assert from 'node:assert/strict';
import type { ExportJob, ProjectInfo } from '../api/types.ts';
import { batchOptions, mergeJobs, orderJobs, reviewSummary, type BatchSettings } from './jobsPlan.ts';

test('逐条检查按类型和时间去重，未覆盖和未知检查都提示人工复查', () => {
  assert.deepEqual(reviewSummary({ issues: [] }), { count: 0, manual: false });
  const issue = { kind: 'black', at: 1 };
  assert.deepEqual(reviewSummary({ issues: [issue, issue] }), { count: 1, manual: false });
  for (const kind of ['frameFailed', 'future']) {
    assert.deepEqual(reviewSummary({ issues: [issue, { kind, at: 1 }] }), { count: 2, manual: true });
  }
});

test('每个草稿按原比例导出，保留帧率，文件名不能改变目标目录', () => {
  const options: BatchSettings = { folder: '/tmp/demo/', resolution: '720p', codec: 'hevc', quality: 'high', audio: false };
  const draft: ProjectInfo = { id: 'd', name: '../a:b/c', width: 1080, height: 1920, dir: '', createdAt: 1, modifiedAt: 1 };
  assert.deepEqual(batchOptions(draft, options), { output: '/tmp/demo/.._a_b_c.mp4', width: 720, height: 1280, codec: 'hevc', audio: false, quality: 'high', fps: undefined });
  assert.equal(batchOptions({ ...draft, width: 1920, height: 1080 }, options).width, 1280);
  assert.equal(batchOptions(draft, { ...options, resolution: '' }).width, undefined);
});

test('按任务号合并同名文件，旧快照不能让已完成任务倒退或重复重试', () => {
  const j: ExportJob = { job: 'e2', id: 'd', output: '/tmp/demo.mp4', state: 'running', progress: 0.4 };
  const done: ExportJob = { ...j, state: 'done', progress: 1 };
  const bad: ExportJob = { ...j, job: 'e8', state: 'failed', error: 'original', retryable: false };
  const queued: ExportJob = { ...j, job: 'e11', progress: 0, queued: true };
  assert.deepEqual(mergeJobs([done, bad], [j, { ...bad, retryable: true }, queued], true), [done, bad, queued]);
  assert.deepEqual(mergeJobs([j], [{ ...j, queued: true, progress: 0 }], true), [j]);
  assert.deepEqual(mergeJobs([j], [{ ...j, queued: true, progress: 0 }]), [j]);
  const fallback = { ...j, progress: 0.03 };
  assert.deepEqual(mergeJobs([j], [fallback], true), [j]);
  assert.deepEqual(mergeJobs([j], [fallback]), [fallback]);
  assert.deepEqual(orderJobs([queued, bad, j, { ...done, job: 'e10' }]).map((x) => x.job), ['e2', 'e11', 'e10', 'e8']);
});
