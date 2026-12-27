import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createJiti } from 'jiti';
import type { Clip, EditorBackend, Op, Project, ProjectChanged, Source } from './types.ts';
import { allClips, cue, draft, FRAME, randomProject, rng, video, type Rng } from './propsKit.ts';

const load = createJiti(import.meta.url, { fsCache: false });
const { EditorStore } = await load.import<typeof import('./store.ts')>('./store.ts');
const C = await load.import<typeof import('./commands.ts')>('./commands.ts');
const { commands, maskRisk, canHold, targetsAt, lookOps, lookOf, LOOK_GROUPS, clipName } = C;
const { projectEnd, clipEnd, findClip, clipLen } = await load.import<typeof import('./geom.ts')>('./geom.ts');

function setup(project: Project, backendOver: Record<string, unknown> = {}) {
  const applied: Op[][] = [], applyArgs: unknown[][] = [], said: string[] = [];
  const backend = { apply: async (ops: Op[], ...rest: unknown[]) => { applied.push(ops); applyArgs.push(rest); throw new Error('不真改'); }, ...backendOver } as unknown as EditorBackend;
  const store = new EditorStore(backend);
  store.say = (t: string) => { said.push(t); };
  store.changed({ revision: 0, project, created: [], by: 'open' } as ProjectChanged);
  return { store, cmd: commands(store), applied, applyArgs, said };
}

const KINDS = ['video', 'text', 'sticker', 'effect', 'audio', 'caption'] as const;
const SOURCES: Source[] = [
  { type: 'video', path: 'a' }, { type: 'image', path: 'a' }, { type: 'audio', path: 'a' }, { type: 'freeze', path: 'a', at: 0 }, { type: 'text', text: 'a' },
  { type: 'cue', text: 'a' }, { type: 'sticker', name: 'a' }, { type: 'effect', name: 'a' }, { type: 'template', template: 'a' }, { type: 'solid', color: '#000' }, { type: 'compound', tracks: [] },
];
test('canHold 扫完全部「轨道种类 × 素材种类」（66 种）：每种素材至少有一种轨能放；字幕只进字幕轨、声音只进声音轨、特效只进特效轨', () => {
  const only = (s: Source['type']) => KINDS.filter((k) => canHold({ id: 't', kind: k, clips: [] }, { id: 'c', start: 0, src_in: 0, src_out: 1, source: SOURCES.find((x) => x.type === s)! }));
  for (const s of SOURCES) assert.ok(only(s.type).length >= 1, `素材 ${s.type} 没有任何轨能放`);
  assert.deepEqual(only('cue'), ['caption']);
  assert.deepEqual(only('audio'), ['audio']);
  assert.deepEqual(only('effect'), ['effect']);
  assert.deepEqual(only('text'), ['text']);
  assert.ok(!only('video').includes('audio') && !only('video').includes('caption'));
});

test('B040 能不能「做成复合片段」：选中的最下面那条轨是视频轨才行；只选了文字、字幕、声音的一律不行', () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const p = randomProject(r, { tracks: r.int(1, 5), clips: 3 });
    const { cmd, store } = setup(p);
    const picked = allClips(p).filter(() => r.chance(0.4)).map((c) => c.id);
    store.set({ selection: picked });
    const idx = picked.map((id) => p.tracks.indexOf(findClip(p, id)!.track));
    const want = picked.length > 0 && p.tracks[Math.min(...idx)]!.kind === 'video';
    assert.equal(cmd.canCompound(), want, `seed ${seed}: 选中 ${picked}，所在轨 ${idx.map((i) => p.tracks[i]!.kind)}`);
    const onlyNonVideo = picked.length > 0 && idx.every((i) => p.tracks[i]!.kind !== 'video');
    if (onlyNonVideo) assert.equal(cmd.canCompound(), false, `seed ${seed}: 没有视频轨上的片段也给「做成复合片段」`);
  }
});

