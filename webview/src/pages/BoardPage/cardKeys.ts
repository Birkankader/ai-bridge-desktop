import type { KeyboardEvent } from 'react';

const CARD = '[data-issue-key]';
const LANE = '[data-board-column]';
const OPEN = '.board-card__open';

function cardsOf(lane: Element): HTMLElement[] {
  return [...lane.querySelectorAll<HTMLElement>(CARD)];
}

/**
 * The board's arrow keys, on its well: from a card's button, Up and Down go to the card above and
 * below in the same lane, Home and End to its first and last card, and Left and Right to the
 * nearest card at the same height in the next lane that has one (mirrored for a right-to-left
 * page). The focus lands on that card's open button, so Enter opens it and the card's own move
 * button is one Tab away. Keys on anything else, or with a modifier, are left alone.
 */
export function moveCardFocus(event: KeyboardEvent<HTMLElement>): void {
  if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
  if (!['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) return;
  const target = event.target as HTMLElement;
  if (target.tagName !== 'BUTTON') return;
  const card = target.closest<HTMLElement>(CARD);
  const lane = card?.closest(LANE);
  if (!card || !lane) return;
  const cards = cardsOf(lane);
  const index = cards.indexOf(card);
  let next: HTMLElement | undefined;
  if (event.key === 'ArrowUp') next = cards[index - 1];
  else if (event.key === 'ArrowDown') next = cards[index + 1];
  else if (event.key === 'Home') next = cards[0];
  else if (event.key === 'End') next = cards[cards.length - 1];
  else {
    const rtl = getComputedStyle(event.currentTarget).direction === 'rtl';
    const forward = (event.key === 'ArrowRight') !== rtl;
    const lanes = [...event.currentTarget.querySelectorAll(LANE)];
    const from = lanes.indexOf(lane);
    for (let at = from + (forward ? 1 : -1); at >= 0 && at < lanes.length; at += forward ? 1 : -1) {
      const others = cardsOf(lanes[at]);
      if (others.length > 0) {
        next = others[Math.min(index, others.length - 1)];
        break;
      }
    }
  }
  // At the edge the key does nothing, and the lane does not scroll under it either.
  event.preventDefault();
  if (!next || next === card) return;
  const button = next.querySelector<HTMLElement>(OPEN);
  button?.focus();
  button?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
}
