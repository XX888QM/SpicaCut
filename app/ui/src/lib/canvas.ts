export const even = (x: number) => Math.max(2, Math.round(x / 2) * 2);
export const sizeFor = (long: number, r: number): [number, number] => (r >= 1 ? [even(long), even(long / r)] : [even(long * r), even(long)]);
