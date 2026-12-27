import assert from 'node:assert/strict';
import { test } from 'node:test';
import { assets, matchShots, maxLength, overlayOps, type Match, type Shot } from './brollPlan.ts';
import type { MediaItem, Project } from '../api/types.ts';

function rng(seed: number) { let x = (seed | 0) || 1; return () => { x ^= x << 13; x ^= x >>> 17; x ^= x << 5; return (x >>> 0) / 4294967296; }; }
const S = 1e6;
const picture = (name: string, extra: Partial<MediaItem> = {}): MediaItem => ({ name, path: '/素材 库/' + name, kind: 'image', addedAt: 1, size: 1, hasAudio: false, ...extra });

function project(r: () => number, fps = 30): Project {
  const len = (6 + Math.floor(r() * 20)) * S;
  return {
    name: 'p', stage: { width: r() < 0.5 ? 720 : 1920, height: r() < 0.5 ? 1280 : 1080, fps: { num: fps, den: r() < 0.3 && fps === 30000 ? 1001 : 1 } },
    tracks: [
      { id: 'top', kind: 'text', clips: [] },
      { id: 'main', kind: 'video', main: true, clips: [{ id: 'm', start: 0, src_out: len, source: { type: 'video', path: '/口播.mp4' } }] },
      { id: 'sub', kind: 'caption', clips: [{ id: 'c0', start: 0, src_out: 2 * S, source: { type: 'cue', text: '字幕' } }] },
    ],
  };
}

test('B208：补画面叠加轨（随机合法镜头）：一条新轨放在主轨正上方；每个镜头一条静音、铺满（cover）、入点 0、出点等于长度、起点不变的片段；不改草稿', () => {
  for (let seed = 1; seed <= 6000; seed++) {
    const r = rng(seed * 997 + 3);
    const p = project(r);
    const frame = Math.round((1e6 * p.stage.fps.den) / p.stage.fps.num);
    const end = p.tracks[1]!.clips[0]!.src_out;
    const shots: Shot[] = [];
    let at = Math.floor(r() * 2) * frame;
    for (let i = 0, n = 1 + Math.floor(r() * 5); i < n; i++) {
      const length = frame * (1 + Math.floor(r() * 60));
      if (at + length > end) break;
      const kind = r() < 0.5 ? 'image' : 'video';
      shots.push({ at, length, media: picture('m' + i + '.' + kind, kind === 'video' ? { kind, duration: length + Math.floor(r() * 3) * S, hasAudio: true } : {}) });
      at += length + Math.floor(r() * 30) * frame;
    }
    if (!shots.length) continue;
    const frozen = JSON.stringify([p, shots]);
    const ops = overlayOps(p, shots, 'roll' + seed, '补画面');
    assert.equal(JSON.stringify([p, shots]), frozen, '输入被改了');
    const info = `seed ${seed} shots=${JSON.stringify(shots.map((s) => [s.at, s.length]))} end=${end}`;
    assert.equal(ops.length, shots.length + 1, info);
    assert.deepEqual(ops[0], { op: 'add_track', kind: 'video', at: 2, id: 'roll' + seed, name: '补画面' }, info);
    shots.forEach((s, i) => {
      const op = ops[i + 1]!;
      assert.equal(op.op, 'add_clip', info);
      assert.equal(op.track, 'roll' + seed, info);
      const c = op.clip as { start: number; src_in: number; src_out: number; audio: { muted: boolean }; visual: { fill: { type: string } }; source: { type: string; path: string } };
      assert.deepEqual([c.start, c.src_in, c.src_out], [s.at, 0, s.length], info);
      assert.equal(c.audio.muted, true, info);
      assert.equal(c.visual.fill.type, 'cover', info + ' 横拍素材盖竖屏要铺满裁边，不能 contain');
      assert.equal(c.source.type, s.media.kind, info);
      assert.equal(c.source.path, s.media.path, info);
    });
  }
});