test('B177 maskRisk 扫完全部组合：没打码是 null；打了码换成不是视频的一律拦（blocked）；其余按有没有手动框分 manual / redo', () => {
  const masks: Clip['face_mask'][] = [null, undefined, {}, { faces: true }, { faces: false }, { picks: [] }, { picks: [{}] }, { faces: true, picks: [{}] }, { frames: [[{ oval: true }]] }, { frames: [[{ oval: false }]] }, { frames: [[{}]] }, { frames: [[]] }, { faces: false, frames: [[{ oval: true }]] }];
  const srcs: Clip['source'][] = [{ type: 'video', path: 'a' }, { type: 'freeze', path: 'a', at: 0 }, { type: 'image', path: 'a' }];
  const tos: Source[] = [{ type: 'video', path: 'b' }, { type: 'image', path: 'b' }, { type: 'audio', path: 'b' }];
  let n = 0;
  for (const m of masks) for (const s of srcs) for (const to of tos) {
    n++;
    const c: Clip = { id: 'c', start: 0, src_in: 0, src_out: 1, source: s, face_mask: m };
    const got = maskRisk(c, to);
    if (!m) { assert.equal(got, null, `没打码: ${JSON.stringify([m, s.type, to.type])}`); continue; }
    if (to.type !== 'video') { assert.equal(got, 'blocked', `打了码换成 ${to.type} 没拦: ${JSON.stringify(m)}`); continue; }
    const freezeBox = s.type === 'freeze' && !!m.frames?.[0]?.some((x) => !x.oval);
    const manual = m.faces === false || !!m.picks?.length || freezeBox;
    assert.equal(got, manual ? 'manual' : 'redo', `${JSON.stringify([m, s.type])}`);
  }
  assert.equal(n, masks.length * srcs.length * tos.length);
});

test('B177 换素材：打过码的只选不导入；取消、选不了都不弹框不导入；点「换」以后只有草稿没变（且片段还在、没被拦）才真换', async () => {
  for (let seed = 1; seed <= 400; seed++) {
    const r = rng(seed);
    const masked = r.chance(0.7);
    const target: Clip = { ...video('v1', 0, 4_000_000), ...(masked ? { face_mask: r.pick([{}, { faces: false }, { picks: [{}] }]) as Clip['face_mask'] } : {}) };
    const other = video('v2', 4_000_000, 2_000_000);
    const p = draft([{ id: 'main', main: true, kind: 'video', clips: [target, other] }]);
    const picked = r.pick([null, 'video', 'image'] as const);
    const imported: string[] = [];
    const rpl: { clip: string; source: Source }[] = [];
    const duringImport = { fn: () => {} };
    const { store, cmd, applied } = setup(p, {
      pickVideo: async () => (picked === 'video' ? '/素材/新 视频.mp4' : null),
      pickMedia: async () => (picked ? { path: `/素材/新.${picked === 'video' ? 'mp4' : 'png'}`, kind: picked, duration: picked === 'video' ? 5_000_000 : undefined } : null),
      importMedia: async (path: string) => { imported.push(path); duringImport.fn(); return { path: `assets/${path.split('/').pop()}`, kind: path.endsWith('mp4') ? 'video' : 'image', duration: 5_000_000 }; },
      apply: async (ops: Op[]) => { rpl.push(...(ops as { clip: string; source: Source }[])); throw new Error('不真改'); },
    });
    store.set({ selection: ['v1'] });
    await cmd.replace('v1', { x: 5, y: 6 });
    if (masked) {
      assert.deepEqual(imported, [], `seed ${seed}: 打过码的片段在确认前就导入了`);
      assert.equal(rpl.length, 0);
      if (picked !== 'video') { assert.equal(store.state.popup, null, `seed ${seed}: 取消/选不了却弹了框`); continue; }
      const pop = store.state.popup;
      assert.ok(pop && pop.kind === 'replace' && pop.fresh === true, `seed ${seed}: 应弹出确认框`);
      const mutate = r.pick(['none', 'newdraft', 'gone', 'running', 'live'] as const);
      const when = r.pick(['before', 'during'] as const);
      const change = () => {
        if (mutate === 'newdraft') store.set({ project: structuredClone(store.state.project!) });
        if (mutate === 'gone') store.set({ project: draft([{ id: 'main', main: true, kind: 'video', clips: [other] }]), selection: [] });
        if (mutate === 'running') store.set({ running: { name: 'x', label: '打码', progress: null } });
        if (mutate === 'live') store.set({ live: { revision: 9, project: store.state.project!, created: [], by: 'ai' } });
      };
      if (when === 'during') duringImport.fn = change; else change();
      await cmd.confirmReplace(pop as Extract<typeof pop, { kind: 'replace' }>);
      const applyRan = rpl.length > 0;
      const want = when === 'before' ? (mutate === 'none' || mutate === 'newdraft' || mutate === 'live') : mutate === 'none';
      assert.equal(applyRan, want, `seed ${seed}: 变化=${mutate}(${when}) 换了=${applyRan}`);
      if (applyRan) assert.equal(rpl[0]!.clip, 'v1');
      if (when === 'during' && (mutate === 'newdraft' || mutate === 'live')) assert.ok(store.state.popup?.kind === 'replace', `seed ${seed}: 导入期间草稿变了(${mutate})，应重弹确认框`);
      assert.equal(imported.length, 1, `seed ${seed}: 点「换」才导入，且只导一次`);
    } else {
      if (picked === null) { assert.equal(applied.length + rpl.length, 0); continue; }
      assert.equal(rpl.length, 1, `seed ${seed}: 没打码的换素材没发出去（选了${picked}）`);
      assert.equal(rpl[0]!.clip, 'v1');
    }
  }
});

