import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createJiti } from 'jiti';
import type { Clip, Op, Project, Source, Track } from './types.ts';
import { cue, rng, video, type Rng } from './propsKit.ts';
import { editorTakesDrop } from './drop.ts';
import { replacementPlan, scopeOf, stylePlan, type Line, type Scope } from './props/captionPlan.ts';
import { replacer } from '../talk/glossary.ts';

const sent: string[] = [];
const g = globalThis as unknown as Record<string, unknown>;
g.window = globalThis;
g.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
g.__TAURI_INTERNALS__ = { invoke: async (cmd: string) => { sent.push(cmd); return null; }, transformCallback: () => 1, unregisterCallback() {}, convertFileSrc: (p: string) => p };
const load = createJiti(import.meta.url, { fsCache: false });

test('B226 播放器命令（定位、播放、倍速……）在播放器框还没接上时一条都不发，接上以后按下命令的先后一条不少地发；没在报框时马上发', async () => {
  const { previewAttach } = await import('../shell/attachQueue.ts');
  const { tauriBackend } = await import('./backend-tauri.ts');
  const WRAPPED: [string, string, (pv: NonNullable<ReturnType<typeof tauriBackend>['preview']>) => Promise<unknown>][] = [
    ['preview_seek', 'seek', (pv) => pv.seek(1)], ['preview_play', 'play', (pv) => pv.play()], ['preview_pause', 'pause', (pv) => pv.pause()], ['preview_toggle', 'toggle', (pv) => pv.toggle()],
    ['preview_scrub', 'scrub', (pv) => pv.scrub(5)], ['preview_scrub_end', 'scrubEnd', (pv) => pv.scrubEnd()], ['preview_rate', 'rate', (pv) => pv.rate(2)],
    ['preview_peek', 'peek', (pv) => pv.peek(3)], ['preview_peek_end', 'peekEnd', (pv) => pv.peekEnd()], ['layers_at', 'layersAt', (pv) => pv.layersAt!(7)],
    ['preview_loop', 'loop', (pv) => pv.loop!(true, [1, 2])], ['preview_compare', 'compare', (pv) => pv.compare!(true)], ['preview_uncrop', 'uncrop', (pv) => pv.uncrop!('c')], ['preview_try', 'trial', (pv) => pv.trial!(null)],
  ];
  for (let seed = 1; seed <= 150; seed++) {
    const r = rng(seed);
    const pv = tauriBackend('D', '/草稿/D').preview!;
    sent.length = 0;
    const wait = r.chance(0.8);
    let attached!: () => void;
    if (wait) previewAttach(() => { sent.push('preview_attach'); return new Promise<void>((ok) => { attached = ok; }); });
    const picks = Array.from({ length: r.int(1, 12) }, () => r.pick(WRAPPED));
    const jobs: Promise<unknown>[] = [];
    for (const [, , f] of picks) jobs.push(f(pv));
    await new Promise((ok) => setTimeout(ok, 1));
    if (wait) {
      assert.deepEqual(sent, ['preview_attach'], `seed ${seed}: 播放器还没接上就发了 ${sent}`);
      attached();
    }
    await Promise.all(jobs);
    assert.deepEqual(sent.filter((c) => c !== 'preview_attach'), picks.map(([c]) => c), `seed ${seed}: 接上以后发的先后/个数不对`);
    if (wait) assert.equal(sent[0], 'preview_attach');
  }
});

test('B226 播放器框 3 秒还接不上：排着的命令都失败并说「播放器还没打开」（not_ready），而不是一直挂着或悄悄发出去', async (t) => {
  const { previewAttach } = await import('../shell/attachQueue.ts');
  const { tauriBackend } = await import('./backend-tauri.ts');
  t.mock.timers.enable({ apis: ['setTimeout'] });
  sent.length = 0;
  let release!: () => void;
  previewAttach(() => new Promise<void>((ok) => { release = ok; }));
  const pv = tauriBackend('E', '/草稿/E').preview!;
  const got: string[] = [];
  [pv.play(), pv.seek(1), pv.rate(2)].forEach((p, i) => { p.then(() => { got[i] = 'ok'; }, (e: { code: string }) => { got[i] = e.code; }); });
  const flush = () => new Promise<void>((ok) => setImmediate(ok));
  try {
    t.mock.timers.tick(2999);
    await flush();
    assert.deepEqual([sent, got], [[], []], '差 1 毫秒不到 3 秒：既不该发出去，也不该提前放弃');
    t.mock.timers.tick(1);
    await flush();
    assert.deepEqual(got, ['not_ready', 'not_ready', 'not_ready'], '满 3 秒还没接上：排着的命令要全部失败并说 not_ready（不是继续挂着）');
    assert.deepEqual(sent, [], '超时以后不该再偷偷发');
  } finally {
    t.mock.timers.reset();
    release();
    await flush();
  }
});

