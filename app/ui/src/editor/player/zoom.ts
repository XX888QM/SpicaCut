export interface View { z: number; cx: number; cy: number }
type Room = { w: number; h: number };
export const kMax = (SW: number, SH: number) => Math.min(2, 4000 / Math.max(SW, SH, 1));
const PAD = 12;

export function fitView(view: View | null, room: Room, kFit: number, SW: number, SH: number) {
  const k = kFit * (view?.z ?? 1);
  const W = Math.max(2, Math.floor(SW * k)), H = Math.max(2, Math.floor(SH * k));
  const place = (size: number, roomSize: number, c: number) => {
    if (!view || size + 2 * PAD <= roomSize) return Math.round((roomSize - size) / 2);
    return Math.round(Math.min(PAD, Math.max(roomSize - size - PAD, roomSize / 2 - c * k)));
  };
  return { k, W, H, L: place(W, room.w, view?.cx ?? 0), TOP: place(H, room.h, view?.cy ?? 0) };
}

function settle(v: View, room: Room, kFit: number, SW: number, SH: number): View | null {
  if (v.z <= 1.0001) return null;
  const k = kFit * v.z;
  const clamp = (c: number, size: number, roomSize: number) => {
    const half = (roomSize / 2 - PAD) / k;
    return size * k + 2 * PAD <= roomSize ? size / 2 : Math.min(size - half, Math.max(half, c));
  };
  return { z: v.z, cx: clamp(v.cx, SW, room.w), cy: clamp(v.cy, SH, room.h) };
}

export function zoomView(v: View | null, f: number, at: [number, number], room: Room, kFit: number, SW: number, SH: number): View | null {
  if (!(kFit > 0) || !(f > 0)) return v;
  const { k, L, TOP } = fitView(v, room, kFit, SW, SH);
  const z = Math.max(1, Math.min(kMax(SW, SH) / kFit, (v?.z ?? 1) * f));
  const k2 = kFit * z;
  const px = (at[0] - L) / k, py = (at[1] - TOP) / k;
  return settle({ z, cx: px + (room.w / 2 - at[0]) / k2, cy: py + (room.h / 2 - at[1]) / k2 }, room, kFit, SW, SH);
}

export function panView(v: View, dx: number, dy: number, room: Room, kFit: number, SW: number, SH: number): View | null {
  const k = kFit * v.z;
  return settle({ z: v.z, cx: v.cx + dx / k, cy: v.cy + dy / k }, room, kFit, SW, SH);
}
