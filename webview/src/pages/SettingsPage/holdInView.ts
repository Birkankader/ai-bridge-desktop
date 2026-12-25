/** The first thing in a setting that takes the keyboard. */
const CONTROL = 'input:not([disabled]),select:not([disabled]),textarea:not([disabled]),button:not([disabled])';

/** How long a page may still be filling with what it asked the core for. */
const SETTLE_MS = 2000;

/** What a person does to move on their own; from then on the page stays where they put it. */
const OWN_MOVES = ['wheel', 'touchstart', 'pointerdown', 'keydown'] as const;

/** Ends the hold before this one: there is one place at a time to be. */
let endLast = () => {};

/**
 * Brings the setting someone came for into view and puts the keyboard on its control, or on the
 * frame itself for a panel, whose first control is rarely what was looked for. Rows that wait for
 * the core are drawn a moment later and push the rest of the page about, so the setting is brought
 * back into view while the page settles, until the person moves on their own.
 */
export function holdInView(frame: HTMLElement, { panel }: { panel: boolean }): void {
  endLast();
  const page = frame.closest<HTMLElement>('#settings-page');
  const aim = () => {
    // A setting taller than the page starts at its heading.
    const tall = page !== null && frame.offsetHeight > page.clientHeight;
    frame.scrollIntoView?.({ block: tall ? 'start' : 'center' });
  };
  const takeKeyboard = () => {
    ((panel ? null : frame.querySelector<HTMLElement>(CONTROL)) ?? frame).focus({ preventScroll: true });
  };
  aim();
  takeKeyboard();
  if (typeof ResizeObserver === 'undefined') return;

  const observer = new ResizeObserver(() => {
    aim();
    if (document.activeElement === frame) takeKeyboard();
  });
  observer.observe(frame);
  const body = frame.closest('.workbench-settings-content');
  if (body) observer.observe(body);

  const stop = () => {
    observer.disconnect();
    clearTimeout(timer);
    for (const move of OWN_MOVES) window.removeEventListener(move, stop, true);
  };
  const timer = setTimeout(stop, SETTLE_MS);
  for (const move of OWN_MOVES) window.addEventListener(move, stop, { capture: true, passive: true });
  endLast = stop;
}
