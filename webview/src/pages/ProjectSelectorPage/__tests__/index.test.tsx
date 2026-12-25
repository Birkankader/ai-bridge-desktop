import { describe, it, expect, vi, beforeEach } from 'vitest';
import { act, render, screen, fireEvent, waitFor } from '@testing-library/react';
import { MessageType } from '@/shared';
import { DIALOG_REQUEST_TIMEOUT_MS } from '@/api/bridge/Bridge';

vi.mock('@/i18n', () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts?.count != null ? `${key}:${String(opts.count)}` : key,
  }),
}));

const setWorkingDirectory = vi.fn();
vi.mock('@/contexts', () => ({
  useWorkingDir: () => ({ setWorkingDirectory }),
}));

type Listener = (message: { payload?: Record<string, unknown> }) => void;
const listeners = new Map<string, Listener>();
const send = vi.fn();

// Defined once at module scope, not rebuilt per render: the page subscribes in
// an effect keyed on `subscribe`, so a fresh function each render would make it
// resubscribe forever.
const subscribe = (type: string, cb: Listener) => {
  listeners.set(type, cb);
  return () => listeners.delete(type);
};

vi.mock('../../../contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ send, isConnected: true, subscribe }),
}));

import { ProjectSelectorPage, filterProjects, sortFavoritesFirst, sortProjects } from '../index';

const PROJECTS = [
  {
    name: 'proj2',
    path: '/Users/me/work/a/proj2',
    sessionCount: 4,
    lastModified: '2026-09-03T00:00:00.000Z',
    createdAt: '2026-01-01T00:00:00.000Z',
  },
  {
    name: 'proj2',
    path: '/Users/me/work/b/proj2',
    sessionCount: 2,
    lastModified: '2026-09-02T00:00:00.000Z',
    createdAt: '2026-06-01T00:00:00.000Z',
  },
  {
    name: 'ccg-demo',
    path: '/private/tmp/ccg-demo',
    sessionCount: 145,
    lastModified: '2026-09-01T00:00:00.000Z',
    createdAt: '2026-08-01T00:00:00.000Z',
  },
];

/** Render, then deliver the PROJECTS_LIST the backend would have sent. */
async function renderWithProjects(
  projects = PROJECTS,
  homeDir: string | null = '/Users/me',
  favoritePaths: string[] = [],
  projectMeta: Array<{ path: string; name?: string; description?: string }> = [],
) {
  const result = render(<ProjectSelectorPage />);
  await waitFor(() => expect(listeners.has(MessageType.PROJECTS_LIST)).toBe(true));
  await act(async () => {
    listeners.get(MessageType.PROJECTS_LIST)!({
      payload: { projects, homeDir, favoritePaths, projectMeta },
    });
  });
  await screen.findByPlaceholderText('searchPlaceholder');
  return result;
}

function starFor(index: number): HTMLElement {
  return screen.getAllByRole('button', { name: /Favorite$/ })[index];
}

function menuButtonFor(index: number): HTMLElement {
  return screen.getAllByRole('button', { name: 'menu.label' })[index];
}

function rowTexts(): string[] {
  return screen
    .getAllByRole('button')
    .filter((b) => b.querySelector('span[aria-hidden]'))
    .map((b) => b.textContent ?? '');
}

