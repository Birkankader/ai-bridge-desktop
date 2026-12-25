import { useEffect, useRef, type KeyboardEvent, type RefObject } from 'react';

// A slider in the list is no choice: an arrow that walked onto it would go on changing its value.
const choicesIn = (list: HTMLElement | null) => (
  Array.from(list?.querySelectorAll<HTMLElement>('button:not(:disabled):not([role="slider"])') ?? [])
);

/**
 * The keyboard in a list that opens over the composer. It goes into the list once each time `ready`
 * comes on (the list is drawn and holds its choices): onto the choice in force, which the list marks
 * with `data-chosen`, else the first one. From there the arrows, Home and End go along the choices; a
 * field or a slider in the list, which Tab reaches, keeps those keys for itself.
 */
export function useChoiceKeys(list: RefObject<HTMLElement>, ready = true): (event: KeyboardEvent) => void {
  const entered = useRef(false);
  useEffect(() => {
    if (!ready) entered.current = false;
    if (!ready || entered.current) return;
    const start = list.current?.querySelector<HTMLElement>('[data-chosen]:not(:disabled)') ?? choicesIn(list.current)[0];
    if (!start) return;
    entered.current = true;
    start.focus();
  });
  return (event) => {
    if (event.defaultPrevented || event.target instanceof HTMLInputElement) return;
    const choices = choicesIn(list.current);
    if (choices.length === 0) return;
    const at = choices.indexOf(document.activeElement as HTMLElement);
    const next = event.key === 'ArrowDown' ? (at + 1) % choices.length
      : event.key === 'ArrowUp' ? (at <= 0 ? choices.length : at) - 1
        : event.key === 'Home' ? 0
          : event.key === 'End' ? choices.length - 1
            : null;
    if (next === null) return;
    event.preventDefault();
    choices[next].focus();
  };
}
