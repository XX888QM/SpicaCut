import { isBatchRequest } from '../studio/batchPlan.ts';

export function homePrompt(input: string) {
  const instruction = input.trim();
  if (!instruction) return;
  if (isBatchRequest(instruction)) return { kind: 'batch' as const, instruction };
  return { kind: 'chat' as const, query: 'chat=1', initialChatText: instruction };
}
