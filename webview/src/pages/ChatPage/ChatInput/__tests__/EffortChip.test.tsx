import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { EffortChip } from '../EffortChip';

const effort = vi.hoisted(() => ({
  state: {} as Record<string, unknown>,
  setLevel: vi.fn(),
  enableUltracode: vi.fn(),
}));

vi.mock('@/hooks/useEffort', () => ({ useEffort: () => effort.state }));

function setEffort(overrides: Record<string, unknown> = {}) {
  effort.state = {
    supportsEffort: true,
    levels: ['low', 'medium', 'high'],
    current: 'high',
    def: { key: 'high', label: 'High', filledDots: 3, totalDots: 3 },
    ultracodeAvailable: false,
    ultracodeEnabled: false,
    isSaving: false,
    setLevel: effort.setLevel,
    enableUltracode: effort.enableUltracode,
    ...overrides,
  };
}

const onDone = vi.fn();

beforeEach(() => setEffort());
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

describe('EffortChip', () => {
  it('names the current level on the chip and draws nothing for a model without effort', () => {
    const { container, rerender } = render(<EffortChip onDone={onDone} />);
    expect(screen.getByRole('button', { name: 'Effort: High' })).toHaveTextContent('High');

    setEffort({ supportsEffort: false });
    rerender(<EffortChip onDone={onDone} />);
    expect(container).toBeEmptyDOMElement();
  });

  it('lists auto and the levels of the model with the current one checked, and picks one', () => {
    render(<EffortChip onDone={onDone} />);
    const chip = screen.getByRole('button', { name: 'Effort: High' });
    expect(chip).toHaveAttribute('aria-expanded', 'false');

    fireEvent.click(chip);
    expect(chip).toHaveAttribute('aria-expanded', 'true');
    const items = screen.getAllByRole('menuitemradio');
    expect(items.map(item => item.textContent?.replace('✓', ''))).toEqual(['Auto', 'Low', 'Medium', 'High']);
    expect(screen.getByRole('menuitemradio', { name: /High/ })).toHaveAttribute('aria-checked', 'true');
    expect(screen.getByRole('menuitemradio', { name: 'Low' })).toHaveAttribute('aria-checked', 'false');
    // Opening puts focus on the current level so the arrows work at once.
    expect(screen.getByRole('menuitemradio', { name: /High/ })).toHaveFocus();

    fireEvent.click(screen.getByRole('menuitemradio', { name: 'Low' }));
    expect(effort.setLevel).toHaveBeenCalledExactlyOnceWith('low');
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
    // The composer takes the keyboard back: the button that was pressed is gone.
    expect(onDone).toHaveBeenCalledTimes(1);
  });

  it('leaves the keyboard alone when a press elsewhere closes the list', () => {
    render(<EffortChip onDone={onDone} />);
    fireEvent.click(screen.getByRole('button', { name: 'Effort: High' }));
    fireEvent.mouseDown(document.body);
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
    expect(onDone).not.toHaveBeenCalled();
  });

  it('offers ultracode when it is available and turns it on through the same setting', () => {
    setEffort({ ultracodeAvailable: true });
    render(<EffortChip onDone={onDone} />);
    fireEvent.click(screen.getByRole('button', { name: 'Effort: High' }));
    fireEvent.click(screen.getByRole('menuitemradio', { name: /Ultracode/ }));
    expect(effort.enableUltracode).toHaveBeenCalledTimes(1);
  });

  it('moves with the arrow keys and closes on Escape without leaving the key to anything else', () => {
    const outside = vi.fn();
    window.addEventListener('keydown', outside);
    render(<EffortChip onDone={onDone} />);
    fireEvent.click(screen.getByRole('button', { name: 'Effort: High' }));

    fireEvent.keyDown(screen.getByRole('menu'), { key: 'ArrowDown' });
    expect(screen.getByRole('menuitemradio', { name: 'Auto' })).toHaveFocus();

    outside.mockClear();
    fireEvent.keyDown(document.activeElement as HTMLElement, { key: 'Escape' });
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
    expect(onDone).toHaveBeenCalledTimes(1);
    expect(outside).not.toHaveBeenCalled();
    window.removeEventListener('keydown', outside);
  });

  it('does not open while a change is being saved', () => {
    setEffort({ isSaving: true });
    render(<EffortChip onDone={onDone} />);
    expect(screen.getByRole('button', { name: 'Effort: High' })).toBeDisabled();
  });
});
