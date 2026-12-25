import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { RailMenu, type RailMenuEntry } from '../RailMenu';

const menuHeight = (height: number) => {
  const original = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'offsetHeight');
  Object.defineProperty(HTMLElement.prototype, 'offsetHeight', {
    configurable: true,
    get(this: HTMLElement) { return this.getAttribute('role') === 'menu' ? height : 0; },
  });
  return () => { if (original) Object.defineProperty(HTMLElement.prototype, 'offsetHeight', original); };
};

const select = vi.fn();
const entries: RailMenuEntry[] = [
  { id: 'a', label: 'Alpha', onSelect: () => select('a'), disabled: true },
  { id: 'b', label: 'Beta', onSelect: () => select('b'), icon: <svg data-testid="beta-icon" />, meta: '2 open' },
  { id: 'line', separator: true },
  { id: 'c', label: 'Gamma', onSelect: () => select('c'), danger: true },
  { id: 'd', label: 'Delta', onSelect: () => select('d'), disabled: true },
];

function renderMenu(props: Partial<Parameters<typeof RailMenu>[0]> = {}) {
  const onClose = vi.fn();
  const view = render(<RailMenu x={20} y={100} label="Things" items={entries} onClose={onClose} {...props} />);
  return { onClose, menu: screen.getByRole('menu', { name: 'Things' }), unmount: view.unmount };
}

afterEach(() => { select.mockClear(); });

describe('RailMenu - items', () => {
  it('draws an icon and a quiet word beside the label, a line for a separator, and real disabled buttons', () => {
    const { menu } = renderMenu();
    expect(screen.getByRole('menuitem', { name: /^Beta/ })).toContainElement(screen.getByTestId('beta-icon'));
    expect(screen.getByRole('menuitem', { name: /^Beta/ })).toHaveTextContent('Beta2 open');
    expect(menu.querySelectorAll('[role="separator"]')).toHaveLength(1);
    expect(screen.getByRole('menuitem', { name: 'Alpha' })).toBeDisabled();
    expect(screen.getByRole('menuitem', { name: 'Gamma' })).toBeEnabled();
  });

  it('says a caption as the name of the group of the items under it, up to the next line', () => {
    renderMenu({ items: [
      { id: 'first', label: 'Alone', onSelect: () => {} },
      { id: 'sort', caption: 'Sort by' }, { id: 'name', label: 'Name', onSelect: () => {} }, { id: 'date', label: 'Date', onSelect: () => {} },
      { id: 'line', separator: true },
      { id: 'show', caption: 'Show' }, { id: 'archived', label: 'Archived', onSelect: () => {}, checked: false },
    ] });
    const namesIn = (group: string) => Array.from(screen.getByRole('group', { name: group }).querySelectorAll('[role^="menuitem"]')).map(item => item.textContent);
    expect(namesIn('Sort by')).toEqual(['Name', 'Date']);
    expect(namesIn('Show')).toEqual(['Archived']);
    expect(screen.getAllByRole('group')).toHaveLength(2);
    expect(screen.getByRole('menuitem', { name: 'Alone' }).closest('[role="group"]')).toBeNull();
  });

  it('draws a caption as plain text that is no item, so the arrows skip it', () => {
    const { menu } = renderMenu({ items: [{ id: 'cap', caption: 'Sort by' }, { id: 'x', label: 'One', onSelect: () => select('x') }] });
    expect(menu).toHaveTextContent('Sort by');
    expect(screen.queryByRole('menuitem', { name: 'Sort by' })).toBeNull();
    expect(screen.getByRole('menuitem', { name: 'One' })).toHaveFocus();
  });

  it('runs the chosen item after closing, and a disabled one does nothing', () => {
    const { onClose } = renderMenu();
    fireEvent.click(screen.getByRole('menuitem', { name: 'Alpha' }));
    expect(select).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole('menuitem', { name: 'Gamma' }));
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(select).toHaveBeenCalledWith('c');
  });

  it('puts the focus on the first enabled item, and the arrows, Home and End skip the disabled ones', () => {
    const { menu } = renderMenu();
    expect(screen.getByRole('menuitem', { name: /^Beta/ })).toHaveFocus();
    fireEvent.keyDown(menu, { key: 'ArrowDown' });
    expect(screen.getByRole('menuitem', { name: 'Gamma' })).toHaveFocus();
    fireEvent.keyDown(menu, { key: 'ArrowDown' });
    expect(screen.getByRole('menuitem', { name: /^Beta/ })).toHaveFocus();
    fireEvent.keyDown(menu, { key: 'ArrowUp' });
    expect(screen.getByRole('menuitem', { name: 'Gamma' })).toHaveFocus();
    fireEvent.keyDown(menu, { key: 'Home' });
    expect(screen.getByRole('menuitem', { name: /^Beta/ })).toHaveFocus();
    fireEvent.keyDown(menu, { key: 'End' });
    expect(screen.getByRole('menuitem', { name: 'Gamma' })).toHaveFocus();
  });
});

