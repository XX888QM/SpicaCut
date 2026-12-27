import type { Op, Project } from '../types';
import { CLIP, CLIP_EFFECTS, EFFECT_PARAMS, ENUMS, FEATURES, KEYFRAMES, NOT_DRAWN, OPS, PROJECT, REFUSED, TRACK, type FeatureInput, type OpField, type Param, type Spec } from './contract.gen.ts';

type Scope = 'clip' | 'track' | 'project';
const SPECS: Record<Scope, Record<string, Spec[]>> = { clip: CLIP, track: TRACK, project: PROJECT };

const ptr = (o: unknown, path: string) => path.split('/').slice(1).reduce<unknown>((x, k) => (x == null ? undefined : (x as Record<string, unknown>)[k]), o);
function setPtr(o: Record<string, unknown>, path: string, v: unknown) {
  const ks = path.split('/').slice(1);
  let x = o;
  for (const k of ks.slice(0, -1)) { if (x[k] == null || typeof x[k] !== 'object') x[k] = {}; x = x[k] as Record<string, unknown>; }
  x[ks.at(-1)!] = v;
}
const isObj = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);
const isColor = (v: unknown) => typeof v === 'string' && /^#([0-9a-f]{3}|[0-9a-f]{6}|[0-9a-f]{8})$/i.test(v);
const TYPE: Record<string, (v: unknown) => boolean> = {
  num: (v) => typeof v === 'number' && Number.isFinite(v),
  int: (v) => Number.isInteger(v),
  bool: (v) => typeof v === 'boolean',
  str: (v) => typeof v === 'string',
  color: isColor,
  obj: isObj,
  arr: Array.isArray,
};

function lookup(specs: Record<string, Spec[]>, path: string): Spec[] | undefined {
  if (specs[path]) return specs[path];
  const g = path.split('/');
  return Object.entries(specs).find(([k]) => { const s = k.split('/'); return s.length === g.length && s.every((x, i) => x === '*' || x === g[i]); })?.[1];
}

function range(path: string, v: number, s: { min?: number; max?: number; min_ex?: boolean; max_ex?: boolean }): string | null {
  const lo = s.min === undefined || (s.min_ex ? v > s.min : v >= s.min - 1e-9);
  const hi = s.max === undefined || (s.max_ex ? v < s.max : v <= s.max + 1e-9);
  return lo && hi ? null : `${path} 要在 ${s.min ?? '…'}–${s.max ?? '…'} 之间，给的是 ${v}`;
}

function shape(path: string, v: unknown): string | null {
  if (path === '/meta') return isObj(v) && Object.values(v).every((x) => typeof x === 'string') ? null : '/meta 的值要是字符串';
  if (path === '/visual/fill') {
    if (isObj(v) && ((v.type === 'color' && isColor(v.color)) || v.type === 'blur' || v.type === 'cover')) return null;
    return `${path} 要写成 {type:"color",color} / {type:"blur"} / {type:"cover"}，给的是 ${JSON.stringify(v)}`;
  }
  if (/\/(fill|paint)$/.test(path)) {
    const ks = isObj(v) ? Object.keys(v) : [];
    if (ks.length === 1 && ks[0] === 'solid' && isColor((v as { solid: unknown }).solid)) return null;
    const l = ks.length === 1 && ks[0] === 'linear' ? (v as { linear: { angle?: unknown; stops?: unknown } }).linear : null;
    if (l && typeof l.angle === 'number' && Array.isArray(l.stops) && l.stops.every((s) => Array.isArray(s) && typeof s[0] === 'number' && s[0] >= 0 && s[0] <= 1 && isColor(s[1]))) return null;
    return `${path} 要写成 {solid: "#RRGGBB"} 或 {linear: {angle, stops}}，给的是 ${JSON.stringify(v)}`;
  }
  if (path === '/stage/background') {
    const b = (isObj(v) ? v : {}) as { type?: unknown; color?: unknown; amount?: unknown; path?: unknown };
    if (b.type === 'color' && isColor(b.color)) return null;
    if (b.type === 'blur' && typeof b.amount === 'number') return range(`${path}/amount`, b.amount, { min: 0.8, max: 1 });
    if (b.type === 'image' && typeof b.path === 'string') return null;
    return `${path} 要写成 {type:"color",color} / {type:"blur",amount} / {type:"image",path}，给的是 ${JSON.stringify(v)}`;
  }
  return null;
}

