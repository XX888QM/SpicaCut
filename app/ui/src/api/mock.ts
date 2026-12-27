import { clampMarks } from '../material/marks.ts';
import type { AgentEvent, AiClient, Changed, ChatLine, Clip, Commands, EventMap, ExportJob, Fav, Folders, MediaItem, ModelPack, Op, Project, ProjectInfo, Settings, TrashedProject } from './types';

const car = new URL('./mock-media/t7.jpg', import.meta.url).href;
const showroom = new URL('./mock-media/t8.jpg', import.meta.url).href;
const offer = new URL('./mock-media/t5.jpg', import.meta.url).href;
const price = new URL('./mock-media/t6.jpg', import.meta.url).href;
const T = [car, showroom, offer, price, offer, price, car, showroom];
const CLIPS = [new URL('./mock-media/clip1.mp4', import.meta.url).href, new URL('./mock-media/clip2.mp4', import.meta.url).href];
const MUSIC = new URL('./mock-media/music1.mp3', import.meta.url).href;
const S = 1_000_000, MB = 1024 * 1024, H = 3600_000, D = 24 * H;
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
const now = Date.now();
let seq = 100;
const uid = (p: string) => `${p}${++seq}`;
const clone = <V>(v: V): V => structuredClone(v);
const fail = (code: string, message: string) => { throw { code, message }; };

const subs = new Map<string, Set<(p: never) => void>>();
function emit<K extends keyof EventMap>(event: K, payload: EventMap[K]) { subs.get(event)?.forEach((cb) => cb(payload as never)); }

const info = (id: string, name: string, cover: string | null, sec: number, modified: number, created: number, w = 1080, h = 1920): ProjectInfo =>
  ({ id, name, dir: `~/Movies/云鑫剪辑RS/Projects/${id}`, cover, duration: sec * S, modifiedAt: modified, createdAt: created, width: w, height: h });
let projects: ProjectInfo[] = [
  info('d1', '门店口播', T[0]!, 22, now - 20 * 60_000, now - 3 * D),
  info('d2', '双十二活动', T[4]!, 15, now - D - 2 * H, now - 4 * D),
  info('d3', '汉兰达租车', T[6]!, 28, now - 2 * D, now - 6 * D),
  info('d4', '口播测试', T[2]!, 41, now - 3 * D, now - 7 * D),
  info('d5', '未命名草稿 2', null, 0, now - 5 * D, now - 5 * D, 1920, 1080),
];
let trash: TrashedProject[] = [{ ...info('d0', '旧的口播', T[3]!, 18, now - 9 * D, now - 12 * D), deletedAt: now - 2 * D, size: 240 * MB }];

interface Open { project: Project; revision: number; undo: Project[]; redo: Project[]; media: MediaItem[]; chat: ChatLine[]; busy: { stop: boolean } | null }
const opened = new Map<string, Open>();

function seedProject(p: ProjectInfo): Project {
  const has = (p.duration ?? 0) > 0;
  const v = (id: string, name: string, start: number, len: number): Clip => ({ id, name, start: start * S, src_in: 0, src_out: len * S, source: { type: 'video', path: CLIPS[0]!, duration: 41 * S } });
  return {
    version: 1, name: p.name,
    stage: { width: p.width ?? 1080, height: p.height ?? 1920, fps: { num: 30, den: 1 } },
    settings: { magnet: true, linkage: true },
    tracks: has ? [
      { id: 't1', kind: 'video', name: '主轨', main: true, clips: [v('c1', '口播原片', 0, 3.4), v('c2', '口播原片', 3.4, 4.2), v('c3', '口播原片', 7.6, 2.9), v('c4', '口播原片', 10.5, 4.3), v('c5', '口播原片', 14.8, 7.2)] },
      { id: 't2', kind: 'audio', name: '', clips: [{ id: 'c6', name: '提示音', start: 0, src_in: 0, src_out: 22 * S, source: { type: 'audio', path: MUSIC, duration: 60 * S } }] },
      { id: 't3', kind: 'text', name: '', clips: [{ id: 'c7', name: '租车省钱看这里', start: 0, src_in: 0, src_out: 4 * S, source: { type: 'text', text: '租车省钱看这里' } }] },
      { id: 't4', kind: 'caption', name: '', clips: ['大家好，我是星河租车的小李', '今天给大家介绍一下怎么租车最划算', '第一个办法', '提前三天预定'].map((text, i): Clip => ({ id: `q${i}`, start: i * 3 * S, src_in: 0, src_out: 2.8 * S, source: { type: 'cue', text } })) },
    ] : [{ id: 't1', kind: 'video', name: '主轨', main: true, clips: [] }],
  };
}

