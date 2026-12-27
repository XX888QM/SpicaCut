type Bounds = { top: number; bottom: number; left: number; right: number };

export function menuPosition(anchor: Bounds, width: number, height: number, viewport: { width: number; height: number }, right: boolean, up: boolean) {
  const margin = 8;
  const gap = anchor.top === anchor.bottom ? 0 : 4;
  const above = anchor.top - margin - gap, below = viewport.height - anchor.bottom - margin - gap;
  const flip = up ? above >= height || above > below : below < height && above > below;
  const x = right ? anchor.right - width : anchor.left;
  const y = flip ? anchor.top - height - gap : anchor.bottom + gap;
  return {
    left: Math.max(margin, Math.min(x, viewport.width - width - margin)),
    top: Math.max(margin, Math.min(y, viewport.height - height - margin)),
  };
}