test('targetsAt：选中的里压着播放头的；有选中但都没压着就不动手；没选就取主轨上压着的（只算「严格压着」，贴边不算）', () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const p = randomProject(r, { clips: 5 });
    const end = projectEnd(p);
    const t = r.pick([0, end, r.int(0, end), ...allClips(p).flatMap((c) => [c.start, clipEnd(c)])]);
    const all = allClips(p);
    const sel = all.filter(() => r.chance(0.3)).map((c) => c.id);
    const got = targetsAt(p, sel, t).map((c) => c.id).sort();
    const inside = (c: Clip) => c.start < t && clipEnd(c) > t;
    const want = (sel.length ? all.filter((c) => sel.includes(c.id) && inside(c)) : p.tracks[0]!.clips.filter(inside)).map((c) => c.id).sort();
    assert.deepEqual(got, want, `seed ${seed}: t=${t} sel=${sel}`);
  }
});

test('⇧⌘B 全部切开：发出的刀都落在没锁的轨、压着播放头的片段上；刀的位置都是播放头；一个编组只发一刀；切完没有可再切的', () => {
  for (let seed = 1; seed <= 2000; seed++) {
    const r = rng(seed);
    const p = randomProject(r, { clips: 5, locks: true, links: true });
    const end = projectEnd(p);
    const t = r.int(0, end);
    const { store, cmd, applied } = setup(p);
    store.set({ playhead: t });
    void cmd.splitAll();
    const ops = (applied[0] ?? []) as Extract<Op, { op: 'split' }>[];
    const candidates = p.tracks.filter((x) => !x.locked).flatMap((x) => x.clips.filter((c) => c.start < t && clipEnd(c) > t));
    if (!candidates.length) { assert.equal(ops.length, 0, `seed ${seed}: 没有可切的却发了刀`); continue; }
    assert.ok(ops.length >= 1, `seed ${seed}: 有可切的没发刀`);
    for (const o of ops) {
      const hit = findClip(p, o.clip)!;
      assert.ok(o.at === t && !hit.track.locked && hit.clip.start < t && clipEnd(hit.clip) > t, `seed ${seed}: 刀 ${JSON.stringify(o)}`);
    }
    const links = ops.map((o) => findClip(p, o.clip)!.clip.link).filter(Boolean);
    assert.equal(new Set(links).size, links.length, `seed ${seed}: 同一编组发了多刀`);
    const linkless = candidates.filter((c) => !c.link).map((c) => c.id);
    assert.ok(linkless.every((id) => ops.some((o) => o.clip === id)), `seed ${seed}: 漏了没编组的片段`);
  }
});

