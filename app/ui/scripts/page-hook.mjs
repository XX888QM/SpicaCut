import { createServer } from 'node:http';
import { once } from 'node:events';

export async function stopTestApp(app) {
  if (app && app.exitCode == null && app.signalCode == null) {
    const timeout = AbortSignal.timeout(10000);
    const gone = once(app, 'exit', { signal: timeout });
    if (!app.kill() && app.exitCode == null && app.signalCode == null) {
      gone.catch(() => {});
      throw new Error('无法停止本次测试启动的进程');
    }
    try { await gone; }
    catch (e) {
      if (timeout.aborted) throw new Error('上一个测试进程 10 秒未退出，停止重启');
      throw e;
    }
  }
}

export async function pageHook(uiPort, port = 0) {
  const queue = new Map(), replies = new Map();
  let waiting, ready = false, serial = 0;
  const server = createServer((req, res) => {
    const origin = req.headers.origin;
    if (origin !== `http://localhost:${uiPort}` && origin !== `http://127.0.0.1:${uiPort}`) {
      return res.writeHead(403).end();
    }
    res.setHeader('access-control-allow-origin', origin);
    res.setHeader('cache-control', 'no-store');
    if (req.url === '/hello') { ready = true; res.end('ok'); return; }
    if (req.url === '/next') {
      const next = queue.keys().next();
      if (!next.done) { res.end(queue.get(next.value)); queue.delete(next.value); return; }
      waiting?.end('');
      waiting = res;
      const timer = setTimeout(() => res.end(''), 15000);
      res.once('close', () => { clearTimeout(timer); if (waiting === res) waiting = null; });
      return;
    }
    if (req.url !== '/result' || req.method !== 'POST') return res.writeHead(404).end();
    let body = '';
    req.setEncoding('utf8');
    req.on('data', chunk => { body += chunk; });
    req.on('end', () => {
      const i = body.indexOf('\n');
      let reply;
      try { reply = JSON.parse(body.slice(i + 1)); }
      catch { res.writeHead(400).end(); return; }
      res.end('ok');
      replies.get(body.slice(0, i))?.(reply);
    });
  });
  server.listen(port, '127.0.0.1');
  await once(server, 'listening');
  return {
    port: server.address().port,
    get ready() { return ready; },
    async restart(app) {
      await stopTestApp(app);
      ready = false;
      waiting?.end(''); waiting = null;
    },
    close() { waiting?.end(''); server.close(); },
    run(code, secs) {
      const id = String(++serial);
      return new Promise((resolve, reject) => {
        const timer = setTimeout(() => {
          replies.delete(id);
          const sent = !queue.delete(id);
          reject(new Error(`页面 ${secs} 秒没回，操作 ${id} ${sent ? '已送出' : '未领取'}`));
        }, secs * 1000);
        replies.set(id, value => {
          clearTimeout(timer);
          replies.delete(id);
          value.err ? reject(new Error(value.err)) : resolve(value.ok);
        });
        const text = id + '\n' + code;
        if (waiting && !waiting.writableEnded && !waiting.destroyed) {
          waiting.end(text); waiting = null;
        } else queue.set(id, text);
      });
    },
  };
}
