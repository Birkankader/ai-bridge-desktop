import { useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { Tabs, tabAfterKey, type TabItem } from '../Tabs';

type Id = 'one' | 'two' | 'three';
const ITEMS: TabItem<Id>[] = [
  { id: 'one', label: 'One' },
  { id: 'two', label: 'Two', disabled: true, title: 'Not now' },
  { id: 'three', label: 'Three', controls: 'panel-three', elementId: 'tab-three', data: { 'data-x': '3' } },
];

function Harness({ activation, onSelect }: { activation?: 'auto' | 'manual'; onSelect?: (id: Id) => void }) {
  const [value, setValue] = useState<Id>('one');
  return (
    <Tabs
      label="Views"
      activation={activation}
      items={ITEMS}
      value={value}
      onSelect={(id) => { onSelect?.(id); setValue(id); }}
    />
  );
}

const tab = (name: string) => screen.getByRole('tab', { name });

describe('Tabs', () => {
  it('is one named row of tabs, the chosen one selected and the only stop of the Tab key', () => {
    render(<Harness />);
    expect(screen.getByRole('tablist', { name: 'Views' }).className).toBe('app-tabs app-tabs--pills');
    expect(tab('One')).toHaveAttribute('aria-selected', 'true');
    expect(tab('Three')).toHaveAttribute('aria-selected', 'false');
    expect(screen.getAllByRole('tab').map(each => each.tabIndex)).toEqual([0, -1, -1]);
    expect(tab('Two')).toBeDisabled();
    expect(tab('Two')).toHaveAttribute('title', 'Not now');
    expect(tab('Three')).toHaveAttribute('aria-controls', 'panel-three');
    expect(tab('Three')).toHaveAttribute('id', 'tab-three');
    expect(tab('Three')).toHaveAttribute('data-x', '3');
    expect(tab('Three')).toHaveAttribute('type', 'button');
  });

  it('chooses as the arrows move, skipping a tab that cannot be chosen', () => {
    const onSelect = vi.fn();
    render(<Harness onSelect={onSelect} />);
    tab('One').focus();
    fireEvent.keyDown(tab('One'), { key: 'ArrowRight' });
    expect(document.activeElement).toBe(tab('Three'));
    expect(onSelect).toHaveBeenLastCalledWith('three');
    expect(tab('Three')).toHaveAttribute('aria-selected', 'true');
    expect(tab('Three').tabIndex).toBe(0);
    fireEvent.keyDown(tab('Three'), { key: 'Home' });
    expect(document.activeElement).toBe(tab('One'));
    expect(onSelect).toHaveBeenLastCalledWith('one');
    fireEvent.keyDown(tab('One'), { key: 'ArrowDown' });
    expect(onSelect).toHaveBeenCalledTimes(2);
  });

  it('with manual activation moves the focus only, and a click chooses', () => {
    const onSelect = vi.fn();
    render(<Harness activation="manual" onSelect={onSelect} />);
    tab('One').focus();
    fireEvent.keyDown(tab('One'), { key: 'End' });
    expect(document.activeElement).toBe(tab('Three'));
    expect(onSelect).not.toHaveBeenCalled();
    expect(tab('One')).toHaveAttribute('aria-selected', 'true');
    fireEvent.click(tab('Three'));
    expect(onSelect).toHaveBeenCalledWith('three');
    // The chosen one again chooses nothing.
    fireEvent.click(tab('Three'));
    expect(onSelect).toHaveBeenCalledTimes(1);
  });

  it('shares the row in the segmented look, its key placed under the chosen tab', () => {
    render(<Tabs<'a' | 'b'> look="segmented" fill size="sm" label="Mode" className="mb-1" value="b" onSelect={() => {}}
      items={[{ id: 'a', label: 'A' }, { id: 'b', label: 'B' }]} />);
    const row = screen.getByRole('tablist', { name: 'Mode' });
    expect(row.className).toBe('app-tabs app-tabs--segmented mb-1');
    expect(row).toHaveAttribute('data-fill');
    expect(row).toHaveAttribute('data-size', 'sm');
    expect(row.style.getPropertyValue('--tab-count')).toBe('2');
    expect(row.style.getPropertyValue('--tab-index')).toBe('1');
  });

  it('lets the Tab key in on the first tab when none is chosen', () => {
    render(<Tabs label="None" value={null} onSelect={() => {}} items={[{ id: 'a', label: 'A' }, { id: 'b', label: 'B' }]} />);
    expect(screen.getAllByRole('tab').map(each => each.tabIndex)).toEqual([0, -1]);
    expect(screen.getAllByRole('tab').every(each => each.getAttribute('aria-selected') === 'false')).toBe(true);
  });

  it('moves along the row with the reading direction', () => {
    expect(tabAfterKey('ArrowRight', 0, 5, false)).toBe(1);
    expect(tabAfterKey('ArrowLeft', 0, 5, false)).toBe(4);
    expect(tabAfterKey('ArrowRight', 0, 5, true)).toBe(4);
    expect(tabAfterKey('ArrowLeft', 4, 5, true)).toBe(0);
    expect(tabAfterKey('Home', 3, 5, true)).toBe(0);
    expect(tabAfterKey('End', 0, 5, false)).toBe(4);
    expect(tabAfterKey('ArrowDown', 0, 5, false)).toBeNull();
  });

  describe('in a row that scrolls', () => {
    const shown: string[] = [];
    let width = 100;
    let resized = () => {};
    beforeEach(() => {
      shown.length = 0;
      width = 100;
      vi.spyOn(Element.prototype, 'scrollWidth', 'get').mockReturnValue(300);
      vi.spyOn(Element.prototype, 'clientWidth', 'get').mockImplementation(() => width);
      vi.spyOn(Element.prototype, 'scrollIntoView').mockImplementation(function (this: Element) { shown.push(this.textContent ?? ''); });
      vi.stubGlobal('ResizeObserver', class {
        constructor(callback: () => void) { resized = callback; }
        observe() {}
        disconnect() {}
      });
    });
    afterEach(() => { vi.restoreAllMocks(); vi.unstubAllGlobals(); });

    it('brings the chosen tab into sight, also when the row got narrower', () => {
      render(<Harness />);
      expect(shown).toEqual(['One']);
      fireEvent.click(tab('Three'));
      expect(shown).toEqual(['One', 'Three']);
      resized();
      expect(shown).toEqual(['One', 'Three', 'Three']);
    });

    it('moves nothing while every tab fits', () => {
      width = 300;
      render(<Harness />);
      fireEvent.click(tab('Three'));
      resized();
      expect(shown).toEqual([]);
    });
  });
});
