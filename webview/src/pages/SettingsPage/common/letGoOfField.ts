/**
 * Lets go of the field being typed in. A field here saves when it loses focus, and one that is taken
 * off the page never does, so whatever takes it off calls this first. (A click usually moves the
 * focus by itself; WebKit does not move it to a button.)
 */
export function letGoOfField() {
  const field = document.activeElement;
  if (field instanceof HTMLInputElement || field instanceof HTMLTextAreaElement) field.blur();
}
