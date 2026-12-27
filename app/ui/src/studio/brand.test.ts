import { test, type TestContext } from 'node:test';
import assert from 'node:assert/strict';
import type { MediaItem, Project } from '../api/types.ts';
import { applyBrand, brandFile, brandShopName, loadBrands, brandOps, clearPrivateFields, configureBrandScope, getActiveBrand, getSavedBrand, newBrand, readBrands, removeBrand, saveBrand } from './brandKit.ts';
import { hasPrivateValue } from './publicText.ts';

test('先核对草稿版本再一次性写品牌，版本冲突不重放', async () => {
  type Request = {id: string; expectedRevision?: number; ops?: unknown[]};
  const called: { name: string; args: Request }[] = [];
  const invoke = async (name: string, args: Request) => {
    called.push({ name, args });
    if (name === 'project_snapshot') return { project, revision: 8 };
    throw { code: 'stale' };
  };
  await assert.rejects(applyBrand('draft', first, invoke as unknown as typeof import('../api/index.ts').call));
  assert.deepEqual(called.map(c => [c.name, c.args.id]), [['project_snapshot', 'draft'], ['edit_apply', 'draft']]);
  assert.equal(called[1]?.args.expectedRevision, 8);
  assert.ok((called[1]?.args.ops?.length ?? 0) > 1);
});

const first = { ...newBrand(), company: 'Store A', contact: 'Office', intro: 'Welcome', outro: 'Visit', scripts: 'Line A\nLine B' };
const project: Project = {
  name: 'Draft', stage: { width: 1080, height: 1920, fps: { num: 30, den: 1 } },
  tracks: [
    { id: 'main', kind: 'video', main: true, clips: [{ id: 'c', start: 0, source: { type: 'video' }, src_out: 9000000, len: 2500000 }] },
    { id: 'cap', kind: 'caption', caption_style: { text: { size: 42 } }, clips: [] },
    { id: 'locked', kind: 'caption', locked: true, clips: [] },
  ],
};

function isolatedBrands(ctx: TestContext) {
  const prior = Object.getOwnPropertyDescriptor(globalThis, 'localStorage');
  const values = new Map<string, string>();
  let full = false;
  const storage = {
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => { if (full) throw new Error(); values.set(key, value); },
    removeItem: (key: string) => { values.delete(key); },
  };
  Object.defineProperty(globalThis, 'localStorage', { value: storage, configurable: true });
  ctx.after(() => {
    if (prior) Object.defineProperty(globalThis, 'localStorage', prior);
    else Reflect.deleteProperty(globalThis, 'localStorage');
  });
  const scope = { edition: 'self' as const, dataDir: '/test-A' };
  configureBrandScope(scope);
  return { scope, values, setFull: (v: boolean) => { full = v; } };
}

