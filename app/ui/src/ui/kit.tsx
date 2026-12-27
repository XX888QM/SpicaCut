import React from 'react';
import { createPortal } from 'react-dom';
import { Check, X, type LucideIcon } from 'lucide-react';
import { useT } from '../i18n';
import { menuPosition } from '../theme/placement';

export function Logo({ size = 18, className = 'text-fg' }: { size?: number; className?: string }) {
  return (
    <svg width={size} height={size} viewBox="0 0 72 72" role="img" aria-label="SpicaCut" className={`block shrink-0 ${className}`}>
      <path style={{ fill: 'var(--brand-leaf)' }} d="M3 2Q17 -1 31 7L53 20L33 32L16 22Q3 15 3 2ZM3 70Q17 73 31 65L63 46C71 41 71 31 63 26L60 24L16 50Q3 57 3 70Z" />
      <path fill="currentColor" d="M3 26Q3 24 5 25L24 36L5 47Q3 48 3 46Z" />
    </svg>
  );
}

export function IconBtn({ icon: Icon, label, size = 16, active, className = '', ...rest }: { icon: LucideIcon; label: string; size?: number; active?: boolean } & React.ComponentProps<'button'>) {
  return (
    <button type="button" aria-label={label} title={label} aria-pressed={active}
      className={`grid size-8 shrink-0 place-items-center rounded-md transition-colors enabled:active:bg-pressed ${active ? 'bg-selected text-accent' : 'text-muted enabled:hover:bg-hover enabled:hover:text-fg'} ${className}`} {...rest}>
      <Icon size={size} strokeWidth={1.75} aria-hidden />
    </button>
  );
}

export function Btn({ tone = 'plain', className = '', ...rest }: { tone?: 'primary' | 'plain' | 'quiet' | 'danger' } & React.ButtonHTMLAttributes<HTMLButtonElement>) {
  const look = {
    primary: 'bg-primary text-on-primary font-semibold enabled:hover:bg-primary-hover',
    plain: 'bg-field text-fg enabled:hover:bg-pressed',
    quiet: 'text-muted enabled:hover:bg-hover enabled:hover:text-fg',
    danger: 'bg-[color-mix(in_srgb,var(--err)_18%,transparent)] text-err-text enabled:hover:bg-[color-mix(in_srgb,var(--err)_28%,transparent)]',
  }[tone];
  return <button type="button" className={`inline-flex h-8 items-center justify-center gap-1.5 rounded-md px-3 text-body whitespace-nowrap transition-colors ${look} ${className}`} {...rest} />;
}

const FOCUSABLE = 'button:not(:disabled),[href],input:not(:disabled),select:not(:disabled),textarea:not(:disabled),[tabindex]:not([tabindex="-1"])';

function tabStops(el: HTMLElement) {
  return [...el.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((node) =>
    node.tabIndex >= 0 && node.getClientRects().length && !node.closest('[inert]') && getComputedStyle(node).visibility !== 'hidden');
}

export function Dialog({ title, onClose, children, className = '', bare }: { title: string; onClose: () => void; children: React.ReactNode; className?: string; bare?: boolean }) {
  const t = useT();
  const box = React.useRef<HTMLDivElement>(null);
  React.useLayoutEffect(() => {
    const back = document.activeElement as HTMLElement | null;
    const el = box.current!;
    const all = tabStops(el);
    (all.find((node) => node.hasAttribute('data-autofocus')) ?? all.find((node) => !node.closest('header')) ?? all[0] ?? el).focus({ preventScroll: true });
    return () => { if (back?.isConnected) back.focus({ preventScroll: true }); };
  }, []);
  const onKey = (e: React.KeyboardEvent) => {
    if (e.nativeEvent.isComposing || e.defaultPrevented) return;
    if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); if (!e.repeat) onClose(); return; }
    if (e.key !== 'Tab' || !box.current) return;
    const all = tabStops(box.current);
    if (!all.length || document.activeElement === box.current) {
      e.preventDefault();
      (e.shiftKey ? all.at(-1) : all[0])?.focus();
      return;
    }
    const first = all[0], last = all.at(-1);
    if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last?.focus(); }
    else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first?.focus(); }
  };
  return createPortal(
    <div className="fixed inset-0 z-50 grid grid-cols-[minmax(0,1fr)] grid-rows-[minmax(0,1fr)] place-items-center bg-[var(--dialog-shade)] p-3" onMouseDown={(e) => { if (e.target === e.currentTarget) onClose(); }}>
      <div ref={box} tabIndex={-1} role="dialog" aria-modal="true" aria-label={title} onKeyDown={onKey}
        className={`yx-pop flex max-h-full max-w-full flex-col overflow-auto rounded-xl bg-raised shadow-[var(--dialog-shadow)] ${className}`}>
        {bare ? null : (
          <header className="flex h-11 shrink-0 items-center justify-between border-b border-line bg-overlay pr-2 pl-4">
            <h2 title={title} className="m-0 truncate text-sub font-semibold">{title}</h2>
            <IconBtn icon={X} label={t('common.close')} onClick={onClose} />
          </header>
        )}
        {children}
      </div>
    </div>,
    document.body,
  );
}