test('↑↓ 跳剪辑点、跳标记：落点是离播放头最近的、方向对的那一个；没有就原地不动', () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const p = randomProject(r, { clips: 5 });
    p.markers = Array.from({ length: r.int(0, 4) }, (_, i) => ({ id: `m${i}`, at: r.int(0, 12) * 1_000_000 }));
    const end = projectEnd(p);
    const { store, cmd } = setup(p);
    const t = r.int(0, end);
    const pts = [...new Set([0, end, ...allClips(p).flatMap((c) => [c.start, clipEnd(c)])])];
    const marks = [...new Set(p.markers.map((m) => m.at))];
    for (const dir of [1, -1] as const) {
      store.set({ playhead: t });
      cmd.jump(dir);
      const cand = pts.filter((x) => (dir > 0 ? x > t + 1 : x < t - 1));
      const want = cand.length ? (dir > 0 ? Math.min(...cand) : Math.max(...cand)) : t;
      assert.equal(store.state.playhead, Math.min(want, end), `seed ${seed}: jump(${dir}) t=${t}`);
      store.set({ playhead: Math.min(t, end) });
      const t2 = store.state.playhead;
      cmd.toMarker(dir);
      const mc = marks.filter((x) => (dir > 0 ? x > t2 + 1 : x < t2 - 1));
      const mwant = mc.length ? (dir > 0 ? Math.min(...mc) : Math.max(...mc)) : t2;
      assert.equal(store.state.playhead, Math.min(mwant, end), `seed ${seed}: toMarker(${dir}) t=${t2} marks=${marks}`);
    }
  }
});

test('合拢空隙：合完这条轨前后顺序、各段长度不变，第一段不动，中间一点缝都没有；只合某一个缝时只有它后面的往前挪那么多', () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const clips: Clip[] = [];
    let at = r.int(0, 3) * 100_000;
    for (let i = r.int(2, 7); i > 0; i--) { const len = r.int(1, 30) * 100_000; clips.push(video(`v${clips.length}`, at, len)); at += len + (r.chance(0.5) ? r.int(1, 20) * 100_000 : 0); }
    const p = draft([{ id: 'main', main: true, kind: 'video', clips }]);
    const gaps = clips.slice(1).map((c, i) => ({ a: clipEnd(clips[i]!), b: c.start })).filter((g) => g.b > g.a);
    const pick = gaps.length && r.chance(0.5) ? r.pick(gaps) : null;
    const { cmd, applied } = setup(p);
    void cmd.closeGaps('main', pick ? pick.a + r.int(0, pick.b - pick.a - 1) : undefined);
    if (!gaps.length) { assert.equal(applied.length, 0, `seed ${seed}: 没缝也发了操作`); continue; }
    const moved = new Map((applied[0] ?? []).map((o) => [(o as { clip: string }).clip, (o as { start: number }).start]));
    const out = clips.map((c) => ({ id: c.id, start: moved.get(c.id) ?? c.start, len: clipLen(c) }));
    assert.equal(out[0]!.start, clips[0]!.start, `seed ${seed}: 第一段被挪了`);
    for (let i = 1; i < out.length; i++) {
      const prevEnd = out[i - 1]!.start + out[i - 1]!.len;
      assert.ok(out[i]!.start >= prevEnd, `seed ${seed}: 合拢后第 ${i} 段压住了前一段`);
      const origGap = clips[i]!.start - clipEnd(clips[i - 1]!);
      if (!pick) assert.equal(out[i]!.start, prevEnd, `seed ${seed}: 合拢后第 ${i} 段前面还有缝`);
      else {
        const closed = origGap > 0 && clips[i]!.start === pick.b;
        assert.equal(out[i]!.start - prevEnd, closed ? 0 : origGap, `seed ${seed}: 只合一个缝时别的缝动了（第 ${i} 段）`);
      }
    }
  }
});

