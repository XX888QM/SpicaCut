import type { Op, Us } from '../types.ts';

export function keyframeOps(clip: string, at: Us, remove: boolean, values: readonly [string, number][]): Op[] {
  return values.map(([prop, value]) => remove
    ? { op: 'remove_keyframe', clip, prop, at }
    : { op: 'set_keyframe', clip, prop, at, value });
}
