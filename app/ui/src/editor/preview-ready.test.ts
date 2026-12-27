import { test } from 'node:test';
import assert from 'node:assert/strict';

const sent: string[] = [];
const g = globalThis as unknown as Record<string, unknown>;
g.window = globalThis;
g.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
g.__TAURI_INTERNALS__ = {
  invoke: async (cmd: string) => { sent.push(cmd); return null; },
  transformCallback: () => 1,
  unregisterCallback() {},
  convertFileSrc: (p: string) => p,
};

test('切草稿那一下按播放：等播放器框报完（接上这个草稿）再发 preview_play，不会先发过去报「播放器还没打开」（总控第 2 条）', async () => {
  const { previewAttach } = await import('../shell/attachQueue.ts');
  const { tauriBackend } = await import('./backend-tauri.ts');
  const pv = tauriBackend('B', '/草稿/B').preview!;
  let attached!: () => void;
  previewAttach(() => { sent.push('preview_attach'); return new Promise<void>((ok) => { attached = ok; }); });
  const played = pv.play();
  const seeked = pv.seek(1_000_000);
  await new Promise((r) => setTimeout(r, 10));
  assert.deepEqual(sent, ['preview_attach'], '播放器还没接上就发了播放');
  attached();
  await Promise.all([played, seeked]);
  assert.deepEqual(sent, ['preview_attach', 'preview_play', 'preview_seek'], '接上以后按原来的先后发');
  await pv.pause();
  assert.equal(sent.at(-1), 'preview_pause');
});
