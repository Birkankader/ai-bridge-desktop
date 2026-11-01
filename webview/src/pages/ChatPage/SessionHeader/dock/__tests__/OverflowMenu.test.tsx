import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, within } from '@testing-library/react';
import { DockItemId, type DockLayout } from '@/types/settings';
import { OPEN_MCP_MODAL_EVENT } from '@/commandPalette/sections/customize/items';
import { OPEN_RUNTIME_RESOURCES_EVENT } from '@/components/RuntimeResources';

const { store } = vi.hoisted(() => {
  // The saved dock layout, held outside React the way the settings file is, and
  // read through useSyncExternalStore so a save re-renders the header.
  let layout: DockLayout | undefined;
  const listeners = new Set<() => void>();
  return {
    store: {
      saves: [] as Array<{ value: DockLayout; scope: string }>,
      get: () => layout,
      set: (next: DockLayout | undefined) => { layout = next; listeners.forEach((listener) => listener()); },
      subscribe: (listener: () => void) => { listeners.add(listener); return () => { listeners.delete(listener); }; },
    },
  };
});

vi.mock('@/contexts/SettingsContext', async () => {
  const { useSyncExternalStore } = await import('react');
  return {
    useSettings: () => ({
      settings: { dockLayout: useSyncExternalStore(store.subscribe, store.get) },
      updateSettingWithScope: async (_key: string, value: DockLayout, scope: string) => {
        store.saves.push({ value, scope });
        store.set(value);
      },
    }),
  };
});
vi.mock('@/contexts/ScheduledMessagesContext', () => ({
  useScheduledMessages: () => ({ reservations: [], panelOpen: false, openPanel: vi.fn(), closePanel: vi.fn() }),
}));
vi.mock('@/contexts/WorkflowStateContext', () => ({
  useWorkflowState: () => ({ tasks: [], runningTasks: [], panelOpen: false, openPanel: vi.fn(), closePanel: vi.fn() }),
}));

import { Dock } from '../Dock';
import { OverflowMenu } from '../OverflowMenu';

function Header() {
  return <div data-testid="header"><Dock /><OverflowMenu /></div>;
}

function openMenu() {
  fireEvent.click(screen.getByRole('button', { name: 'More' }));
  return screen.getByRole('dialog', { name: 'More' });
}

function row(id: DockItemId) {
  return document.querySelector<HTMLElement>(`[data-dock-item="${id}"]`)!;
}

/** Buttons in the header itself, outside the ⋮ popover. */
function dockedButtons() {
  return within(screen.getByTestId('header')).getAllByRole('button')
    .filter((button) => !button.closest('[role="dialog"]') && button.getAttribute('aria-haspopup') !== 'dialog');
}

beforeEach(() => {
  store.saves.length = 0;
  store.set(undefined);
});

describe('header dock and ⋮ menu', () => {
  it('shows only ⋮ until something is docked, and lists every item inside it', () => {
    render(<Header />);
    expect(dockedButtons()).toHaveLength(0);

    const menu = openMenu();
    const ids = Array.from(menu.querySelectorAll('[data-dock-item]')).map((element) => element.getAttribute('data-dock-item'));
    expect(ids).toEqual(Object.values(DockItemId));
    expect(menu.querySelector('[data-dock-item="newTab"]')).toBeNull();
  });

  it('puts an item in the dock with its eye, saved globally, and keeps it in the menu', () => {
    render(<Header />);
    openMenu();

    const eye = within(row(DockItemId.MCP_SERVERS)).getByRole('button', { name: 'Add to dock' });
    expect(eye).toHaveAttribute('aria-pressed', 'false');
    fireEvent.click(eye);

    expect(store.saves).toHaveLength(1);
    expect(store.saves[0].scope).toBe('global');
    expect(store.saves[0].value.visible).toEqual([DockItemId.MCP_SERVERS]);
    expect(dockedButtons().map((button) => button.getAttribute('aria-label'))).toEqual(['MCP Servers']);
    expect(within(row(DockItemId.MCP_SERVERS)).getByRole('button', { name: 'Remove from dock' })).toHaveAttribute('aria-pressed', 'true');
  });

  it('runs an item from its row and closes the menu, returning focus to ⋮', () => {
    const opened = vi.fn();
    window.addEventListener(OPEN_MCP_MODAL_EVENT, opened);
    try {
      render(<Header />);
      openMenu();

      fireEvent.click(row(DockItemId.MCP_SERVERS).querySelector('[data-dock-run]')!);
    } finally {
      window.removeEventListener(OPEN_MCP_MODAL_EVENT, opened);
    }

    expect(opened).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(screen.getByRole('button', { name: 'More' })).toHaveFocus();
  });

  it('opens the same dialogs from a row and from the docked icon', () => {
    store.set({ order: Object.values(DockItemId), visible: [DockItemId.RUNTIME_RESOURCES, DockItemId.MCP_SERVERS] });
    const opened: string[] = [];
    const record = (event: Event) => opened.push(event.type);
    window.addEventListener(OPEN_MCP_MODAL_EVENT, record);
    window.addEventListener(OPEN_RUNTIME_RESOURCES_EVENT, record);
    try {
      render(<Header />);
      for (const button of dockedButtons()) fireEvent.click(button);
      openMenu();
      fireEvent.click(row(DockItemId.MCP_SERVERS).querySelector('[data-dock-run]')!);
    } finally {
      window.removeEventListener(OPEN_MCP_MODAL_EVENT, record);
      window.removeEventListener(OPEN_RUNTIME_RESOURCES_EVENT, record);
    }
    expect(opened).toEqual([OPEN_RUNTIME_RESOURCES_EVENT, OPEN_MCP_MODAL_EVENT, OPEN_MCP_MODAL_EVENT]);
  });

  it('moves between the rows that run with the arrow keys and closes on Esc', () => {
    render(<Header />);
    const menu = openMenu();
    const runs = Array.from(menu.querySelectorAll<HTMLElement>('[data-dock-run]'));
    expect(runs[0]).toHaveFocus();

    fireEvent.keyDown(runs[0], { key: 'ArrowDown' });
    expect(runs[1]).toHaveFocus();
    fireEvent.keyDown(runs[1], { key: 'End' });
    expect(runs[runs.length - 1]).toHaveFocus();
    fireEvent.keyDown(runs[runs.length - 1], { key: 'ArrowDown' });
    expect(runs[0]).toHaveFocus();

    // From an eye, the arrows continue from that eye's row.
    const eye = within(row(DockItemId.BACKGROUND_TASKS)).getByRole('button', { name: 'Add to dock' });
    eye.focus();
    fireEvent.keyDown(eye, { key: 'ArrowDown' });
    expect(row(DockItemId.SCHEDULED_MESSAGES).querySelector('[data-dock-run]')).toHaveFocus();

    fireEvent.keyDown(document.activeElement!, { key: 'Escape' });
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(screen.getByRole('button', { name: 'More' })).toHaveFocus();
  });

  it('opens a layout saved by an older build without its removed items', () => {
    store.set({
      order: ['newTab', 'tunnel', 'settings', DockItemId.MCP_SERVERS] as DockItemId[],
      visible: ['newTab', 'settings', DockItemId.MCP_SERVERS] as DockItemId[],
    });
    render(<Header />);

    expect(dockedButtons().map((button) => button.getAttribute('aria-label'))).toEqual(['MCP Servers']);
    const menu = openMenu();
    expect(menu.querySelector('[data-dock-item]')?.getAttribute('data-dock-item')).toBe(DockItemId.MCP_SERVERS);
    expect(menu.querySelector('[data-dock-item="settings"]')).toBeNull();
  });
});
