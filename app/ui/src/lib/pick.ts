
export function togglePick(list: readonly string[], path: string, many: boolean): string[] {
  if (!many) return list[0] === path ? [] : [path];
  return list.includes(path) ? list.filter((x) => x !== path) : [...list, path];
}

export function addPicks(list: readonly string[], paths: readonly string[], many: boolean): string[] {
  if (!many) return paths.length ? [paths[0]!] : [...list];
  return [...list, ...paths.filter((p, i) => !list.includes(p) && paths.indexOf(p) === i)];
}

export function packQueries(message: string): { feature: string; onlyRuntime?: boolean }[] {
  const q: { feature: string; onlyRuntime?: boolean }[] = [];
  if (/语音识别程序/.test(message)) q.push({ feature: 'asr', onlyRuntime: true });
  if (/人脸检测/.test(message)) q.push({ feature: 'face-detect' });
  if (/人脸关键点/.test(message)) q.push({ feature: 'face-mesh' });
  if (/人声分离的模型|人声分离模型/.test(message)) q.push({ feature: 'vocal-split' });
  if (/人像抠图/.test(message)) q.push({ feature: 'cutout' });
  if (!q.length && /语音识别|字幕|口播/.test(message)) q.push({ feature: 'asr' });
  return q;
}