test('补齐缝隙：每个拉长的结尾都不超过下一段的开头，视频音频不超过素材剩下的长度，倒放的不拉；拉长量是正的', () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const clips: Clip[] = [];
    let at = 0;
    for (let i = r.int(2, 6); i > 0; i--) {
      const len = r.int(1, 20) * 100_000, speed = r.pick([1, 1, 2, 0.5]);
      const src_in = r.int(0, 3) * 100_000, src_out = src_in + Math.round(len * speed);
      clips.push({ id: `v${clips.length}`, start: at, src_in, src_out, speed: { constant: speed }, reverse: r.chance(0.2), source: { type: 'video', path: 'a', duration: src_out + r.int(0, 8) * 100_000 } });
      at += len + r.int(0, 15) * 100_000;
    }
    const p = draft([{ id: 'main', main: true, kind: 'video', clips }]);
    const { cmd, store, applied } = setup(p);
    store.set({ selection: clips.filter(() => r.chance(0.6)).map((c) => c.id) });
    void cmd.fillGaps();
    for (const o of (applied[0] ?? []) as Extract<Op, { op: 'trim' }>[]) {
      const c = clips.find((x) => x.id === o.clip)!;
      const next = clips.filter((x) => x.start >= clipEnd(c) && x.id !== c.id).sort((a, b) => a.start - b.start)[0]!;
      const dur = (c.source as { duration: number }).duration, sp = (c.speed as { constant: number }).constant;
      assert.ok(o.to > clipEnd(c) && o.to <= next.start, `seed ${seed}: 拉到 ${o.to}，原结尾 ${clipEnd(c)}，下一段 ${next.start}`);
      assert.ok(!c.reverse, `seed ${seed}: 倒放的也拉了`);
      assert.ok(o.to - clipEnd(c) <= (dur - c.src_out) / sp + 1, `seed ${seed}: 拉过了素材尾巴`);
    }
  }
});

test('加字幕：新字幕不压住任何已有字幕、长度 ≥ 一帧且 ≤ 2 秒；放不下就不加', () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const caps: Clip[] = [];
    let at = r.int(0, 3) * 500_000;
    for (let i = r.int(0, 5); i > 0; i--) { const len = r.int(1, 10) * 300_000; caps.push(cue(`q${caps.length}`, at, len)); at += len + r.int(0, 6) * 100_000; }
    const p = draft([{ id: 'main', main: true, kind: 'video', clips: [video('v', 0, 20_000_000)] }, ...(caps.length || r.chance(0.5) ? [{ id: 'cap', kind: 'caption' as const, clips: caps }] : [])]);
    const t = r.int(0, 12_000_000);
    const { cmd, applied } = setup(p);
    void cmd.addCaption(t);
    const ops = applied[0] as Op[] | undefined;
    const add = ops?.find((o) => o.op === 'add_cue') as Extract<Op, { op: 'add_cue' }> | undefined;
    if (!add) { const hasCap = p.tracks.some((x) => x.kind === 'caption'); if (hasCap) assert.ok(caps.some((c) => c.start <= t && clipEnd(c) > t) || caps.some((c) => c.start > t && c.start - t < FRAME), `seed ${seed}: 能放却没放 t=${t}`); continue; }
    assert.equal(add.cue.start, t);
    assert.ok(add.cue.end - t >= FRAME && add.cue.end - t <= 2_000_000, `seed ${seed}: 长度 ${add.cue.end - t}`);
    for (const c of caps) assert.ok(add.cue.end <= c.start || add.cue.start >= clipEnd(c), `seed ${seed}: 压住了字幕 ${c.id}[${c.start},${clipEnd(c)}) 新的[${add.cue.start},${add.cue.end})`);
    if (!p.tracks.some((x) => x.kind === 'caption')) assert.equal((ops![0] as { op: string }).op, 'add_track', `seed ${seed}: 没字幕轨要先开轨`);
    else assert.equal(add.track, 'cap');
  }
});

test('⌥← ⌥→ 挪一帧：不会挪到负时间；一个编组只发一个；往右先挪右边的、往左先挪左边的；主轨开磁吸时主轨上的不挪', () => {
  for (let seed = 1; seed <= 2500; seed++) {
    const r = rng(seed);
    const p = randomProject(r, { clips: 5, links: true });
    p.settings.magnet = r.chance(0.5);
    const { store, cmd, applied } = setup(p);
    store.set({ selection: allClips(p).filter(() => r.chance(0.5)).map((c) => c.id) });
    const dir = r.pick([1, -1] as const);
    void cmd.nudge(dir);
    const ops = (applied[0] ?? []) as Extract<Op, { op: 'move' }>[];
    for (const o of ops) {
      const hit = findClip(p, o.clip)!;
      assert.ok(o.start >= 0, `seed ${seed}: 挪到负时间 ${o.start}`);
      assert.ok(!(hit.track.main && p.settings.magnet), `seed ${seed}: 磁吸主轨上的片段也挪了`);
      assert.equal(o.start, Math.max(0, hit.clip.start + dir * FRAME));
    }
    const starts = ops.map((o) => findClip(p, o.clip)!.clip.start);
    for (let i = 1; i < starts.length; i++) assert.ok(dir > 0 ? starts[i - 1]! >= starts[i]! : starts[i - 1]! <= starts[i]!, `seed ${seed}: 挪的顺序不对 ${starts}`);
    const links = ops.map((o) => findClip(p, o.clip)!.clip.link).filter(Boolean);
    assert.equal(new Set(links).size, links.length);
  }
});

