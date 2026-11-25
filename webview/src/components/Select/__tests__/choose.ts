import { fireEvent } from '@testing-library/react';

/** The options a Select's list offers, in order. Opens the list and closes it again. */
export function offeredOptions(trigger: HTMLElement): { value: string; label: string }[] {
  fireEvent.click(trigger);
  const options = Array.from(listOf(trigger).querySelectorAll<HTMLButtonElement>('[role="option"]'))
    // The first span holds the label; the chosen one also carries a check mark.
    .map(option => ({ value: option.value, label: option.querySelector('span')?.textContent ?? '' }));
  fireEvent.click(trigger);
  return options;
}

/** Opens a Select and clicks the option with this value, as a user picks one. */
export function chooseValue(trigger: HTMLElement, value: string) {
  fireEvent.click(trigger);
  const option = Array.from(listOf(trigger).querySelectorAll<HTMLButtonElement>('[role="option"]'))
    .find(each => each.value === value);
  if (!option) throw new Error(`The list offers no option of value ${JSON.stringify(value)}`);
  fireEvent.click(option);
}

function listOf(trigger: HTMLElement): HTMLElement {
  const id = trigger.getAttribute('aria-controls');
  const list = id ? document.getElementById(id) : null;
  if (!list) throw new Error('The Select did not open: it is disabled, or this is not its trigger');
  return list;
}