describe('ProjectSelectorPage', () => {
  beforeEach(() => {
    listeners.clear();
    // Reset, not clear: a rejection set up by one case would otherwise stay on
    // the mock and fail the next case's initial GET_PROJECTS.
    send.mockReset();
    send.mockResolvedValue({});
    setWorkingDirectory.mockClear();
    // The sort toggle persists to real localStorage (jsdom's stub in
    // setup.ts), which outlives one `it` — clear it so a choice made in one
    // test does not become the next test's starting order.
    localStorage.clear();
  });

  it('lists every project, not a windowful', async () => {
    await renderWithProjects();
    expect(rowTexts()).toHaveLength(3);
  });

  // The home prefix is the run of characters every row shares, so it is the
  // first thing to give up when a row runs out of width.
  it('shortens the home directory to a tilde and leaves other paths alone', async () => {
    await renderWithProjects();

    expect(screen.getByText('~/work/a/proj2')).toBeTruthy();
    expect(screen.getByText('/private/tmp/ccg-demo')).toBeTruthy();
  });

  it('shows the full path so same-named projects can be told apart', async () => {
    await renderWithProjects();

    expect(screen.getByText('~/work/a/proj2')).toBeTruthy();
    expect(screen.getByText('~/work/b/proj2')).toBeTruthy();
  });

  it('filters by name', async () => {
    await renderWithProjects();
    fireEvent.change(screen.getByPlaceholderText('searchPlaceholder'), {
      target: { value: 'ccg' },
    });

    expect(rowTexts()).toHaveLength(1);
    expect(screen.getByText('/private/tmp/ccg-demo')).toBeTruthy();
  });

  it('filters by path, which is the only thing separating same-named projects', async () => {
    await renderWithProjects();
    fireEvent.change(screen.getByPlaceholderText('searchPlaceholder'), {
      target: { value: 'work/b' },
    });

    expect(rowTexts()).toHaveLength(1);
    expect(screen.getByText('~/work/b/proj2')).toBeTruthy();
  });

  // Someone reading "~/work/a" on screen and typing it is searching for what
  // they can see, not for the absolute path underneath.
  it('filters by the abbreviated path as shown', async () => {
    await renderWithProjects();
    fireEvent.change(screen.getByPlaceholderText('searchPlaceholder'), {
      target: { value: '~/work/a' },
    });

    expect(rowTexts()).toHaveLength(1);
  });

  it('says so when nothing matches', async () => {
    await renderWithProjects();
    fireEvent.change(screen.getByPlaceholderText('searchPlaceholder'), {
      target: { value: 'nothing-here' },
    });

    expect(rowTexts()).toHaveLength(0);
    expect(screen.getByText('noMatches')).toBeTruthy();
  });

  it('moves the cursor with the arrow keys and opens with Enter', async () => {
    await renderWithProjects();
    const search = screen.getByPlaceholderText('searchPlaceholder');

    fireEvent.keyDown(search, { key: 'ArrowDown' });
    fireEvent.keyDown(search, { key: 'ArrowDown' });
    fireEvent.keyDown(search, { key: 'Enter' });

    expect(setWorkingDirectory).toHaveBeenCalledWith('/private/tmp/ccg-demo', { replace: false });
  });

  it('wraps the cursor around at the top', async () => {
    await renderWithProjects();
    const search = screen.getByPlaceholderText('searchPlaceholder');

    fireEvent.keyDown(search, { key: 'ArrowUp' });
    fireEvent.keyDown(search, { key: 'Enter' });

    expect(setWorkingDirectory).toHaveBeenCalledWith('/private/tmp/ccg-demo', { replace: false });
  });

  // Narrowing the list can strand the cursor past the end of it; Enter must not
  // then open whatever row used to be there.
  it('brings the cursor back into range when the list narrows under it', async () => {
    await renderWithProjects();
    const search = screen.getByPlaceholderText('searchPlaceholder');

    fireEvent.keyDown(search, { key: 'ArrowDown' });
    fireEvent.keyDown(search, { key: 'ArrowDown' });
    fireEvent.change(search, { target: { value: 'ccg' } });
    fireEvent.keyDown(search, { key: 'Enter' });

    expect(setWorkingDirectory).toHaveBeenCalledWith('/private/tmp/ccg-demo', { replace: false });
  });

  it('opens the project that was clicked', async () => {
    await renderWithProjects();

    const rows = screen.getAllByRole('button').filter((b) => b.querySelector('span[aria-hidden]'));
    fireEvent.click(rows[1]);

    expect(setWorkingDirectory).toHaveBeenCalledWith('/Users/me/work/b/proj2', { replace: false });
  });

  it('shows the full path when the backend sends no home directory', async () => {
    await renderWithProjects(PROJECTS, null);

    expect(screen.getByText('/Users/me/work/a/proj2')).toBeTruthy();
  });

  describe('pinning', () => {
    it('lifts pinned projects to the top, whatever their recency', async () => {
      // ccg-demo is last by recency; pinning must put it first.
      await renderWithProjects(PROJECTS, '/Users/me', ['/private/tmp/ccg-demo']);

      expect(rowTexts()[0]).toContain('ccg-demo');
    });

    it('keeps the backend order inside each group', async () => {
      await renderWithProjects(PROJECTS, '/Users/me', ['/private/tmp/ccg-demo']);

      const texts = rowTexts();
      expect(texts[1]).toContain('~/work/a/proj2');
      expect(texts[2]).toContain('~/work/b/proj2');
    });

    it('asks the backend to pin when the star is clicked', async () => {
      await renderWithProjects();
      send.mockResolvedValue({ status: 'ok', favoritePaths: ['/Users/me/work/a/proj2'] });

      await act(async () => {
        fireEvent.click(starFor(0));
      });

      expect(send).toHaveBeenCalledWith(MessageType.SET_PROJECT_FAVORITE, {
        path: '/Users/me/work/a/proj2',
        favorite: true,
      });
    });

    it('asks to unpin when the star of a pinned project is clicked', async () => {
      await renderWithProjects(PROJECTS, '/Users/me', ['/Users/me/work/a/proj2']);
      send.mockResolvedValue({ status: 'ok', favoritePaths: [] });

      await act(async () => {
        fireEvent.click(starFor(0));
      });

      expect(send).toHaveBeenCalledWith(MessageType.SET_PROJECT_FAVORITE, {
        path: '/Users/me/work/a/proj2',
        favorite: false,
      });
    });

    // The star sits inside the row; clicking it must not also open the project.
    it('does not open the project when the star is clicked', async () => {
      await renderWithProjects();
      send.mockResolvedValue({ status: 'ok', favoritePaths: ['/Users/me/work/a/proj2'] });

      await act(async () => {
        fireEvent.click(starFor(0));
      });

      expect(setWorkingDirectory).not.toHaveBeenCalled();
    });

    it('settles on the list the backend stored, not the one it drew', async () => {
      await renderWithProjects();
      // Another window pinned something too; the reply is the truth.
      send.mockResolvedValue({
        status: 'ok',
        favoritePaths: ['/Users/me/work/a/proj2', '/private/tmp/ccg-demo'],
      });

      await act(async () => {
        fireEvent.click(starFor(0));
      });

      const texts = rowTexts();
      expect(texts[0]).toContain('~/work/a/proj2');
      expect(texts[1]).toContain('ccg-demo');
    });

    // A refused write comes back with the list as it still stands on disk, so
    // the screen must not keep claiming a pin that was never saved.
    it('drops the star again when the backend refused the write', async () => {
      await renderWithProjects();
      send.mockResolvedValue({ status: 'error', favoritePaths: [] });

      await act(async () => {
        fireEvent.click(starFor(0));
      });

      expect(starFor(0).getAttribute('aria-pressed')).toBe('false');
    });

    it('drops the star again when the request itself failed', async () => {
      await renderWithProjects();
      send.mockRejectedValue(new Error('socket closed'));

      await act(async () => {
        fireEvent.click(starFor(0));
      });

      expect(starFor(0).getAttribute('aria-pressed')).toBe('false');
    });

    it('marks a pinned row as pressed', async () => {
      await renderWithProjects(PROJECTS, '/Users/me', ['/private/tmp/ccg-demo']);

      expect(starFor(0).getAttribute('aria-pressed')).toBe('true');
      expect(starFor(1).getAttribute('aria-pressed')).toBe('false');
    });
  });

  describe('sort order', () => {
    it('defaults to recent', async () => {
      await renderWithProjects();

      expect(screen.getByRole('button', { name: 'sortOrder.recent' }).getAttribute(
        'aria-pressed',
      )).toBe('true');
    });

    it('re-sorts the list when switched to created', async () => {
      await renderWithProjects();

      fireEvent.click(screen.getByRole('button', { name: 'sortOrder.created' }));

      // a/proj2 is newest by lastModified but oldest by createdAt.
      expect(rowTexts()[0]).toContain('ccg-demo');
    });

    it('remembers the choice for the next time the picker opens', async () => {
      const first = await renderWithProjects();
      fireEvent.click(screen.getByRole('button', { name: 'sortOrder.created' }));
      first.unmount();

      listeners.clear();
      await renderWithProjects();

      expect(screen.getByRole('button', { name: 'sortOrder.created' }).getAttribute(
        'aria-pressed',
      )).toBe('true');
    });
  });

  // Add Project hands off to the host's native folder dialog. These tests only ever
  // fake `send` — no dialog is opened, and nothing is sent to a backend.
  describe('add project', () => {
    /** `send` answers OPEN_FOLDER_DIALOG as given and everything else with an empty reply. */
    function answerFolderDialog(answer: () => Promise<unknown>) {
      send.mockImplementation((type: string) =>
        type === MessageType.OPEN_FOLDER_DIALOG ? answer() : Promise.resolve({}),
      );
    }

    function clickOpenFolder() {
      return act(async () => {
        fireEvent.click(screen.getByRole('button', { name: 'shell:rail.openFolder' }));
      });
    }

    it('opens the picked folder as a project once the dialog answers', async () => {
      answerFolderDialog(() => Promise.resolve({ requestId: 'r', path: String.raw`C:\work\new` }));
      await renderWithProjects();

      await clickOpenFolder();

      await waitFor(() =>
        expect(setWorkingDirectory).toHaveBeenCalledWith(String.raw`C:\work\new`, { replace: false }),
      );
    });

    // The dialog waits on the user, so the request must outlive the 30 s default.
    it('waits for the dialog with the long dialog timeout', async () => {
      answerFolderDialog(() => Promise.resolve({ path: '/picked' }));
      await renderWithProjects();

      await clickOpenFolder();

      expect(send).toHaveBeenCalledWith(MessageType.OPEN_FOLDER_DIALOG, {}, {
        timeout: DIALOG_REQUEST_TIMEOUT_MS,
      });
    });

    it('does not navigate when the dialog was cancelled', async () => {
      answerFolderDialog(() => Promise.resolve({ requestId: 'r', path: null }));
      await renderWithProjects();

      await clickOpenFolder();

      await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.OPEN_FOLDER_DIALOG, {}, expect.anything()));
      expect(setWorkingDirectory).not.toHaveBeenCalled();
    });

    it('does not navigate on an empty path', async () => {
      answerFolderDialog(() => Promise.resolve({ path: '' }));
      await renderWithProjects();

      await clickOpenFolder();

      expect(setWorkingDirectory).not.toHaveBeenCalled();
    });

    // The click handler fires the request and does not await it, so a rejection the
    // page failed to catch would surface as an unhandled rejection — which vitest
    // reports as an error and fails the run on. The page must log it instead.
    it('survives a failed dialog request without navigating or leaking a rejection', async () => {
      const consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});
      answerFolderDialog(() => Promise.reject(new Error('No RPC client connected')));
      await renderWithProjects();

      await clickOpenFolder();
      await new Promise((resolve) => setTimeout(resolve, 0));

      expect(setWorkingDirectory).not.toHaveBeenCalled();
      expect(consoleError).toHaveBeenCalledWith(
        '[ProjectSelectorPage] Folder dialog failed:',
        expect.objectContaining({ message: 'No RPC client connected' }),
      );
      consoleError.mockRestore();
    });
  });

  describe('delete', () => {
    // The core counts what would go before the confirmation is shown.
    it('asks the core what the delete would remove, before confirming', async () => {
      send.mockImplementation((type: string) =>
        Promise.resolve(
          type === MessageType.PREVIEW_DELETE_PROJECT
            ? { status: 'ok', chats: [{ agent: 'claude', count: 1 }], kept: 2 }
            : { status: 'ok' },
        ),
      );
      await renderWithProjects();

      fireEvent.click(menuButtonFor(0));
      fireEvent.click(screen.getByRole('menuitem', { name: 'menu.delete' }));

      const dialog = await screen.findByRole('dialog');
      expect(send).toHaveBeenCalledWith(MessageType.PREVIEW_DELETE_PROJECT, {
        path: '/Users/me/work/a/proj2',
      });
      expect(dialog.textContent).toContain('deleteConfirm.agentChats');
      expect(dialog.textContent).toContain('deleteConfirm.kept');
      expect(send).not.toHaveBeenCalledWith(MessageType.DELETE_PROJECT, expect.anything());
    });

    it('sends the project path once the confirmation is accepted', async () => {
      send.mockResolvedValue({ status: 'ok' });
      await renderWithProjects();

      fireEvent.click(menuButtonFor(0));
      fireEvent.click(screen.getByRole('menuitem', { name: 'menu.delete' }));
      const confirmButton = await screen.findByRole('button', { name: 'deleteConfirm.confirmLabel' });
      await act(async () => {
        fireEvent.click(confirmButton);
      });

      await waitFor(() =>
        expect(send).toHaveBeenCalledWith(MessageType.DELETE_PROJECT, {
          path: '/Users/me/work/a/proj2',
        }),
      );
    });

    it('drops the row from the list once the backend confirms', async () => {
      send.mockResolvedValue({ status: 'ok' });
      await renderWithProjects();
      expect(rowTexts()).toHaveLength(3);

      fireEvent.click(menuButtonFor(0));
      fireEvent.click(screen.getByRole('menuitem', { name: 'menu.delete' }));
      const confirmButton = await screen.findByRole('button', { name: 'deleteConfirm.confirmLabel' });
      await act(async () => {
        fireEvent.click(confirmButton);
      });

      await waitFor(() => expect(rowTexts()).toHaveLength(2));
      expect(rowTexts().some((text) => text.includes('~/work/a/proj2'))).toBe(false);
    });

    // A refused delete must not make the row disappear while claiming success.
    it('keeps the row when the backend refuses the delete', async () => {
      send.mockResolvedValue({ status: 'error' });
      await renderWithProjects();

      fireEvent.click(menuButtonFor(0));
      fireEvent.click(screen.getByRole('menuitem', { name: 'menu.delete' }));
      const confirmButton = await screen.findByRole('button', { name: 'deleteConfirm.confirmLabel' });
      await act(async () => {
        fireEvent.click(confirmButton);
      });

      await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.DELETE_PROJECT, expect.anything()));
      expect(rowTexts()).toHaveLength(3);
    });

    it('deletes nothing when the confirmation is cancelled', async () => {
      await renderWithProjects();

      fireEvent.click(menuButtonFor(0));
      fireEvent.click(screen.getByRole('menuitem', { name: 'menu.delete' }));
      fireEvent.click(await screen.findByRole('button', { name: 'confirmDialog.cancel' }));

      await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
      expect(send).not.toHaveBeenCalledWith(MessageType.DELETE_PROJECT, expect.anything());
      expect(rowTexts()).toHaveLength(3);
    });
  });

  describe('project alias and description', () => {
    it('shows the alias in place of the real name', async () => {
      await renderWithProjects(PROJECTS, '/Users/me', [], [
        { path: '/private/tmp/ccg-demo', name: 'My Cool App' },
      ]);

      expect(screen.getByText('My Cool App')).toBeInTheDocument();
      expect(screen.queryByText('ccg-demo')).not.toBeInTheDocument();
    });

    it('shows the real name when no alias is set', async () => {
      await renderWithProjects();

      expect(screen.getByText('ccg-demo')).toBeInTheDocument();
    });

    it('finds a project by its alias when the real name no longer matches the query', async () => {
      await renderWithProjects(PROJECTS, '/Users/me', [], [
        { path: '/private/tmp/ccg-demo', name: 'My Cool App' },
      ]);

      fireEvent.change(screen.getByPlaceholderText('searchPlaceholder'), {
        target: { value: 'cool' },
      });

      expect(rowTexts()).toHaveLength(1);
      expect(screen.getByText('My Cool App')).toBeInTheDocument();
    });

    it('sends the edited fields for the right project and applies the reply', async () => {
      send.mockResolvedValue({
        status: 'ok',
        projectMeta: [{ path: '/Users/me/work/a/proj2', name: 'My App' }],
      });
      await renderWithProjects();

      fireEvent.click(menuButtonFor(0));
      fireEvent.click(screen.getByRole('menuitem', { name: 'menu.editProject' }));
      fireEvent.change(screen.getByLabelText('editDialog.nameLabel'), {
        target: { value: 'My App' },
      });
      await act(async () => {
        fireEvent.click(screen.getByRole('button', { name: 'editDialog.save' }));
      });

      expect(send).toHaveBeenCalledWith(MessageType.SET_PROJECT_META, {
        path: '/Users/me/work/a/proj2',
        name: 'My App',
        description: '',
      });
      await waitFor(() => expect(screen.getByText('My App')).toBeInTheDocument());
    });
  });
});