test('B208：补画面叠加轨（随机坏镜头）：重叠、倒序、超出成片、短于一帧、不是整数、素材丢了、视频比镜头短、声音素材，哪一种混进来整批都不写（返回空）', () => {
  for (let seed = 1; seed <= 6000; seed++) {
    const r = rng(seed * 313 + 7);
    const p = project(r);
    const frame = Math.round(1e6 / 30);
    const end = p.tracks[1]!.clips[0]!.src_out;
    const good = (at: number, length: number): Shot => ({ at, length, media: picture('g.png') });
    const shots = [good(0, 3 * S), good(4 * S, 2 * S)];
    const bad = Math.floor(r() * 10);
    const i = Math.floor(r() * 2);
    const s = shots[i]!;
    const corrupt: (() => void)[] = [
      () => { s.at = i === 1 ? 2 * S : 0; if (i === 0) shots.reverse(); },
      () => { shots[1]!.at = shots[0]!.at + Math.floor(r() * (shots[0]!.length - 1)); },
      () => { s.length = end + frame; },
      () => { s.length = frame - 1; },
      () => { s.at += 0.5; },
      () => { s.length += 0.25; },
      () => { s.media = { ...s.media, missing: true }; },
      () => { s.media = picture('v.mp4', { kind: 'video', duration: s.length - 1 }); },
      () => { s.media = picture('a.mp3', { kind: 'audio', duration: 10 * S }); },
      () => { shots[1]!.at = end - shots[1]!.length + 1; },
    ];
    corrupt[bad]!();
    if (bad === 1) shots.sort((a, b) => a.at - b.at), shots[1]!.at = shots[0]!.at + 1;
    assert.deepEqual(overlayOps(p, shots, 'x', ''), [], `seed ${seed} 坏法 ${bad} ${JSON.stringify(shots.map((x) => [x.at, x.length, x.media.kind, x.media.missing]))}`);
  }
  assert.deepEqual(overlayOps(project(rng(1)), [], 'x', ''), []);
  const pe = project(rng(2)), endE = pe.tracks[1]!.clips[0]!.src_out;
  assert.equal(overlayOps(pe, [{ at: endE - 2 * S, length: 2 * S, media: picture('g.png') }], 'x', '').length, 2);
});

test('B208（穷举 8 组近义词 × 两个方向）：软件不内置行业近义词——字幕说 A、素材名叫 B 时不会配上；用户在关键词框写了 A=B 才配上', () => {
  const pairs: [string, string][] = [['到店', '门头'], ['奔驰', 'mercedes'], ['内饰', '车内'], ['地址', '导航'], ['租车', '用车'], ['价格', 'price'], ['优惠', '折扣'], ['门店', '店面']];
  for (const [a, b] of pairs) for (const [say, name] of [[a, b], [b, a]] as const) {
    const p: Project = {
      name: 'p', stage: { width: 720, height: 1280, fps: { num: 30, den: 1 } },
      tracks: [
        { id: 'main', kind: 'video', main: true, clips: [{ id: 'm', start: 0, src_out: 10 * S, source: { type: 'video', path: '/口播.mp4' } }] },
        { id: 'sub', kind: 'caption', clips: [{ id: 'c', start: S, src_out: 2 * S, source: { type: 'cue', text: '这里有' + say + '的画面' } }] },
      ],
    };
    const files = assets(p, [picture(name + '.png')], [], {});
    assert.equal(files.length, 1);
    assert.equal(matchShots(p, files, '').rows.length, 0, `${say} 配上了 ${name}：内置了近义词`);
    assert.ok(matchShots(p, files, `${a}=${b}`).rows.length >= 1, `${a}=${b} 用户写了就该配上`);
  }
});

test('B208：每条候选的可用长度（随机镜头位置和素材）：不超过镜头后面剩下的空位；视频不超过自己的时长；图片只看空位；声音是 0', () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed * 59 + 1);
    const limit = Math.floor(r() * 20 * S);
    const row = { at: 0, text: '', keyword: '', choices: [], limit, suggested: 0, frame: 33333 } as Match;
    const dur = Math.floor(r() * 30 * S);
    for (const m of [picture('a.png'), picture('v.mp4', { kind: 'video', duration: dur }), picture('v2.mp4', { kind: 'video' }), picture('s.mp3', { kind: 'audio', duration: dur })]) {
      const got = maxLength(row, m);
      assert.ok(got >= 0 && got <= limit, `seed ${seed} ${m.kind}`);
      if (m.kind === 'video') assert.equal(got, Math.min(limit, m.duration ?? 0));
      if (m.kind === 'image') assert.equal(got, limit);
      if (m.kind === 'audio') assert.equal(got, 0);
    }
  }
});
