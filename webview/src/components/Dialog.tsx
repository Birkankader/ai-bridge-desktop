import { createContext, useContext, useLayoutEffect, useRef, type ReactNode, type RefObject } from 'react';
import { Portal } from './Portal';

const LayerDepth = createContext(0);
const layers: Array<{ token: object; depth: number }> = [];
const focusableSelector = 'button:not([disabled]), a[href], input:not([disabled]), textarea:not([disabled]), select:not([disabled]), [tabindex]:not([tabindex="-1"])';

function focusable(root: HTMLElement): HTMLElement[] {
  return Array.from(root.querySelectorAll<HTMLElement>(focusableSelector)).filter(element =>
    element.tabIndex >= 0 && !element.closest('[hidden], [inert], [aria-hidden="true"]') &&
    getComputedStyle(element).display !== 'none' && getComputedStyle(element).visibility !== 'hidden');
}

/**
 * The z-index of a layer at [depth]. Each nested layer stacks one above the one
 * it opened from, so a list opened inside a dialog is drawn over that dialog.
 */
export function layerZIndex(depth: number): number {
  return 100 + depth;
}

/** Depth of the innermost open layer; 0 when none is open. */
export function topLayerDepth(): number {
  return layers.reduce((deepest, item) => Math.max(deepest, item.depth), 0);
}

/** One Escape owner across modal dialogs and portalled popovers. */
export function useDismissableLayer({ enabled = true, root, onClose, modal = false, initialFocus, trigger }: {
  enabled?: boolean;
  root: RefObject<HTMLElement>;
  onClose: () => void;
  modal?: boolean;
  initialFocus?: RefObject<HTMLElement>;
  trigger?: RefObject<HTMLElement>;
}) {
  const depth = useContext(LayerDepth) + 1;
  const latest = useRef({ onClose, initialFocus, trigger });
  latest.current = { onClose, initialFocus, trigger };
  useLayoutEffect(() => {
    if (!enabled) return;
    const entry = { token: {}, depth };
    layers.push(entry);
    const top = () => layers.reduce<typeof entry | undefined>((best, item) => !best || item.depth >= best.depth ? item : best, undefined) === entry;
    const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const focusFirst = () => (latest.current.initialFocus?.current ?? (root.current && focusable(root.current)[0]) ?? root.current)?.focus();
    if (modal && top()) focusFirst();
    const onKey = (event: KeyboardEvent) => {
      if (!top() || event.defaultPrevented) return;
      if (event.key === 'Escape') {
        event.preventDefault();
        event.stopImmediatePropagation();
        latest.current.onClose();
      } else if (modal && event.key === 'Tab' && root.current) {
        const items = focusable(root.current);
        const first = items[0];
        const last = items[items.length - 1];
        if (!first || (event.shiftKey && (document.activeElement === first || document.activeElement === root.current)) ||
            (!event.shiftKey && (document.activeElement === last || !root.current.contains(document.activeElement)))) {
          event.preventDefault();
          (event.shiftKey ? last ?? root.current : first ?? root.current).focus();
        }
      }
    };
    const onFocus = (event: FocusEvent) => {
      if (modal && top() && root.current && event.target instanceof Node && !root.current.contains(event.target)) focusFirst();
    };
    window.addEventListener('keydown', onKey, true);
    document.addEventListener('focusin', onFocus);
    return () => {
      layers.splice(layers.indexOf(entry), 1);
      window.removeEventListener('keydown', onKey, true);
      document.removeEventListener('focusin', onFocus);
      const target = latest.current.trigger?.current ?? opener;
      if (target?.isConnected) target.focus();
    };
  }, [enabled, root, modal, depth]);
  return depth;
}

export function Dialog({ children, label, onClose, onEscape = onClose, className = '', initialFocus, backdropTestId }: {
  children: ReactNode;
  label: string;
  onClose: () => void;
  onEscape?: () => void;
  className?: string;
  initialFocus?: RefObject<HTMLElement>;
  backdropTestId?: string;
}) {
  const root = useRef<HTMLDivElement>(null);
  const depth = useDismissableLayer({ root, onClose: onEscape, modal: true, initialFocus });
  return <LayerDepth.Provider value={depth}><Portal>
    <div data-escape-layer="dialog" data-testid={backdropTestId}
      style={{ zIndex: layerZIndex(depth) }}
      className="fixed inset-0 z-50 flex items-center justify-center p-4 bg-overlay-scrim"
      // React bubbles portal events through the component tree, so without
      // these a click inside the dialog also reaches the opener's handlers
      // (a message row's action, say). The dialog is the end of the line.
      onMouseDown={event => event.stopPropagation()}
      onClick={event => { event.stopPropagation(); if (event.target === event.currentTarget) onClose(); }}>
      <div ref={root} role="dialog" aria-modal="true" aria-label={label} tabIndex={-1}
        className={`max-h-[calc(100dvh-2rem)] min-w-0 focus:outline-none ${className}`}>
        {children}
      </div>
    </div>
  </Portal></LayerDepth.Provider>;
}
