import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import { ApprovalPanel } from '../ApprovalPanel';
import { TitleWithFileLink } from '../PermissionBanner/TitleWithFileLink';

const options = [
  { key: '1', label: 'Yes' },
  { key: '2', label: 'Yes, for this session' },
  { key: '3', label: 'No' },
];

function renderPanel(overrides: Partial<Parameters<typeof ApprovalPanel>[0]> = {}) {
  const props = {
    title: 'Run this command?',
    options,
    onOptionSelect: vi.fn(),
    onCancel: vi.fn(),
    ...overrides,
  };
  render(<ApprovalPanel {...props} />);
  return props;
}

function focus(element: HTMLElement) {
  act(() => element.focus());
}

describe('ApprovalPanel keyboard ownership', () => {
  it('opens the focused diff link with Enter without answering the permission', async () => {
    const user = userEvent.setup();
    const onOpen = vi.fn();
    const props = renderPanel({
      title: <TitleWithFileLink template="Write to FILE?" marker="FILE" file="cart.js" onOpen={onOpen} />,
    });
    focus(screen.getByRole('button', { name: 'cart.js' }));

    await user.keyboard('{Enter}');

    expect(onOpen).toHaveBeenCalledTimes(1);
    expect(props.onOptionSelect).not.toHaveBeenCalled();
  });

  it('collapses and expands with Enter without answering the permission', async () => {
    const user = userEvent.setup();
    const props = renderPanel();
    focus(screen.getByRole('button', { name: 'Collapse' }));

    await user.keyboard('{Enter}');
    expect(screen.queryByRole('button', { name: '1 Yes' })).not.toBeInTheDocument();
    focus(screen.getByRole('button', { name: 'Expand' }));
    await user.keyboard('{Enter}');

    expect(screen.getByRole('button', { name: '1 Yes' })).toBeInTheDocument();
    expect(props.onOptionSelect).not.toHaveBeenCalled();
  });

  it('lets Enter activate the cancel hint instead of the last selected option', async () => {
    const user = userEvent.setup();
    const props = renderPanel();
    focus(screen.getByRole('button', { name: 'Esc to cancel' }));

    await user.keyboard('{Enter}');

    expect(props.onCancel).toHaveBeenCalledTimes(1);
    expect(props.onOptionSelect).not.toHaveBeenCalled();
  });

  it('uses native Enter to activate exactly the focused option once', async () => {
    const user = userEvent.setup();
    const props = renderPanel();
    focus(screen.getByRole('button', { name: '3 No' }));

    await user.keyboard('{Enter}');

    expect(props.onOptionSelect).toHaveBeenCalledExactlyOnceWith(2);
  });

  it('keeps number and arrow shortcuts when an option owns focus', async () => {
    const user = userEvent.setup();
    const props = renderPanel();

    await user.keyboard('{ArrowDown}');
    expect(screen.getByRole('button', { name: '2 Yes, for this session' })).toHaveFocus();
    await user.keyboard('3');

    expect(props.onOptionSelect).toHaveBeenCalledExactlyOnceWith(2);
  });

  it('keeps bare-body shortcuts after focus is released', () => {
    const props = renderPanel();
    act(() => (document.activeElement as HTMLElement).blur());
    expect(document.body).toHaveFocus();

    fireEvent.keyDown(document.body, { key: 'ArrowDown' });
    expect(screen.getByRole('button', { name: '2 Yes, for this session' })).toHaveFocus();
    act(() => (document.activeElement as HTMLElement).blur());
    fireEvent.keyDown(document.body, { key: 'Enter' });

    expect(props.onOptionSelect).toHaveBeenCalledExactlyOnceWith(1);
  });

  it('takes no answer from a key still held from before the card had the keyboard', () => {
    const props = renderPanel();
    // The Enter that chose a row of a list which then closed goes on repeating with the focus nowhere.
    act(() => (document.activeElement as HTMLElement).blur());
    fireEvent.keyDown(document.body, { key: 'Enter', repeat: true });
    fireEvent.keyDown(document.body, { key: '1', repeat: true });
    expect(props.onOptionSelect).not.toHaveBeenCalled();
    // On the answer itself the browser would click: the repeat is stopped there, a fresh press is not.
    const first = screen.getByRole('button', { name: '1 Yes' });
    focus(first);
    expect(fireEvent.keyDown(first, { key: 'Enter', repeat: true })).toBe(false);
    expect(fireEvent.keyDown(first, { key: 'Enter' })).toBe(true);
    // Moving along the answers with a held arrow is fine.
    fireEvent.keyDown(first, { key: 'ArrowDown', repeat: true });
    expect(screen.getByRole('button', { name: '2 Yes, for this session' })).toHaveFocus();
  });

  it('does not take keys from a button outside the panel, including window dispatches', async () => {
    const user = userEvent.setup();
    const onOutside = vi.fn();
    render(<button onClick={onOutside}>Outside action</button>);
    const props = renderPanel();
    const outside = screen.getByRole('button', { name: 'Outside action' });
    focus(outside);

    for (const key of ['1', 'ArrowUp', 'ArrowDown', 'Enter']) {
      expect(fireEvent.keyDown(outside, { key })).toBe(true);
      expect(fireEvent.keyDown(window, { key })).toBe(true);
    }
    await user.keyboard('{Enter}');

    expect(outside).toHaveFocus();
    expect(onOutside).toHaveBeenCalledTimes(1);
    expect(props.onOptionSelect).not.toHaveBeenCalled();
  });

  it('does not take number/arrow/Enter keys from other interactive panel controls', () => {
    const props = renderPanel({
      preview: <div>
        <a href="#preview" data-testid="link">Preview link</a>
        <select aria-label="Preview setting"><option>One</option><option>Two</option></select>
        <div role="slider" tabIndex={0} aria-label="Preview slider" />
        <button>Preview action</button>
      </div>,
    });
    const controls = [
      screen.getByTestId('link'),
      screen.getByRole('combobox'),
      screen.getByRole('slider'),
      screen.getByRole('button', { name: 'Preview action' }),
      screen.getByRole('button', { name: 'Collapse' }),
    ];
    for (const control of controls) {
      focus(control);
      for (const key of ['1', 'ArrowUp', 'ArrowDown', 'Enter']) {
        expect(fireEvent.keyDown(control, { key })).toBe(true);
      }
    }

    expect(props.onOptionSelect).not.toHaveBeenCalled();
  });

  it('does not answer when an interactive preview control lives in a shadow root', () => {
    const props = renderPanel({ preview: <div data-testid="shadow-host" /> });
    const shadow = screen.getByTestId('shadow-host').attachShadow({ mode: 'open' });
    const button = document.createElement('button');
    shadow.appendChild(button);
    focus(button);

    for (const key of ['1', 'ArrowUp', 'Enter']) {
      expect(fireEvent.keyDown(button, { key, bubbles: true, composed: true })).toBe(true);
    }

    expect(props.onOptionSelect).not.toHaveBeenCalled();
  });

  it.each(['ctrlKey', 'metaKey', 'altKey', 'shiftKey'])(
    'does not use modified approval shortcuts (%s)', modifier => {
      const props = renderPanel();
      const option = screen.getByRole('button', { name: '1 Yes' });
      for (const key of ['1', 'ArrowDown', 'Enter', 'Escape']) {
        expect(fireEvent.keyDown(option, { key, [modifier]: true })).toBe(true);
      }

      expect(option).toHaveFocus();
      expect(props.onOptionSelect).not.toHaveBeenCalled();
      expect(props.onCancel).not.toHaveBeenCalled();
    },
  );

  it.each([{ isComposing: true }, { keyCode: 229 }])('does not answer or cancel during IME composition (%j)', ime => {
    const props = renderPanel();
    const option = screen.getByRole('button', { name: '1 Yes' });
    for (const key of ['1', 'ArrowDown', 'Enter', 'Escape']) {
      expect(fireEvent.keyDown(option, { key, ...ime })).toBe(true);
    }

    expect(option).toHaveFocus();
    expect(props.onOptionSelect).not.toHaveBeenCalled();
    expect(props.onCancel).not.toHaveBeenCalled();
  });

  it('preserves IME and modified editing keys in feedback, then submits on a plain Enter', async () => {
    const onTextSubmit = vi.fn();
    const props = renderPanel({ onTextSubmit });
    const input = screen.getByRole('textbox');
    focus(input);
    fireEvent.change(input, { target: { value: 'Please use the other file.' } });
    const events = [
      { key: 'Enter', isComposing: true },
      { key: 'Enter', keyCode: 229 },
      { key: 'Escape', isComposing: true },
      { key: 'Enter', shiftKey: true },
      { key: 'ArrowUp', ctrlKey: true },
      { key: 'ArrowDown', shiftKey: true },
    ];
    for (const event of events) expect(fireEvent.keyDown(input, event)).toBe(true);

    expect(input).toHaveFocus();
    expect(onTextSubmit).not.toHaveBeenCalled();
    expect(props.onOptionSelect).not.toHaveBeenCalled();
    expect(props.onCancel).not.toHaveBeenCalled();
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => expect(onTextSubmit).toHaveBeenCalledExactlyOnceWith('Please use the other file.'));
  });
});