test('B077 editorTakesDrop：页面上只要有任何一个 aria-modal="true" 的框就不收拖放，其余情况都收（扫完全部 0..4 个框 × 属性组合）', () => {
  const attrs = ['true', 'false', '', 'TRUE', undefined] as const;
  const doc = (nodes: (string | undefined)[]) => ({
    querySelector: (sel: string) => {
      const m = /^\[aria-modal="([^"]*)"\]$/.exec(sel);
      assert.ok(m, `选择器写法变了：${sel}`);
      return nodes.some((v) => v === m![1]) ? ({} as Element) : null;
    },
  }) as unknown as Pick<Document, 'querySelector'>;
  let n = 0;
  const go = (acc: (string | undefined)[], depth: number) => {
    if (depth === 0) { n++; assert.equal(editorTakesDrop(doc(acc)), !acc.includes('true'), `框们的 aria-modal=${JSON.stringify(acc)}`); return; }
    for (const a of attrs) go([...acc, a], depth - 1);
  };
  for (let d = 0; d <= 4; d++) go([], d);
  assert.ok(n > 700);
});

test('B039 样机假 core 的转动：不管怎么转，角度永远落在 (−180, 180]，转两次 90 度是 180 不是 −180；转满一圈回到原处', async () => {
  const { applyOps, demoProject } = await load.import<typeof import('./harness/mock-core.ts')>('./harness/mock-core.ts');
  const base = demoProject();
  const id = base.tracks.flatMap((t) => t.clips).find((c) => c.source.type === 'video' && c.visual)?.id ?? base.tracks.flatMap((t) => t.clips).find((c) => c.source.type === 'video')!.id;
  const rot = (p: Project) => p.tracks.flatMap((t) => t.clips).find((c) => c.id === id)!.visual!.transform.rotation;
  const turn = (p: Project, d: number) => applyOps(p, [{ op: 'rotate', clip: id, degrees: d }]).project;
  assert.equal(rot(turn(turn(base, 90), 90)), 180);
  for (let seed = 1; seed <= 1500; seed++) {
    const r = rng(seed);
    let p = base, total = rot(base);
    for (let i = r.int(1, 8); i > 0; i--) {
      const d = r.pick([90, 90, -90, 180, 45, 360, -360, 1, -1, 725, -725, r.int(-1000, 1000)]);
      p = turn(p, d); total += d;
      const v = rot(p);
      assert.ok(v > -180 && v <= 180, `seed ${seed}: 转到 ${v}`);
      assert.equal((((v - total) % 360) + 360) % 360, 0, `seed ${seed}: 累计转了 ${total}，显示 ${v}`);
    }
  }
});

test('B177 样机假 core 换素材跟前端的 maskRisk 说的一致：打过码的片段，换成照片被拦（blocked）、换成视频放行；没打码换什么都行', async () => {
  const { applyOps, demoProject } = await load.import<typeof import('./harness/mock-core.ts')>('./harness/mock-core.ts');
  const { maskRisk } = await load.import<typeof import('./commands.ts')>('./commands.ts');
  const p0 = demoProject();
  const vid = p0.tracks.flatMap((t) => t.clips).find((c) => c.source.type === 'video')!;
  const vsrc: Source = { type: 'video', path: 'x.mp4', duration: 600_000_000 }, isrc: Source = { type: 'image', path: 'x.png' };
  const masks: Clip['face_mask'][] = [undefined, {}, { faces: true }, { faces: false, picks: [{}] }, { faces: true, picks: [{}] }];
  const targets: Source[] = [vsrc, isrc];
  for (const m of masks) for (const to of targets) {
    const p = structuredClone(p0);
    const c = p.tracks.flatMap((t) => t.clips).find((x) => x.id === vid.id)!;
    if (m) c.face_mask = structuredClone(m) as never;
    let threw = false;
    try { applyOps(p, [{ op: 'replace_source', clip: vid.id, source: to }]); } catch { threw = true; }
    assert.equal(threw, maskRisk(c, to) === 'blocked', `face_mask=${JSON.stringify(m)} 换成 ${to.type}：假 core ${threw ? '拒' : '收'}，前端判 ${maskRisk(c, to)}`);
  }
});

