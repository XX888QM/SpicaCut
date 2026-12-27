import { test } from 'node:test';
import assert from 'node:assert/strict';
import type { Clip, Keyframe, Op, Project, ProjectChanged, Track } from '../types.ts';
import { cue, draft, randomProject, rng, video, type Rng } from '../propsKit.ts';
import { clipEnd, clipLen, findClip, frameUs, lanes, nearest, projectEnd, timecode, visibleRange } from '../geom.ts';
import { BEAT, beatOps, gapsOf, moveInto, rateOf, savedClip, wordTicks } from './bits.ts';
import { clearVolumeOps, dbText, eased, fadeGain, heardAt, keyLevel, levelAtY, lineY, localOf, momentOf, VOLUME_MAX } from './volume.ts';
import { DONE, stepName } from './stepNames.ts';
import { representatives, script, type Step } from './livePlan.ts';
import { ACTIONS, SCHEMES, actionFor, checkShortcuts, conflictOf, forMenu, keyLabel, keymapOf, menuKeys, overlap, prefsOf, withKey, type KeyHit, type KeyPrefs } from './keymap.ts';
import { applyLang, t, TABLES } from '../../i18n/index.ts';
import { OPS } from '../../chat/toolCard.ts';

test('visibleRange 对拍暴力扫描：排好、不重叠的片段里，返回的下标区间正好是跟 [from,to] 有交集的那些', () => {
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed);
    const clips: Clip[] = [];
    let at = r.int(0, 5);
    for (let i = r.int(0, 12); i > 0; i--) { const len = r.int(0, 8); clips.push(video(`v${i}`, at, len)); at += len + r.int(0, 6); }
    const from = r.int(-3, at + 3), to = from + r.int(0, 20);
    const [lo, hi] = visibleRange(clips, from, to);
    const brute = clips.map((_, i) => i).filter((i) => clipEnd(clips[i]!) >= from && clips[i]!.start <= to);
    assert.ok(lo <= hi && lo >= 0 && hi <= clips.length, `seed ${seed}: 下标 [${lo},${hi})`);
    assert.deepEqual(Array.from({ length: hi - lo }, (_, k) => lo + k), brute, `seed ${seed}: from=${from} to=${to} clips=${clips.map((c) => `[${c.start},${clipEnd(c)}]`)}`);
  }
});

test('nearest（吸附）：落在范围内的最近点；范围内没有就是 null；平手取先给的', () => {
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed);
    const pts = Array.from({ length: r.int(0, 8) }, () => r.int(-50, 50));
    const t0 = r.int(-60, 60), max = r.int(0, 20);
    const got = nearest(pts, t0, max);
    const within = pts.filter((p) => Math.abs(p - t0) <= max);
    if (!within.length) { assert.equal(got, null, `seed ${seed}`); continue; }
    const best = Math.min(...within.map((p) => Math.abs(p - t0)));
    assert.equal(Math.abs(got! - t0), best, `seed ${seed}: pts=${pts} t=${t0} max=${max} got=${got}`);
    assert.equal(got, within.find((p) => Math.abs(p - t0) === best), `seed ${seed}: 平手没取先给的`);
  }
});

test('clipLen / clipEnd：给了 len 就用 len；没给按常速换算，速度为 0 当 1，不出现 NaN / Infinity；片段结尾 = 开始 + 长度', () => {
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed);
    const c: Clip = { id: 'c', start: r.int(0, 1e7), src_in: r.int(0, 1e6), src_out: 0, source: { type: 'video', path: 'a' } };
    c.src_out = c.src_in + r.int(0, 1e7);
    if (r.chance(0.7)) c.speed = { constant: r.pick([0, 0.25, 0.5, 1, 2, 4, 1.5]) };
    if (r.chance(0.3)) c.len = r.int(0, 1e7);
    const n = clipLen(c);
    assert.ok(Number.isFinite(n) && Number.isInteger(n) && n >= 0, `seed ${seed}: ${JSON.stringify(c)} -> ${n}`);
    if (c.len != null) assert.equal(n, c.len);
    assert.equal(clipEnd(c), c.start + n);
  }
});

test('timecode：每一段都在范围里（分秒 <60、帧 <帧率），随时间单调不减，往回换算误差不到一帧', () => {
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed);
    const fps = r.pick([24, 25, 30, 60, 50]);
    const a = r.int(0, 4e9), b = a + r.int(0, 5e6);
    const parse = (s: string) => s.split(':').map(Number) as [number, number, number, number];
    const [h, m, s, f] = parse(timecode(a, fps));
    assert.ok(m < 60 && s < 60 && f < fps && [h, m, s, f].every((x) => Number.isInteger(x) && x >= 0), `seed ${seed}: ${timecode(a, fps)} @${fps}`);
    const total = (x: [number, number, number, number]) => ((x[0] * 60 + x[1]) * 60 + x[2]) * fps + x[3];
    assert.ok(total(parse(timecode(b, fps))) >= total(parse(timecode(a, fps))), `seed ${seed}: 时间码倒退 ${a}->${b}`);
    assert.ok(Math.abs(total([h, m, s, f]) - (a / 1e6) * fps) < 1.001, `seed ${seed}: ${a}us @${fps} 得 ${timecode(a, fps)}`);
  }
  assert.equal(timecode(-5), '00:00:00:00');
});

test('轨道排布 lanes：每条轨正好出现一次（主轨、上面的、下面的不重不漏）；上面的没有声音轨、下面的全是声音轨', () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const p = randomProject(r, { tracks: r.int(1, 7) });
    const { above, main, below } = lanes(p);
    const all = [...above, ...(main ? [main] : []), ...below].map((x) => x.id).sort();
    assert.deepEqual(all, p.tracks.map((x) => x.id).sort(), `seed ${seed}: ${p.tracks.map((x) => x.kind)}`);
    assert.ok(above.every((x) => x.kind !== 'audio') && below.every((x) => x.kind === 'audio'), `seed ${seed}`);
  }
});

test('projectEnd = 所有片段结尾的最大值；frameUs 是正整数', () => {
  for (let seed = 1; seed <= 2000; seed++) {
    const r = rng(seed);
    const p = randomProject(r, { clips: 6 });
    assert.equal(projectEnd(p), Math.max(0, ...p.tracks.flatMap((x) => x.clips.map(clipEnd))), `seed ${seed}`);
    const fps = { num: r.pick([24, 25, 30, 60, 30000, 24000]), den: r.pick([1, 1001]) };
    const f = frameUs({ ...p, stage: { ...p.stage, fps } });
    assert.ok(Number.isInteger(f) && f > 0, `seed ${seed}: fps ${fps.num}/${fps.den} -> ${f}`);
  }
});

test('gapsOf 对拍逐点扫描：缝按先后排好、互不相连、每一格要么在某个片段里要么在某条缝里（第一段之前不算）', () => {
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed);
    const clips: Clip[] = [];
    for (let i = r.int(0, 7); i > 0; i--) clips.push(video(`v${i}`, r.int(0, 40), r.int(1, 10)));
    const gaps = gapsOf({ clips });
    for (let i = 0; i < gaps.length; i++) {
      assert.ok(gaps[i]![0] < gaps[i]![1], `seed ${seed}: 空的缝 ${gaps[i]}`);
      if (i) assert.ok(gaps[i - 1]![1] < gaps[i]![0], `seed ${seed}: 缝没排好或挨着 ${JSON.stringify(gaps)}`);
    }
    if (!clips.length) { assert.deepEqual(gaps, []); continue; }
    const firstStart = Math.min(...clips.map((c) => c.start)), end = Math.max(...clips.map(clipEnd));
    for (let x = firstStart; x < end; x++) {
      const covered = clips.some((c) => c.start <= x && x < clipEnd(c));
      const inGap = gaps.some(([a, b]) => a <= x && x < b);
      assert.equal(inGap, !covered, `seed ${seed}: 点 ${x} covered=${covered} gaps=${JSON.stringify(gaps)} clips=${clips.map((c) => `[${c.start},${clipEnd(c)})`)}`);
    }
    assert.ok(gaps.every(([a, b]) => a >= firstStart && b <= end));
  }
});