test('品牌新建、切换、编辑与版本隔离，失效写入和损坏数据均不能覆盖保存内容', (ctx) => {
  const { scope, values, setFull } = isolatedBrands(ctx);
  assert.equal(getActiveBrand(), null);
  const initial = readBrands()!;
  const one = saveBrand(initial, { ...first, other: 'not part of profile' } as typeof first);
  assert.deepEqual(getActiveBrand(), first);
  assert.ok(![...values.values()][0]!.includes('other'));
  const second = { ...newBrand(), company: 'Store B' };
  const two = saveBrand(one, second);
  assert.deepEqual(getActiveBrand(), second);
  assert.deepEqual(getSavedBrand(first.id), first);
  assert.equal(getSavedBrand(), null);
  assert.throws(() => saveBrand(one, first));
  const edited = saveBrand(two, { ...first, company: ' Store A2 ' });
  assert.equal(edited.profiles.length, 2);
  assert.equal(getActiveBrand()?.company, 'Store A2');
  assert.deepEqual(edited.profiles[1], second);
  configureBrandScope({ ...scope, edition: 'customer' });
  assert.equal(getActiveBrand(), null);
  configureBrandScope({ ...scope, dataDir: '/test-B' });
  assert.equal(getActiveBrand(), null);
  configureBrandScope(scope);
  assert.throws(() => saveBrand(edited, { ...first, company: ' ' }));
  assert.throws(() => saveBrand(edited, { ...first, scripts: 'password=sample' }));
  assert.throws(() => saveBrand(edited, { ...first, scripts: '密钥：示例' }));
  assert.throws(() => saveBrand(edited, { ...first, color: 'invalid' }));
  setFull(true);
  assert.throws(() => saveBrand(edited, second));
  assert.deepEqual(readBrands(), edited);
  setFull(false);
  assert.equal(removeBrand(edited, second.id).active, first.id);
  assert.equal(getSavedBrand(second.id), null);
  assert.throws(() => removeBrand(edited, first.id));
  const both = saveBrand(readBrands()!, second);
  assert.equal(removeBrand(both, second.id).profiles.length, 1);
  assert.equal(getActiveBrand(), null);
  assert.deepEqual(removeBrand(readBrands()!, first.id), initial);
  assert.deepEqual(readBrands(), initial);
  const key = [...values.keys()][0]!;
  values.set(key, '{bad');
  assert.equal(readBrands(), null);
  assert.throws(() => saveBrand(edited, first));
  assert.equal(values.get(key), '{bad');
});

test('中英文凭据不能保存或套用，正常品牌说明仍可使用', (ctx) => {
  const { values } = isolatedBrands(ctx);
  const initial = readBrands()!;
  const samples = [
    ...['refresh_token', 'client_secret', 'app_secret', 'api_secret', 'access_token', 'api key', 'clientSecret', '密钥', '访问令牌']
      .flatMap((name) => ['=', '：', ' '].map((sep) => name + sep + 'example_only')),
    '{"token": "example_only"}', 'refresh_\u200btoken  example_only', 'app secret\nexample_only', '密码为虚构样例',
  ];
  for (const scripts of samples) {
    assert.equal(hasPrivateValue(scripts), true);
    assert.throws(() => saveBrand(initial, { ...first, scripts }));
    assert.throws(() => brandOps(project, { ...first, scripts }, []));
  }
  assert.equal(values.size, 0);
  const normal = { ...first, scripts: '支持密码锁，欢迎到店体验。\nRefresh your home this weekend.\nAPI documentation included.' };
  assert.equal(hasPrivateValue(normal.scripts), false);
  saveBrand(initial, normal);
  assert.deepEqual(getActiveBrand(), normal);
});

test('旧品牌仅隐藏问题配置，确认清理时检查版本，写失败保留原始资料，其他字段和品牌照旧', (ctx) => {
  const { values, setFull } = isolatedBrands(ctx);
  const library = saveBrand(readBrands()!, first);
  const key = [...values.keys()][0]!;
  const suspect = { ...first, id: 'second', company: 'app_secret = example_only', scripts: 'refresh_token example_only' };
  const old = { active: suspect.id, profiles: [first, suspect] };
  values.set(key, JSON.stringify(old));
  const blocked = readBrands()!;
  assert.deepEqual(blocked, { active: '', profiles: [first], hidden: 1 });
  assert.equal(getActiveBrand(), null);
  assert.throws(() => saveBrand(blocked, first));
  assert.throws(() => removeBrand(blocked, first.id));
  assert.throws(() => saveBrand(library, first));
  assert.equal(values.get(key), JSON.stringify(old));
  values.set(key, JSON.stringify({ ...old, profiles: [first, { ...suspect, scripts: 'api_secret another_example' }] }));
  assert.throws(() => clearPrivateFields(blocked));
  values.set(key, JSON.stringify({ ...old, active: first.id }));
  assert.deepEqual(getActiveBrand(), first);
  assert.throws(() => clearPrivateFields(blocked));
  const current = readBrands()!;
  setFull(true);
  assert.throws(() => clearPrivateFields(current));
  assert.equal(values.get(key), JSON.stringify({ ...old, active: first.id }));
  setFull(false);
  const cleaned = clearPrivateFields(current);
  assert.deepEqual(readBrands(), cleaned);
  assert.equal(cleaned.active, first.id);
  assert.deepEqual(cleaned.profiles[0], first);
  assert.deepEqual(cleaned.profiles[1], { ...suspect, company: cleaned.profiles[1]!.company, scripts: '' });
  assert.ok(cleaned.profiles[1]!.company.length > 0);
  assert.ok(!values.get(key)!.includes('example_only'));
  assert.throws(() => clearPrivateFields(current));
  values.set(key, JSON.stringify({ active: suspect.id, profiles: [suspect] }));
  const hiddenOnly = readBrands()!;
  assert.deepEqual(hiddenOnly, { active: '', profiles: [], hidden: 1 });
  assert.equal(clearPrivateFields(hiddenOnly).active, '');
  assert.equal(getActiveBrand(), null);
});

