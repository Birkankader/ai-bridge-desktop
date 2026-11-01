import { describe, expect, it, vi } from 'vitest';
import { act, renderHook } from '@testing-library/react';
import { DockItemId, type DockLayout } from '@/types/settings';

// The settings cache re-renders a moment after a save, not during it. This mock
// never changes what it returns, which holds the hook inside that window — where
// two quick toggles land when someone clicks two eyes in a row.
const { saves } = vi.hoisted(() => ({ saves: [] as Array<{ value: DockLayout; scope: string }> }));
vi.mock('@/contexts/SettingsContext', () => {
  const settings = { dockLayout: { order: [], visible: [] } };
  return {
    useSettings: () => ({
      settings,
      updateSettingWithScope: async (_key: string, value: DockLayout, scope: string) => {
        saves.push({ value, scope });
      },
    }),
  };
});

import { useDockLayout } from '../useDockLayout';
import { toggleDockVisible } from '../toggleDockVisible';

describe('useDockLayout', () => {
  it('builds a quick second change on the first instead of on the rendered layout', () => {
    const { result } = renderHook(() => useDockLayout());

    act(() => {
      result.current.update((current) => toggleDockVisible(current, DockItemId.RUNTIME_RESOURCES));
      result.current.update((current) => toggleDockVisible(current, DockItemId.MCP_SERVERS));
    });

    expect(saves.map((save) => save.value.visible)).toEqual([
      [DockItemId.RUNTIME_RESOURCES],
      [DockItemId.RUNTIME_RESOURCES, DockItemId.MCP_SERVERS],
    ]);
    expect(saves.every((save) => save.scope === 'global')).toBe(true);
  });
});