function openOf(id: string): Open {
  let o = opened.get(id);
  if (o) return o;
  const p = projects.find((x) => x.id === id) ?? fail('not_found', '这个草稿找不到了，可能已经删了');
  o = {
    project: seedProject(p as ProjectInfo), revision: 0, undo: [], redo: [], chat: [], busy: null,
    media: (p as ProjectInfo).duration ? [
      { path: CLIPS[0]!, name: '口播原片', kind: 'video', duration: 41 * S, width: 1080, height: 1920, fps: 30, hasAudio: true, size: 82 * MB, addedAt: now - 3 * D },
      { path: T[1]!, name: '门头照', kind: 'image', width: 1080, height: 1920, hasAudio: false, size: 2 * MB, addedAt: now - 3 * D },
      { path: CLIPS[1]!, name: '活动现场', kind: 'video', duration: 12.4 * S, width: 1080, height: 1920, fps: 30, hasAudio: true, size: 24 * MB, addedAt: now - 2 * D },
      { path: CLIPS[0]!.replace('clip1', 'clip1#2'), name: '车内实拍', kind: 'video', duration: 8_200_000, width: 1080, height: 1920, fps: 30, hasAudio: true, size: 16 * MB, addedAt: now - 2 * D },
      { path: MUSIC, name: '店里录的旁白', kind: 'audio', duration: 4 * S, hasAudio: true, size: 1 * MB, addedAt: now - D },
    ] : [],
  };
  opened.set(id, o);
  return o;
}

function changed(id: string, o: Open, by: Changed['by'], created: string[] = []): Changed {
  const c: Changed = { id, revision: o.revision, project: clone(o.project), created, canUndo: o.undo.length > 0, undoStep: by === 'ui' && o.undo.length > 0, canRedo: o.redo.length > 0, by };
  if (by !== 'open') emit('project:changed', c);
  return c;
}

function applyOps(p: Project, ops: Op[], created: string[]) {
  const track = (id: unknown) => p.tracks.find((t) => t.id === id) ?? fail('not_found', `没有这条轨道：${String(id)}`);
  for (const op of ops) {
    if (op.op === 'add_track') { const id = (op.id as string) || uid('t'); p.tracks.push({ id, kind: op.kind as never, name: '', clips: [] }); created.push(id); }
    else if (op.op === 'add_clip' || op.op === 'insert_clip') {
      const t = track(op.track) as Project['tracks'][number];
      const clip = { ...(op.clip as Clip) };
      clip.id ||= uid('c');
      if (op.op === 'insert_clip') {
        const at = op.at as number, len = clip.src_out - (clip.src_in ?? 0);
        t.clips.forEach((c) => { if (c.start >= at) c.start += len; });
        clip.start = at;
      }
      t.clips.push(clip); t.clips.sort((a, b) => a.start - b.start); created.push(clip.id);
    } else if (op.op === 'edit_cue') {
      const t = p.tracks.find((x) => x.clips.some((c) => c.id === op.clip));
      const q = t?.clips.find((c) => c.id === op.clip)?.source;
      if (!q || q.type !== 'cue' || t?.locked) return fail('invalid', 'Cannot edit caption');
      for (const key of ['text', 'words', 'second']) if (op[key] !== undefined) q[key] = op[key];
      if (q.second === '') delete q.second;
    } else if (op.op === 'set_track' && op.path === '/caption_style') {
      const t = track(op.track);
      if (t.locked) return fail('invalid', 'Cannot edit a locked track');
      t.caption_style = op.value;
    } else if (op.op === 'set') {
      const c = p.tracks.flatMap((t) => t.clips).find((x) => x.id === op.clip) ?? fail('not_found', '片段找不到了');
      const keys = String(op.path).split('/').filter(Boolean);
      let at = c as Record<string, unknown>;
      keys.slice(0, -1).forEach((k) => { at = (at[k] ??= {}) as Record<string, unknown>; });
      at[keys.at(-1)!] = op.value;
    } else if (op.op === 'set_project' && op.path === '/name') p.name = String(op.value);
  }
}

