import type { ChatTask } from '../api/types.ts';
import type { Part } from './chatSync.ts';

export type Tool = Extract<Part, { type: 'tool' }>;

export function startTool(parts: Part[], id: string, name: string): Part[] {
  const previous = parts.find((p): p is Tool => p.type === 'tool' && p.id === id);
  if (previous?.state === 'running') return parts;
  if (previous) {
    let archived = `${id}#${parts.length}`;
    while (parts.some(p => p.type === 'tool' && p.id === archived)) archived += '#';
    parts = parts.map(p => p === previous ? { ...previous, id: archived } : p);
  }
  return [...parts, { type: 'tool', id, name, state: 'running' }];
}

export function latestTask(id: string, current: ChatTask | null, next: ChatTask) {
  if (next.id !== id) return current;
  if (current?.id !== id || next.task > current.task || (next.task === current.task && next.seq > current.seq)) return next;
  return current;
}

export function toolStatus(tool: Tool, task: ChatTask | null, index: number) {
  const step = task?.steps[index];
  if (step?.name === tool.name && step.state === 'skipped') return 'skipped';
  if (tool.state !== 'running') return tool.state;
  if (tool.args === undefined || (task && (step?.name !== tool.name || step.state === 'waiting'))) return 'waiting';
  return 'running';
}

export function planSteps(task: ChatTask, parts: Part[]) {
  const tools = parts.filter((p): p is Tool => p.type === 'tool');
  const plan = task.steps.map((step, i) => ({
    ...step, args: tools[i]?.name === step.name ? tools[i]?.args : undefined,
  }));
  for (const tool of tools.slice(plan.length)) {
    if (tool.state === 'running') plan.push({ name: tool.name, state: 'waiting', args: tool.args });
  }
  return plan;
}