function captionTracks(r: Rng): Track[] {
  return Array.from({ length: r.int(1, 3) }, (_, ti) => {
    const clips: Clip[] = [];
    let at = 0;
    for (let i = r.int(0, 6); i > 0; i--) {
      const text = Array.from({ length: r.int(0, 8) }, () => r.pick(['你', '好', '世', '界', 'a', 'b', ' ', '😀'])).join('');
      const words = r.chance(0.5) && text ? [...text].map((ch, k) => ({ text: ch, start: k * 100, end: k * 100 + 90 })) : undefined;
      const c = cue(`q${ti}-${clips.length}`, at, 1000, text);
      (c.source as { words?: unknown }).words = words;
      if (r.chance(0.3)) (c.source as { second?: string }).second = r.pick(['', 'hello', '你好', 'a b']);
      if (r.chance(0.3)) c.caption_style = { size: r.int(1, 3) } as never;
      clips.push(c);
      at += 1000;
    }
    return { id: `cap${ti}`, kind: 'caption', ...(r.chance(0.5) ? { caption_style: { size: r.int(1, 3) } as never } : {}), ...(r.chance(0.2) ? { locked: true } : {}), clips };
  });
}
test('scopeOf：只留字幕轨里的字幕；范围是「这条轨」就只留这条，「选中的」只留选中的；没有字幕的轨不出现；原轨道不被改', () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const tracks: Track[] = [...captionTracks(r), { id: 'v', kind: 'video', clips: [video('vv', 0, 1000)] }];
    const before = structuredClone(tracks);
    const all = tracks.flatMap((t) => t.clips.map((c) => c.id));
    const sel = all.filter(() => r.chance(0.3));
    const scope = r.pick<Scope>(['track', 'selected', 'all']);
    const trackId = r.pick(tracks).id;
    const out = scopeOf(tracks, trackId, sel, scope);
    assert.deepEqual(tracks, before, `seed ${seed}: 入参被改`);
    for (const t of out) {
      assert.equal(t.kind, 'caption'); assert.ok(t.clips.length > 0, `seed ${seed}: 空轨也出来了`);
      assert.ok(t.clips.every((c) => c.source.type === 'cue'));
      if (scope === 'track') assert.equal(t.id, trackId);
      if (scope === 'selected') assert.ok(t.clips.every((c) => sel.includes(c.id)));
    }
    const want = tracks.filter((t) => t.kind === 'caption' && (scope !== 'track' || t.id === trackId)).flatMap((t) => t.clips.filter((c) => scope !== 'selected' || sel.includes(c.id)).map((c) => c.id));
    assert.deepEqual(out.flatMap((t) => t.clips.map((c) => c.id)), want, `seed ${seed}`);
  }
});

