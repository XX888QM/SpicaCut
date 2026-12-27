export function latestOnly() {
  let busy = false;
  let next: (() => Promise<unknown>) | null = null;
  const waiting: (() => void)[] = [];
  const send = (job: () => Promise<unknown>) => {
    next = job;
    if (busy) return;
    busy = true;
    void (async () => {
      while (next) {
        const s = next;
        next = null;
        try { await s(); } catch {  }
      }
      busy = false;
      for (const w of waiting.splice(0)) w();
    })();
  };
  send.idle = (ms: number) => (busy ? new Promise<void>((ok, bad) => {
    const done = () => { clearTimeout(timer); ok(); };
    const timer = setTimeout(() => { waiting.splice(waiting.indexOf(done), 1); bad(new Error('attach timeout')); }, ms);
    waiting.push(done);
  }) : Promise.resolve());
  return send;
}

export const previewAttach = latestOnly();
