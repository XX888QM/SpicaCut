
export function slotPicks<T>(picks: (T | undefined)[]): T[] {
  const chosen = picks.filter((p): p is T => p !== undefined);
  if (!chosen.length) return [];
  const seen: T[] = [];
  let turn = 0;
  return picks.map((p) => {
    if (p !== undefined) { seen.push(p); return p; }
    return seen.length ? seen[turn++ % seen.length]! : chosen[0]!;
  });
}