describe('sortFavoritesFirst', () => {
  it('leaves the order alone when nothing is pinned', () => {
    expect(sortFavoritesFirst(PROJECTS, []).map((p) => p.path)).toEqual(
      PROJECTS.map((p) => p.path),
    );
  });

  // The pin is stored as it was spelled when pinned; the listed path can be
  // spelled differently for the same directory.
  it('matches a pin spelled with the other separator', () => {
    const projects = [
      { name: 'a', path: '/Users/me/a', sessionCount: 1, lastModified: '', createdAt: '' },
      { name: 'b', path: 'C:\\Users\\me\\b', sessionCount: 1, lastModified: '', createdAt: '' },
    ];

    expect(sortFavoritesFirst(projects, ['C:/Users/me/b']).map((p) => p.name)).toEqual(['b', 'a']);
  });

  it('ignores a pin for a project that is no longer listed', () => {
    expect(sortFavoritesFirst(PROJECTS, ['/Users/me/gone']).map((p) => p.path)).toEqual(
      PROJECTS.map((p) => p.path),
    );
  });
});

describe('filterProjects', () => {
  it('returns everything for a blank query', () => {
    expect(filterProjects(PROJECTS, '   ', '/Users/me')).toHaveLength(3);
  });

  it('ignores case', () => {
    expect(filterProjects(PROJECTS, 'CCG-DEMO', '/Users/me')).toHaveLength(1);
    expect(filterProjects(PROJECTS, 'CCG-DEMO'.replace('E', 'É'), '/Users/me')).toHaveLength(1);
  });
});

describe('sortProjects', () => {
  it('orders by lastModified, newest first, for "recent"', () => {
    expect(sortProjects(PROJECTS, 'recent').map((p) => p.path)).toEqual([
      '/Users/me/work/a/proj2',
      '/Users/me/work/b/proj2',
      '/private/tmp/ccg-demo',
    ]);
  });

  // "recent" ranks a/proj2 first (newest lastModified); "created" ranks it
  // last (oldest createdAt) — the exact disagreement this order exists for.
  it('orders by createdAt, newest first, for "created"', () => {
    expect(sortProjects(PROJECTS, 'created').map((p) => p.path)).toEqual([
      '/private/tmp/ccg-demo',
      '/Users/me/work/b/proj2',
      '/Users/me/work/a/proj2',
    ]);
  });
});
