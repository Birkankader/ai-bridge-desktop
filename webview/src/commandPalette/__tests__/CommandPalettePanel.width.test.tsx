import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render } from '@testing-library/react';
import { CommandPalettePanel } from '../ui/CommandPalettePanel';
import type { PanelSection } from '@/types/commandPalette';
import { PanelItemType, PanelSectionId } from '@/types/commandPalette';

vi.mock('@/hooks/useVersionInfo', () => ({ useVersionInfo: () => ({ pluginVersion: '1', cliVersion: '1', refresh: vi.fn(), isLoading: false }) }));

afterEach(cleanup);

const sections: PanelSection[] = [{ id: PanelSectionId.Context, title: 'Context', items: [] }];

describe('the / panel above the composer', () => {
  it('sits over the composer at its width and scrolls with the app scrollbar, not an inline style', () => {
    const { container } = render(<CommandPalettePanel sections={sections} selectedSectionIndex={0} selectedItemIndex={0}
      onItemClick={vi.fn()} onItemExecute={vi.fn()} onClose={vi.fn()} />);
    const panel = container.querySelector('[data-slash-panel]') as HTMLElement;
    expect(panel).not.toBeNull();
    // Presentation comes from the app's classes, so the width follows the
    // composer and the theme's scrollbar styling applies.
    expect(panel.className).toContain('absolute');
    expect(panel.className).toContain('bottom-full');
    expect(panel.className).toContain('w-full');
    expect(panel.className).toContain('slash-command-panel');
    expect(panel.getAttribute('style')).toBeNull();
  });

  it('is one list to scroll: no section keeps its rows in a box of its own, however many it has', () => {
    const rows = Array.from({ length: 40 }, (_, index) => ({
      id: `command-${index}`, label: `/command-${index}`, name: `/command-${index}`, description: '',
      type: PanelItemType.Command as const, action: vi.fn(),
    }));
    const { container } = render(<CommandPalettePanel
      sections={[{ id: PanelSectionId.CustomCommands, title: 'Commands & skills', items: rows }, ...sections]}
      selectedSectionIndex={0} selectedItemIndex={0} onItemClick={vi.fn()} onItemExecute={vi.fn()} onClose={vi.fn()} />);
    const panel = container.querySelector('[data-slash-panel]') as HTMLElement;
    expect(panel.className).toContain('overflow-y-auto');
    expect([...panel.querySelectorAll<HTMLElement>('*')].filter(node => node.style.overflowY || node.style.maxHeight)).toEqual([]);
  });
});
