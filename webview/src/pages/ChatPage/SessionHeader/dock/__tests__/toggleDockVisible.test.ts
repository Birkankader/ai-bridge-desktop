import { describe, it, expect } from 'vitest';
import { DockItemId } from '@/types/settings';
import { toggleDockVisible } from '../toggleDockVisible';

const { SCHEDULED_MESSAGES, BACKGROUND_TASKS, SETTINGS } = DockItemId;

describe('toggleDockVisible', () => {
  const layout = { order: [SCHEDULED_MESSAGES, BACKGROUND_TASKS, SETTINGS], visible: [BACKGROUND_TASKS] };

  it('adds an item to visible', () => {
    const next = toggleDockVisible(layout, SETTINGS);
    expect(next.visible).toEqual([BACKGROUND_TASKS, SETTINGS]);
  });

  it('removes an item from visible', () => {
    const next = toggleDockVisible(layout, BACKGROUND_TASKS);
    expect(next.visible).toEqual([]);
  });

  it('never changes order', () => {
    const next = toggleDockVisible(layout, SETTINGS);
    expect(next.order).toEqual(layout.order);
  });

  it('does not mutate the input layout', () => {
    const original = { order: [BACKGROUND_TASKS, SETTINGS], visible: [] };
    const snapshot = JSON.parse(JSON.stringify(original));
    toggleDockVisible(original, BACKGROUND_TASKS);
    expect(original).toEqual(snapshot);
  });
});
