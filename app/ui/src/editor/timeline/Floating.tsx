import * as React from 'react';
import { createPortal } from 'react-dom';
import { menuPosition } from '../../theme/placement';

export const editingBlocked = () => !!document.querySelector('[aria-modal="true"]:not(dialog:not([open])), [data-testid=cover-designer], .ed-tl[data-dragging], .ed-menu, .ed-viewer-popup, .yx-pop[role=menu]');

export function menuKeys(e: React.KeyboardEvent) {
  if (!['ArrowUp', 'ArrowDown', 'Home', 'End'].includes(e.key)) return;
  const el = (e.target as HTMLElement).closest('[role=menu]');
  if (!el) return;
  const list = [...el.querySelectorAll<HTMLButtonElement>('button:not(:disabled)')];
  const i = list.indexOf(document.activeElement as HTMLButtonElement);
  const index = e.key === 'Home' ? 0 : e.key === 'End' ? list.length - 1 : (i + (e.key === 'ArrowUp' ? -1 : 1) + list.length) % list.length;
  list[index]?.focus();
  e.preventDefault();
  e.stopPropagation();
}

export function Floating({ at, onClose, onEscape, role = 'menu', className = '', children, ...attrs }: {
  at: { x: number; y: number } | HTMLButtonElement; onClose: () => void; onEscape?: () => void;
  role?: 'menu' | 'dialog' | 'alertdialog'; className?: string; children: React.ReactNode;
  'aria-label'?: string; 'data-testid'?: string;
}) {
  const ref = React.useRef<HTMLDivElement>(null);
  const close = React.useRef(onClose);
  close.current = onClose;
  const trigger = at instanceof HTMLButtonElement ? at : null;
  const x = 'x' in at ? at.x : 0, y = 'y' in at ? at.y : 0;
  React.useLayoutEffect(() => {
    const el = ref.current!;
    const position = () => {
      const scale = Number(document.documentElement.style.zoom) || 1;
      el.style.maxHeight = (innerHeight - 16) / scale + 'px';
      el.style.maxWidth = (innerWidth - 16) / scale + 'px';
      const bounds = trigger?.getBoundingClientRect() ?? { left: x, right: x, top: y, bottom: y };
      const rect = el.getBoundingClientRect();
      const pt = menuPosition(bounds, rect.width, rect.height, { width: innerWidth, height: innerHeight }, false, false);
      el.style.left = pt.left / scale + 'px';
      el.style.top = pt.top / scale + 'px';
    };
    position();
    const observer = new ResizeObserver(position);
    observer.observe(el);
    const away = (e: Event) => {
      const target = e.target as Node;
      if (!el.contains(target) && !trigger?.contains(target)) close.current();
    };
    const first = el.querySelector<HTMLElement>('input:not(:disabled), button:not(:disabled), select:not(:disabled)');
    (first ?? el).focus({ preventScroll: true });
    addEventListener(role === 'menu' ? 'pointerdown' : 'click', away, true);
    addEventListener('focusin', away, true);
    addEventListener('resize', position);
    return () => {
      observer.disconnect();
      removeEventListener(role === 'menu' ? 'pointerdown' : 'click', away, true);
      removeEventListener('focusin', away, true);
      removeEventListener('resize', position);
    };
  }, [trigger, x, y, role]);
  return createPortal(
    <div ref={ref} role={role} tabIndex={-1} className={`ed-menu ed-floating ${className}`} {...attrs}
      onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); }}
      onKeyDown={(e) => {
        if (e.nativeEvent.isComposing) return;
        if (e.key === 'Escape' || (role === 'menu' && e.key === 'Tab')) {
          e.preventDefault(); e.stopPropagation();
          if (e.key === 'Escape' && onEscape) return onEscape();
          onClose();
          trigger?.focus({ preventScroll: true });
        } else if (role === 'menu') menuKeys(e);
      }}>
      {children}
    </div>, document.body,
  );
}