describe('RailMenu - placement', () => {
  it('hangs from the point by default, as the row menus do', () => {
    const restore = menuHeight(80);
    try {
      const { menu } = renderMenu({ x: 20, y: 100 });
      expect(menu.style.left).toBe('20px');
      expect(menu.style.top).toBe('100px');
    } finally {
      restore();
    }
  });

  it('flips up by default when it would run off the bottom of the window', () => {
    const restore = menuHeight(80);
    try {
      const { menu } = renderMenu({ x: 20, y: window.innerHeight - 20 });
      expect(menu.style.top).toBe(`${window.innerHeight - 20 - 80}px`);
    } finally {
      restore();
    }
  });

  it('ends at the point when it opens above, and is at least as wide as asked', () => {
    const restore = menuHeight(80);
    try {
      const { menu } = renderMenu({ x: 20, y: 300, placement: 'above', minWidth: 228 });
      expect(menu.style.top).toBe('220px');
      expect(menu.style.minWidth).toBe('228px');
    } finally {
      restore();
    }
  });

  it('keeps clear of the edges of a window too short for it, and scrolls inside', () => {
    const restore = menuHeight(80);
    try {
      const { menu } = renderMenu({ x: 20, y: 30, placement: 'above' });
      expect(menu.style.top).toBe('4px');
      expect(menu.style.maxHeight).toBe(`${window.innerHeight - 8}px`);
    } finally {
      restore();
    }
  });

  it('never lies over the button it hangs from: too long for the window, it scrolls under it', () => {
    const restore = menuHeight(window.innerHeight - 60);
    try {
      const { menu } = renderMenu({ x: 20, y: 100, trigger: { current: document.createElement('button') } });
      expect(menu.style.top).toBe('100px');
      expect(menu.style.maxHeight).toBe(`${window.innerHeight - 104}px`);
    } finally {
      restore();
    }
  });
});

describe('RailMenu - closing', () => {
  it('closes on a press anywhere outside, a press on its trigger excepted', () => {
    const trigger = document.createElement('button');
    document.body.append(trigger);
    try {
      const { onClose } = renderMenu({ trigger: { current: trigger } });
      fireEvent.pointerDown(trigger);
      expect(onClose).not.toHaveBeenCalled();
      fireEvent.pointerDown(document.body);
      expect(onClose).toHaveBeenCalledTimes(1);
    } finally {
      trigger.remove();
    }
  });

  it('gives the focus back to its trigger even when the press that opened it did not focus the trigger', () => {
    const trigger = document.createElement('button');
    document.body.append(trigger);
    try {
      // Nothing is focused when it opens (WebKit does not focus a button on click).
      const { unmount } = renderMenu({ trigger: { current: trigger } });
      expect(screen.getByRole('menuitem', { name: /^Beta/ })).toHaveFocus();
      unmount();
      expect(trigger).toHaveFocus();
    } finally {
      trigger.remove();
    }
  });

  it('counts a press on what it was opened from as outside when it has no trigger', () => {
    const anchor = document.createElement('button');
    document.body.append(anchor);
    try {
      const { onClose } = renderMenu();
      fireEvent.pointerDown(anchor);
      expect(onClose).toHaveBeenCalledTimes(1);
    } finally {
      anchor.remove();
    }
  });
});