test('片头片尾不重叠，不改主轨、独立字幕和锁定轨，复制素材用导入后路径', () => {
  const copy = structuredClone(project);
  const b = { ...first, music: '/src/audio.m4a', logo: '/src/store.png', color: '#d0e4fa', font: 'Sample' };
  const assets = [
    { kind: 'image', path: '/assets/store.png', from: b.logo },
    { kind: 'audio', path: '/assets/audio.m4a', from: b.music, duration: 8000000 },
  ] as MediaItem[];
  const ops = brandOps(project, b, assets);
  assert.deepEqual(project, copy);
  const clips = ops.filter((op) => op.op === 'add_clip').map((op) => op.clip);
  assert.deepEqual(clips.map((c) => [c.start, c.src_out]), [[0, 1250000], [1250000, 1250000], [0, 2500000], [0, 2500000]]);
  assert.equal(clips[0].source.text, 'Store A\nWelcome');
  assert.equal(clips[1].source.text, 'Visit\nOffice');
  assert.equal(clips[2].source.path, '/assets/store.png');
  assert.equal(clips[3].source.path, '/assets/audio.m4a');
  const styles = ops.filter((op) => op.op === 'set_track');
  assert.equal(styles.length, 1);
  assert.equal(styles[0].track, 'cap');
  assert.equal(styles[0].value.size, 42);
  assert.equal(styles[0].value.font, b.font);
  assert.equal(styles[0].value.fill.solid, b.color);
  assert.ok(!JSON.stringify(ops).includes('Line A'));
  assert.deepEqual(ops.filter((op) => op.op === 'add_track').map((op) => op.kind), ['text', 'video', 'audio']);
  const shortMusic = brandOps(project, b, [assets[0]!, { ...assets[1]!, duration: 500000 }]);
  assert.equal(shortMusic.find((op) => op.op === 'add_clip' && op.clip.source.type === 'audio')!.clip.src_out, 500000);
});

test('越过片尾的字幕不延长成片，片尾、标志、配乐按变速后的时长收尾', () => {
  const s = 1_000_000;
  const draft = structuredClone(project);
  const video = draft.tracks[0]!.clips[0]!;
  video.src_out = 16_117_265;
  video.len = 10 * s;
  video.speed = { curve: [[0, 1], [1, 3]] };
  draft.tracks[1]!.clips.push({ id: 'late', source: { type: 'cue', text: 'Keep' }, start: 15 * s, src_out: 10 * s });
  const original = structuredClone(draft);
  const profile = { ...first, logo: '/store.png', music: '/sound.mp3' };
  const assets = [{ kind: 'image', path: profile.logo }, { kind: 'audio', path: profile.music, duration: 60 * s }] as MediaItem[];
  const ops = brandOps(draft, profile, assets);
  const clips = ops.filter((op) => op.op === 'add_clip').map((op) => op.clip);
  assert.deepEqual(clips.map((c) => [c.start, c.src_out]), [[0, 3 * s], [7 * s, 3 * s], [0, 10 * s], [0, 10 * s]]);
  assert.deepEqual(draft, original);
  assert.ok(ops.every((op) => ['add_clip', 'add_track', 'set_track'].includes(op.op)));
  assert.ok(ops.filter((op) => op.op === 'set_track').every((op) => op.path === '/caption_style/text'));
  delete video.len;
  video.src_out = 20 * s;
  video.speed = { constant: 2 };
  assert.equal(brandOps(draft, first, []).filter((op) => op.op === 'add_clip')[1]!.clip.start, 7 * s);
  assert.throws(() => brandOps({ ...draft, tracks: [draft.tracks[1]!] }, first, []));
});

