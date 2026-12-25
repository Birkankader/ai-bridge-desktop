import { useEffect, useLayoutEffect, useRef, type RefObject } from 'react';
import { topLayerDepth } from './Dialog';
import { draftInProgressElsewhere, typedTextOf, typingTargetOf } from '@/utils/typingTarget';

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

/** Marks the root of a surface that stays open while the user works beside it (see {@link useEscapeLayer}). */
const BESIDE = '[data-escape-beside]';
const LAYER_OVER = LAYER_MARKUP.split(', ').map((mark) => `${mark}:not(${BESIDE})`).join(', ');

/** The attribute that marks the chat composer, so a key pressed in it can be told from one in any other field. */
export const COMPOSER_ATTRIBUTE = 'data-composer';
const COMPOSER = `[${COMPOSER_ATTRIBUTE}]`;

let passiveLayers = 0;
/** Those of them that stay open while the user works beside them. */
let besideLayers = 0;

/**
 * Announce that a surface which handles Escape itself is open while [open] is
 * true, so the waiting card leaves the key to it. The surface still closes
 * itself; this only tells everyone else not to.
 *
 * [beside] is for one that stays open while the user goes on in the chat, such as the find bar: Escape is
 * its own all that time, but the keyboard only while the focus is in it (`data-escape-beside` marks its root).
 */
export function useEscapeLayer(open: boolean, beside = false): void {
  useLayoutEffect(() => {
    if (!open) return;
    passiveLayers += 1;
    if (beside) besideLayers += 1;
    return () => {
      passiveLayers -= 1;
      if (beside) besideLayers -= 1;
    };
  }, [open, beside]);
}

/** Whether something other than a waiting card currently takes Escape. */
export function isEscapeLayerOpen(root: ParentNode = document): boolean {
  return passiveLayers > 0 || topLayerDepth() > 0 || root.querySelector(LAYER_MARKUP) !== null;
}

/** Whether [element] is in something open above the page, so taking the focus from it would take it out of a dialog. */
export function isInOpenLayer(element: Element | null): boolean {
  return element?.closest(LAYER_MARKUP) != null;
}

/**
 * Whether a card that appears now leaves the keyboard where it is: in a draft being written, or in
 * what is open above the page (a list, a menu, a dialog), unless the card is drawn in that. The Enter
 * meant for a row of an open list would answer the card instead.
 */
export function keyboardIsBusyElsewhere(card: HTMLElement | null): boolean {
  if (draftInProgressElsewhere(card)) return true;
  if (!isInOpenLayer(card)) {
    return document.activeElement?.closest(BESIDE) != null
      || passiveLayers > besideLayers || topLayerDepth() > 0 || document.querySelector(LAYER_OVER) !== null;
  }
  const at = document.activeElement?.closest(LAYER_MARKUP);
  return at != null && !at.contains(card);
}

/**
 * What takes the keyboard in a card that waits on the user, the chat's own card before a subtask's; null while
 * none waits. `data-card-focus` marks it: the answer Enter gives, a field, or the card itself.
 */
export function waitingCardFocus(): HTMLElement | null {
  return document.querySelector<HTMLElement>('[data-card-focus]:not(:disabled)');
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
      // An Escape still held from the list it closed is not meant for the card.
      if (event.key !== 'Escape' || event.repeat) return;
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
