import assert from 'node:assert/strict';
import { test } from 'node:test';
import { audition, listenSpans } from './listenSpans.ts';
import type { EditorStore } from '../editor/store.ts';

test('全片与单处对比均按真实时间线剪点跳过，包含相邻标记和首尾裁切', () => {
  const script = { at: 1, end: 10, ranges: [[1, 2], [3, 3.125], [4, 7], [9, 10]] as [number, number][] };
  assert.deepEqual(listenSpans(script, false), [[1e6, 10e6]]);
  assert.deepEqual(listenSpans(script, true), [[2e6, 3e6], [3.125e6, 4e6], [7e6, 9e6]]);
  assert.deepEqual(listenSpans(script, false, 1), [[1e6, 5.125e6]]);
  assert.deepEqual(listenSpans(script, true, 1), [[2e6, 3e6], [3.125e6, 4e6]]);
  assert.deepEqual(listenSpans({ ...script, ranges: [[1, 10]] }, true), []);
  assert.deepEqual(listenSpans({ ...script, ranges: [] }, true), [[1e6, 10e6]]);
});

function makePlayer() {
  const state = { playhead: 0, playing: true, loop: true, rate: 2, project: {} };
  const listeners = new Set<() => void>();
  const send = () => listeners.forEach((f) => f());
  const player = {
    state,
    seekRevision: 0,
    peekEnd: () => {},
    play: () => { state.playing = true; state.rate = 1; send(); },
    pause: () => { state.playing = false; send(); },
    tick: (at: number) => { state.playhead = at; send(); },
    seek(at: number) { this.seekRevision++; this.tick(at); },
    scrub(at: number) { this.seekRevision++; this.tick(at); },
    toggleLoop: () => { state.loop = !state.loop; send(); },
    setRate: (rate: number) => { state.rate = rate; send(); },
    subscribe: (f: () => void) => { listeners.add(f); return () => listeners.delete(f); },
  };
  return { player, state, listeners, send };
}

test('试听复用播放器，遇剪点跳转，停止、手动暂停、时间线更新均解绑并恢复倍速与循环', () => {
  const { player, state, listeners, send } = makePlayer();
  for (const finish of [() => player.tick(9), player.pause, () => { state.project = {}; send(); }]) {
    let stops = 0;
    const stop = audition(player as unknown as EditorStore, [[1, 4], [7, 9]], () => stops++);
    assert.equal(state.playhead, 1);
    player.tick(4);
    assert.equal(state.playhead, 7);
    assert.equal(state.playing, true);
    finish();
    stop();
    assert.equal(listeners.size, 0);
    assert.equal(stops, 1);
    assert.equal(state.playing, false);
    assert.equal(state.rate, 2);
    assert.equal(state.loop, true);
  }
});

test('手动定位、拖动和退出试听立即取消已排定的剪点，过后不抢回播放头', async () => {
  await Promise.all(['seek', 'scrub', 'close'].map(async (action) => {
    const { player, state, listeners } = makePlayer();
    const stop = audition(player as unknown as EditorStore, [[1e6, 1.05e6], [2e6, 15e6]], () => {});
    if (action === 'seek') player.seek(0);
    else if (action === 'scrub') player.scrub(1.025e6);
    else stop();
    assert.equal(listeners.size, 0);
    assert.equal(state.playing, false);
    await new Promise((resolve) => setTimeout(resolve, 100));
    assert.equal(state.playhead, action === 'seek' ? 0 : action === 'scrub' ? 1.025e6 : 1e6);
  }));
});