export function Segmented<T extends string | number>({ value, options, onChange, label, className = '' }: { value: T; options: { value: T; label: string }[]; onChange: (v: T) => void; label: string; className?: string }) {
  return (
    <div role="radiogroup" aria-label={label} className={`inline-grid grid-flow-col auto-cols-fr rounded-lg bg-well p-0.5 ${className}`}
      onKeyDown={(e) => {
        const step = ['ArrowDown', 'ArrowRight'].includes(e.key) ? 1 : ['ArrowUp', 'ArrowLeft'].includes(e.key) ? -1 : 0;
        if (!step || !options.length) return;
        e.preventDefault(); e.stopPropagation();
        const i = options.findIndex((o) => o.value === value), next = options[(i + step + options.length) % options.length]!;
        onChange(next.value);
        (e.currentTarget.children[options.indexOf(next)] as HTMLElement | undefined)?.focus();
      }}>
      {options.map((o) => (
        <button key={String(o.value)} type="button" role="radio" aria-checked={o.value === value} tabIndex={o.value === value ? 0 : -1} onClick={() => onChange(o.value)}
          className={`min-h-7 min-w-12 rounded-md px-2.5 text-cap transition-colors ${o.value === value ? 'bg-pill font-semibold text-fg' : 'text-muted hover:bg-hover hover:text-fg'}`}>{o.label}</button>
      ))}
    </div>
  );
}

export function Switch({ on, onChange, label }: { on: boolean; onChange: (on: boolean) => void; label: string }) {
  return (
    <button type="button" role="switch" aria-checked={on} aria-label={label} onClick={() => onChange(!on)}
      className={`relative h-5 w-9 shrink-0 rounded-full transition-colors ${on ? 'bg-[var(--switch-on)]' : 'bg-pill'}`}>
      <span className={`absolute top-0.5 left-0.5 size-4 rounded-full bg-switch-knob shadow transition-transform ${on ? 'translate-x-4' : ''}`} />
    </button>
  );
}

export function Check2({ on, onChange, children, title, ...input }: {
  on: boolean; onChange: (on: boolean) => void; children: React.ReactNode; title?: string;
} & Pick<React.InputHTMLAttributes<HTMLInputElement>, 'id' | 'disabled'>) {
  return (
    <label title={title} className="inline-flex min-h-7 cursor-default items-center gap-2 text-body font-semibold">
      <input {...input} type="checkbox" className="peer sr-only" checked={on} onChange={(e) => onChange(e.target.checked)} />
      <span className={`grid size-4 place-items-center rounded-[4px] border peer-focus-visible:outline-2 peer-focus-visible:outline-offset-2 peer-focus-visible:outline-accent ${on ? 'border-primary bg-primary text-on-primary' : 'border-line-strong'}`}>
        {on ? <Check size={12} strokeWidth={3} aria-hidden /> : null}
      </span>
      {children}
    </label>
  );
}

