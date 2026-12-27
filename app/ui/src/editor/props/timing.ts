export const timeOf = (frame: number, fps: number) => Math.ceil(frame * 1e6 / fps);
export const snapTime = (us: number, fps: number) => timeOf(Math.round(us * fps / 1e6), fps);

export function parseTime(text: string, fps: number): number | null {
  const s = text.trim();
  if (/^(?:\d+(?:\.\d*)?|\.\d+)$/.test(s)) {
    const us = Math.round(Number(s) * 1e6);
    return Number.isSafeInteger(us) ? us : null;
  }
  if (!/^\d+(?::\d+){1,3}$/.test(s)) return null;
  const [f = 0, sec = 0, min = 0, h = 0] = s.split(':').reverse().map(Number);
  const nominal = Math.round(fps);
  if (f >= nominal || sec >= 60 || min >= 60 || !(fps > 0)) return null;
  const us = timeOf(((h * 60 + min) * 60 + sec) * nominal + f, fps);
  return Number.isSafeInteger(us) ? us : null;
}
