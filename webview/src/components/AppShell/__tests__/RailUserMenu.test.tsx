import { describe, expect, it, vi, beforeEach } from 'vitest';
import { fireEvent, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { MemoryRouter } from 'react-router-dom';
import { Route } from '@/router/routes';
import { RailUserMenu, nextScheduledLabel, userDisplayName } from '../RailUserMenu';

const openSettingsAt = vi.fn().mockResolvedValue(undefined);
vi.mock('@/utils/openSettingsAt', () => ({ openSettingsAt: (route: unknown) => openSettingsAt(route) }));

const openTeams = vi.fn();
vi.mock('@/utils/openTeams', () => ({ openTeams: (options?: unknown) => openTeams(options) }));

const openBoard = vi.fn();
vi.mock('@/utils/openBoard', () => ({ openBoard: () => openBoard() }));

const openSchedulePanel = vi.fn();
const openTasksPanel = vi.fn();
let hasScheduled = true;
let hasWorkflow = true;
let reservations: Array<{ sendAt: string }> = [];
let running = 0;
let finished = 0;
vi.mock('@/contexts/ScheduledMessagesContext', () => ({
  useScheduledMessagesOrNull: () => (hasScheduled ? { reservations, openPanel: openSchedulePanel } : null),
}));
vi.mock('@/contexts/WorkflowStateContext', () => ({
  useWorkflowStateOrNull: () => (hasWorkflow
    ? {
      runningTasks: Array.from({ length: running }),
      finishedTasks: Array.from({ length: finished }),
      openPanel: openTasksPanel,
    }
    : null),
}));

interface FooterProps {
  userName?: string | null;
  homeDir?: string | null;
}

function renderMenu(path = '/sessions/new', { userName = 'ada', homeDir = null }: FooterProps = {}) {
  const onNavigate = vi.fn();
  const view = render(
    <MemoryRouter initialEntries={[path]}>
      <RailUserMenu userName={userName} homeDir={homeDir} onNavigate={onNavigate} />
    </MemoryRouter>,
  );
  return { onNavigate, ...view };
}

const userButton = (name: string | RegExp = 'ada') => screen.getByRole('button', { name });
const openMenu = (name: string | RegExp = 'ada') => {
  fireEvent.click(userButton(name));
  return screen.getByRole('menu');
};
const item = (name: string | RegExp) => screen.getByRole('menuitem', { name });

beforeEach(() => {
  vi.clearAllMocks();
  hasScheduled = true;
  hasWorkflow = true;
  reservations = [];
  running = 0;
  finished = 0;
});

describe('nextScheduledLabel', () => {
  const noon = new Date(2026, 9, 27, 12, 0).getTime();

  it('is the time of day for a message due today, and the date too for another day', () => {
    expect(nextScheduledLabel([new Date(2026, 9, 27, 15, 30).toISOString()], 'en-US', noon)).toBe('3:30 PM');
    expect(nextScheduledLabel([new Date(2026, 9, 28, 9, 0).toISOString()], 'en-US', noon)).toMatch(/^Oct 28,? (at )?9:00 AM$/);
  });

  it('picks the soonest of several, ignores what is already past, and is null with nothing waiting', () => {
    const at = (h: number) => new Date(2026, 9, 27, h, 0).toISOString();
    expect(nextScheduledLabel([at(18), at(14), at(9)], 'en-US', noon)).toBe('2:00 PM');
    expect(nextScheduledLabel([at(9)], 'en-US', noon)).toBeNull();
    expect(nextScheduledLabel([], 'en-US', noon)).toBeNull();
  });
});

describe('userDisplayName', () => {
  it('is the login name, trimmed', () => {
    expect(userDisplayName('  Birkan ', String.raw`C:\Users\other`)).toBe('Birkan');
  });

  it('falls back to the last segment of the home folder, whichever way it is spelled', () => {
    expect(userDisplayName(null, String.raw`C:\Users\Birkan`)).toBe('Birkan');
    expect(userDisplayName('', '/home/ada/')).toBe('ada');
    expect(userDisplayName('   ', 'C:\\Users\\Birkan\\\\')).toBe('Birkan');
    expect(userDisplayName(null, '/Users/ada')).toBe('ada');
  });

  it('is null when neither names anyone: no home folder, the filesystem root, a bare drive', () => {
    expect(userDisplayName(null, null)).toBeNull();
    expect(userDisplayName(null, '/')).toBeNull();
    expect(userDisplayName(null, 'C:\\')).toBeNull();
  });
});

describe('RailUserMenu - the button', () => {
  it('is one row naming the user, with their initials on the avatar, and no menu until it is pressed', () => {
    renderMenu('/sessions/new', { userName: 'Birkan Kader' });
    const button = userButton('Birkan Kader');
    expect(button).toHaveAttribute('aria-haspopup', 'menu');
    expect(button).toHaveAttribute('aria-expanded', 'false');
    expect(button).toHaveTextContent('BKBirkan Kader');
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
    // The four rows it replaces are not drawn.
    expect(screen.queryByRole('button', { name: /Settings|MCP servers|Scheduled messages|Background tasks/ })).not.toBeInTheDocument();
  });

  it('shows the home folder\'s name when the system gave no login name, and "Menu" when it gave nothing', () => {
    const first = renderMenu('/sessions/new', { userName: null, homeDir: String.raw`C:\Users\Ada` });
    expect(userButton('Ada')).toBeInTheDocument();
    first.unmount();
    renderMenu('/sessions/new', { userName: '', homeDir: null });
    expect(userButton('Menu')).toHaveTextContent('MMenu');
  });

  it('says nothing about tasks while none runs, and shows a dot and says so while one does', () => {
    finished = 2;
    const first = renderMenu();
    expect(screen.queryByTestId('rail-user-running')).not.toBeInTheDocument();
    expect(userButton('ada')).toBeInTheDocument();
    first.unmount();

    running = 3;
    renderMenu();
    expect(screen.getByTestId('rail-user-running')).toBeInTheDocument();
    // The dot is decoration; the button says it in words.
    expect(userButton('ada 3 running')).toBeInTheDocument();
  });
});

describe('RailUserMenu - the menu', () => {
  it('lists settings, the MCP servers, a line, then the two panels of the conversation', () => {
    renderMenu();
    const menu = openMenu();
    expect(userButton()).toHaveAttribute('aria-expanded', 'true');
    expect(menu).toHaveAccessibleName('Menu');
    expect(Array.from(menu.children).map((child) => child.getAttribute('role') === 'separator' ? '---' : child.textContent)).toEqual([
      'Settings', 'MCP servers', 'Teams', 'Agents & skills', 'Board', 'Guide', '---', 'Scheduled messages', 'Background tasks',
    ]);
  });

  it('keeps both conversation panels visible but disabled where their contexts are not provided', () => {
    hasScheduled = false;
    hasWorkflow = false;
    // No project, so there is no conversation to open them in either.
    renderMenu('/');
    const menu = openMenu();
    expect(within(menu).getAllByRole('menuitem').map((i) => i.textContent)).toEqual([
      'Settings', 'MCP servers', 'Teams', 'Agents & skills', 'Board', 'Guide', 'Scheduled messages', 'Background tasks',
    ]);
    // A disabled row still says why it cannot be used.
    expect(item(/Scheduled messages/)).toBeDisabled();
    expect(item(/Scheduled messages/).getAttribute('title')).toBeTruthy();
  });

  it('keeps the line for a lone panel, and the other panel stays there disabled', () => {
    hasScheduled = false;
    renderMenu();
    const menu = openMenu();
    expect(within(menu).getAllByRole('menuitem').map((i) => i.textContent)).toEqual([
      'Settings', 'MCP servers', 'Teams', 'Agents & skills', 'Board', 'Guide', 'Scheduled messages', 'Background tasks',
    ]);
    expect(within(menu).getByRole('separator')).toBeInTheDocument();
    expect(item(/Scheduled messages/)).toBeDisabled();
    expect(item(/Background tasks/)).toBeEnabled();
  });

  it('says what each has to tell from data the window holds', () => {
    reservations = [{ sendAt: new Date(Date.now() + 2 * 3600_000).toISOString() }];
    running = 2;
    finished = 1;
    renderMenu();
    openMenu('ada 2 running');
    expect(item(/Scheduled messages/)).toHaveTextContent(/\d/);
    expect(item(/Background tasks/)).toHaveTextContent('2 running');
  });

  it('counts the finished tasks when none is running, and says nothing with none at all', () => {
    finished = 3;
    const first = renderMenu();
    openMenu();
    expect(item(/Background tasks/)).toHaveTextContent('3 done');
    first.unmount();
    finished = 0;
    renderMenu();
    openMenu();
    expect(item(/Background tasks/).textContent).toBe('Background tasks');
    expect(item(/Scheduled messages/).textContent).toBe('Scheduled messages');
  });

  it('has a Teams row that works with no project and in any page, and opens the Teams page', () => {
    const { onNavigate } = renderMenu('/');
    openMenu();
    expect(item('Teams')).toBeEnabled();
    fireEvent.click(item('Teams'));
    expect(openTeams).toHaveBeenCalledTimes(1);
    expect(onNavigate).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
  });

  it('has an Agents & skills row beside it that opens the Agents tab of the same area, with no project', () => {
    const { onNavigate } = renderMenu('/');
    openMenu();
    expect(item('Agents & skills')).toBeEnabled();
    fireEvent.click(item('Agents & skills'));
    expect(openTeams).toHaveBeenCalledWith({ tab: 'agents' });
    expect(onNavigate).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
  });

  it('has a Board row that opens the Jira board, with no project', () => {
    const { onNavigate } = renderMenu('/');
    openMenu();
    expect(item('Board')).toBeEnabled();
    fireEvent.click(item('Board'));
    expect(openBoard).toHaveBeenCalledTimes(1);
    expect(onNavigate).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
  });

  it('opens settings and the MCP page, closes, and lets the drawer close', () => {
    const { onNavigate } = renderMenu();
    openMenu();
    fireEvent.click(item('Settings'));
    expect(openSettingsAt).toHaveBeenLastCalledWith(Route.SETTINGS_MODEL);
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();

    openMenu();
    fireEvent.click(item('MCP servers'));
    expect(openSettingsAt).toHaveBeenLastCalledWith(Route.SETTINGS_MCP);
    expect(onNavigate).toHaveBeenCalledTimes(2);
  });

  it('opens the panels in the conversation', () => {
    const { onNavigate } = renderMenu();
    openMenu();
    fireEvent.click(item(/Scheduled messages/));
    expect(openSchedulePanel).toHaveBeenCalledTimes(1);
    openMenu();
    fireEvent.click(item(/Background tasks/));
    expect(openTasksPanel).toHaveBeenCalledTimes(1);
    expect(onNavigate).toHaveBeenCalledTimes(2);
    expect(openSettingsAt).not.toHaveBeenCalled();
  });

  it('leaves the two panels off where there is no conversation to show them in, but not settings', () => {
    const { onNavigate } = renderMenu('/settings/general');
    openMenu();
    expect(item(/Scheduled messages/)).toBeDisabled();
    expect(item(/Background tasks/)).toBeDisabled();
    expect(item('Settings')).toBeEnabled();
    expect(item('MCP servers')).toBeEnabled();

    fireEvent.click(item(/Background tasks/));
    expect(openTasksPanel).not.toHaveBeenCalled();
    expect(onNavigate).not.toHaveBeenCalled();
  });

  it('leaves the panels off on the project selector too, and settings open there', () => {
    renderMenu('/');
    openMenu();
    expect(item(/Scheduled messages/)).toBeDisabled();
    fireEvent.click(item('Settings'));
    expect(openSettingsAt).toHaveBeenCalledWith(Route.SETTINGS_MODEL);
  });

  it('opens above the button: its bottom edge at the button\'s top, its left edge aligned, as wide as the button', () => {
    const offsetHeight = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'offsetHeight');
    Object.defineProperty(HTMLElement.prototype, 'offsetHeight', {
      configurable: true,
      get(this: HTMLElement) { return this.getAttribute('role') === 'menu' ? 120 : 0; },
    });
    try {
      renderMenu();
      vi.spyOn(userButton(), 'getBoundingClientRect').mockReturnValue({
        left: 10, top: 600, width: 228, height: 40, right: 238, bottom: 640, x: 10, y: 600, toJSON: () => ({}),
      });
      const menu = openMenu();
      expect(menu.style.left).toBe('10px');
      expect(menu.style.top).toBe('480px');
      expect(menu.style.minWidth).toBe('228px');
      expect(menu.style.visibility).toBe('visible');
    } finally {
      if (offsetHeight) Object.defineProperty(HTMLElement.prototype, 'offsetHeight', offsetHeight);
    }
  });
});