test('rateOf：「1.25」「125%」「x1.25」「1.25倍」都读成同一个数；负数、零、乱写是 null；任何字符串都不会抛', () => {
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed);
    const pct = r.int(1, 1000);
    const n = pct / 100;
    const forms = [`${n}`, `${pct}%`, `x${n}`, `×${n}`, `${n}倍`, ` ${n} x `, `X ${n}`];
    for (const f of forms) { const got = rateOf(f); assert.ok(got !== null && Math.abs(got - n) < 1e-9, `seed ${seed}: ${JSON.stringify(f)} -> ${got}`); }
    for (const bad of [`-${n}`, '0', '0%', '0.0倍', '', 'abc', `${n}%%`, `${n}.`, 'NaN', 'Infinity', '1e3', `${n}，`]) assert.equal(rateOf(bad), null, `seed ${seed}: ${JSON.stringify(bad)} 应该读不出`);
    const junk = Array.from({ length: r.int(0, 12) }, () => r.pick(['1', '.', '%', 'x', '倍', ' ', '-', '9', '😀', '\u0000', 'e'])).join('');
    const got = rateOf(junk);
    assert.ok(got === null || (got > 0 && Number.isFinite(got)), `seed ${seed}: ${JSON.stringify(junk)} -> ${got}`);
  }
});

function beatProject(r: Rng) {
  const clip = video('c1', r.int(0, 5) * 1_000_000, 6_000_000, { src_in: 1_000_000, src_out: 7_000_000, source: { type: 'video', path: 'a.mp4' } });
  const other = video('c2', 20_000_000, 3_000_000, { source: { type: 'video', path: 'a.mp4' } });
  const markers: NonNullable<Project['markers']> = [];
  const marks: { id: string; src: string; at: number }[] = [];
  for (let i = 0; i < r.int(0, 10); i++) {
    const kind = r.pick(['own', 'ownLegacy', 'user', 'otherCopy', 'otherFile', 'outOfRange'] as const);
    const id = kind === 'ownLegacy' ? `beat-c1-${i}` : `m${i}`;
    if (kind === 'outOfRange') { markers.push({ id, at: clip.start + 7_000_000 + r.int(0, 100) }); marks.push({ id, src: 'a.mp4', at: 3_000_000 }); continue; }
    const at = kind === 'otherCopy' ? other.start + r.int(0, 2_000_000) : clip.start + r.int(0, 5_999_999);
    markers.push({ id, at, ...(kind === 'ownLegacy' ? { label: BEAT } : kind === 'user' ? { label: '我的标记' } : {}) });
    if (kind === 'own') marks.push({ id, src: 'a.mp4', at: 1_000_000 + (at - clip.start) });
    if (kind === 'otherFile') marks.push({ id, src: 'b.mp4', at: 1_000_000 });
    if (kind === 'otherCopy') marks.push({ id, src: 'a.mp4', at: 9_000_000 });
  }
  const p = draft([{ id: 'main', main: true, kind: 'video', clips: [clip, other] }], { markers, meta: { beats: JSON.stringify({ marks, extra: 'keep' }) } });
  return { p, clip, marks };
}
test('节拍增删：清除/删除只动这一段范围内的节拍标记，用户标记、别的副本、别的文件的节拍原样留下；保存的 JSON 其余字段不丢；在片段外不加', () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const { p, clip, marks } = beatProject(r);
    const at = clip.start + r.int(0, 6_000_000);
    for (const action of ['remove', 'clear'] as const) {
      const ops = beatOps(p, clip, action, at);
      const removed = ops.filter((o) => o.op === 'remove_marker').map((o) => (o as { marker: string }).marker);
      for (const id of removed) {
        const m = p.markers!.find((x) => x.id === id)!;
        assert.ok(m.at >= clip.start && m.at < clip.start + 6_000_000, `seed ${seed}: 删了片段外的标记 ${id}`);
        assert.ok(m.label !== '我的标记', `seed ${seed}: 删了用户自己的标记`);
        const rec = marks.find((x) => x.id === id);
        assert.ok(!rec || rec.src === 'a.mp4', `seed ${seed}: 删了别的文件的节拍`);
      }
      if (action === 'remove') assert.ok(removed.length <= 1, `seed ${seed}: remove 删了多个`);
      const save = ops.find((o) => o.op === 'set_project') as Extract<Op, { op: 'set_project' }> | undefined;
      if (removed.length) {
        const data = JSON.parse(save!.value as string);
        assert.equal(data.extra, 'keep', `seed ${seed}: 保存时丢了别的字段`);
        assert.deepEqual(data.marks.map((x: { id: string }) => x.id).sort(), marks.map((x) => x.id).filter((id) => !removed.includes(id)).sort(), `seed ${seed}: 保存的记录和删掉的标记对不上`);
      } else assert.equal(ops.length, 0, `seed ${seed}: 没东西可删却发了 ${JSON.stringify(ops)}`);
    }
    const out = beatOps(p, clip, 'add', clip.start + 6_000_000 + r.int(0, 5));
    assert.deepEqual(out, [], `seed ${seed}: 在片段外加了节拍`);
    const early = beatOps(p, clip, 'add', clip.start - 1);
    assert.deepEqual(early, []);
    const add = beatOps(p, clip, 'add', at);
    if (add.length) {
      const [m, s] = add as [Extract<Op, { op: 'add_marker' }>, Extract<Op, { op: 'set_project' }>];
      assert.equal(m.at, at);
      const data = JSON.parse(s.value as string);
      const rec = data.marks.find((x: { id: string }) => x.id === m.id);
      assert.ok(rec && rec.at >= clip.src_in && rec.at <= clip.src_out && rec.src === 'a.mp4', `seed ${seed}: 记录的素材时刻 ${JSON.stringify(rec)}`);
      assert.equal(data.marks.length, marks.length + 1);
    }
  }
});

test('节拍：meta.beats 是坏 JSON / 不是对象 / marks 不是数组时，一律不动手（返回空）而不是抛', () => {
  const clip = video('c1', 0, 1_000_000);
  for (const bad of ['{', 'null', '[]', '"x"', '3', '{"marks":3}', '{"marks":{}}', '']) {
    const p = draft([{ id: 'main', main: true, kind: 'video', clips: [clip] }], { meta: { beats: bad } });
    for (const a of ['add', 'remove', 'clear'] as const) {
      const got = beatOps(p, clip, a, 100);
      if (bad === '') assert.ok(Array.isArray(got)); else assert.deepEqual(got, [], `${JSON.stringify(bad)} ${a}`);
    }
  }
});

