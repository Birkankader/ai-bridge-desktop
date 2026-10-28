import { useEffect, useLayoutEffect, useRef, type RefObject } from 'react';
import { topLayerDepth } from './Dialog';
import { typedTextOf, typingTargetOf } from '@/utils/typingTarget';

/**
 * Who owns Escape.
 *
 * Escape closes the innermost thing that is open: a picker, a menu, a mention
 * list, the drawer, the review sheet, a dialog. The card that waits on the user
 * (permission, plan, question) is the outermost of them, because its Escape
 * does the most (it denies the request and ends the turn). It therefore asks
 * first whether anything else is open, and stands aside when so.
 *
 * Three kinds of layer count as open:
 *  - dismissable layers (`useDismissableLayer`: dialogs, the review sheet, the
 *    drawer, context menus, select lists), through their own registry;
 *  - passive layers, which keep their own Escape handler and only announce that
 *    they are open with {@link useEscapeLayer};
 *  - markup, for anything that says so with `data-escape-layer`, `role=dialog`
 *    or `aria-modal`.
 */
const LAYER_MARKUP = '[data-escape-layer], [role="dialog"], [aria-modal="true"]';

/** The attribute that marks the chat composer, so a key pressed in it can be told from one in any other field. */
export const COMPOSER_ATTRIBUTE = 'data-composer';
const COMPOSER = `[${COMPOSER_ATTRIBUTE}]`;

let passiveLayers = 0;

/**
 * Announce that a surface which handles Escape itself is open while [open] is
 * true, so the waiting card leaves the key to it. The surface still closes
 * itself; this only tells everyone else not to.
 */
export function useEscapeLayer(open: boolean): void {
  useLayoutEffect(() => {
    if (!open) return;
    passiveLayers += 1;
    return () => {
      passiveLayers -= 1;
    };
  }, [open]);
}

/** Whether something other than a waiting card currently takes Escape. */
export function isEscapeLayerOpen(root: ParentNode = document): boolean {
  return passiveLayers > 0 || topLayerDepth() > 0 || root.querySelector(LAYER_MARKUP) !== null;
}

/** Whether [target] is the chat composer's editor with nothing written in it. */
function isEmptyComposer(target: unknown): boolean {
  if (!(target instanceof HTMLElement) || !target.closest(COMPOSER)) return false;
  const field = typingTargetOf({ target });
  return field !== null && typedTextOf(field).trim() === '';
}

/**
 * Whether an Escape that reached the window is aimed at the card in [panel]:
 * focus is inside it, nowhere in particular (the page body), or in a composer
 * with nothing written in it. The card says "Esc to cancel" and an empty composer
 * has no use for the key, so it counts as the card's. Focus on anything else, a
 * draft in the composer above all, means the key is that control's, not the card's.
 *
 * The composed path is read, not `contains`, so a focused element inside a
 * shadow root (the review diff in the card) still counts as inside.
 */
export function escapeIsAimedAtCard(event: Pick<KeyboardEvent, 'composedPath' | 'target'>, panel: HTMLElement | null): boolean {
  const path = typeof event.composedPath === 'function' ? event.composedPath() : [event.target];
  const neutral = (node: unknown) => !(node instanceof HTMLElement) || node === document.body || node === document.documentElement;
  let target: unknown = path[0];
  // Window and body dispatches also occur once focus has been released; the
  // focused control, if any, is then the real target.
  if (neutral(target)) target = document.activeElement;
  if (neutral(target) || isEmptyComposer(target)) return true;
  return !!panel && (path.includes(panel) || panel.contains(target as Node));
}

/**
 * Escape for a card that waits on the user: runs [onEscape] only when no other
 * layer is open and the key is aimed at the card (see {@link escapeIsAimedAtCard}).
 *
 * Whether a layer is open is read when the key first reaches the window (the
 * capture phase), before any listener has had its say, and the card acts at the
 * end of the bubble phase. A layer that closes itself on the same key (a
 * picker, a menu) therefore cannot hand the same Escape on to the card through
 * a re-render that ran between the two listeners, and a card registered
 * earlier than the layer no longer wins by listener order.
 */
export function useCardEscape(panelRef: RefObject<HTMLElement>, onEscape: () => void): void {
  const latest = useRef(onEscape);
  latest.current = onEscape;

  useEffect(() => {
    let layerWasOpen = false;
    const onCapture = (event: KeyboardEvent) => {
      if (event.key === 'Escape') layerWasOpen = isEscapeLayerOpen();
    };
    const onBubble = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      const blocked = layerWasOpen;
      layerWasOpen = false;
      if (blocked || event.defaultPrevented) return;
      if (event.isComposing || event.keyCode === 229 || event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return;
      if (isEscapeLayerOpen() || !escapeIsAimedAtCard(event, panelRef.current)) return;
      event.preventDefault();
      latest.current();
    };
    window.addEventListener('keydown', onCapture, true);
    window.addEventListener('keydown', onBubble);
    return () => {
      window.removeEventListener('keydown', onCapture, true);
      window.removeEventListener('keydown', onBubble);
    };
  }, [panelRef]);
}
