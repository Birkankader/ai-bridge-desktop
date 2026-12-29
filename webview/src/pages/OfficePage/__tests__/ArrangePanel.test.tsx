import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { ArrangePanel, arrangeKey } from '../ArrangePanel';
import type { ArrangeHandle } from '../room/arrange';
import type { DeskSlot } from '../room/items';
import { BIG_STEP, STEP, TURN_STEP } from '../room/places';

const SLOTS: DeskSlot[] = ['monitor', 'keyboard', 'mouse'];

/** The last of a list: the panel rendered last in a test that renders two. */
function last<T>(items: T[]): T {
  return items[items.length - 1];
}

function fakeHandle() {
  return {
    slots: vi.fn(() => SLOTS),
    select: vi.fn(),
    move: vi.fn(),
    turn: vi.fn(),
    reset: vi.fn(),
    arrangement: vi.fn(() => ({})),
  } satisfies ArrangeHandle;
}

function renderPanel(change: Partial<Parameters<typeof ArrangePanel>[0]> = {}) {
  const handle = fakeHandle();
  const props = {
    handle,
    slots: SLOTS,
    selected: null as DeskSlot | null,
    dirty: false,
    busy: false,
    error: null as string | null,
    onSave: vi.fn(),
    onCancel: vi.fn(),
    ...change,
  };
  return { handle, props, ...render(<ArrangePanel {...props} />) };
}

describe('arrangeKey', () => {
  it('moves with the arrows, a bigger step with Shift, and turns with Q and E', () => {
    const key = (key: string, shiftKey = false) => arrangeKey({ key, shiftKey }, SLOTS, 'mouse');
    expect(key('ArrowLeft')).toEqual({ move: [-STEP, 0] });
    expect(key('ArrowRight')).toEqual({ move: [STEP, 0] });
    expect(key('ArrowUp')).toEqual({ move: [0, STEP] });
    expect(key('ArrowDown', true)).toEqual({ move: [0, -BIG_STEP] });
    expect(key('q')).toEqual({ turn: TURN_STEP });
    expect(key('E')).toEqual({ turn: -TURN_STEP });
    expect(key('Escape')).toBe('cancel');
    expect(key('a')).toBeNull();
  });

  it('chooses the next thing with Tab and the one before with Shift+Tab, round the desk', () => {
    const tab = (selected: DeskSlot | null, shiftKey = false) => arrangeKey({ key: 'Tab', shiftKey }, SLOTS, selected);
    expect(tab(null)).toEqual({ select: 'monitor' });
    expect(tab('monitor')).toEqual({ select: 'keyboard' });
    expect(tab('mouse')).toEqual({ select: 'monitor' });
    expect(tab(null, true)).toEqual({ select: 'mouse' });
    expect(tab('monitor', true)).toEqual({ select: 'mouse' });
    expect(tab('keyboard', true)).toEqual({ select: 'monitor' });
    expect(arrangeKey({ key: 'Tab', shiftKey: false }, [], null)).toBeNull();
  });
});