test('moveInto 搬片段：锁着的轨或负位置不动手；落点空着就只发一个 move；有人占着就整批换位且不带 len；放回去的片段 id 不变', () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const mk = (id: string, locked = false): Track => ({ id, kind: 'video', locked, clips: [] });
    const from = mk('a', r.chance(0.15)), to = mk('b', r.chance(0.15));
    const c = video('c', r.int(0, 20) * 100, r.int(1, 20) * 100, { len: undefined });
    from.clips.push(c);
    for (let i = r.int(0, 3); i > 0; i--) to.clips.push(video(`o${i}`, r.int(0, 40) * 100, r.int(1, 10) * 100));
    const at = r.int(-2, 40) * 100;
    const ops = moveInto({ ...c, len: clipLen(c) }, from, to, at, r.chance(0.5));
    if (from.locked || to.locked || at < 0) { assert.deepEqual(ops, [], `seed ${seed}`); continue; }
    const busy = to.clips.some((o) => o.start < at + clipLen(c) && clipEnd(o) > at);
    if (!busy) { assert.deepEqual(ops, [{ op: 'move', clip: 'c', start: at, track: 'b' }], `seed ${seed}`); continue; }
    const last = ops.at(-1) as Extract<Op, { op: 'insert_clip' | 'overwrite_clip' }>;
    assert.ok(last.op === 'insert_clip' || last.op === 'overwrite_clip');
    assert.equal(last.clip.id, 'c', `seed ${seed}: 放回去的片段换了 id`);
    assert.ok(!('len' in last.clip), `seed ${seed}: 带着旧的 len 放回去`);
    assert.equal(last.at, at);
    assert.equal(ops[0]!.op, 'add_track'); assert.equal(ops[2]!.op, 'remove_track');
    assert.equal((ops[0] as { id: string }).id, (ops[2] as { track: string }).track, `seed ${seed}: 临时轨开了又删了别的`);
  }
});

test('wordTicks：点的位置从左到右、至少隔 4 像素、都落在片段宽度内；倒放、曲线变速、素材段为空时一个都不画', () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const span = r.int(1, 20) * 100_000, src_in = r.int(0, 10) * 100_000;
    const c: Clip = { id: 'c', start: 0, src_in, src_out: src_in + span, source: { type: 'video', path: 'a' }, ...(r.chance(0.1) ? { reverse: true } : {}), ...(r.chance(0.1) ? { speed: { curve: [[0, 1]] } } : {}), ...(r.chance(0.3) ? { speed: { constant: r.pick([0.5, 2]) } } : {}) };
    c.len = clipLen(c);
    const words = Array.from({ length: r.int(0, 30) }, () => ({ text: r.pick(['你', '好', ' ', 'ab', '']), start: src_in - 100_000 + r.int(0, span + 200_000) })).sort((a, b) => a.start - b.start);
    const zoom = r.pick([2, 10, 40, 200, 600]);
    const ticks = wordTicks(c, words, zoom);
    if (c.reverse || (c.speed && 'curve' in c.speed)) { assert.deepEqual(ticks, [], `seed ${seed}`); continue; }
    const width = (c.len! * zoom) / 1_000_000;
    for (let i = 0; i < ticks.length; i++) {
      assert.ok(ticks[i]!.x >= 0 && ticks[i]!.x <= width + 1e-6, `seed ${seed}: x=${ticks[i]!.x} 宽 ${width}`);
      if (i) assert.ok(ticks[i]!.x - ticks[i - 1]!.x >= 4, `seed ${seed}: 两个点只隔 ${ticks[i]!.x - ticks[i - 1]!.x}`);
      assert.ok(ticks[i]!.text.trim(), `seed ${seed}: 画了空字`);
    }
  }
});

test('收藏的片段 savedClip：开始归 0、id 清空、不带 len / link / 转场；字幕把当前显示的样式钉死（深拷贝）；原片段一个字段都不被改', () => {
  for (let seed = 1; seed <= 1500; seed++) {
    const r = rng(seed);
    const style = { size: r.int(1, 99) } as never;
    const c: Clip = { ...cue('q', r.int(1, 1e6), 1000), len: 1000, link: 'L', transition: { kind: 'x', duration: 1 }, ...(r.chance(0.5) ? { caption_style: { size: 7 } as never } : {}) };
    const before = structuredClone(c);
    const out = savedClip(c, { caption_style: style });
    assert.deepEqual(c, before, `seed ${seed}: 原片段被改了`);
    assert.ok(out.start === 0 && out.id === '' && !('len' in out) && !('link' in out) && !('transition' in out), `seed ${seed}: ${JSON.stringify(out)}`);
    const want = c.caption_style ?? style;
    assert.deepEqual(out.caption_style, want);
    assert.notEqual(out.caption_style, want, `seed ${seed}: 样式没深拷贝`);
  }
});

test('音量线高低换算：lineY 随音量单调下降、落在 0..h；levelAtY 在非吸附区能还原原来的音量，吸附区只会吸到 1 倍', () => {
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed);
    const h = r.int(10, 400);
    const a = r() * VOLUME_MAX, b = r() * VOLUME_MAX;
    assert.ok((a <= b) === (lineY(a, h) >= lineY(b, h)) || Math.abs(a - b) < 1e-9, `seed ${seed}: 不单调 ${a} ${b}`);
    for (const v of [a, 0, VOLUME_MAX, 1, VOLUME_MAX * 3, -5]) { const y = lineY(v, h); assert.ok(y >= -1e-9 && y <= h + 1e-9, `seed ${seed}: lineY(${v},${h})=${y}`); }
    const back = levelAtY(lineY(a, h), h);
    const snapped = Math.abs(lineY(a, h) - lineY(1, h)) <= 3;
    if (snapped) assert.equal(back, 1, `seed ${seed}: 吸附区没吸到 1`);
    else assert.ok(Math.abs(back - a) <= 1e-6 * Math.max(1, a), `seed ${seed}: h=${h} level=${a} -> ${back}`);
    const y = r.int(-50, h + 50);
    const lv = levelAtY(y, h);
    assert.ok(lv >= 0 && lv <= VOLUME_MAX, `seed ${seed}: levelAtY(${y},${h})=${lv}`);
  }
  assert.equal(levelAtY(10, 0), 1); assert.equal(levelAtY(10, -4), 1); assert.equal(levelAtY(5, NaN), 1);
});

test('缓动 eased：0 以下是 0、1 以上是 1、中间落在 0..1；除 hold 外随 x 不降；hold 在 1 之前一直是 0', () => {
  for (const ease of [undefined, 'linear', 'ease_in', 'ease_out', 'ease_in_out', 'hold', 'nonsense']) {
    assert.equal(eased(ease, -1), 0); assert.equal(eased(ease, 0), 0);
    if (ease !== 'hold') { assert.equal(eased(ease, 1), 1); assert.equal(eased(ease, 7), 1); }
    let prev = 0;
    for (let i = 0; i <= 1000; i++) {
      const v = eased(ease, i / 1000);
      assert.ok(v >= -1e-12 && v <= 1 + 1e-12, `${ease}@${i / 1000} = ${v}`);
      assert.ok(v >= prev - 1e-9, `${ease}@${i / 1000} 倒退 ${prev}->${v}`);
      if (ease === 'hold' && i < 1000) assert.equal(v, 0);
      prev = v;
    }
  }
});