describe('RailUserMenu - keyboard and focus', () => {
  it('opens on Enter and on Space, with the first item focused', async () => {
    const user = userEvent.setup();
    renderMenu();
    userButton().focus();
    await user.keyboard('{Enter}');
    expect(screen.getByRole('menu')).toBeInTheDocument();
    expect(item('Settings')).toHaveFocus();
    await user.keyboard('{Escape}');
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();

    await user.keyboard(' ');
    expect(item('Settings')).toHaveFocus();
  });

  it('opens on ArrowUp (and ArrowDown), and the arrow does nothing to a menu that is already open', () => {
    renderMenu();
    fireEvent.keyDown(userButton(), { key: 'ArrowUp' });
    expect(item('Settings')).toHaveFocus();
    fireEvent.keyDown(userButton(), { key: 'ArrowUp' });
    expect(screen.getAllByRole('menu')).toHaveLength(1);
    fireEvent.keyDown(userButton(), { key: 'ArrowDown' });
    expect(screen.getAllByRole('menu')).toHaveLength(1);
  });

  it('walks the items with the arrows, and Home and End jump, skipping what is disabled', () => {
    renderMenu('/settings/general');
    fireEvent.keyDown(userButton(), { key: 'ArrowUp' });
    const menu = screen.getByRole('menu');
    expect(item('Settings')).toHaveFocus();
    fireEvent.keyDown(menu, { key: 'ArrowDown' });
    expect(item('MCP servers')).toHaveFocus();
    fireEvent.keyDown(menu, { key: 'ArrowDown' });
    expect(item('Teams')).toHaveFocus();
    fireEvent.keyDown(menu, { key: 'ArrowDown' });
    expect(item('Agents & skills')).toHaveFocus();
    fireEvent.keyDown(menu, { key: 'ArrowDown' });
    expect(item('Board')).toHaveFocus();
    fireEvent.keyDown(menu, { key: 'ArrowDown' });
    expect(item('Guide')).toHaveFocus();
    // The two panels are disabled here: the walk wraps round to the first item.
    fireEvent.keyDown(menu, { key: 'ArrowDown' });
    expect(item('Settings')).toHaveFocus();
    fireEvent.keyDown(menu, { key: 'ArrowUp' });
    expect(item('Guide')).toHaveFocus();
    fireEvent.keyDown(menu, { key: 'Home' });
    expect(item('Settings')).toHaveFocus();
    fireEvent.keyDown(menu, { key: 'End' });
    expect(item('Guide')).toHaveFocus();
  });

  it('reaches the panels with the arrows when there is a conversation', () => {
    renderMenu();
    fireEvent.keyDown(userButton(), { key: 'ArrowUp' });
    const menu = screen.getByRole('menu');
    fireEvent.keyDown(menu, { key: 'End' });
    expect(item(/Background tasks/)).toHaveFocus();
    fireEvent.keyDown(menu, { key: 'ArrowUp' });
    expect(item(/Scheduled messages/)).toHaveFocus();
  });

  it('closes on Escape and gives the focus back to the button', () => {
    renderMenu();
    fireEvent.click(userButton());
    expect(item('Settings')).toHaveFocus();
    fireEvent.keyDown(item('Settings'), { key: 'Escape' });
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
    expect(userButton()).toHaveFocus();
    expect(userButton()).toHaveAttribute('aria-expanded', 'false');
  });

  it('closes on Tab, and the focus goes back to the button', () => {
    renderMenu();
    fireEvent.click(userButton());
    fireEvent.keyDown(screen.getByRole('menu'), { key: 'Tab' });
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
    expect(userButton()).toHaveFocus();
  });

  it('closes on a press outside, and on choosing an item, with the focus back on the button either way', () => {
    renderMenu();
    fireEvent.click(userButton());
    fireEvent.pointerDown(document.body);
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
    expect(userButton()).toHaveFocus();

    fireEvent.click(userButton());
    fireEvent.click(item('Settings'));
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
    expect(userButton()).toHaveFocus();
  });

  it('closes when the button is pressed again, instead of closing and opening again', () => {
    renderMenu();
    fireEvent.click(userButton());
    expect(screen.getByRole('menu')).toBeInTheDocument();
    // A real press sends the pointer event first, then the click.
    fireEvent.pointerDown(userButton());
    fireEvent.click(userButton());
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
  });
});
