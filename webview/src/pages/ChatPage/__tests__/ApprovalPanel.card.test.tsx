import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { StrictMode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ApprovalPanel } from '../ApprovalPanel';

const options = [
  { key: '1', label: 'Yes' },
  { key: '2', label: 'Yes, allow all commands this session' },
  { key: '3', label: 'No' },
];

function renderCard(overrides: Partial<Parameters<typeof ApprovalPanel>[0]> = {}) {
  const props = {
    title: 'Run this command?',
    subtitle: 'Runs the settings page tests',
    icon: <svg data-testid="card-icon" />,
    preview: <pre>bash ./scripts/build.sh wv-test</pre>,
    options,
    onOptionSelect: vi.fn(),
    onCancel: vi.fn(),
    ...overrides,
  };
  render(<ApprovalPanel {...props} />);
  return props;
}

afterEach(() => {
  cleanup();
  document.body.innerHTML = '';
});

describe('the ask card', () => {
  it('is a region named by its heading, with what is asked and the thing it is about', () => {
    renderCard();
    const heading = screen.getByRole('heading', { name: 'Run this command?' });
    expect(screen.getByRole('region', { name: 'Run this command?' })).toContainElement(heading);
    expect(screen.getByText('Runs the settings page tests')).toBeInTheDocument();
    expect(screen.getByText('bash ./scripts/build.sh wv-test')).toBeInTheDocument();
    expect(screen.getByTestId('card-icon')).toBeInTheDocument();
  });

  it('bounds itself, scrolls only its middle, and keeps the answers and the cancel hint visible', () => {
    renderCard();
    const section = screen.getByRole('region', { name: 'Run this command?' });
    // The card cannot grow past the space it has: a wall of explanation scrolls inside.
    expect(section.className).toContain('max-h-[calc(70vh-2rem)]');
    const body = section.querySelector('[data-approval-body]') as HTMLElement;
    expect(body).not.toBeNull();
    expect(body.className).toContain('overflow-y-auto');
    // The thing being approved lives in the scrolling body...
    expect(body).toContainElement(screen.getByText('bash ./scripts/build.sh wv-test'));
    // ...the answers and the Escape hint do not.
    expect(body).not.toContainElement(screen.getByRole('button', { name: '1 Yes' }));
    expect(body).not.toContainElement(screen.getByRole('button', { name: 'Esc to cancel' }));
    expect(screen.getByRole('button', { name: 'Esc to cancel' })).toBeVisible();
  });

  it('keeps the same three answers with the same names, and only the first is the solid one', () => {
    renderCard();
    const first = screen.getByRole('button', { name: '1 Yes' });
    const second = screen.getByRole('button', { name: '2 Yes, allow all commands this session' });
    const third = screen.getByRole('button', { name: '3 No' });
    expect(first.className).toContain('bg-accent-primary');
    expect(second.className).not.toContain('bg-accent-primary');
    expect(third.className).not.toContain('bg-accent-primary');
    // The Enter hint is decoration: it must not change what a screen reader announces.
    expect(first.querySelector('kbd')).toHaveAttribute('aria-hidden', 'true');
    expect(second.querySelector('kbd')).toBeNull();
  });

  it('answers by click and by number key as before', () => {
    const props = renderCard();
    fireEvent.click(screen.getByRole('button', { name: '2 Yes, allow all commands this session' }));
    expect(props.onOptionSelect).toHaveBeenLastCalledWith(1);
    act(() => (document.activeElement as HTMLElement | null)?.blur());
    fireEvent.keyDown(window, { key: '3' });
    expect(props.onOptionSelect).toHaveBeenLastCalledWith(2);
  });

  it('takes focus on the first answer when it appears, so Enter answers at once', () => {
    renderCard();
    expect(screen.getByRole('button', { name: '1 Yes' })).toHaveFocus();
  });

  describe('now that the composer stays while the card is up', () => {
    function composerWith(text: string) {
      const composer = document.createElement('div');
      composer.setAttribute('contenteditable', 'plaintext-only');
      composer.setAttribute('role', 'textbox');
      composer.tabIndex = 0;
      composer.textContent = text;
      document.body.appendChild(composer);
      composer.focus();
      return composer;
    }

    it('does not take focus from a draft being typed, so the next keystroke cannot answer', () => {
      const composer = composerWith('queue this for later');
      expect(composer).toHaveFocus();
      renderCard();
      expect(composer).toHaveFocus();
      expect(screen.getByRole('button', { name: '1 Yes' })).not.toHaveFocus();
    });

    it('still takes focus from an empty composer', () => {
      composerWith('');
      renderCard();
      expect(screen.getByRole('button', { name: '1 Yes' })).toHaveFocus();
    });

    // The mode list, the model picker, any menu or dialog: the Enter meant for a row there would allow the request.
    it('waits while a list over the box is open, and leaves the keyboard in it', () => {
      document.body.insertAdjacentHTML('beforeend', '<div data-escape-layer="modes"><button>Plan mode</button></div>');
      const plan = screen.getByRole('button', { name: 'Plan mode' });
      plan.focus();
      renderCard();
      expect(plan).toHaveFocus();
      cleanup();

      // The development server draws in strict mode, which runs every first effect twice.
      render(<StrictMode><ApprovalPanel title="Run this command?" options={options} onOptionSelect={vi.fn()} onCancel={vi.fn()} /></StrictMode>);
      expect(plan).toHaveFocus();
    });

    it('marks the answer in force, where a list that closes puts the keyboard', () => {
      renderCard();
      const marked = () => Array.from(document.querySelectorAll('[data-card-focus]'), element => element.textContent);
      expect(marked()).toEqual([screen.getByRole('button', { name: '1 Yes' }).textContent]);
      fireEvent.keyDown(window, { key: 'ArrowDown' });
      expect(marked()).toEqual([document.activeElement!.textContent]);
      expect(screen.getByRole('button', { name: '1 Yes' })).not.toHaveFocus();
    });

    it('takes the keyboard in the dialog it is drawn in, but not from a list open over that', () => {
      const card = { title: 'Run this command?', options, onOptionSelect: vi.fn(), onCancel: vi.fn() };
      const { rerender } = render(<div role="dialog"><button autoFocus>Close</button></div>);
      rerender(<div role="dialog"><button autoFocus>Close</button><ApprovalPanel {...card} /></div>);
      expect(screen.getByRole('button', { name: '1 Yes' })).toHaveFocus();
      cleanup();

      const menu = <div data-escape-layer><button autoFocus>Copy</button></div>;
      const second = render(<div role="dialog">{menu}</div>);
      second.rerender(<div role="dialog">{menu}<ApprovalPanel {...card} /></div>);
      expect(screen.getByRole('button', { name: 'Copy' })).toHaveFocus();
    });

    it('leaves a number typed into the draft in the draft', () => {
      const composer = composerWith('queue this');
      const props = renderCard();
      fireEvent.keyDown(composer, { key: '1' });
      expect(props.onOptionSelect).not.toHaveBeenCalled();
    });
  });
});
