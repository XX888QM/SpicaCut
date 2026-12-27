import * as React from 'react';
import { useStore } from '../store';
import type { Levels } from '../types';
import { useT } from '../../i18n/index.ts';

const FLOOR = -60;
const FALL = 24;
const HOLD_MS = 1500;
export const toDb = (v: number) => (v > 0 ? Math.max(FLOOR, 20 * Math.log10(v)) : FLOOR);
export const meterPos = (db: number) => Math.max(0, Math.min(1, (db - FLOOR) / -FLOOR));
type Ch = { peak: number; rms: number; held: number; heldAt: number };
const quiet = (): Ch => ({ peak: FLOOR, rms: FLOOR, held: FLOOR, heldAt: 0 });

export function Meters() {
  const store = useStore();
  const t = useT();
  const shown = React.useRef<[Ch, Ch]>([quiet(), quiet()]);
  const lastAt = React.useRef(0);
  const [, draw] = React.useReducer((n: number) => n + 1, 0);
  const [clipped, setClipped] = React.useState<[boolean, boolean]>([false, false]);
  const preview = store.backend.preview;

  React.useEffect(() => {
    if (!preview) return;
    const feed = (lv: Levels) => {
      const now = performance.now(), dt = (now - lastAt.current) / 1000;
      lastAt.current = now;
      shown.current = shown.current.map((c, i) => {
        const peak = toDb(lv.peak[i]!), rms = toDb(lv.rms[i]!), fall = c.peak - FALL * Math.min(1, dt);
        const hold = peak >= c.held || now - c.heldAt > HOLD_MS;
        return { peak: Math.max(peak, fall), rms: Math.max(rms, c.rms - FALL * Math.min(1, dt)), held: hold ? peak : c.held, heldAt: hold ? now : c.heldAt };
      }) as [Ch, Ch];
      if (lv.peak.some((p) => p >= 1)) setClipped((was) => [was[0] || lv.peak[0]! >= 1, was[1] || lv.peak[1]! >= 1]);
      draw();
    };
    const off = preview.onState((s) => { if (s.levels) feed(s.levels); });
    const timer = window.setInterval(() => {
      const now = performance.now();
      if (now - lastAt.current < 150 || shown.current.every((c) => c.peak <= FLOOR && c.held <= FLOOR)) return;
      shown.current = shown.current.map((c) => ({ ...c, peak: Math.max(FLOOR, c.peak - FALL * 0.06 * 4), rms: Math.max(FLOOR, c.rms - FALL * 0.06 * 4), held: now - c.heldAt > HOLD_MS ? FLOOR : c.held })) as [Ch, Ch];
      draw();
    }, 60);
    return () => { off(); clearInterval(timer); };
  }, [preview]);
  if (!preview) return null;
  const top = Math.max(shown.current[0].held, shown.current[1].held);
  const pct = (db: number) => `${(1 - meterPos(db)) * 100}%`;
  return (
    <div className="ed-meters" role="group" aria-label={t('editor.meters.label')} data-testid="meters">
      <span className="ed-meters-db" data-clip={top >= -0.05 ? '' : undefined} data-testid="meters-peak" title={t('editor.meters.peak')}>{top <= FLOOR ? '−∞' : top.toFixed(1).replace('-', '−')}</span>
      <div className="ed-meters-bars">
        {shown.current.map((c, i) => (
          <div key={i} className="ed-meter" data-peak-db={c.peak.toFixed(1)} data-rms-db={c.rms.toFixed(1)} data-held-db={c.held.toFixed(1)}>
            <button type="button" className="ed-meter-clip" data-on={clipped[i] ? '' : undefined} aria-pressed={clipped[i]} aria-label={t('editor.meters.clip', { ch: t(i ? 'editor.meters.right' : 'editor.meters.left') })}
              title={t('editor.meters.clipTip')} onClick={() => setClipped([false, false])} data-testid={`meter-clip-${i}`} />
            <div className="ed-meter-lane">
              <i className="ed-meter-peak" style={{ clipPath: `inset(${pct(c.peak)} 0 0 0)` }} />
              <i className="ed-meter-rms" style={{ clipPath: `inset(${pct(c.rms)} 0 0 0)` }} />
              {c.held > FLOOR && <i className="ed-meter-hold" style={{ top: pct(c.held) }} />}
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