test('拒绝远程地址、相对路径、缺失或错误类型的素材、空时间线及重复套用', () => {
  for (const path of ['data:image/a.png', '//server/a.jpg', 'https://example.com/a.png', 'a.png', '/a/../b.png', '/b.mp3', '/a.png\n']) {
    assert.equal(brandFile('logo', path), false, path);
  }
  assert.equal(brandFile('logo', '/assets/a.JPG'), true);
  assert.throws(() => brandOps(project, { ...first, logo: '/assets/logo.jpg' }, []));
  assert.throws(() => brandOps(project, { ...first, music: '/assets/music.mp3' }, [{ kind: 'video', path: '/assets/music.mp3' } as MediaItem]));
  assert.throws(() => brandOps({ ...project, tracks: [] }, first, []));
  for (const id of ['yx-brand-title', 'yx-brand-shop', 'yx-brand-logo', 'yx-brand-bed']) {
    assert.throws(() => brandOps({ ...project, tracks: [{ ...project.tracks[0]!, id }] }, first, []));
  }
  assert.doesNotThrow(() => brandOps({ ...project, tracks: [{ ...project.tracks[0]!, id: 'shop' }] }, first, []));
});

test('品牌资料存进软件设置文件：旧网页存储的资料迁过去不丢，换了存储也能从设置找回，写设置失败时本机新资料优先', async (ctx) => {
  const { values } = isolatedBrands(ctx);
  const store: { ui: Record<string, unknown> } = { ui: {} };
  let failWrites = false;
  const call = (async (name: string, args?: { patch?: { ui: Record<string, unknown> } }) => {
    if (name === 'settings_get') return structuredClone(store);
    if (failWrites) throw new Error('disk');
    Object.assign(store.ui, args!.patch!.ui);
  }) as unknown as typeof import('../api/index.ts').call;
  const tick = () => new Promise((r) => setTimeout(r, 0));
  const one = saveBrand(readBrands()!, first);
  const legacy = [...values.values()][0]!;
  await loadBrands(call);
  await tick();
  assert.equal(store.ui.brandLibrary, legacy);
  assert.equal(getActiveBrand()?.company, 'Store A');
  assert.equal(brandShopName(), 'Store A');
  assert.equal(values.get([...values.keys()][0]!), legacy);
  const second = { ...newBrand(), company: 'Store B' };
  saveBrand(one, second);
  await tick();
  assert.equal(JSON.parse(store.ui.brandLibrary as string).profiles.length, 2);
  values.clear();
  assert.equal(getActiveBrand(), null);
  await loadBrands(call);
  assert.equal(getActiveBrand()?.company, 'Store B');
  failWrites = true;
  saveBrand(readBrands()!, { ...first, company: 'Store C' });
  await tick();
  failWrites = false;
  await loadBrands(call);
  await tick();
  assert.equal(getActiveBrand()?.company, 'Store C');
  assert.equal(JSON.parse(store.ui.brandLibrary as string).profiles.find((p: { company: string }) => p.company === 'Store C')?.company, 'Store C');
});
