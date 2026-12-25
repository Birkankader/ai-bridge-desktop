import { describe, expect, it, vi } from 'vitest';
import { render } from '@testing-library/react';
import { SettingsHeader } from '../SettingsHeader';
import { SettingsLayout } from '../SettingsLayout';
import type { SettingsCategory } from '../catalog';
import { Route } from '@/router/routes';

vi.mock('@/i18n', () => ({ useTranslation: () => ({ t: (key: string) => key }) }));
vi.mock('@/components/AppShell/AppShellContext', () => ({
  useAppShellOrNull: () => ({ railVisible: false, narrow: false, toggleRail: vi.fn(), railId: 'rail' }),
}));
vi.mock('../SettingsSearch', () => ({
  SETTINGS_PAGE_ID: 'settings-page',
  SETTINGS_RESULTS_ID: 'settings-results',
  focusSettingsContent: vi.fn(),
  useSettingsQuery: () => ({ query: '', setQuery: vi.fn(), clear: vi.fn() }),
}));
vi.mock('../CategoryPage', () => ({ CategoryPage: () => <div data-testid="settings-page-body" /> }));
vi.mock('../ScopeTabs', () => ({ ScopeTabs: () => null }));
vi.mock('@/components/AppUpdate/UpdateBanner', () => ({ UpdateBanner: () => null }));

const category: SettingsCategory = { id: 'model', route: Route.SETTINGS_MODEL, label: 'nav.model', section: 'agent', scoped: true };

describe('SettingsHeader', () => {
  it('puts the rail toggle at the inline start, before the title, while the rail is away', () => {
    const { container } = render(<SettingsHeader category={category} />);
    const header = container.querySelector('header')!;
    const toggle = header.querySelector('button[aria-controls="rail"]')!;
    const title = header.querySelector('h1')!;
    expect(toggle).not.toBeNull();
    // The toggle comes first in the row; the title follows it.
    expect(toggle.compareDocumentPosition(title) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(header.firstElementChild?.contains(toggle)).toBe(true);
  });

  it('keeps the bar outside the page scroller, so no scrollbar runs through it', () => {
    const { container } = render(<SettingsLayout category={category} />);
    const header = container.querySelector('header')!;
    const scroller = container.querySelector('.overflow-y-auto');
    expect(scroller).not.toBeNull();
    // The title bar is a sibling of the scroller, never inside it.
    expect(scroller!.contains(header)).toBe(false);
    expect(header.parentElement).toBe(scroller!.parentElement);
    expect(scroller!.contains(container.querySelector('[data-testid="settings-page-body"]'))).toBe(true);
  });

  it('gives the bar one fixed height, the same as the chat header', () => {
    const { container } = render(<SettingsLayout category={category} />);
    expect(container.querySelector('header')!.className).toContain('h-[44px]');
  });
});