test('音量关键帧插值 keyLevel：在两个点之间不越出它们的值（都 ≥0）、经过点时等于点的值、点之外取头尾；没有点是 1', () => {
  assert.equal(keyLevel([], 123), 1);
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const keys: Keyframe[] = [];
    let at = r.int(0, 5) * 1000;
    for (let i = r.int(1, 6); i > 0; i--) { keys.push({ at, value: r.pick([0, 0.5, 1, 2, 10, r() * 10]), ease: r.pick([undefined, 'ease_in', 'ease_out', 'ease_in_out', 'hold']) }); at += r.int(1, 20) * 1000; }
    for (const k of keys) assert.ok(Math.abs(keyLevel(keys, k.at) - k.value) < 1e-9 || k !== keys.find((x) => x.at === k.at), `seed ${seed}: 经过点 ${k.at} 不等于它的值`);
    assert.equal(keyLevel(keys, keys[0]!.at - 1), keys[0]!.value);
    assert.equal(keyLevel(keys, keys.at(-1)!.at + 1), keys.at(-1)!.value);
    const m = r.int(keys[0]!.at, keys.at(-1)!.at);
    const v = keyLevel(keys, m);
    const lo = Math.min(...keys.map((k) => k.value)), hi = Math.max(...keys.map((k) => k.value));
    assert.ok(v >= lo - 1e-9 && v <= hi + 1e-9 && Number.isFinite(v), `seed ${seed}: m=${m} -> ${v} 不在 [${lo},${hi}]`);
  }
});

test('淡入淡出 fadeGain：永远在 0..1；淡入淡出都为 0 时恒为 1；片头从 0 起、片尾到 0；两段加起来比片长也不会超过 1', () => {
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed);
    const len = r.int(1, 1e7), fi = r.pick([0, r.int(0, 2e7)]), fo = r.pick([0, r.int(0, 2e7)]), local = r.pick([0, len, r.int(-10, len + 10)]);
    const g = fadeGain(local, len, fi, fo);
    assert.ok(g >= 0 && g <= 1 && Number.isFinite(g), `seed ${seed}: local=${local} len=${len} in=${fi} out=${fo} -> ${g}`);
    if (!fi && !fo) assert.equal(g, 1);
    if (fi > 0) assert.equal(fadeGain(0, len, fi, fo), 0, `seed ${seed}: 淡入起点不是 0`);
    if (fo > 0) assert.equal(fadeGain(len, len, fi, fo), 0, `seed ${seed}: 淡出终点不是 0`);
  }
  assert.equal(fadeGain(5, 0, 10, 10), 1);
});

test('momentOf / localOf 互为逆运算（误差不超过一格取整）；倒放时头尾对调', () => {
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed);
    const span = r.int(1, 1e7), src_in = r.int(0, 1e6), len = r.int(1, 1e7);
    const c: Clip = { id: 'c', start: 0, src_in, src_out: src_in + span, source: { type: 'video', path: 'a' }, reverse: r.chance(0.5) };
    const local = r.int(0, len);
    const m = momentOf(c, len, local);
    assert.ok(m >= src_in && m <= src_in + span, `seed ${seed}: 素材时刻 ${m} 出了 [${src_in},${src_in + span}]`);
    const back = localOf(c, len, m);
    assert.ok(Math.abs(back - local) <= Math.ceil(len / span) + 1, `seed ${seed}: local=${local} -> m=${m} -> ${back} (len=${len} span=${span})`);
    if (c.reverse) { assert.equal(momentOf(c, len, 0), src_in + span); assert.equal(momentOf(c, len, len), src_in); }
    else { assert.equal(momentOf(c, len, 0), src_in); assert.equal(momentOf(c, len, len), src_in + span); }
  }
});

test('清掉音量点 clearVolumeOps：没有点就不发；清完以后播放头那一刻听到的音量不变（超过 10 倍的除外，会被夹到 10）', () => {
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed);
    const len = r.int(1, 1e7), span = r.int(1, 1e7);
    const c: Clip = { id: 'c', start: r.int(0, 1e6), src_in: 0, src_out: span, source: { type: 'audio', path: 'a' }, reverse: r.chance(0.3), audio: { volume: r.pick([0, 0.5, 1, 2, 5]), fade_in: 0, fade_out: 0, denoise: false } };
    const keys: Keyframe[] = [];
    let at = 0;
    for (let i = r.int(0, 5); i > 0; i--) { keys.push({ at, value: r.pick([0, 0.3, 1, 1.7, 3]), ease: r.pick([undefined, 'ease_in_out']) }); at += r.int(1, span / 4 + 1); }
    if (keys.length) c.keyframes = { volume: keys };
    const playhead = c.start + r.int(-5, len + 5);
    const ops = clearVolumeOps(c, len, playhead);
    if (!keys.length) { assert.deepEqual(ops, []); continue; }
    assert.equal(ops.length, 2);
    assert.deepEqual(ops[0], { op: 'set', clip: 'c', path: '/keyframes/volume', value: [] });
    const vol = (ops[1] as { value: number }).value;
    const heard = (c.audio!.volume) * keyLevel(keys, momentOf(c, len, playhead - c.start));
    if (heard <= VOLUME_MAX) assert.ok(Math.abs(vol - heard) < 1e-5, `seed ${seed}: 清点前听到 ${heard}，清点后设成 ${vol}`);
    else assert.equal(vol, VOLUME_MAX);
  }
});

test('dbText：1 倍写 0.0 dB、0 写 −∞、更大的前面有 +、更小的是负；不出现 NaN', () => {
  assert.equal(dbText(1), '0.0 dB'); assert.equal(dbText(0), '−∞ dB'); assert.equal(dbText(-3), '−∞ dB');
  for (let seed = 1; seed <= 2000; seed++) {
    const r = rng(seed);
    const v = r() * 10 + 1e-4;
    const s = dbText(v);
    assert.ok(!s.includes('NaN') && s.endsWith(' dB'), `seed ${seed}: ${v} -> ${s}`);
    if (v >= 1.01) assert.ok(s.startsWith('+'), `${v} -> ${s}`);
    if (v <= 0.99) assert.ok(s.startsWith('−'), `${v} -> ${s}`);
  }
});

test('B082 操作记录起名：外壳给的「真做的事」（挪音量点、改音量……）一律用它自己的名字，不是第一个操作的名字；几个操作写 ×N（扫完全部名字 × 次数）', () => {
  applyLang('zh');
  const seen = new Set<string>();
  for (const [op, key] of Object.entries(DONE)) {
    const base = t(key);
    assert.ok(base && base !== key, `${op}: 没有中文名`);
    seen.add(base);
    assert.equal(stepName({ label: 'x', op, count: 1 }), base, `${op}`);
    for (const n of [2, 3, 17]) {
      const s = stepName({ label: 'x', op, count: n });
      assert.ok(s.includes(base) && s.includes(String(n)), `${op}×${n}: ${s}`);
    }
    for (const bad of ['去关键帧', '加关键帧']) assert.ok(!(base === bad), `${op} 又叫成了 ${bad}`);
  }
  assert.ok(seen.size >= Object.keys(DONE).length - 1, '外壳起的名字有重复');
  for (const op of Object.keys(OPS)) {
    const s = stepName({ label: '', op, count: 1 });
    assert.ok(s && !s.startsWith('chat.') && !s.startsWith('editor.'), `${op}: 没翻译出来 ${s}`);
  }
  applyLang('en');
  for (const [op, key] of Object.entries(DONE)) assert.equal(stepName({ label: 'x', op, count: 1 }), t(key));
  applyLang('zh');
});

