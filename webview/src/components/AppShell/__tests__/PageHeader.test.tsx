import { describe, expect, it, vi, beforeEach } from 'vitest';
import { BrowserRouter, MemoryRouter, Route, Routes } from 'react-router-dom';
import { fireEvent, render, screen } from '@testing-library/react';
import { PageHeader } from '../PageHeader';

let shell: { railVisible: boolean; narrow: boolean } | null = { railVisible: true, narrow: false };
vi.mock('@/components/AppShell/AppShellContext', () => ({
  useAppShellOrNull: () => (shell ? { ...shell, toggleRail: vi.fn(), railId: 'rail' } : null),
}));
vi.mock('@/i18n', () => ({ useTranslation: () => ({ t: (key: string) => key }) }));

const header = () => document.querySelector('header[data-page-header]')!;
const toggle = () => header().querySelector('button[aria-controls="rail"]');

beforeEach(() => {
  shell = { railVisible: true, narrow: false };
});

describe('PageHeader', () => {
  it('returns to the preceding page even with the sidebar closed', () => {
    shell = { narrow: true, railVisible: false };
    render(<MemoryRouter initialEntries={['/chat', '/guide']}>
      <Routes>
        <Route path="/chat" element={<p>Original chat</p>} />
        <Route path="/guide" element={<PageHeader back title="Guide" />} />
      </Routes>
    </MemoryRouter>);
    fireEvent.click(screen.getByRole('button', { name: 'navigation.back' }));
    expect(screen.getByText('Original chat')).toBeInTheDocument();
  });

  it('opens a new chat where nothing is behind, also when another page took the window\'s first place', () => {
    // A page opened with `replace` has a key of its own and still nothing before it.
    window.history.replaceState({ idx: 0, key: 'later', usr: null }, '', '/guide');
    render(<BrowserRouter>
      <Routes>
        <Route path="/guide" element={<PageHeader back title="Guide" />} />
        <Route path="/sessions/new" element={<p>New chat</p>} />
      </Routes>
    </BrowserRouter>);
    fireEvent.click(screen.getByRole('button', { name: 'navigation.back' }));
    expect(screen.getByText('New chat')).toBeInTheDocument();
  });

  it('is one row of one height that drags the window, with the title as the page\'s h1 in the chat title\'s type', () => {
    render(<PageHeader title="Guide" />);
    expect(header().className).toContain('h-[44px]');
    expect(header()).toHaveAttribute('data-window-drag');
    const title = screen.getByRole('heading', { level: 1, name: 'Guide' });
    expect(title.className).not.toContain('sr-only');
    expect(title.className).toContain('text-title');
    expect(title.className).toContain('font-medium');
  });

  it('has the rail toggle first while the rail is away or a drawer, and none while it is docked', () => {
    const { unmount } = render(<PageHeader title="Board" />);
    expect(toggle()).toBeNull();
    unmount();

    shell = { railVisible: false, narrow: false };
    const away = render(<PageHeader title="Board" />);
    const title = screen.getByRole('heading', { level: 1 });
    expect(toggle()).not.toBeNull();
    expect(toggle()!.compareDocumentPosition(title) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    away.unmount();

    shell = { railVisible: true, narrow: true };
    render(<PageHeader title="Board" />);
    expect(toggle()).not.toBeNull();
  });

  it('reads a hidden title out, puts the row\'s own content after it, and draws no h1 without a title', () => {
    const { unmount } = render(<PageHeader title="Board" titleHidden><button type="button">Issues</button></PageHeader>);
    const title = screen.getByRole('heading', { level: 1, name: 'Board' });
    expect(title.className).toBe('sr-only');
    const tab = screen.getByRole('button', { name: 'Issues' });
    expect(title.compareDocumentPosition(tab) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    unmount();

    render(<PageHeader><nav aria-label="Tabs" /></PageHeader>);
    expect(screen.queryByRole('heading', { level: 1 })).toBeNull();
    expect(screen.getByRole('navigation', { name: 'Tabs' })).toBeInTheDocument();
  });
});
