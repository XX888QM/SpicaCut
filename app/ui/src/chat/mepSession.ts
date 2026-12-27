import type { MepStatus } from '../api/types.ts';
import { safeBackendMessage } from './chatSync.ts';

export type MepView = {
  status?: MepStatus;
  busy?: 'starting' | 'stopping';
  message?: 'copied' | 'copyError' | 'stopError' | 'readError';
  reason?: string;
};

export async function copyInstruction(instruction: Promise<string>) {
  if (navigator.clipboard?.write && typeof ClipboardItem !== 'undefined') {
    const data = instruction.then(value => new Blob([value], { type: 'text/plain' }));
    data.catch(() => {});
    await navigator.clipboard.write([new ClipboardItem({ 'text/plain': data })]);
  } else {
    await navigator.clipboard.writeText(await instruction);
  }
}

const closingSessions = new Map<string, Promise<void>>();

export function createMepSession(api: {
  id: string;
  read: () => Promise<MepStatus>;
  start: () => Promise<string>;
  stop: () => Promise<void>;
  copy: (instruction: Promise<string>) => Promise<void>;
}, update: (view: MepView) => void) {
  let view: MepView = {};
  let disposed = false;
  let seq = 0;
  let reading = false;
  let starting: Promise<void> | undefined;
  let stopping: Promise<void> | undefined;
  const publish = (next: MepView) => {
    view = next;
    if (!disposed) update(next);
  };
  const refresh = async () => {
    if (disposed || view.busy || reading) return;
    const request = ++seq;
    reading = true;
    try {
      const closing = closingSessions.get(api.id);
      if (closing) await closing;
      if (disposed || request !== seq) return;
      const status = await api.read();
      if (request === seq) publish({ status, message: status.state === 'open' && view.message !== 'readError' ? view.message : undefined });
    } catch {
      if (request === seq && view.message !== 'stopError') publish({ ...view, message: 'readError' });
    } finally { reading = false; }
  };
  const stop = (failed = false, reason?: string) => {
    if (stopping) return stopping;
    ++seq;
    publish({ ...view, busy: 'stopping', message: undefined });
    stopping = Promise.resolve(starting).then(api.stop).then(
      () => publish({ status: { state: 'stopped' }, message: failed ? 'copyError' : undefined, reason }),
      () => publish({ ...view, busy: undefined, message: 'stopError' }),
    ).finally(() => { stopping = undefined; });
    return stopping;
  };
  const start = async () => {
    if (disposed || view.busy || view.message === 'stopError' || view.message === 'readError' || !view.status || !['stopped', 'expired'].includes(view.status.state)) return;
    ++seq;
    publish({ ...view, busy: 'starting', message: undefined });
    let reason: string | undefined;
    const instruction = Promise.resolve().then(api.start).then(text => {
      if (disposed || stopping || !text) throw new Error();
      return text;
    }, error => {
      reason = safeBackendMessage(error);
      throw error;
    });
    starting = instruction.then(() => {}, () => {});
    try {
      await Promise.all([instruction, api.copy(instruction)]);
      if (disposed || stopping) return;
      publish({ status: { state: 'open' }, message: 'copied' });
      await refresh();
    } catch {
      if (!disposed) await stop(true, reason);
    } finally { starting = undefined; }
  };
  const dispose = () => {
    if (disposed) return;
    disposed = true;
    ++seq;
    if (view.status?.state === 'open' || view.busy || view.message === 'stopError') {
      const closing = stop();
      closingSessions.set(api.id, closing);
      return closing.finally(() => {
        if (closingSessions.get(api.id) === closing) closingSessions.delete(api.id);
      });
    }
  };
  return { refresh, start, stop, dispose };
}