test('操作记录起名：engine 的中文原话（带 {name} 的模板）按样子对上再换语言；对不上的原样显示；空话给「编辑」', () => {
  applyLang('zh');
  for (const [key, zh] of Object.entries(TABLES.zh).filter(([k]) => k.startsWith('editor.step.'))) {
    const names = [...zh.matchAll(/\{(\w+)\}/g)].map((m) => m[1]!);
    for (const fill of ['甲', 'a b', '片段 1（含括号）', '点.号*星$']) {
      const label = zh.replace(/\{\w+\}/g, fill);
      const got = stepName({ label, count: 1 });
      const want = t(key as never, Object.fromEntries(names.map((n) => [n, fill])));
      assert.equal(got, want, `${key} 填 ${JSON.stringify(fill)}`);
    }
  }
  assert.equal(stepName({ label: '没见过的新功能', count: 1 }), '没见过的新功能');
  assert.ok(stepName({ label: '', count: 1 }).length > 0);
});

test('B123 快捷键方案名和快捷键相关的所有界面字里不出现竞品软件的名字（中英文各扫一遍）', () => {
  const bad = /剪映|capcut|jianying|jian ying/i;
  for (const lang of ['zh', 'en'] as const) {
    for (const [k, v] of Object.entries(TABLES[lang])) {
      if (/^editor\.(keys|keyGroup|keyDoes|keyMenu)\./.test(k)) assert.ok(!bad.test(v), `${lang} ${k}: ${v}`);
    }
  }
  applyLang('zh');
  for (const s of SCHEMES) assert.ok(!bad.test(s.name) && !bad.test(t(s.name as never)), `方案名 ${s.name}`);
  assert.equal(t('editor.keys.schemeDefault'), '帧穗默认');
});

const CODES = ['KeyA', 'KeyB', 'KeyC', 'KeyQ', 'KeyV', 'KeyZ', 'Space', 'ArrowLeft', 'ArrowUp', 'Delete', 'Backspace', 'Equal', 'Minus', 'Digit0', 'Slash', 'Comma', 'KeyM', 'KeyN', 'KeyL'];
const randHit = (r: Rng): KeyHit => ({ code: r.pick(CODES), ...(r.chance(0.4) ? { mod: true } : {}), ...(r.chance(0.1) ? { ctrl: true } : {}), ...(r.chance(0.2) ? { alt: true } : {}), ...(r.chance(0.5) ? { shift: r.chance(0.5) } : {}) });
const randPrefs = (r: Rng): KeyPrefs => {
  let p: KeyPrefs = { scheme: r.pick(SCHEMES).id, own: [] };
  for (let i = r.int(0, 8); i > 0; i--) { const a = r.pick(ACTIONS); p = withKey(p, a.id, r.int(0, a.keys.length - 1), randHit(r)); }
  return p;
};
test('键位表自查：三个方案都没有互抢、没有占软件菜单的键（checkShortcuts 为空）', () => assert.deepEqual(checkShortcuts(), []));

test('任意方案 + 任意自己改的键叠出来以后：一个键只管一件事（所有键两两不碰上），按下每个键都能找到它自己的动作和位', () => {
  for (let seed = 1; seed <= 800; seed++) {
    const r = rng(seed);
    const prefs = randPrefs(r);
    const m = keymapOf(prefs);
    const flat = [...m].flatMap(([id, slots]) => slots.flatMap((hs, slot) => hs.map((k) => ({ id, slot, k }))));
    for (let i = 0; i < flat.length; i++) for (let j = i + 1; j < flat.length; j++) {
      assert.ok(!overlap(flat[i]!.k, flat[j]!.k), `seed ${seed}: ${keyLabel(flat[i]!.k)}(${flat[i]!.id}) 跟 ${keyLabel(flat[j]!.k)}(${flat[j]!.id}) 撞了；${JSON.stringify(prefs)}`);
    }
    for (const { id, slot, k } of flat) {
      for (const shift of k.shift === undefined ? [false, true] : [k.shift]) {
        const e = { code: k.code, metaKey: !!k.mod, ctrlKey: !!k.ctrl, altKey: !!k.alt, shiftKey: shift };
        const got = actionFor(e, m);
        assert.ok(got?.action.id === id && got.slot === slot, `seed ${seed}: 按 ${keyLabel({ ...k, shift })} 应是 ${id}#${slot}，得到 ${got?.action.id}#${got?.slot}`);
      }
    }
    assert.ok([...m].every(([id, slots]) => slots.length === ACTIONS.find((a) => a.id === id)!.keys.length), `seed ${seed}: 位数变了`);
  }
});

test('读设置 prefsOf：什么乱七八糟的东西都不抛、再读一遍结果不变；留下的每一项动作、位、键名都合法，且互不撞键', () => {
  const junkOf = (r: Rng): unknown => r.pick<() => unknown>([
    () => null, () => undefined, () => 3, () => 'x', () => [], () => ({}),
    () => ({ scheme: r.pick(['default', 'premiere', 'fcp', 'zzz', 3, null]), own: r.pick([null, 5, 'a', {}]) }),
    () => ({ scheme: 'fcp', own: Array.from({ length: r.int(0, 40) }, () => ({ id: r.pick([...ACTIONS.map((a) => a.id), 'nope', 3, null]), slot: r.pick([0, 1, -1, 2, 1.5, '0', NaN, null, 99]), hit: r.pick([randHit(r), { code: 'Key A' }, { code: '' }, { code: 'KeyA'.repeat(10) }, { code: 3 }, null, 'x', { code: 'KeyA', mod: 'yes' }]) })) }),
    () => ({ own: new Array(500).fill({ id: 'split', slot: 0, hit: { code: 'KeyB' } }) }),
  ])();
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const raw = junkOf(r);
    const a = prefsOf(raw);
    assert.deepEqual(prefsOf(a), a, `seed ${seed}: 再读一遍变了 ${JSON.stringify(raw)?.slice(0, 200)}`);
    assert.ok(a.own.length <= 200);
    for (const o of a.own) {
      const act = ACTIONS.find((x) => x.id === o.id);
      assert.ok(act && Number.isInteger(o.slot) && o.slot >= 0 && o.slot < act.keys.length && /^[A-Za-z0-9]{1,20}$/.test(o.hit.code), `seed ${seed}: 留下了不合法的 ${JSON.stringify(o)}`);
    }
    for (let i = 0; i < a.own.length; i++) for (let j = i + 1; j < a.own.length; j++) assert.ok(!(a.own[i]!.id === a.own[j]!.id && a.own[i]!.slot === a.own[j]!.slot) && !overlap(a.own[i]!.hit, a.own[j]!.hit), `seed ${seed}: 留下了撞车的两项`);
  }
});

test('改键前查冲突：查出没冲突的键，改上去以后真的落在那一位上，别的动作的键一个不丢', () => {
  for (let seed = 1; seed <= 1500; seed++) {
    const r = rng(seed);
    const prefs = randPrefs(r);
    const m = keymapOf(prefs);
    const a = r.pick(ACTIONS), slot = r.int(0, a.keys.length - 1);
    const k = { ...randHit(r), shift: r.chance(0.5) };
    const conflict = conflictOf(k, a.id, slot, m);
    if (conflict) continue;
    const m2 = keymapOf(withKey(prefs, a.id, slot, k));
    assert.ok(m2.get(a.id)![slot]!.some((x) => overlap(x, k)), `seed ${seed}: 没冲突的键 ${keyLabel(k)} 没落到 ${a.id}#${slot}`);
    for (const [id, slots] of m) slots.forEach((hs, s) => {
      if (id === a.id && s === slot) return;
      for (const x of hs) assert.ok(m2.get(id)![s]!.some((y) => overlap(x, y) || (x.code === y.code)), `seed ${seed}: 改 ${a.id}#${slot} 以后 ${id}#${s} 的 ${keyLabel(x)} 丢了`);
    });
  }
});