export function Menu({ button, children, align = 'left', up, className = '', contextTarget }: {
  up?: boolean; align?: 'left' | 'right'; className?: string;
  contextTarget?: React.RefObject<HTMLElement | null>;
  button: (p: { open: boolean; toggle: () => void; ref: React.RefObject<HTMLButtonElement | null> }) => React.ReactNode;
  children: (close: () => void) => React.ReactNode;
}) {
  const [anchor, setAnchor] = React.useState<'button' | 'last' | { x: number; y: number } | null>(null);
  const open = anchor !== null;
  const root = React.useRef<HTMLDivElement>(null), ref = React.useRef<HTMLButtonElement>(null);
  const popup = React.useRef<HTMLDivElement>(null);
  React.useEffect(() => {
    const target = contextTarget?.current;
    if (!target) return;
    const show = (e: MouseEvent) => {
      if ((e.target as Element).closest('input:not([type=checkbox]), textarea, [contenteditable]')) return;
      e.preventDefault();
      if (!popup.current?.contains(e.target as Node)) setAnchor({ x: e.clientX, y: e.clientY });
    };
    target.addEventListener('contextmenu', show);
    return () => target.removeEventListener('contextmenu', show);
  }, [contextTarget]);
  React.useLayoutEffect(() => {
    const menu = popup.current;
    if (!menu || !anchor) return;
    const context = typeof anchor !== 'string';
    const bounds = context ? { left: anchor.x, right: anchor.x, top: anchor.y, bottom: anchor.y } : (ref.current ?? root.current!).getBoundingClientRect();
    const scale = Number(document.documentElement.style.zoom) || 1;
    const viewport = { width: innerWidth, height: innerHeight };
    menu.style.maxWidth = (viewport.width - 16) / scale + 'px';
    menu.style.maxHeight = (viewport.height - 16) / scale + 'px';
    const position = menuPosition(bounds, menu.offsetWidth * scale, menu.offsetHeight * scale, viewport, !context && align === 'right', !!up);
    menu.style.left = position.left / scale + 'px';
    menu.style.top = position.top / scale + 'px';
    const items = menu.querySelectorAll<HTMLElement>('[role^="menuitem"]:not(:disabled)');
    items[anchor === 'last' ? items.length - 1 : 0]?.focus();
  }, [anchor, align, up]);
  React.useEffect(() => {
    if (!anchor) return;
    const dismiss = () => setAnchor(null);
    const off = (e: Event) => {
      if (!(e.target instanceof Node)) return dismiss();
      if (popup.current?.contains(e.target)) return;
      if (e.type === 'scroll' || !root.current?.contains(e.target)) dismiss();
    };
    document.addEventListener('pointerdown', off, true);
    document.addEventListener('focusin', off);
    window.addEventListener('scroll', off, true);
    window.addEventListener('resize', dismiss);
    window.addEventListener('yx-interface-zoom', dismiss);
    window.addEventListener('blur', dismiss);
    return () => {
      document.removeEventListener('pointerdown', off, true);
      document.removeEventListener('focusin', off);
      window.removeEventListener('scroll', off, true);
      window.removeEventListener('resize', dismiss);
      window.removeEventListener('yx-interface-zoom', dismiss);
      window.removeEventListener('blur', dismiss);
    };
  }, [anchor]);
  const close = () => { setAnchor(null); ref.current?.focus({ preventScroll: true }); };
  return (
    <div ref={root} className="relative" onKeyDown={(e) => {
      if (e.nativeEvent.isComposing) return;
      const down = e.key === 'ArrowDown', upKey = e.key === 'ArrowUp';
      if (!open) {
        if (e.key === ' ') e.stopPropagation();
        if (down || upKey) { e.preventDefault(); e.stopPropagation(); setAnchor(upKey ? 'last' : 'button'); }
        return;
      }
      e.stopPropagation();
      if (e.key === 'Escape' || e.key === 'Tab') { e.preventDefault(); close(); return; }
      if (!down && !upKey && e.key !== 'Home' && e.key !== 'End') return;
      e.preventDefault();
      const all = [...(popup.current?.querySelectorAll<HTMLElement>('[role^="menuitem"]:not(:disabled)') ?? [])];
      const i = all.indexOf(document.activeElement as HTMLElement);
      all[e.key === 'Home' ? 0 : e.key === 'End' ? all.length - 1 : (i + (down ? 1 : -1) + all.length) % all.length]?.focus();
    }}>
      {button({ open, toggle: () => setAnchor((v) => v ? null : 'button'), ref })}
      {open ? createPortal(
        <div ref={popup} role="menu" className={`yx-pop fixed z-[55] w-max min-w-40 overflow-auto rounded-lg bg-overlay p-1 shadow-[var(--menu-shadow)] ${className}`}>
          {children(close)}
        </div>, document.body,
      ) : null}
    </div>
  );
}

export function MenuItem({ children, onClick, checked, multiple, danger, icon: Icon, ...rest }: {
  children: React.ReactNode; onClick: () => void; checked?: boolean; multiple?: boolean; danger?: boolean; icon?: LucideIcon; disabled?: boolean; title?: string;
}) {
  return (
    <button type="button" role={checked === undefined ? 'menuitem' : multiple ? 'menuitemcheckbox' : 'menuitemradio'}
      tabIndex={-1} aria-checked={checked} onClick={onClick} {...rest}
      className={`flex min-h-8 w-full items-center gap-2 rounded-md px-2.5 py-1 text-left text-body enabled:hover:bg-hover focus-visible:bg-pressed focus-visible:outline-none ${danger ? 'text-err-text' : 'text-fg'}`}>
      {Icon ? <Icon size={15} strokeWidth={1.75} aria-hidden className="shrink-0 text-muted" /> : null}
      <span className="min-w-0 flex-1">{children}</span>
      {checked ? <Check size={14} aria-hidden className="shrink-0 text-accent" /> : null}
    </button>
  );
}

export function Card({ children, className = '', label, see }: { children: React.ReactNode; className?: string; label?: string; see?: boolean }) {
  return <section aria-label={label} className={`yx-card flex min-h-0 min-w-0 flex-col overflow-hidden rounded-card ${see ? '' : 'bg-panel'} ${className}`}>{children}</section>;
}

export function useToast() {
  const [say, setSay] = React.useState<{ text: string; bad?: boolean } | null>(null);
  React.useEffect(() => { if (!say) return; const t = setTimeout(() => setSay(null), 3200); return () => clearTimeout(t); }, [say]);
  const node = say ? createPortal(
    <div role={say.bad ? 'alert' : 'status'} className={`yx-pop fixed bottom-6 left-1/2 z-[60] max-w-[min(680px,90vw)] wrap-anywhere -translate-x-1/2 rounded-lg border border-[var(--overlay-line)] bg-overlay px-4 py-2 text-body shadow-lg ${say.bad ? 'text-err-text' : 'text-fg'}`}>{say.text}</div>,
    document.body,
  ) : null;
  const toast = React.useCallback((text: string, bad?: boolean) => setSay({ text, bad }), []);
  return { toast, node };
}