test('删除：只发没锁的轨上选中的片段，一个编组一个；选了但全锁着不发请求；波纹标志原样带上', () => {
  for (let seed = 1; seed <= 2500; seed++) {
    const r = rng(seed);
    const p = randomProject(r, { clips: 4, locks: true, links: true });
    const { store, cmd, applied } = setup(p);
    store.set({ selection: allClips(p).filter(() => r.chance(0.5)).map((c) => c.id) });
    const ripple = r.chance(0.5);
    void cmd.remove(ripple);
    const sel = store.state.selection;
    const usable = sel.filter((id) => !findClip(p, id)!.track.locked);
    if (!usable.length) { assert.equal(applied.length, 0, `seed ${seed}: 没有能删的却发了`); continue; }
    const op = applied[0]![0] as Extract<Op, { op: 'delete' }>;
    assert.equal(op.ripple, ripple);
    assert.ok(op.clips.every((id) => usable.includes(id)), `seed ${seed}: 删了锁着的或没选的`);
    const links = op.clips.map((id) => findClip(p, id)!.clip.link).filter(Boolean);
    assert.equal(new Set(links).size, links.length, `seed ${seed}: 一个编组发了多个`);
    assert.ok(usable.filter((id) => !findClip(p, id)!.clip.link).every((id) => op.clips.includes(id)), `seed ${seed}: 漏删`);
  }
});

test('单段静音：有一段没静音就全静音，全静音了就全取消；只动有声音的段', () => {
  for (let seed = 1; seed <= 2000; seed++) {
    const r = rng(seed);
    const p = randomProject(r, { clips: 4 });
    for (const c of allClips(p)) if (r.chance(0.5)) c.audio = { volume: 1, fade_in: 0, fade_out: 0, denoise: false, muted: r.chance(0.5) };
    const { store, cmd, applied } = setup(p);
    const sel = allClips(p).filter(() => r.chance(0.5));
    store.set({ selection: sel.map((c) => c.id) });
    void cmd.toggleMute();
    const sound = sel.filter((c) => ['video', 'audio', 'compound'].includes(c.source.type));
    if (!sound.length) { assert.equal(applied.length, 0); continue; }
    const on = sound.some((c) => !c.audio?.muted);
    const ops = applied[0] as Extract<Op, { op: 'set' }>[];
    assert.deepEqual(ops.map((o) => o.clip).sort(), sound.map((c) => c.id).sort(), `seed ${seed}`);
    assert.ok(ops.every((o) => o.path === '/audio/muted' && o.value === on), `seed ${seed}: 静音方向不一致`);
  }
});