test('挂在软件菜单上的键：menuKeys 给出的都是 CmdOrCtrl 打头的写法；forMenu 认的就是那个键（所有方案扫一遍）', () => {
  for (const s of SCHEMES) {
    const m = keymapOf({ scheme: s.id, own: [] });
    const mk = menuKeys(m);
    assert.deepEqual(Object.keys(mk).sort(), ['split', 'zoom_fit', 'zoom_in', 'zoom_out'], s.id);
    for (const [name, v] of Object.entries(mk)) assert.ok(v === null || /^CmdOrCtrl(\+(Alt|Shift))*\+[A-Za-z0-9]+$/.test(v), `${s.id} ${name}: ${v}`);
  }
  const split = ACTIONS.find((a) => a.id === 'split')!;
  assert.equal(forMenu(split, 0, { code: 'KeyB', metaKey: true, ctrlKey: false, altKey: false, shiftKey: false }), true);
  assert.equal(forMenu(split, 0, { code: 'KeyB', metaKey: true, ctrlKey: false, altKey: false, shiftKey: true }), false);
  assert.equal(forMenu(split, 0, { code: 'KeyB', metaKey: false, ctrlKey: false, altKey: false, shiftKey: false }), false);
});

const mkStep = (track: string, i: number): Step => ({ kind: 'ring', task: 'edit', track, from: i, to: i });
test('representatives：不超过 10 步；总是原来步骤的子集（不重不造）；步数够就正好 10；轨数 ≤10 时每条轨都至少留一步；每轨内部保持原来的先后', () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const tracks = Array.from({ length: r.int(1, 14) }, (_, i) => `t${i}`);
    const steps = Array.from({ length: r.int(0, 60) }, (_, i) => mkStep(r.pick(tracks), i));
    const out = representatives(steps);
    assert.ok(out.length <= 10, `seed ${seed}: ${out.length} 步`);
    assert.ok(out.every((s) => steps.includes(s)) && new Set(out).size === out.length, `seed ${seed}: 不是子集或有重复`);
    assert.equal(out.length, Math.min(10, steps.length), `seed ${seed}: ${steps.length} 步选了 ${out.length}`);
    const used = new Set(steps.map((s) => s.track));
    if (used.size <= 10 && steps.length > 10) for (const t of used) assert.ok(out.some((s) => s.track === t), `seed ${seed}: 轨 ${t} 一步都没留`);
    for (const t of used) { const froms = out.filter((s) => s.track === t).map((s) => s.from); assert.deepEqual(froms, [...froms].sort((a, b) => a - b), `seed ${seed}: ${t} 的先后乱了`); }
  }
});

function aiChange(_before: Project, after: Project, ops: Op[], by: ProjectChanged['by'] = 'ai', created: string[] = []): ProjectChanged {
  return { revision: 1, project: after, created, by, ops };
}
test('AI 脚本 script：删除只给「真被删的片段」各一条划掉的步骤，位置就是它在旧稿里的位置；手改（ui）的删除不演', () => {
  for (let seed = 1; seed <= 2500; seed++) {
    const r = rng(seed);
    const p = randomProject(r, { clips: 4 });
    const all = p.tracks.flatMap((t) => t.clips);
    if (!all.length) continue;
    const gone = all.filter(() => r.chance(0.4)).slice(0, 8).map((c) => c.id);
    if (!gone.length) continue;
    const after: Project = { ...p, tracks: p.tracks.map((t) => ({ ...t, clips: t.clips.filter((c) => !gone.includes(c.id)) })) };
    const ops: Op[] = [{ op: 'delete', clips: gone, ripple: false }];
    const { steps } = script(p, aiChange(p, after, ops));
    assert.equal(steps.length, gone.length, `seed ${seed}: 删了 ${gone.length} 个，脚本 ${steps.length} 步`);
    for (const id of gone) {
      const { clip, track } = findClip(p, id)!;
      assert.ok(steps.some((s) => s.kind === 'strike' && s.task === 'delete' && s.track === track.id && s.from === clip.start && s.to === clipEnd(clip)), `seed ${seed}: 缺 ${id}[${clip.start},${clipEnd(clip)}) 的划掉`);
    }
    assert.deepEqual(script(p, { ...aiChange(p, after, ops), by: 'ui' }).steps, [], `seed ${seed}: 手改的删除也演了`);
  }
});

test('AI 脚本 script：切在片段里面就给一刀（位置=刀口、轨=那一轨）；切在边上或片段外不给；没有操作就是空', () => {
  for (let seed = 1; seed <= 2500; seed++) {
    const r = rng(seed);
    const len = r.int(2, 20) * 100_000;
    const c = video('v', r.int(0, 10) * 100_000, len);
    const p = draft([{ id: 'main', main: true, kind: 'video', clips: [c] }]);
    const at = r.chance(0.35) ? r.pick([c.start, clipEnd(c), c.start - 1, c.start + 1, clipEnd(c) - 1, clipEnd(c) + 1]) : c.start + r.int(-3, len + 3) * (r.chance(0.5) ? 1 : 1000);
    const inside = at > c.start && at < clipEnd(c);
    const after = inside
      ? draft([{ id: 'main', main: true, kind: 'video', clips: [{ ...c, src_out: at - c.start, len: at - c.start }, video('v2', at, clipEnd(c) - at)] }])
      : p;
    const { steps } = script(p, aiChange(p, after, [{ op: 'split', clip: 'v', at }], 'ai', inside ? ['v2'] : []));
    if (!inside) { assert.deepEqual(steps, [], `seed ${seed}: 切在 ${at}（片段 [${c.start},${clipEnd(c)})）外却演了 ${JSON.stringify(steps)}`); continue; }
    assert.equal(steps.length, 1, `seed ${seed}: ${JSON.stringify(steps)}`);
    assert.deepEqual([steps[0]!.kind, steps[0]!.task, steps[0]!.track, steps[0]!.from, steps[0]!.to], ['cut', 'split', 'main', at, at], `seed ${seed}`);
  }
  assert.deepEqual(script(draft([]), { revision: 1, project: draft([]), created: [], by: 'ai' }).steps, []);
});