function param(path: string, v: unknown, p: Param | undefined, what: string): string | null {
  if (!p) return `${what}没有 ${path.split('/').pop()} 这个参数`;
  if (!TYPE[p.t]!(v)) return `${path} 要填 ${p.t}，给的是 ${JSON.stringify(v)}`;
  return range(path, v as number, p);
}

function lists(cur: unknown, path: string, value: unknown): string | null | undefined {
  const next = structuredClone(cur) as Record<string, unknown>;
  setPtr(next, path, value);
  if (path.startsWith('/visual/effects')) {
    const list = ptr(next, '/visual/effects');
    if (!Array.isArray(list)) return '/visual/effects 要整个写成数组';
    for (const e of list) {
      const name = isObj(e) ? String(e.name ?? '') : '', ps = CLIP_EFFECTS[name];
      if (!ps) return `画面不画「${name}」这个效果`;
      for (const [k, x] of Object.entries((e as { params?: Record<string, unknown> }).params ?? {})) { const bad = param(`/visual/effects/${name}/params/${k}`, x, ps[k], `「${name}」`); if (bad) return bad; }
    }
    return null;
  }
  if (path.startsWith('/source/params') && ptr(cur, '/source/type') === 'effect') {
    const ps = ptr(next, '/source/params');
    if (!isObj(ps)) return '/source/params 要写成对象';
    for (const [k, x] of Object.entries(ps)) { const bad = param(`/source/params/${k}`, x, EFFECT_PARAMS[k], '特效'); if (bad) return bad; }
    return null;
  }
  return undefined;
}

export function check(scope: Scope, cur: unknown, path: string, value: unknown): string | null {
  if (REFUSED[scope]!.some((r) => path === r || path.startsWith(`${r}/`))) return `${path} 不能直接改`;
  if (scope === 'project' && /^\/meta\/[^/]+$/.test(path)) return typeof value === 'string' ? null : `${path} 要填字符串`;
  const nd = NOT_DRAWN[scope]?.[path];
  if (nd && JSON.stringify(value) !== JSON.stringify(nd.default)) return `画面还不画 ${path}（${nd.why}），界面先别出这个控件`;
  const special = lists(cur, path, value);
  if (special !== undefined) return special;
  const specs = SPECS[scope];
  const list = lookup(specs, path);
  const kids = () => {
    for (const [k, x] of Array.isArray(value) ? value.map((x, i) => [String(i), x] as const) : isObj(value) ? Object.entries(value) : []) {
      if (x === undefined) continue;
      const bad = check(scope, cur, `${path}/${k}`, x);
      if (bad) return bad;
    }
    return null;
  };
  if (!list) {
    if (!Object.keys(specs).some((k) => k.startsWith(`${path}/`))) return `没有 ${path} 这个属性`;
    return isObj(value) ? kids() : `${path} 要整个写成对象`;
  }
  const s = list.find((x) => !x.when || x.when.is.includes(String(ptr(cur, x.when.at) ?? '')));
  if (!s) return `${String(ptr(cur, list[0]!.when!.at) ?? '')} 没有 ${path} 这个属性`;
  if (value === null) return s.null ? null : `${path} 不能是空的`;
  if (!TYPE[s.t]!(value)) return `${path} 要填 ${s.t}，给的是 ${JSON.stringify(value)}`;
  if (typeof value === 'number') { const bad = range(path, value, s); if (bad) return bad; }
  const names = s.values ?? (s.of ? ENUMS[s.of] : undefined);
  if (names && typeof value === 'string' && !names.includes(value)) return `${path} 没有「${value}」这一种`;
  if (path === '/visual/lut' && !/\.(cube|clf|ctf)$/i.test(value as string)) return `${path} 要是 .cube / .clf / .ctf 文件，给的是 ${value}`;
  if (s.required && isObj(value)) { const miss = s.required.filter((k) => value[k] === undefined); if (miss.length) return `${path} 要带上 ${miss.join('、')}`; }
  if (s.shape) return shape(path, value);
  return kids();
}