function setPtr(o: Record<string, unknown>, path: string, value: unknown) {
  const ks = path.split('/').slice(1);
  let x = o;
  for (const k of ks.slice(0, -1)) { if (typeof x[k] !== 'object' || x[k] === null) x[k] = {}; x = x[k] as Record<string, unknown>; }
  x[ks.at(-1)!] = value;
}
const randClip = (r: Rng, id: string, type: 'video' | 'audio' | 'text'): Clip => ({
  id, start: 0, src_in: 0, src_out: 1_000_000,
  source: type === 'text' ? { type: 'text', text: id, style: { size: r.int(1, 9) } as never } : type === 'audio' ? { type: 'audio', path: id } : { type: 'video', path: id },
  ...(type !== 'audio' ? { visual: { transform: { x: r.int(-3, 3), y: 0, scale_x: 1, scale_y: 1, rotation: r.pick([0, 90]), flip_h: false, flip_v: false }, crop: { left: r.int(0, 2) / 10, top: 0, right: 0, bottom: 0 }, corner_radius: 0, opacity: r.pick([1, 0.5]), blend: 'normal', adjust: r.chance(0.5) ? { brightness: r.int(0, 3) } : {}, anim: {}, ...(r.chance(0.5) ? { effects: [{ name: r.pick(['blur', 'cutout', 'reshape', 'glow']) }] } : {}) } as never } : {}),
  ...(type !== 'text' ? { audio: { volume: r.pick([0.5, 1, 2]), fade_in: r.int(0, 3), fade_out: 0, denoise: false } } : {}),
});
test('粘贴属性（lookOps）：贴一遍以后再贴一遍不会再有操作；不碰拷的那段自己；只动勾选的几样；声音和画面不互贴', () => {
  const ids = LOOK_GROUPS.map((g) => g.id);
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const from = randClip(r, 'from', r.pick(['video', 'audio', 'text'] as const));
    const tos = Array.from({ length: r.int(1, 4) }, (_, i) => randClip(r, `to${i}`, r.pick(['video', 'audio', 'text'] as const)));
    const groups = ids.filter(() => r.chance(0.5));
    const look = lookOf(from);
    const ops = lookOps(look, groups, [...tos, from]);
    for (const o of ops) {
      const op = o as Extract<Op, { op: 'set' }>;
      assert.notEqual(op.clip, 'from', `seed ${seed}: 贴到了自己身上`);
      const g = LOOK_GROUPS.find((x) => x.paths.includes(op.path))!;
      assert.ok(groups.includes(g.id), `seed ${seed}: 没勾的「${g.id}」也贴了`);
      const to = tos.find((c) => c.id === op.clip)!;
      if (from.source.type === 'audio') assert.ok(!g.paths[0]!.startsWith('/visual'), `seed ${seed}: 声音的属性里贴了画面的 ${op.path}`);
      if (to.source.type === 'audio') assert.ok(!op.path.startsWith('/visual'), `seed ${seed}: 画面属性贴到了声音上`);
    }
    const next = tos.map((c) => { const k = structuredClone(c); for (const o of ops.filter((x) => (x as { clip: string }).clip === c.id)) setPtr(k as unknown as Record<string, unknown>, (o as { path: string }).path, (o as { value: unknown }).value); return k; });
    const mine = (c: Clip) => ((c.visual as { effects?: { name: string }[] } | undefined)?.effects ?? []).filter((e) => e.name === 'cutout' || e.name === 'reshape');
    tos.forEach((c, i) => assert.deepEqual(mine(next[i]!), mine(c), `seed ${seed}: 粘贴属性把 ${c.id} 自己的抠像/美型弄丢了`));
    const again = lookOps(look, groups, next);
    assert.deepEqual(again, [], `seed ${seed}: 贴过一遍还有 ${JSON.stringify(again).slice(0, 200)}`);
  }
});

test('片段显示名：自己起的名优先；文字最多 16 个字加省略号、不含换行；中文、表情符号不会被劈开', () => {
  const pool = ['a', '字', '😀', '\n', ' ', '日', 'Z', '👨‍👩‍👧'];
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const text = Array.from({ length: r.int(0, 40) }, () => r.pick(pool)).join('');
    const c = { id: 'c', start: 0, src_in: 0, src_out: 1, source: { type: r.pick(['text', 'cue'] as const), text } } as Clip;
    const n = clipName(c);
    assert.ok(!n.includes('\n'), `seed ${seed}: 名字里有换行`);
    assert.ok([...n].length <= 17, `seed ${seed}: 名字太长 ${[...n].length}`);
    assert.ok(!/[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/.test(n), `seed ${seed}: 劈开了代理对 ${JSON.stringify(n)}`);
    const short = [...text.replace(/\n/g, ' ')];
    if (short.length <= 16) assert.equal(n, short.join(''), `seed ${seed}: 不够长的被改了`);
    else assert.equal(n, `${short.slice(0, 16).join('')}…`);
    assert.equal(clipName({ ...c, name: '自己的名字' }), '自己的名字');
  }
});