test('AI 脚本 script 抗乱：任意操作批次（切、裁、删、剪区间、挪、插、改字幕……）配任意新旧草稿，都不抛错、不超过 10 步、每步的起止都是有限数', () => {
  for (let seed = 1; seed <= 6000; seed++) {
    const r = rng(seed);
    const before = randomProject(r, { clips: 6, locks: true });
    const after = r.chance(0.5) ? before : randomProject(r, { clips: 6 });
    const ids = [...before.tracks, ...after.tracks].flatMap((t) => t.clips.map((c) => c.id));
    const T = () => r.int(0, 30) * 100_000;
    const ops = Array.from({ length: r.int(1, 8) }, (): Op => {
      const id = r.chance(0.8) && ids.length ? r.pick(ids) : 'zz';
      const tr = r.pick(after.tracks).id;
      return r.pick<() => Op>([
        () => ({ op: 'split', clip: id, at: T() }), () => ({ op: 'trim', clip: id, edge: r.pick(['start', 'end'] as const), to: T(), ripple: r.chance(0.5) }),
        () => ({ op: 'delete', clips: [id], ripple: r.chance(0.5) }), () => ({ op: 'cut_range', start: T(), end: T() + 100_000 }),
        () => ({ op: 'move', clip: id, start: T() }), () => ({ op: 'add_marker', at: T() }), () => ({ op: 'set_cues', track: tr, cues: [] }),
        () => ({ op: 'set_track', track: tr, path: '/x', value: 1 }), () => ({ op: 'insert_clip', track: tr, at: T(), clip: { id } as never }),
        () => ({ op: 'set', clip: id, path: '/audio/volume', value: 1 }),
      ])();
    });
    const by = r.pick(['ai', 'mcp', 'ui'] as const);
    let steps: Step[];
    try { steps = script(before, { revision: 1, project: after, created: ids.filter(() => r.chance(0.3)), by, ops, notes: [] }).steps; }
    catch (e) { assert.fail(`seed ${seed}: 抛错 ${e}；by=${by} ops=${JSON.stringify(ops)}`); }
    assert.ok(steps.length <= 10, `seed ${seed}: ${steps.length} 步`);
    assert.ok(steps.every((s) => Number.isFinite(s.from) && Number.isFinite(s.to) && typeof s.track === 'string'), `seed ${seed}: ${JSON.stringify(steps).slice(0, 200)}`);
  }
});

test('缓动 eased 对着独立算的 CSS cubic-bezier 曲线：误差不到百万分之一（二分次数、控制点写错都会差）', () => {
  const ref = (x1: number, y1: number, x2: number, y2: number, x: number) => {
    const b = (p1: number, p2: number, t: number) => 3 * p1 * t * (1 - t) ** 2 + 3 * p2 * t * t * (1 - t) + t ** 3;
    let lo = 0, hi = 1;
    for (let i = 0; i < 200; i++) { const m = (lo + hi) / 2; if (b(x1, x2, m) < x) lo = m; else hi = m; }
    return b(y1, y2, (lo + hi) / 2);
  };
  const curves: Record<string, [number, number, number, number]> = { ease_in: [0.42, 0, 1, 1], ease_out: [0, 0, 0.58, 1], ease_in_out: [0.42, 0, 0.58, 1] };
  for (const [name, c] of Object.entries(curves)) for (let i = 0; i <= 200; i++) {
    const x = i / 200, got = eased(name, x), want = ref(...c, x);
    assert.ok(Math.abs(got - want) < 1e-6, `${name}@${x}: 得到 ${got}，应为 ${want}`);
  }
  for (let i = 0; i <= 100; i++) assert.ok(Math.abs(eased('linear', i / 100) - i / 100) < 1e-12);
});

test('淡入淡出两段加起来比片长：按比例缩，交汇处刚好升到 1（不缩的话到不了 1）', () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const len = r.int(10, 1e7), fi = r.int(1, 2 * len), fo = r.int(Math.max(1, len - fi + 1), 2 * len);
    const peak = (len * fi) / (fi + fo);
    const g = fadeGain(peak, len, fi, fo);
    assert.ok(Math.abs(g - 1) < 1e-9, `seed ${seed}: len=${len} in=${fi} out=${fo} 交汇处 ${peak} 得到 ${g}`);
  }
});

test('dbText 已知值：2 倍 +6.0、0.5 倍 −6.0、10 倍 +20.0、0.1 倍 −20.0', () => {
  assert.equal(dbText(2), '+6.0 dB'); assert.equal(dbText(0.5), '−6.0 dB');
  assert.equal(dbText(10), '+20.0 dB'); assert.equal(dbText(0.1), '−20.0 dB');
});

test('prefsOf 只看前 200 项：第 201 项起哪怕是合法的也不收', () => {
  const junk = Array.from({ length: 200 }, () => ({ id: 'no-such-action', slot: 0, hit: { code: 'KeyA' } }));
  const a = ACTIONS[0]!;
  const good = { id: a.id, slot: 0, hit: { code: 'KeyZ', mod: true, shift: false } };
  assert.equal(prefsOf({ scheme: 'default', own: [...junk, good] }).own.length, 0, '超过 200 项的合法项被收了');
  assert.equal(prefsOf({ scheme: 'default', own: [good] }).own.length, 1, '对照：只有它一项时应该收');
});

test('改键前查冲突：软件菜单自己的键（退出、关闭、隐藏、新建、导入、导出……）一律报冲突', () => {
  const a = ACTIONS[0]!;
  for (const code of ['KeyQ', 'KeyW', 'KeyH', 'KeyN', 'KeyI', 'KeyE']) {
    const c = conflictOf({ code, mod: true, shift: false }, a.id, 0);
    assert.ok(c, `⌘${code} 是软件菜单的键，却没报冲突`);
  }
});

test('菜单键：自己改的第一个键是 ⌘⌃ 组合时不挂菜单（挂的只认带 ⌘ 不带 ⌃ 的）', () => {
  for (const s of SCHEMES) {
    const m = keymapOf({ scheme: s.id, own: [{ id: 'split', slot: 0, hit: { code: 'KeyJ', mod: true, ctrl: true, shift: false } }] });
    assert.equal(menuKeys(m).split, null, `${s.id}: ⌘⌃J 不该挂到菜单上`);
  }
});

test('representatives：一条轨的步骤比 10 多时，头一步和最后一步都留着', () => {
  for (let n = 11; n <= 80; n++) {
    const steps = Array.from({ length: n }, (_, i) => mkStep('only', i));
    const out = representatives(steps);
    assert.equal(out.length, 10, `n=${n}`);
    assert.ok(out.includes(steps[0]!) && out.includes(steps[n - 1]!), `n=${n}: 首尾没留住 ${JSON.stringify(out.map((x) => x.from))}`);
    const gaps = out.slice(1).map((x, i) => x.from - out[i]!.from);
    assert.ok(Math.max(...gaps) - Math.min(...gaps) <= 1, `n=${n}: 间隔不均匀 ${gaps}`);
  }
});

test('操作记录起名：模板里带正则符号（括号、点、星、美元、竖线）时也按字面对上', async () => {
  const zh = TABLES.zh as Record<string, string>, en = TABLES.en as Record<string, string>;
  const key = 'editor.step.zzProbe';
  zh[key] = '处理(第{n}段)[甲]$.*+?|'; en[key] = 'Probe ({n}) done';
  try {
    const probe: string = './stepNames.ts?probe';
    const mod = (await import(probe)) as typeof import('./stepNames.ts');
    applyLang('zh');
    assert.equal(mod.stepName({ label: '处理(第7段)[甲]$.*+?|', count: 1 }), '处理(第7段)[甲]$.*+?|');
    applyLang('en');
    assert.equal(mod.stepName({ label: '处理(第7段)[甲]$.*+?|', count: 1 }), 'Probe (7) done', '带符号的模板没对上，没换成英文');
    assert.equal(mod.stepName({ label: '处理X第7段Y甲Z', count: 1 }), '处理X第7段Y甲Z', '符号被当成通配，把不相干的话认成了模板');
    const label = '处理(第7段)[甲]$.*+?|';
    let probed = 0;
    [...label].forEach((ch, i) => {
      if (!'()[]$.*+?|'.includes(ch)) return;
      const other = label.slice(0, i) + 'X' + label.slice(i + 1);
      probed++;
      assert.equal(mod.stepName({ label: other, count: 1 }), other, `模板里的「${ch}」被当成了通配：把第 ${i} 个字换成 X 的另一句话也认成了这个模板`);
    });
    assert.equal(probed, 10);
  } finally { delete zh[key]; delete en[key]; applyLang('zh'); }
});

