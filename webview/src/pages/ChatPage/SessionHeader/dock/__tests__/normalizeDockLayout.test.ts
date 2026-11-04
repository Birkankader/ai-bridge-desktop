import { describe, it, expect } from 'vitest';
import { DockItemId } from '@/types/settings';
import { normalizeDockLayout } from '../normalizeDockLayout';

const ALL_IDS = Object.values(DockItemId);

describe('normalizeDockLayout', () => {
  it('treats an empty layout as "nothing visible yet, declaration order"', () => {
    const result = normalizeDockLayout({ order: [], visible: [] });
    expect(result.order).toEqual(ALL_IDS);
    expect(result.visible).toEqual([]);
  });

  it('treats a missing/malformed layout as an empty one rather than throwing', () => {
    for (const bad of [undefined, null, 'nope', 42, [], {}]) {
      const result = normalizeDockLayout(bad as never);
      expect(result.order).toEqual(ALL_IDS);
      expect(result.visible).toEqual([]);
    }
  });

  it('keeps the saved order', () => {
    const result = normalizeDockLayout({
      order: [DockItemId.RUNTIME_RESOURCES, DockItemId.MCP_SERVERS, DockItemId.BACKGROUND_TASKS],
      visible: [],
    });
    expect(result.order.slice(0, 3)).toEqual([DockItemId.RUNTIME_RESOURCES, DockItemId.MCP_SERVERS, DockItemId.BACKGROUND_TASKS]);
  });

  // A newly shipped item is absent from every layout saved before it existed. It
  // must surface in the ⋮ menu (in `order`) rather than being invisible forever.
  it('appends items missing from the saved order, in declaration order, defaulting to not visible', () => {
    const result = normalizeDockLayout({ order: [DockItemId.MCP_SERVERS], visible: [DockItemId.MCP_SERVERS] });

    expect(result.order[0]).toBe(DockItemId.MCP_SERVERS);
    const expectedRest = ALL_IDS.filter((id) => id !== DockItemId.MCP_SERVERS);
    expect(result.order.slice(1)).toEqual(expectedRest);
    // The task board is the one new item that starts in the dock (SHOWN_WHEN_NEW).
    expect(result.visible).toEqual([DockItemId.MCP_SERVERS, DockItemId.TASK_BOARD]);
  });

  // A used install saved its layout before the task board existed, often as the old default
  // (an empty order and four visible items). The board still shows up in the dock there, and
  // stays where the user puts it once the layout names it.
  it('shows the task board in a layout saved before it, and keeps it hidden once the user hid it', () => {
    const old = normalizeDockLayout({ order: [], visible: [DockItemId.TERMINAL, DockItemId.FILES, DockItemId.GIT, DockItemId.PREVIEW] });
    expect(old.visible).toEqual([DockItemId.TERMINAL, DockItemId.FILES, DockItemId.GIT, DockItemId.PREVIEW, DockItemId.TASK_BOARD]);
    const hidden = normalizeDockLayout({ order: old.order, visible: old.visible.filter((id) => id !== DockItemId.TASK_BOARD) });
    expect(hidden.visible).not.toContain(DockItemId.TASK_BOARD);
    expect(normalizeDockLayout({ order: [], visible: [] }).visible).toEqual([]);
  });

  it('order always covers every known id exactly once', () => {
    const result = normalizeDockLayout({ order: [DockItemId.BACKGROUND_TASKS], visible: [] });
    expect([...result.order].sort()).toEqual([...ALL_IDS].sort());
    expect(new Set(result.order).size).toBe(ALL_IDS.length);
  });

  // Ids from a newer/older build, or a hand-edited settings file.
  it('drops ids it does not recognize, from both order and visible', () => {
    const result = normalizeDockLayout({
      order: [DockItemId.MCP_SERVERS, 'ghostItem' as DockItemId],
      visible: ['ghostItem' as DockItemId, DockItemId.MCP_SERVERS],
    });
    expect(result.order).not.toContain('ghostItem');
    expect(result.visible).toEqual([DockItemId.MCP_SERVERS, DockItemId.TASK_BOARD]);
  });

  // Items this fork removed from the dock: the usage battery, the remote tunnel,
  // the account switcher, the new-tab button and the settings button. A layout
  // saved while they existed still opens, keeping the order of the items that
  // remain.
  it('drops items removed from the dock from a layout saved by an older build', () => {
    const result = normalizeDockLayout({
      order: ['newTab', DockItemId.SCHEDULED_MESSAGES, 'tunnel', 'tokenBattery', 'settings', DockItemId.MCP_SERVERS] as DockItemId[],
      visible: ['newTab', 'accountSwitcher', 'settings', DockItemId.MCP_SERVERS] as DockItemId[],
    });
    expect(result.order.slice(0, 2)).toEqual([DockItemId.SCHEDULED_MESSAGES, DockItemId.MCP_SERVERS]);
    expect(result.order).toHaveLength(ALL_IDS.length);
    expect(result.order).not.toContain('settings');
    expect(result.visible).toEqual([DockItemId.MCP_SERVERS, DockItemId.TASK_BOARD]);
  });

  it('keeps the first occurrence when an id is duplicated in order', () => {
    const result = normalizeDockLayout({ order: [DockItemId.MCP_SERVERS, DockItemId.MCP_SERVERS], visible: [] });
    expect(result.order.filter((id) => id === DockItemId.MCP_SERVERS)).toHaveLength(1);
  });

  it('drops non-string entries without discarding the rest', () => {
    const result = normalizeDockLayout({
      order: [null as unknown as DockItemId, DockItemId.RUNTIME_RESOURCES],
      visible: [],
    });
    expect(result.order[0]).toBe(DockItemId.RUNTIME_RESOURCES);
  });

  // order always ends up covering every known id (unplaced ones are appended), so
  // a visible id absent from the SAVED order can still surface once order fills
  // in — it is only dropped when the id itself is unrecognized (covered above).
  it('does not drop a visible id merely because the saved order omitted it', () => {
    const result = normalizeDockLayout({ order: [DockItemId.RUNTIME_RESOURCES], visible: [DockItemId.MCP_SERVERS] });
    expect(result.visible).toEqual([DockItemId.MCP_SERVERS, DockItemId.TASK_BOARD]);
  });

  it('is idempotent — normalizing its own output changes nothing', () => {
    const once = normalizeDockLayout({ order: [DockItemId.BACKGROUND_TASKS], visible: [DockItemId.BACKGROUND_TASKS] });
    expect(normalizeDockLayout(once)).toEqual(once);
  });
});
