import { test } from 'node:test';
import assert from 'node:assert/strict';
import { homePrompt } from './homePrompt.ts';
import { parseBatchInstruction } from '../studio/batchPlan.ts';

test('首页批量要求只交给批量成片，保留数量和时长', () => {
  const instruction = '十台车剪十条，每条30秒';
  const prompt = homePrompt(`  ${instruction}  `);
  assert.deepEqual(prompt, { kind: 'batch', instruction });
  assert.equal(prompt?.kind, 'batch');
  const plan = parseBatchInstruction(prompt.instruction);
  assert.equal(plan.count, 10);
  assert.equal(plan.seconds, 30);
});

test('空白不启动，单稿的原文与路由分开传递', () => {
  assert.equal(homePrompt('　 '), undefined);
  for (const initialChatText of ['剪一条旅行视频', 'Cut a 30s clip #1?x=1&y=2']) {
    assert.deepEqual(homePrompt(initialChatText), { kind: 'chat', query: 'chat=1', initialChatText });
  }
});
