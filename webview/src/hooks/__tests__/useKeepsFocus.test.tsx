import { useRef } from 'react';
import { act, render, screen } from '@testing-library/react';
import { expect, it } from 'vitest';
import { useKeepsFocus } from '../useKeepsFocus';

function Control({ saving }: { saving: boolean }) {
  const ref = useRef<HTMLButtonElement>(null);
  useKeepsFocus(ref, saving);
  return <><button ref={ref} disabled={saving}>Save</button><button>Elsewhere</button></>;
}
const control = () => screen.getByRole('button', { name: 'Save' });
/** What a browser does to a focused control that was disabled, at its next drawing. */
const loseFocus = () => act(() => {
  document.body.tabIndex = -1;
  document.body.focus();
});

it('gives the keyboard back to a control that was disabled while it saved', () => {
  const { rerender } = render(<Control saving={false} />);
  control().focus();
  rerender(<Control saving />);
  loseFocus();
  expect(document.body).toHaveFocus();
  rerender(<Control saving={false} />);
  expect(control()).toHaveFocus();
});

it('leaves the keyboard with who has moved on, and with who never had the control', () => {
  const { rerender } = render(<Control saving={false} />);
  control().focus();
  rerender(<Control saving />);
  screen.getByRole('button', { name: 'Elsewhere' }).focus();
  rerender(<Control saving={false} />);
  expect(screen.getByRole('button', { name: 'Elsewhere' })).toHaveFocus();

  loseFocus();
  rerender(<Control saving />);
  rerender(<Control saving={false} />);
  expect(document.body).toHaveFocus();
});
