import type { Clip, Op } from '../types';

type AnyOp = Op & { op: string; clip?: string; path?: string; value?: unknown; vertical?: boolean };
type Fx = { name: string; params?: Record<string, number> };

const get = (o: unknown, path: string): unknown => path.split('/').slice(1).reduce<unknown>((x, k) => (x == null ? undefined : (x as Record<string, unknown>)[k]), o);
const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

function fits(first: Clip, c: Clip, path: string): boolean {
  if (!path.startsWith('/source/')) return true;
  if (/^\/source\/(text|runs)(?:\/|$)/.test(path) || first.source.type === 'template') return false;
  return first.source.type === c.source.type;
}

function mergeFx(mine: Fx[], before: Fx[], after: Fx[]): Fx[] {
  let out = mine.filter((e) => !before.some((b) => b.name === e.name) || after.some((a) => a.name === e.name));
  for (const a of after) {
    const was = before.find((b) => b.name === a.name);
    if (was && same(was, a)) continue;
    out = out.some((e) => e.name === a.name) ? out.map((e) => (e.name === a.name ? structuredClone(a) : e)) : [...out, structuredClone(a)];
  }
  return out;
}

export function fanOut(first: Clip, others: readonly Clip[], ops: readonly Op[]): Op[] {
  if (!others.length) return [...ops];
  const extra: Op[] = [];
  for (const raw of ops) {
    const o = raw as AnyOp;
    if (o.clip !== first.id) continue;
    switch (o.op) {
      case 'set': {
        const path = o.path!;
        for (const c of others.filter((x) => fits(first, x, path))) {
          let value = o.value;
          if (path === '/visual/transform/x' || path === '/visual/transform/y') {
            const was = Number(get(first, path) ?? 0), own = Number(get(c, path) ?? 0);
            value = +(own + Number(o.value) - was).toFixed(3);
          } else if (path === '/audio/fade_in' || path === '/audio/fade_out') {
            const speed = c.speed && 'constant' in c.speed ? c.speed.constant : 1;
            value = Math.min(Number(value), c.len ?? Math.round((c.src_out - c.src_in) / speed));
          } else if (path === '/visual/filter/intensity' && !c.visual?.filter) {
            const filter = first.visual?.filter;
            if (filter) extra.push({ op: 'set', clip: c.id, path: '/visual/filter', value: { ...filter, intensity: value } });
            continue;
          } else if (path.startsWith('/visual/mask/') && !c.visual?.mask) {
            const mask = first.visual?.mask;
            if (mask) extra.push({ op: 'set', clip: c.id, path: '/visual/mask', value: { ...mask, [path.slice('/visual/mask/'.length)]: value } });
            continue;
          } else if (path === '/visual/effects') {
            value = mergeFx((get(c, path) as Fx[] | undefined) ?? [], (get(first, path) as Fx[] | undefined) ?? [], (o.value as Fx[] | null) ?? []);
          }
          if (!same(get(c, path), value)) extra.push({ ...o, clip: c.id, value } as Op);
        }
        break;
      }
      case 'mirror': {
        const key = o.vertical ? 'flip_v' : 'flip_h', path = `/visual/transform/${key}`;
        const to = !get(first, path);
        for (const c of others) if (!!get(c, path) !== to) extra.push({ op: 'set', clip: c.id, path, value: to } as Op);
        break;
      }
      case 'set_speed':
      case 'crop':
      case 'rotate':
        for (const c of others) extra.push({ ...o, clip: c.id } as Op);
        break;
      default:
    }
  }
  return [...ops, ...extra];
}
