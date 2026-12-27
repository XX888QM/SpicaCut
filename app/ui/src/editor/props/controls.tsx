import * as React from 'react';
import { ChevronDown, ChevronLeft, ChevronRight, ChevronUp, Diamond, RotateCcw } from 'lucide-react';
import { useT } from '../../i18n/index.ts';

export function Toggle({ on, onChange, label, disabled }: { on: boolean; onChange: (v: boolean) => void; label: string; disabled?: boolean }) {
  return <button type="button" role="switch" aria-checked={on} aria-label={label} disabled={disabled} className="ed-switch" data-on={on ? '' : undefined} onClick={() => onChange(!on)}><i /></button>;
}

export function Check({ on, onChange, label }: { on: boolean; onChange: (v: boolean) => void; label: string }) {
  return <button type="button" role="checkbox" aria-checked={on} aria-label={label} className="ed-check" data-on={on ? '' : undefined} onClick={() => onChange(!on)} />;
}

export function tabKeys(e: React.KeyboardEvent) {
  if (e.altKey || e.ctrlKey || e.metaKey || !['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(e.key)) return;
  const tabs = [...e.currentTarget.querySelectorAll<HTMLButtonElement>('button[role=tab]:not(:disabled)')];
  const i = tabs.indexOf(e.target as HTMLButtonElement);
  if (i < 0) return;
  e.preventDefault();
  e.stopPropagation();
  const next = e.key === 'Home' ? 0 : e.key === 'End' ? tabs.length - 1 : (i + (e.key === 'ArrowLeft' ? -1 : 1) + tabs.length) % tabs.length;
  tabs[next]!.focus();
  tabs[next]!.click();
}

export function Seg<T extends string | number>({ value, options, onChange, label, small }: { value: T; options: readonly (readonly [T, string])[]; onChange: (v: T) => void; label: string; small?: boolean }) {
  return (
    <div className="ed-seg" role="tablist" onKeyDown={tabKeys} aria-label={label} data-small={small ? '' : undefined}>
      {options.map(([v, text]) => (
        <button key={String(v)} type="button" role="tab" tabIndex={v === value ? 0 : -1} aria-selected={v === value} onClick={() => onChange(v)}>{text}</button>
      ))}
    </div>
  );
}

export function KeyBtns({ has, onToggle, onPrev, onNext }: { has: boolean; onToggle: () => void; onPrev?: () => void; onNext?: () => void }) {
  const t = useT();
  return (
    <span className="ed-kfbtns">
      <button type="button" aria-label={t('editor.ctl.prevKey')} disabled={!onPrev} onClick={onPrev}><ChevronLeft size={11} /></button>
      <button type="button" aria-label={has ? t('editor.ctl.delKey') : t('editor.ctl.addKey')} data-on={has ? '' : undefined} onClick={onToggle} className="ed-kf-diamond">
        <Diamond size={11} fill={has ? 'currentColor' : 'none'} />
      </button>
      <button type="button" aria-label={t('editor.ctl.nextKey')} disabled={!onNext} onClick={onNext}><ChevronRight size={11} /></button>
    </span>
  );
}

export function ResetBtn({ onClick, label }: { onClick: () => void; label?: string }) {
  const t = useT();
  label ??= t('editor.ctl.reset');
  return <button type="button" className="ed-icon-btn" aria-label={label} title={label} onClick={onClick}><RotateCcw size={12} /></button>;
}

export function Section({ title, children, enabled, onEnable, onReset, keys, defaultOpen = true, id, showWhenOff }: {
  title: string; children?: React.ReactNode; enabled?: boolean; onEnable?: (v: boolean) => void; onReset?: () => void; keys?: React.ReactNode; defaultOpen?: boolean; id?: string; showWhenOff?: boolean;
}) {
  const t = useT();
  const [open, setOpen] = React.useState(defaultOpen);
  React.useEffect(() => { if (enabled) setOpen(true); }, [enabled]);
  const body = children && open && (enabled !== false || showWhenOff);
  return (
    <section className="ed-sec" data-section={id}>
      <header>
        {onEnable && <Check on={!!enabled} onChange={onEnable} label={t('editor.ctl.switch', { title })} />}
        <button type="button" className="ed-sec-title" aria-expanded={open} onClick={() => setOpen(!open)}>
          {title}{children ? <ChevronDown size={12} style={{ transform: open ? undefined : 'rotate(-90deg)' }} /> : null}
        </button>
        <span className="ed-sec-tools">{onReset && <ResetBtn onClick={onReset} />}{keys}</span>
      </header>
      {body && <div className="ed-sec-body">{children}</div>}
    </section>
  );
}

export function SliderRow({ label, value, min, max, step = 1, unit = '', onCommit, keys, disabled, testid, curve, narrow, onLive, reset, compact, track }: {
  label: string; value: number; min: number; max: number; step?: number; unit?: string; onCommit: (v: number) => void; keys?: React.ReactNode; disabled?: boolean; testid?: string;
  curve?: 'log';
  narrow?: string;
  onLive?: (v: number) => void;
  reset?: number;
  compact?: boolean;
  track?: string;
}) {
  const t = useT();
  const [draft, setDraft] = React.useState<number | null>(null);
  const live = React.useRef(false);
  const v = draft ?? value;
  const clamp = (x: number) => Math.min(max, Math.max(min, x));
  const toPos = (x: number) => (curve === 'log' ? Math.log(x / min) / Math.log(max / min) : x);
  const fromPos = (p: number) => (curve === 'log' ? +(min * Math.pow(max / min, p)).toFixed(2) : p);
  const commit = (x: number) => {
    setDraft(null);
    const went = live.current; live.current = false;
    if (Number.isFinite(x) && (clamp(x) !== value || went)) onCommit(clamp(x));
  };
  const digits = step < 1 ? String(step).split('.')[1]!.length : 0;
  return (
    <div className={compact ? 'ed-row-ctl ed-row-compact' : 'ed-row-ctl'} data-disabled={disabled ? '' : undefined} data-testid={testid} data-narrow={narrow}>
      <label className="ed-ctl-label">{label}</label>
      <input type="range" className="ed-slider" aria-label={label} disabled={disabled} data-mid={min < 0 && max > 0 && !curve ? '' : undefined} data-track={track ? '' : undefined}
        min={curve === 'log' ? 0 : min} max={curve === 'log' ? 1 : max} step={curve === 'log' ? 0.001 : step} value={toPos(v)}
        style={{ '--p': `${((toPos(v) - toPos(min)) / (toPos(max) - toPos(min))) * 100}%`, '--z': `${(-min / (max - min)) * 100}%`, ...(track ? { '--track': track } : {}) } as React.CSSProperties}
        onDoubleClick={reset === undefined ? undefined : () => commit(reset)}
        onChange={(e) => { const x = fromPos(Number(e.target.value)); setDraft(x); if (onLive) { live.current = true; onLive(x); } }}
        onPointerUp={() => draft !== null && commit(draft)} onPointerCancel={() => draft !== null && commit(draft)} onKeyUp={() => draft !== null && commit(draft)} onBlur={() => draft !== null && commit(draft)} />
      <span className="ed-num">
        <NumberField label={t('editor.ctl.value', { label })} disabled={disabled} value={v.toFixed(digits)} onCommit={commit} />
        {unit && <span className="ed-unit">{unit}</span>}
        <span className="ed-step">
          <button type="button" tabIndex={-1} aria-label={t('editor.ctl.up', { label })} disabled={disabled} onClick={() => commit(+(v + step).toFixed(digits))}><ChevronUp size={11} aria-hidden /></button>
          <button type="button" tabIndex={-1} aria-label={t('editor.ctl.down', { label })} disabled={disabled} onClick={() => commit(+(v - step).toFixed(digits))}><ChevronDown size={11} aria-hidden /></button>
        </span>
      </span>
      {compact ? null : keys ?? <span className="ed-kfbtns-blank" />}
    </div>
  );
}

function NumberField({ label, value, disabled, onCommit }: { label: string; value: string; disabled?: boolean; onCommit: (v: number) => void }) {
  const [text, setText] = React.useState<string | null>(null);
  const edited = React.useRef(false);
  return <input aria-label={label} inputMode="decimal" disabled={disabled} value={text ?? value}
    onFocus={(e) => { edited.current = false; e.target.select(); }}
    onChange={(e) => { edited.current = true; setText(e.target.value); }}
    onBlur={(e) => {
      const raw = e.currentTarget.value.trim();
      setText(null);
      if (!edited.current || !raw) return;
      edited.current = false;
      const n = Number(raw);
      if (Number.isFinite(n)) onCommit(n);
    }}
    onKeyDown={(e) => {
      if (e.nativeEvent.isComposing || (e.key !== 'Enter' && e.key !== 'Escape')) return;
      e.preventDefault();
      e.stopPropagation();
      if (e.key === 'Escape') edited.current = false;
      e.currentTarget.blur();
    }} />;
}

function PairBox({ v, name, label, onCommit }: { v: number; name: string; label: string; onCommit: (v: number) => void }) {
  const t = useT();
  return (
    <span className="ed-num ed-num-pair">
      <em>{name}</em>
      <NumberField label={t('editor.ctl.pair', { label, name })} value={String(Math.round(v))} onCommit={(x) => { if (x !== v) onCommit(x); }} />
    </span>
  );
}

export function PairRow({ label, a, b, names, onCommit, keys }: { label: string; a: number; b: number; names: [string, string]; onCommit: (which: 0 | 1, v: number) => void; keys?: React.ReactNode }) {
  return (
    <div className="ed-row-ctl">
      <label className="ed-ctl-label">{label}</label>
      <span className="ed-pair"><PairBox v={a} name={names[0]} label={label} onCommit={(x) => onCommit(0, x)} /><PairBox v={b} name={names[1]} label={label} onCommit={(x) => onCommit(1, x)} /></span>
      {keys ?? <span className="ed-kfbtns-blank" />}
    </div>
  );
}

export function Row({ label, children }: { label: string; children: React.ReactNode }) {
  return <div className="ed-row-ctl ed-row-free"><label className="ed-ctl-label">{label}</label><span className="ed-row-body">{children}</span></div>;
}