export function rangeOf(scope: Scope, cur: unknown, path: string): { t?: string; min?: number; max?: number } | undefined {
  const fx = /^\/visual\/effects\/(\d+)\/params\/(\w+)$/.exec(path);
  if (fx) return CLIP_EFFECTS[String(ptr(cur, `/visual/effects/${fx[1]}/name`) ?? '')]?.[fx[2]!];
  const sp = /^\/source\/params\/(\w+)$/.exec(path);
  if (sp && ptr(cur, '/source/type') === 'effect') return EFFECT_PARAMS[sp[1]!];
  const s = lookup(SPECS[scope], path)?.find((x) => !x.when || x.when.is.includes(String(ptr(cur, x.when.at) ?? '')));
  return s && { t: s.t, min: s.doc?.min ?? undefined, max: s.doc?.max ?? undefined };
}

function top(scope: Scope, cur: unknown, path: string, value: unknown): string | null {
  const s = lookup(SPECS[scope], path)?.[0];
  if (s?.under && ptr(cur, s.under) == null) {
    const req = lookup(SPECS[scope], s.under)?.[0]?.required ?? [];
    if (req.length) return `${s.under} 还没有，先整个加上（要有 ${req.join('、')}）再改 ${path}`;
  }
  return check(scope, cur, path, value);
}

const findClip = (p: Project, id: string) => p.tracks.flatMap((t) => t.clips).find((c) => c.id === id);

function opField(op: string, k: string, f: OpField, v: unknown): string | null {
  const at = `${op}.${k}`;
  const need = (ok: boolean, what: string) => (ok ? null : `${at} 要是${what}，给的是 ${JSON.stringify(v)}`);
  const objOk = (x: unknown) => isObj(x) && (f.required ?? []).every((r) => x[r] !== undefined);
  switch (f.type) {
    case 'id': return need(typeof v === 'string' && v !== '', ' id');
    case 'ids': return need(Array.isArray(v) && v.every((x) => typeof x === 'string' && x !== ''), ' id 的数组');
    case 'integer': return need(Number.isInteger(v), '整数');
    case 'number': return need(typeof v === 'number' && Number.isFinite(v), '数');
    case 'bool': return need(typeof v === 'boolean', ' true/false');
    case 'string': return need(typeof v === 'string', '字');
    case 'color': return need(isColor(v), '颜色');
    case 'enum': return need(f.values!.includes(v as string), `其中一种（${f.values!.join('、')}）`);
    case 'object': return need(objOk(v), `对象（要有 ${(f.required ?? []).join('、')}）`);
    case 'array': return need(Array.isArray(v) && v.every((x) => !isObj(x) || objOk(x)), `数组（每项要有 ${(f.required ?? []).join('、')}）`);
    default: return null;
  }
}
export function opShape(o: Record<string, unknown> & { op: string }): string | null {
  const s = OPS[o.op];
  if (!s) return `core 没有「${o.op}」这种操作`;
  for (const [k, v] of Object.entries(o)) {
    if (k === 'op' || v === undefined) continue;
    const f = s.fields[k];
    if (!f) return `${o.op} 没有 ${k} 这一项（core 会悄悄丢掉；认得：${Object.keys(s.fields).join('、')}）`;
    if (v === null && !s.required.includes(k)) continue;
    const bad = opField(o.op, k, f, v);
    if (bad) return bad;
  }
  const miss = s.required.filter((r) => o[r] === undefined);
  return miss.length ? `${o.op} 要有 ${miss.join('、')}` : null;
}