test('字幕批量替换 replacementPlan：锁着的轨不动；替换后变空白的不发（只计数）；换字不改字数时逐字时间原样保留，改了字数就清空逐字时间；每条操作都真的改了字', () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const tracks = captionTracks(r);
    const entries = Array.from({ length: r.int(0, 3) }, () => ({ from: r.pick(['你', '好', 'ab', 'a', '世界']), to: r.pick(['您', '', 'x', 'ABC', '他们', '😀😀', '好']) }))
      .filter((e, i, a) => e.from !== e.to && a.findIndex((x) => x.from === e.from) === i);
    const line = r.pick<Line>(['main', 'second', 'both']);
    const rep = replacer(entries.filter((e) => e.to !== ''));
    const plan = replacementPlan(tracks, entries.filter((e) => e.to !== ''), line);
    for (const row of plan.rows) {
      const hit = tracks.flatMap((t) => t.clips.map((c) => ({ t, c }))).find((x) => x.c.id === row.id)!;
      assert.ok(!hit.t.locked, `seed ${seed}: 动了锁着的轨`);
      const q = hit.c.source as Extract<Source, { type: 'cue' }>;
      assert.ok(row.op.text !== undefined || row.op.second !== undefined, `seed ${seed}: 空操作`);
      if (row.op.text !== undefined) {
        assert.notEqual(row.op.text, q.text); assert.ok(row.op.text.trim(), `seed ${seed}: 替换成了空白字幕`);
        assert.equal(row.op.text, line === 'second' ? q.text : rep(q.text));
        const w = row.op.words ?? [];
        if (w.length) {
          assert.equal(w.map((x) => x.text).join(''), row.op.text, `seed ${seed}: 逐字和整句对不上`);
          assert.deepEqual(w.map((x) => [x.start, x.end]), q.words!.map((x) => [x.start, x.end]), `seed ${seed}: 逐字时间被改`);
          assert.equal([...q.text].length, [...row.op.text].length);
        } else if (q.words?.length) assert.ok(plan.reset >= 1, `seed ${seed}: 清了逐字时间却没计数`);
      }
    }
    const blanks = tracks.filter((t) => !t.locked).flatMap((t) => t.clips).filter((c) => {
      const q = c.source as Extract<Source, { type: 'cue' }>;
      const text = line === 'second' ? q.text : rep(q.text);
      const second = line === 'main' || !q.second ? q.second : rep(q.second);
      return (text !== q.text || second !== q.second) && !text.trim();
    }).length;
    assert.equal(plan.blank, blanks, `seed ${seed}: 空白计数`);
  }
});

function applyStyleOps(tracks: Track[], ops: Op[]): Track[] {
  const out = structuredClone(tracks);
  for (const o of ops) {
    if (o.op === 'set_track') out.find((t) => t.id === o.track)!.caption_style = o.value as never;
    else if (o.op === 'set') out.flatMap((t) => t.clips).find((c) => c.id === o.clip)!.caption_style = o.value as never;
  }
  return out;
}
test('字幕批量样式 stylePlan：照操作改完以后，范围里没锁的每条字幕看到的样式都等于要的样式，锁着的轨一点没动；再算一遍没有要改的（幂等）；count 就是原来样式不对的条数', () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const r = rng(seed);
    const tracks = scopeOf(captionTracks(r), 'x', [], 'all');
    const picked = r.chance(0.5);
    const sel = tracks.flatMap((t) => t.clips.map((c) => c.id)).filter(() => r.chance(0.5));
    const scope = picked ? 'selected' : r.pick<Scope>(['track', 'all']);
    const scoped = scopeOf(tracks, tracks[0]?.id ?? 'x', sel, scope);
    const style = r.pick([null, undefined, { size: 1 }, { size: 2 }, { size: 9 }]) as never;
    const { ops, count } = stylePlan(scoped, style, scope);
    if (scope === 'selected') assert.ok(ops.every((o) => o.op !== 'set_track'), `seed ${seed}: 只改选中的字幕时不能连整条轨的样式一起改`);
    if (!style) { assert.deepEqual(ops, []); assert.equal(count, 0); continue; }
    const eff = (t: Track, c: Clip) => JSON.stringify(c.caption_style ?? t.caption_style);
    const want = scoped.filter((t) => !t.locked).flatMap((t) => t.clips.filter((c) => eff(t, c) !== JSON.stringify(style)));
    assert.equal(count, want.length, `seed ${seed}: count`);
    const after = applyStyleOps(scoped, ops);
    for (const t of after) {
      const orig = scoped.find((x) => x.id === t.id)!;
      if (orig.locked) { assert.deepEqual(t, orig, `seed ${seed}: 锁着的轨被改`); continue; }
      for (const c of t.clips) assert.equal(JSON.stringify(c.caption_style ?? t.caption_style), JSON.stringify(style), `seed ${seed}: 轨 ${t.id} 的 ${c.id} 样式没改对`);
    }
    const again = stylePlan(after, style, scope);
    assert.deepEqual([again.ops, again.count], [[], 0], `seed ${seed}: 改完再算还有 ${JSON.stringify(again.ops)}`);
  }
});