const packs: ModelPack[] = [
  { id: 'asr-local', name: '语音识别', description: '把说的话变成字幕，不联网也能用', kind: 'model', features: ['智能字幕', '剪口播'], license: 'Apache-2.0', status: 'installed', downloadSize: 620 * MB, sizeOnDisk: 1100 * MB, version: '1', noUrl: false, files: [] },
  { id: 'vad', name: '找停顿', description: '找出说话中间的空白，剪口播用', kind: 'model', features: ['剪口播'], license: 'MIT', status: 'installed', downloadSize: 2 * MB, sizeOnDisk: 2 * MB, version: '1', noUrl: false, files: [] },
  { id: 'vocal-split', name: '人声分离', description: '把人声和背景音乐分开', kind: 'model', features: ['人声分离', '去掉背景音乐'], license: 'MIT', status: 'missing', downloadSize: 180 * MB, sizeOnDisk: 0, noUrl: false, files: [] },
  { id: 'face', name: '人脸打码', description: '自动找到人脸，跟着打码', kind: 'model', features: ['打码'], license: 'MIT', status: 'outdated', downloadSize: 24 * MB, sizeOnDisk: 22 * MB, version: '1', latest: '2', noUrl: false, files: [] },
  { id: 'fonts-cn', name: '中文字体包', description: '花字、标题用的 30 款免费可商用字体', kind: 'font', features: ['花字', '文字模板'], license: 'OFL-1.1', status: 'missing', downloadSize: 310 * MB, sizeOnDisk: 0, noUrl: false, files: [] },
  { id: 'face-mesh', name: '人脸关键点模型（478 点）', description: '美颜的眼睛、嘴唇、牙齿要它', kind: 'model', features: ['face-mesh'], license: 'Apache-2.0', status: 'missing', downloadSize: 5 * MB, sizeOnDisk: 0, noUrl: true,
    files: [{ name: 'face_mesh_478.onnx', size: 5 * MB, optional: false, noUrl: true, installed: false }, { name: 'LICENSE.txt', size: 12000, optional: false, noUrl: true, installed: false }] },
];
const downloading = new Set<string>();

let settings: Settings = { ai: { provider: 'custom', thinking: false, vision: false, keys: {} }, export: { codec: 'h264', quality: 'normal' }, preview: { keepPitch: true, scrubAudio: true, proxyOn: true, proxySize: 540, finePreview: true }, shop: { name: '星河租车' }, storage: { autoEmptyBin: false }, media: { copyOnImport: false }, ui: {} };
const mask = (k: string) => (k.length > 8 ? `${k.slice(0, 3)}…${k.slice(-4)}` : '••••');
function merge(into: Record<string, unknown>, patch: Record<string, unknown>) {
  for (const [k, v] of Object.entries(patch)) {
    if (v === null) delete into[k];
    else if (typeof v === 'object' && !Array.isArray(v)) merge((into[k] ??= {}) as Record<string, unknown>, v as Record<string, unknown>);
    else into[k] = v;
  }
}

const launcher = '/Applications/帧穗 SpicaCut.app/Contents/MacOS/yunxin-mcp';
const config = JSON.stringify({ mcpServers: { 'yunxin-jianji': { command: launcher, args: [] } } }, null, 2);
const clients: AiClient[] = [{ id: 'stdio', name: 'MCP', note: '', detected: false, connected: null, how: [], hand: '', config, file: '' }];
let aiFolders: string[] = [];

async function fakeAgent(id: string, o: Open) {
  const busy = { stop: false };
  o.busy = busy;
  const send = (event: AgentEvent) => emit('ai:event', { id, event });
  let said = '';
  const say = async (s: string) => { for (const ch of s) { if (busy.stop) return false; said += ch; send({ type: 'text', text: ch }); await wait(16); } return true; };
  const tool = async (tid: string, name: string, args: unknown, result: string) => {
    if (busy.stop) return false;
    send({ type: 'tool_start', id: tid, name }); await wait(300);
    send({ type: 'tool_call', id: tid, name, args }); await wait(800);
    if (busy.stop) return false;
    send({ type: 'tool_result', id: tid, name, ok: true, text: result });
    return true;
  };
  const ok = (await say('好的，我先听一遍口播，找出口误和停顿。'))
    && (await tool('k1', 'jianji_transcript', { clip: 'c1' }, '一共 38 句，412 个字'))
    && (await tool('k2', 'jianji_timeline', { ops: [{ op: 'cut_range', start: 1_000_000, end: 1_800_000 }, { op: 'cut_range', start: 5_000_000, end: 5_400_000 }, { op: 'split', clip: 'c1', at: 9_000_000 }], notes: ['口误', '停顿太长', ''] }, '剪了 6 处口误、11 段停顿，短了 7.4 秒'))
    && (await say('\n\n剪好了：片子从 41 秒变成 33.6 秒。不满意点顶上的“撤销”就能退回去。要不要再配上字幕？'));
  o.chat.push({ role: 'assistant', text: said });
  o.busy = null;
  send({ type: 'done', reason: ok ? 'finished' : 'cancelled', steps: 2 });
}

const extraOut = (name: string | undefined, ext: string, path?: string) => path ?? `~/Movies/云鑫剪辑RS/导出/${name ?? '片子'}.${ext}`;
const nameOf = (id: string) => projects.find((x) => x.id === id)?.name;

