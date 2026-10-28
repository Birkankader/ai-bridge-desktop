/**
 * Whether the user is not looking at this window, so an alert about it is worth raising.
 *
 * A window is "away" when it is hidden (`document.hidden`). It can also be fully visible and still
 * not be what the user is looking at, because another application has the focus (the editor beside
 * it, say), and `document.hidden` stays false for it. That counts as away too: it is what a
 * notification is for.
 */
export function isUserAway(): boolean {
  if (document.hidden) return true;
  return !document.hasFocus();
}
