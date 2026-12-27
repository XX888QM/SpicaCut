import type { Op } from '../types';

export function dragWriter(apply: (ops: Op[], group?: string) => Promise<void>) {
  type Item = { ops: Op[]; group?: string };
  const queue: Item[] = [];
  let busy = false, group: string | undefined;
  const send = () => {
    if (busy) return;
    const item = queue.shift();
    if (!item) return;
    busy = true;
    void apply(item.ops, item.group).finally(() => { busy = false; send(); });
  };
  const put = (ops: Op[]) => {
    const last = queue.at(-1);
    if (group && last?.group === group) last.ops = ops;
    else queue.push({ ops, group });
    send();
  };
  return {
    move(ops: Op[]) {
      group ??= `drag-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`;
      put(ops);
    },
    end(ops: Op[]) { put(ops); group = undefined; },
  };
}