test('操作记录起名：模板里带 ^ 和反斜杠时也按字面对上', async () => {
  const zh = TABLES.zh as Record<string, string>, en = TABLES.en as Record<string, string>;
  const key = 'editor.step.zzProbe2';
  zh[key] = '甲^乙\\丙{n}'; en[key] = 'Probe2 {n}';
  try {
    const probe: string = './stepNames.ts?probe2';
    const mod = (await import(probe)) as typeof import('./stepNames.ts');
    applyLang('en');
    assert.equal(mod.stepName({ label: '甲^乙\\丙9', count: 1 }), 'Probe2 9');
    assert.equal(mod.stepName({ label: '甲X乙\\丙9', count: 1 }), '甲X乙\\丙9');
  } finally { delete zh[key]; delete en[key]; applyLang('zh'); }
});

test('听到的音量 heardAt（随机片段，含倒放）：没有音量点也没有淡入淡出时处处等于片段音量；压在某个音量点上那一刻等于片段音量 × 那个点的值；片段音量翻倍听到的也翻倍；有淡入片头是 0、有淡出片尾是 0，中间不超过不淡时听到的；永远是不小于 0 的有限数', () => {
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed);
    const span = r.int(4, 200) * 1000, src_in = r.int(0, 50) * 1000, reverse = r.chance(0.3);
    const vol = r.pick([0, 0.5, 1, 2, 7]);
    const mk = (volume: number, fade_in: number, fade_out: number): Clip => ({ id: 'c', start: 0, src_in, src_out: src_in + span, source: { type: 'audio', path: 'a' }, reverse, audio: { volume, fade_in, fade_out, denoise: false } });
    const keys: Keyframe[] = [];
    let at = src_in + r.int(0, 3) * 1000;
    for (let i = r.int(0, 4); i > 0 && at <= src_in + span; i--) { keys.push({ at, value: r.pick([0, 0.3, 1, 1.7, 3]) }); at += r.int(1, 40) * 1000; }
    const local = r.int(0, span), plain = mk(vol, 0, 0);
    const info = `seed ${seed}: 片段 [${src_in},${src_in + span}] 倒放=${reverse} 音量 ${vol} 点 ${JSON.stringify(keys)} 第 ${local} 微秒`;
    assert.equal(heardAt(plain, span, local, []), vol, `${info}：没有点、没有淡入淡出`);
    for (const k of keys) {
      const where = reverse ? src_in + span - k.at : k.at - src_in;
      assert.ok(Math.abs(heardAt(plain, span, where, keys) - vol * k.value) < 1e-9, `${info}：压在 ${k.at} 那个点上听到 ${heardAt(plain, span, where, keys)}，应是 ${vol * k.value}`);
    }
    const base = heardAt(plain, span, local, keys);
    assert.ok(Number.isFinite(base) && base >= 0, `${info} → ${base}`);
    assert.ok(Math.abs(heardAt(mk(vol * 2, 0, 0), span, local, keys) - base * 2) < 1e-9, `${info}：片段音量翻倍`);
    const fi = r.int(1, span), fo = r.int(1, span), faded = mk(vol, fi, fo);
    assert.equal(heardAt(faded, span, 0, keys), 0, `${info}：淡入 ${fi} 的片头`);
    assert.equal(heardAt(faded, span, span, keys), 0, `${info}：淡出 ${fo} 的片尾`);
    const mid = heardAt(faded, span, local, keys);
    assert.ok(mid >= 0 && mid <= base + 1e-12, `${info}：淡入 ${fi} 淡出 ${fo} 时听到 ${mid}，比不淡时的 ${base} 还大`);
    assert.ok(Math.abs(mid - base * fadeGain(local, span, fi, fo)) < 1e-9, `${info}：淡入淡出的倍数没乘上`);
  }
});

test('轨道排布 lanes 的上下次序（0 到 8 条随机种类的轨，主轨标在任意一条画面轨上或者没标）：主轨是标了 main 的那条，没标就是第一条画面轨，都没有就没有主轨；上面的是其余非声音轨、越靠后的越在上（倒序）；下面的声音轨保持原来的先后', () => {
  for (let seed = 1; seed <= 4000; seed++) {
    const r = rng(seed);
    const kinds = Array.from({ length: r.int(0, 8) }, () => r.pick(['video', 'text', 'audio', 'caption', 'sticker'] as const));
    const videos = kinds.flatMap((k, i) => (k === 'video' ? [i] : []));
    const flagged = videos.length && r.chance(0.6) ? r.pick(videos) : -1;
    const tracks: Track[] = kinds.map((kind, i) => ({ id: `t${i}`, kind, ...(i === flagged ? { main: true } : {}), clips: [] }));
    const got = lanes(draft(tracks));
    const mainAt = flagged >= 0 ? flagged : (videos[0] ?? -1);
    const info = `seed ${seed}: ${kinds.map((k, i) => (i === flagged ? k + '*' : k))}`;
    assert.equal(got.main?.id, mainAt >= 0 ? `t${mainAt}` : undefined, `${info} 主轨`);
    assert.deepEqual(got.above.map((x) => x.id), tracks.filter((x, i) => i !== mainAt && x.kind !== 'audio').map((x) => x.id).reverse(), `${info} 上面的`);
    assert.deepEqual(got.below.map((x) => x.id), tracks.filter((x) => x.kind === 'audio').map((x) => x.id), `${info} 下面的`);
  }
});

test('representatives 每条轨怎么挑（1 到 6 条轨、每轨 11 到 40 步、随机穿插）：10 个名额先每轨一个、剩下的按出现先后轮流分（各轨相差不超过 1，先出现的不少于后出现的）；每条轨留下的第 j 步离「把这条轨等分」的位置不超过半格（取最近的，不偏前也不偏后）', () => {
  for (let seed = 1; seed <= 2000; seed++) {
    const r = rng(seed);
    const per = Array.from({ length: r.int(1, 6) }, (_, ti) => Array.from({ length: r.int(11, 40) }, (_, i) => mkStep(`t${ti}`, i)));
    const queues = per.map((list) => [...list]);
    const steps: Step[] = [];
    while (queues.some((q) => q.length)) { const q = r.pick(queues.filter((x) => x.length)); steps.push(q.shift()!); }
    const firstSeen = [...new Set(steps.map((s) => s.track))];
    const out = representatives(steps);
    assert.equal(out.length, 10, `seed ${seed}`);
    const counts = firstSeen.map((tr) => out.filter((s) => s.track === tr).length);
    assert.ok(Math.max(...counts) - Math.min(...counts) <= 1 && counts.every((c, i) => i === 0 || c <= counts[i - 1]!), `seed ${seed}: 各轨名额 ${counts}（按出现先后）分得不匀`);
    for (const tr of firstSeen) {
      const len = per[Number(tr.slice(1))]!.length;
      const kept = out.filter((s) => s.track === tr).map((s) => s.from);
      kept.forEach((from, j) => {
        const ideal = kept.length > 1 ? (j * (len - 1)) / (kept.length - 1) : 0;
        assert.ok(Math.abs(from - ideal) <= 0.5 + 1e-9, `seed ${seed}: 轨 ${tr} 共 ${len} 步留 ${kept.length} 步，第 ${j} 个取了第 ${from} 步，离等分位置 ${ideal.toFixed(2)} 超过半格；留下的是 ${kept}`);
      });
    }
  }
});