describe('ArrangePanel', () => {
  it('lists the things on the desk and chooses one, or none with a second click', () => {
    const { handle } = renderPanel();
    expect(screen.getByRole('heading', { name: 'Arranging your desk' })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Keyboard' }));
    expect(handle.select).toHaveBeenCalledWith('keyboard');

    const chosen = renderPanel({ selected: 'mouse' });
    const mouse = last(screen.getAllByRole('button', { name: 'Mouse' }));
    expect(mouse).toHaveAttribute('aria-pressed', 'true');
    fireEvent.click(mouse);
    expect(chosen.handle.select).toHaveBeenCalledWith(null);
  });

  it('turns the chosen thing with its buttons, which wait for a choice', () => {
    renderPanel();
    expect(screen.getByRole('button', { name: 'Turn left' })).toBeDisabled();
    const { handle } = renderPanel({ selected: 'monitor' });
    fireEvent.click(last(screen.getAllByRole('button', { name: 'Turn left' })));
    fireEvent.click(last(screen.getAllByRole('button', { name: 'Turn right' })));
    expect(handle.turn).toHaveBeenNthCalledWith(1, 'monitor', TURN_STEP);
    expect(handle.turn).toHaveBeenNthCalledWith(2, 'monitor', -TURN_STEP);
  });

  it('saves only a change, cancels, goes back to the standard places and says what went wrong', () => {
    const { handle, props } = renderPanel({ error: 'The office server did not take it.' });
    expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled();
    expect(screen.getByRole('alert')).toHaveTextContent('The office server did not take it.');
    fireEvent.click(screen.getByRole('button', { name: 'Reset to the standard places' }));
    expect(handle.reset).toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(props.onCancel).toHaveBeenCalled();

    const changed = renderPanel({ dirty: true });
    fireEvent.click(last(screen.getAllByRole('button', { name: 'Save' })));
    expect(changed.props.onSave).toHaveBeenCalled();
  });

  it("takes the user's own thing off with its button or Delete, never what every desk comes with, and puts spare ones on", () => {
    const onTakeOff = vi.fn();
    const onPutOn = vi.fn();
    const own = { monitor: 'Wide monitor' };
    const spare = [{ item: 'deco.duck', name: 'Rubber duck', fits: true }, { item: 'lamp.lava', name: 'Lava lamp', fits: false }];
    const { props, rerender } = renderPanel({ selected: 'monitor', own, spare, onTakeOff, onPutOn });
    expect(screen.getByRole('button', { name: 'Wide monitor' })).toHaveAttribute('aria-pressed', 'true');
    fireEvent.click(screen.getByRole('button', { name: 'Take off the desk' }));
    fireEvent.keyDown(window, { key: 'Delete' });
    expect(onTakeOff.mock.calls).toEqual([['monitor'], ['monitor']]);
    fireEvent.click(screen.getByRole('button', { name: 'Rubber duck' }));
    expect(onPutOn).toHaveBeenCalledWith('deco.duck');
    expect(screen.getByRole('button', { name: 'Lava lamp' })).toBeDisabled();
    rerender(<ArrangePanel {...props} selected="keyboard" />);
    expect(screen.getByRole('button', { name: 'Take off the desk' })).toBeDisabled();
    fireEvent.keyDown(window, { key: 'Delete' });
    expect(onTakeOff).toHaveBeenCalledTimes(2);
  });

  it('waits while there is no handle or a save is under way, but can always be cancelled', () => {
    renderPanel({ handle: null, dirty: true });
    expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Keyboard' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Cancel' })).toBeEnabled();
    renderPanel({ busy: true, dirty: true });
    expect(last(screen.getAllByRole('button', { name: 'Save' }))).toBeDisabled();
  });

  it('moves, turns and chooses with the keys, and Escape cancels', () => {
    const { handle, props } = renderPanel({ selected: 'keyboard' });
    fireEvent.keyDown(window, { key: 'ArrowRight' });
    fireEvent.keyDown(window, { key: 'ArrowUp', shiftKey: true });
    fireEvent.keyDown(window, { key: 'e' });
    expect(handle.move).toHaveBeenNthCalledWith(1, 'keyboard', STEP, 0);
    expect(handle.move).toHaveBeenNthCalledWith(2, 'keyboard', 0, BIG_STEP);
    expect(handle.turn).toHaveBeenCalledWith('keyboard', -TURN_STEP);
    // Nothing is focused: Tab belongs to the room.
    fireEvent.keyDown(window, { key: 'Tab' });
    expect(handle.select).toHaveBeenCalledWith('mouse');
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(props.onCancel).toHaveBeenCalled();
  });

  it('leaves Tab to the panel while one of its buttons has the focus, and keys typed in a field alone', () => {
    const { handle } = renderPanel({ selected: 'keyboard' });
    const reset = screen.getByRole('button', { name: 'Reset to the standard places' });
    reset.focus();
    fireEvent.keyDown(reset, { key: 'Tab' });
    expect(handle.select).not.toHaveBeenCalled();

    const field = document.createElement('input');
    document.body.append(field);
    fireEvent.keyDown(field, { key: 'ArrowLeft' });
    fireEvent.keyDown(field, { key: 'q' });
    expect(handle.move).not.toHaveBeenCalled();
    expect(handle.turn).not.toHaveBeenCalled();
    field.remove();
  });

  it('moves nothing by key while nothing is chosen', () => {
    const { handle } = renderPanel();
    fireEvent.keyDown(window, { key: 'ArrowLeft' });
    fireEvent.keyDown(window, { key: 'q' });
    expect(handle.move).not.toHaveBeenCalled();
    expect(handle.turn).not.toHaveBeenCalled();
  });
});