export function checkOp(p: Project, op: Op | { op: string; [k: string]: unknown }): string | null {
  const o = op as Record<string, unknown> & { op: string };
  const shape = opShape(o);
  if (shape) return shape;
  switch (o.op) {
    case 'set': { const c = findClip(p, o.clip as string); return c ? top('clip', c, o.path as string, o.value) : null; }
    case 'set_track': { const t = p.tracks.find((x) => x.id === o.track); return t ? top('track', t, o.path as string, o.value) : null; }
    case 'set_project': return top('project', { ...p, tracks: [] }, o.path as string, o.value);
    case 'set_keyframe': case 'remove_keyframe': {
      const path = KEYFRAMES[o.prop as string];
      if (!path) return `没有「${o.prop}」这个关键帧属性`;
      const c = findClip(p, o.clip as string);
      return o.op === 'set_keyframe' && c ? top('clip', c, path, o.value) : null;
    }
    case 'add_transition':
      if (!ENUMS.transition!.includes(o.kind as string)) return `没有「${o.kind}」这个转场`;
      return Number.isInteger(o.duration) && (o.duration as number) > 0 ? null : `转场时长要是正的整数微秒，给的是 ${o.duration}`;
    case 'add_clip': case 'insert_clip': {
      const c = o.clip as { source: Record<string, unknown> & { type: string } };
      for (const [k, v] of Object.entries(c.source)) {
        if (k === 'type' || v === undefined || !lookup(CLIP, `/source/${k}`) && !Object.keys(CLIP).some((x) => x.startsWith(`/source/${k}/`))) continue;
        const bad = check('clip', c, `/source/${k}`, v);
        if (bad) return bad;
      }
      return null;
    }
    default: return null;
  }
}

function feat(s: FeatureInput, v: unknown, at: string, out: string[]) {
  const here = at || '输入';
  const types = s.type === undefined ? [] : Array.isArray(s.type) ? s.type : [s.type];
  const fits = (t: string) => t === 'object' ? isObj(v) : t === 'array' ? Array.isArray(v) : t === 'string' ? typeof v === 'string' : t === 'boolean' ? typeof v === 'boolean' : t === 'number' ? typeof v === 'number' && Number.isFinite(v) : t === 'integer' ? Number.isInteger(v) : true;
  if (types.length && !types.some(fits)) { out.push(`${here} 要是 ${types.join(' 或 ')}，给的是 ${JSON.stringify(v)}`); return; }
  if (s.enum && !s.enum.some((x) => JSON.stringify(x) === JSON.stringify(v))) out.push(`${here} 没有 ${JSON.stringify(v)} 这一种（认得：${s.enum.map((x) => JSON.stringify(x)).join('、')}）`);
  if (typeof v === 'number' && ((s.minimum !== undefined && v < s.minimum) || (s.maximum !== undefined && v > s.maximum))) out.push(`${here} 要在 ${s.minimum}–${s.maximum} 之间，给的是 ${v}`);
  if (Array.isArray(v)) {
    if ((s.minItems !== undefined && v.length < s.minItems) || (s.maxItems !== undefined && v.length > s.maxItems)) out.push(`${here} 个数不对：${v.length}`);
    if (s.items) v.forEach((x, i) => feat(s.prefixItems?.[i] ?? s.items!, x, `${here}[${i}]`, out));
  }
  if (isObj(v) && s.properties) {
    for (const [k, x] of Object.entries(v)) {
      if (x === undefined) continue;
      const p = s.properties[k];
      if (p) feat(p, x, at ? `${at}.${k}` : k, out);
      else if (s.additionalProperties === false) out.push(`${here} 没有 ${k} 这个参数（认得：${Object.keys(s.properties).join('、')}）`);
    }
    for (const r of s.required ?? []) if ((v as Record<string, unknown>)[r] === undefined) out.push(`${here} 要有 ${r}`);
  }
}

export function checkFeature(name: string, input: unknown): string | null {
  const s = FEATURES[name];
  if (!s) return `engine 没有这个功能：${name}`;
  const out: string[] = [];
  feat(s, input ?? {}, '', out);
  return out.length ? `${name}：${out.join('；')}` : null;
}