type Handlers = { [K in keyof Commands]: (a: Commands[K][0]) => Commands[K][1] | Promise<Commands[K][1]> };
const handlers: Handlers = {
  app_info: () => ({ name: '帧穗 SpicaCut', version: '0.6.12', edition: 'self', dataDir: '~/Library/Application Support/com.yunxinzc.jianji.rs', projectsDir: '~/Movies/云鑫剪辑RS/Projects', exportsDir: settings.export.dir ?? '~/Movies/云鑫剪辑RS/导出', modules: { core: 'ready', media: 'ready', export: 'stub', models: 'ready', ai: 'ready', preview: 'stub', mcp: 'ready' } }),
  app_take_links: () => [],
  voice_change_voices: () => [],
  voice_change_make: () => { throw { code: 'not_ready', message: 'Offline' }; },
  voice_change_use: () => { throw { code: 'not_ready', message: 'Offline' }; },
  app_reveal: () => {},
  app_play: () => {},
  app_open_url: () => {},
  dialog_pick_media: async () => { await wait(200); return ['/Users/me/Desktop/新拍的.mp4']; },
  dialog_pick_save: ({ name }) => `~/Movies/云鑫剪辑RS/导出/${name}`,
  dialog_pick_folder: () => '~/Desktop',

  media_shelf: () => ({ entries: projects.flatMap((d) => openOf(d.id).media.map((m) => ({ ...m, missing: false, duplicate: false, drafts: [d.id], usedBy: [d.id] }))).filter((m, i, all) => all.findIndex((x) => x.path === m.path) === i), warnings: [] }),
  media_trial: () => T[0]!,
  media_audition: ({ times }) => times.map(() => T[0]!),
  media_audition_cancel: () => {},
  broll_probe: ({ paths }) => paths.map((path): MediaItem => {
    const image = /\.(png|jpe?g|webp|heic|bmp)$/i.test(path);
    return { path, name: path.split('/').pop()!, kind: image ? 'image' : 'video', duration: image ? undefined : 9 * S,
      hasAudio: !image, size: 2 * MB, width: 1920, height: 1080, addedAt: now };
  }),
  preflight_verify: () => {},
  preflight_output: () => ({ issues: [{ kind: 'unavailable', at: 0 }], samples: 0, visionSamples: 0, fps: 30, aspect: 16 / 9 }),
  preflight_scan: () => ({ issues: [{kind: 'unavailable', at: 0}], samples: 0 }),
  preflight_cancel: () => {},
  brand_voices: () => [],
  batch_folder: () => [],
  highlight_listen: () => ({ lines: [], data: { state: 'missing' } }),
  batch_preview: () => '',
  batch_create: () => fail('not_ready', '请在桌面软件里生成视频'),
  highlight_create: () => fail('not_ready', '请在桌面软件里生成短片'),
  platform_version: () => fail('not_ready', '请在桌面软件里生成多平台版本'),
  platform_cancel: () => {},
  storage_info: () => ({ projectsDir: projects[0]?.dir.replace(/\/[^/]+$/, '') ?? '', free: 500 * MB, total: 4096 * MB, drafts: projects.map(({ id, name }) => ({ id, name, size: MB })), trash: trash.reduce((s, d) => s + d.size, 0) }),
  storage_move: ({ home }) => {
    const projectsDir = home + '/Projects';
    projects.forEach((d) => { d.dir = projectsDir + '/' + d.id; });
    return { projectsDir, drafts: projects.length + trash.length, bytes: projects.length * MB, left: [] };
  },
  project_list: (arg) => clone(projects.filter(p => !p.temporary || p.id === arg?.editing)).sort((a, b) => b.modifiedAt - a.modifiedAt),
  project_cover: ({ id, modifiedAt }) => projects.find(p => p.id === id && (modifiedAt === undefined || p.modifiedAt === modifiedAt))?.cover ?? null,
  project_finish_start: ({ id }) => {
    if (projects.some(p => p.id === id && p.temporary)) {
      projects = projects.filter(p => p.id !== id);
      opened.delete(id);
    }
  },
  project_retry_save: () => {},
  project_create: ({ name, temporary }) => {
    const n = projects.filter((p) => p.name.startsWith('未命名草稿')).length;
    const p = info(uid('d'), name || `未命名草稿 ${n + 1}`, null, 0, Date.now(), Date.now());
    p.duration = undefined;
    p.temporary = temporary && !name;
    projects = [p, ...projects];
    return clone(p);
  },
  project_open: ({ id }) => changed(id, openOf(id), 'open'),
  project_snapshot: ({ id }) => changed(id, openOf(id), 'open'),
  project_close: () => {},
  project_rename: ({ id, name }) => {
    const p = projects.find((x) => x.id === id) ?? fail('not_found', '这个草稿找不到了');
    Object.assign(p as ProjectInfo, { name, modifiedAt: Date.now(), temporary: false });
    const o = opened.get(id);
    if (o) o.project.name = name;
    return clone(p as ProjectInfo);
  },
  project_delete: ({ id }) => {
    const p = projects.find((x) => x.id === id);
    if (!p) return;
    projects = projects.filter((x) => x.id !== id);
    trash = [{ ...p, deletedAt: Date.now(), size: 30 * MB }, ...trash];
  },
  project_trash_list: () => clone(trash),
  project_purge: ({ ids }) => {
    const gone = trash.filter((x) => ids.includes(x.id));
    if (gone.length !== ids.length) fail('not_found', '最近删除里没有这个草稿');
    trash = trash.filter((x) => !ids.includes(x.id));
    return { freed: gone.reduce((n, x) => n + x.size, 0), deleted: gone.map((x) => x.name), kept: [] };
  },
  project_trash_empty: () => { const gone = trash; trash = []; return { freed: gone.reduce((n, x) => n + x.size, 0), deleted: gone.map((x) => x.name), kept: [] }; },
  project_restore: ({ id }) => {
    const t = trash.find((x) => x.id === id) ?? fail('not_found', '回收站里没有这个草稿');
    trash = trash.filter((x) => x.id !== id);
    const { deletedAt: _, size: _s, ...p } = t as TrashedProject;
    projects = [p, ...projects];
    return clone(p);
  },

  media_import: async ({ id, paths }) => {
    await wait(300);
    const items = paths.map((path, i): MediaItem => ({ path: CLIPS[i % 2]!, name: path.split('/').pop()!.replace(/\.[^.]+$/, ''), kind: 'video', duration: 9.6 * S, width: 1080, height: 1920, fps: 30, hasAudio: true, size: 18 * MB, addedAt: Date.now() }));
    openOf(id).media.unshift(...items);
    if (items.length) {
      projects.find(p => p.id === id)!.temporary = false;
      emit('media:imported', { id });
    }
    return items;
  },
  media_shots: () => [],
  media_list: ({ id }) => clone(openOf(id).media),
  media_remove: ({ id, path }) => { const o = openOf(id); o.media = o.media.filter((m) => m.path !== path); },
  media_marks: ({ id, path, markIn, markOut }) => {
    const m = openOf(id).media.find((x) => x.path === path);
    if (!m) throw { code: 'not_found', message: '素材栏里没有这个文件：' + path };
    const { from, to } = clampMarks({ from: markIn ?? null, to: markOut ?? null }, m.kind === 'image' ? 0 : m.duration ?? 0);
    m.markIn = from ?? undefined; m.markOut = to ?? undefined;
    return clone(m);
  },
  media_missing: () => [],
  media_relink: () => ({ found: [], still: [] }),
  media_thumbs: ({ path }) => ({ path: path.includes('clip2') ? T[4]! : path.endsWith('.jpg') ? path : path.includes('#2') ? T[7]! : T[0]!, thumbW: 240, thumbH: 426, times: [0] }),
  media_waveform: () => ({ peaks: Array.from({ length: 200 }, (_, i) => { const v = Math.round(Math.abs(Math.sin(i / 3)) * 20000); return [-v, v]; }), perSec: 50 }),

  edit_apply: ({ id, ops, expectedRevision }) => {
    const o = openOf(id), next = clone(o.project), created: string[] = [];
    if (expectedRevision != null && expectedRevision !== o.revision) fail('stale', '草稿已更改，请刷新预览后再应用');
    applyOps(next, ops, created);
    projects.find(p => p.id === id)!.temporary = false;
    o.undo.push(o.project); o.redo = []; o.project = next; o.revision++;
    return changed(id, o, 'ui', created);
  },
  edit_undo: ({ id, expectedRevision }) => {
    const o = openOf(id);
    if (expectedRevision != null && expectedRevision !== o.revision) fail('stale', '草稿已更改，不能撤销先前的操作');
    const back = o.undo.pop();
    if (back) { o.redo.push(o.project); o.project = back; o.revision++; }
    return changed(id, o, 'undo');
  },
  edit_redo: ({ id }) => {
    const o = openOf(id), fwd = o.redo.pop();
    if (fwd) { o.undo.push(o.project); o.project = fwd; o.revision++; }
    return changed(id, o, 'redo');
  },

  preview_attach: () => {},
  preview_seek: ({ id, at }) => emit('preview:state', { id, playing: false, at }),
  preview_play: () => {},
  preview_pause: () => {},

  export_start: ({ id, options }) => {
    const p = projects.find((x) => x.id === id);
    const job: ExportJob = { job: uid('job'), id, output: options.output ?? `~/Movies/云鑫剪辑RS/导出/${p?.name ?? '片子'}.mp4`, kind: 'video', state: 'running', progress: 0 };
    job.createdAt = Date.now();
    jobOptions.set(job.job, clone(options));
    jobs.set(job.job, job);
    const tick = setInterval(() => {
      if (job.state !== 'running') { clearInterval(tick); emit('export:progress', { ...job }); emit('export:finished', { ...job }); return; }
      job.progress = Math.min(1, job.progress + 0.06);
      job.etaSec = Math.round((1 - job.progress) * 10); job.fps = 142;
      if (job.progress >= 1) { job.state = 'done'; clearInterval(tick); emit('export:progress', { ...job }); emit('export:finished', { ...job }); return; }
      emit('export:progress', { ...job });
    }, 250);
    return { ...job };
  },
  export_subtitles: ({ id, format, path }) => {
    if (format !== 'srt' && format !== 'vtt' && format !== 'txt') fail('invalid', '字幕只能存成 SRT、VTT 或 TXT');
    if (!(openOf(id).project.tracks.some((t) => t.kind === 'caption' && t.clips.length))) fail('invalid', '这条片子还没有字幕，先加字幕再导出');
    return extraOut(nameOf(id), format, path);
  },
  export_gif: ({ id, from_us, to_us, path }) => {
    if (!(to_us > from_us)) fail('invalid', '选中的范围不对');
    if (to_us - from_us > 300 * S) fail('invalid', 'GIF 最长 300 秒，长的导成视频');
    return background(id, 'gif', extraOut(nameOf(id), 'gif', path));
  },
  export_audio_stems: ({ id, format, folder }) => ['人声', '配乐'].map((kind) => background(id, 'audio', extraOut(nameOf(id) + ' - ' + kind, format, folder ? `${folder}/${kind}.${format}` : undefined))),
  export_audio: ({ id, format, path }) => {
    if (!['m4a', 'mp3', 'wav'].includes(format)) fail('invalid', '声音只能存成 M4A、MP3 或 WAV');
    return background(id, 'audio', extraOut(nameOf(id), format, path));
  },
  export_premiere: ({ id, path }) => editorProject(id, path, 'xml'),
  export_fcpxml: ({ id, path }) => editorProject(id, path, 'fcpxml'),
  export_otio: ({ id, path }) => editorProject(id, path, 'otio'),
  export_slides: () => fail('not_ready', '浏览器里不能导出画面，到软件里试'),
  dialog_pick_doc: () => null,
  docs_import: () => fail('not_ready', '浏览器里不能导入 PDF / PPT，到软件里试'),
  export_jianying: ({ id, path }) => ({ folder: path ?? `~/Movies/云鑫剪辑RS/导出/${nameOf(id) ?? '片子'}-剪映草稿`, left_out: ['有 1 处打码没带过去，导进去后要重新打码', '2 个贴纸动画没带过去'], changed: ['“柔光”滤镜换成了最接近的一个'] }),
  app_check_update: () => ({ checked: false, current: '0.6.12', newer: false }),
  old_drafts_list: () => [
    { path: '~/Movies/云鑫剪辑/Projects/p1731000000000', name: '去年的门店口播', modifiedAt: now - 30 * D, duration: 36 * S },
    { path: '~/Movies/云鑫剪辑/Projects/p1731100000000', name: '国庆活动', modifiedAt: now - 60 * D, duration: 22 * S },
  ],
  old_draft_import: ({ path }) => {
    if (!path.includes('/Projects/')) fail('not_found', '这个草稿文件夹打不开');
    const p = info(uid('d'), '去年的门店口播（旧）', T[2]!, 36, Date.now(), Date.now());
    projects = [p, ...projects];
    return { id: p.id, name: p.name, notCarried: ['片段「c3」：贴纸动画没带过来'], changed: ['“柔光”滤镜换成了最接近的一个'], report: '导入报告' };
  },
  project_duplicate: ({ id }) => {
    const p = projects.find((x) => x.id === id) ?? fail('not_found', '这个草稿找不到了，可能已经删了');
    const c = { ...(p as ProjectInfo), id: uid('d'), name: `${(p as ProjectInfo).name} 副本`, modifiedAt: Date.now(), createdAt: Date.now() };
    projects = [c, ...projects];
    return clone(c);
  },
  history_list: () => [],
  history_peek: () => fail('not_ready', '浏览器里没有历史版本'),
  history_recover: () => fail('not_ready', 'Offline'),
  history_restore: () => fail('not_ready', '浏览器里没有历史版本'),
  history_snapshot: () => fail('not_ready', '浏览器里没有历史版本'),
  export_retry: ({ job, folder }) => {
    const prev = jobs.get(job), options = jobOptions.get(job);
    if (!prev?.retryable || !options) return fail('invalid', '当前任务无法重试');
    prev.retryable = false;
    return handlers.export_start({id: prev.id, options: folder ? {...options, output: folder + '/' + prev.output.split('/').pop()} : options});
  },
  export_cancel: ({ job }) => {
    const j = jobs.get(job);
    if (j?.state === 'running') { j.state = 'cancelled'; j.retryable = jobOptions.has(job); }
  },
  export_jobs: () => [...jobs.values()].map((j) => ({ ...j })),

  models_list: () => clone(packs),
  models_download: ({ id }) => {
    const p = packs.find((x) => x.id === id) ?? fail('not_found', '没有这个包');
    if (downloading.has(id)) return;
    downloading.add(id);
    let got = 0;
    const pack = p as ModelPack;
    const tick = setInterval(() => {
      const total = pack.downloadSize;
      if (!downloading.has(id)) { clearInterval(tick); pack.job = undefined; emit('model:progress', { id, phase: 'cancelled', downloaded: got, total, speedBps: 0, etaSec: null }); return; }
      got = Math.min(total, got + total / 16);
      const done = got >= total;
      const prog = { id, phase: done ? 'done' : got > total * 0.9 ? 'verifying' : 'downloading', downloaded: got, total, speedBps: 8.4 * MB, etaSec: Math.round((total - got) / (8.4 * MB)) } as const;
      pack.job = done ? undefined : { ...prog };
      if (done) { clearInterval(tick); downloading.delete(id); pack.status = 'installed'; pack.sizeOnDisk = total * 1.6; pack.version = pack.latest ?? '1'; }
      emit('model:progress', { ...prog });
    }, 300);
  },
  models_cancel: ({ id }) => { downloading.delete(id); },
  models_remove: ({ id }) => { const p = packs.find((x) => x.id === id); if (p) { p.status = 'missing'; p.sizeOnDisk = 0; } },
  models_missing: ({ feature }) => packs.filter((p) => p.status === 'missing' && p.features.includes(feature)).map((p) => p.id),
  models_install_file: ({ id }) => { const p = packs.find((x) => x.id === id) ?? fail('not_found', '没有这个包'); p.status = 'installed'; p.sizeOnDisk = p.downloadSize; p.files = p.files.map((f) => ({ ...f, installed: true })); },
  models_locate: () => [],
  dialog_pick_files: () => [],

  ai_chat_send: ({ id, text }) => {
    const o = openOf(id);
    if (o.busy) fail('busy', 'AI 还在忙上一句，等它说完或者先点“停”');
    o.chat.push({ role: 'user', text });
    void fakeAgent(id, o);
  },
  mcp_activity: () => [],
  mep_status: () => ({ state: 'offline' }),
  mep_start: () => fail('not_ready', 'Offline'),
  mep_stop: () => {},
  ai_chat_task: () => null,
  ai_chat_control: () => fail('not_ready', 'Offline'),
  ai_chat_stop: ({ id }) => { const o = opened.get(id); if (o?.busy) o.busy.stop = true; },
  ai_chat_history: ({ id }) => clone(openOf(id).chat),
  ai_chat_running: ({ id }) => { const o = openOf(id); return { running: !!o.busy, seq: 0, history: clone(o.chat) }; },
  ai_chat_clear: ({ id }) => { openOf(id).chat = []; },

  settings_get: () => clone(settings),
  shell_set_lang: () => {},
  settings_set: ({ patch }) => {
    const prev = { ...settings.ai };
    const keys = { ...patch.ai?.keys } as Record<string, string | null>;
    for (const [k, v] of Object.entries(keys)) if (v) keys[k] = mask(v);
    merge(settings as unknown as Record<string, unknown>, clone(patch) as Record<string, unknown>);
    if (patch.ai?.keys) merge(settings.ai.keys as Record<string, unknown>, keys);
    if (settings.ai.baseUrl !== prev.baseUrl && !keys.custom) settings.ai.keys = {};
    if (settings.ai.baseUrl !== prev.baseUrl || settings.ai.model !== prev.model || !settings.ai.keys?.custom) settings.ai.vision = false;
    emit('settings:changed', clone(settings));
    return clone(settings);
  },

  ai_clients_list: () => ({ server: 'yunxin-jianji', launcher, ready: true, clients: clone(clients) }),
  ai_clients_connect: () => fail('not_ready', 'Manual configuration only'),
  ai_folders_list: () => clone(aiFolders),
  ai_folders_add: () => { const f = '~/Movies/拍的素材'; if (!aiFolders.includes(f)) aiFolders = [...aiFolders, f]; return clone(aiFolders); },
  ai_folders_remove: ({ path }) => { aiFolders = aiFolders.filter((f) => f !== path); return clone(aiFolders); },

  library_list: () => [],
  preview_keep_pitch: ({ on }) => { settings.preview!.keepPitch = on; },
  preview_scrub_audio: ({ on }) => { settings.preview!.scrubAudio = on; },
  preview_render: () => ({ available: false, state: 'idle', ready: 0, total: 0, hits: 0 }),
  app_diagnose: async () => { await wait(600); return '~/Desktop/SpicaCut-诊断包-1211.zip'; },
  feature_list: () => [],
  feature_run: ({ name, id, input }) => {
    const path = typeof input?.path === 'string' ? input.path : undefined;
    if (name === 'yunxin.export-jianying') return { lines: [], data: { folder: path ?? nameOf(id), left_out: [], changed: [] } };
    const ext = ({ 'yunxin.export-premiere': 'xml', 'yunxin.export-fcpxml': 'fcpxml', 'yunxin.export-otio': 'otio' } as Record<string, string>)[name];
    if (ext) return { lines: [], data: editorProject(id, path, ext) };
    return fail('not_ready', '浏览器里没有 engine，到软件里试');
  },
  feature_cancel: () => {},
  feature_running: () => null,
  ai_publish_copy: async () => { throw { code: 'inactive', message: '还没填 Key' }; },
  ai_find_typos: async () => ({ errors: [], skipped: 0 }),
  ai_test: async () => { await wait(400); return { ok: true, message: '测试接口连接成功' }; },
  fav_list: () => clone(favs),
  fav_set: ({ kind, item, on }) => {
    const key = kind === 'media' ? `media:${(item as MediaItem).path}` : `${kind}:${(item as { id: string }).id}`;
    favs = favs.filter((f) => f.key !== key);
    if (on) favs.unshift({ key, kind, item: clone(item), missing: false, addedAt: Date.now() });
    return clone(favs);
  },
  folder_list: () => clone(folders),
  folder_create: ({ name }) => { folders.folders.push({ id: uid('f'), name: name.trim(), createdAt: Date.now() }); return clone(folders); },
  folder_rename: ({ folder, name }) => { const f = folders.folders.find((x) => x.id === folder) ?? fail('not_found', '这个文件夹已经没有了'); f.name = name.trim(); return clone(folders); },
  folder_delete: ({ folder }) => {
    const n = Object.values(folders.placed).filter((f) => f === folder).length;
    if (n) fail('invalid', `里面还有 ${n} 个草稿，先把它们移出来再删`);
    folders.folders = folders.folders.filter((x) => x.id !== folder);
    return clone(folders);
  },
  folder_move: ({ ids, folder }) => { for (const id of ids) { if (folder) folders.placed[id] = folder; else delete folders.placed[id]; } return clone(folders); },
  pack_plan: () => fail('not_ready', '浏览器里不能打包，到软件里试'),
  pack_start: () => fail('not_ready', '浏览器里不能打包，到软件里试'),
  pack_cancel: () => {},
  pack_open: () => fail('not_ready', '浏览器里不能打开包，到软件里试'),
  dialog_pick_zip: () => null,
  cache_usage: () => [],
  cache_clear: () => fail('not_ready', '浏览器里没有缓存可清'),
};
let favs: Fav[] = [];
const folders: Folders = { folders: [], placed: {} };
const jobs = new Map<string, ExportJob>();
const jobOptions = new Map<string, Commands['export_start'][0]['options']>();
function editorProject(id: string, path: string | undefined, ext: string) {
  const file = path ?? `~/Movies/云鑫剪辑RS/导出/${nameOf(id) ?? '片子'}.${ext}`;
  return { file, subtitles: ext === 'fcpxml' ? null : file.replace(/\.[^.]+$/, '.srt'), left_out: ['人脸打码：那边没有打码，要重新打', '模板「门店开业」'], changed: ['字幕的花字换成了普通白字'] };
}
function background(id: string, kind: 'gif' | 'audio', output: string): string {
  const job: ExportJob = { job: uid('job'), id, output, kind, state: 'running', progress: 0 };
  jobs.set(job.job, job);
  const tick = setInterval(() => {
    if (job.state === 'running') { job.progress = Math.min(1, job.progress + 0.2); if (job.progress >= 1) job.state = 'done'; }
    emit('export:progress', { ...job });
    if (job.state !== 'running') { clearInterval(tick); emit('export:finished', { ...job }); }
  }, 250);
  return output;
}

export const mock = {
  emit,
  async call<K extends keyof Commands>(cmd: K, args: unknown): Promise<Commands[K][1]> {
    await wait(10);
    return (handlers[cmd] as (a: unknown) => Commands[K][1])(args);
  },
  on<K extends keyof EventMap>(event: K, cb: (p: EventMap[K]) => void) {
    const set = subs.get(event) ?? new Set();
    subs.set(event, set);
    set.add(cb as (p: never) => void);
    return () => { set.delete(cb as (p: never) => void); };
  },
};
