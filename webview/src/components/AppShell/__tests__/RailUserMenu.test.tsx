import { describe, expect, it, vi, beforeEach } from 'vitest';
import { fireEvent, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { MemoryRouter } from 'react-router-dom';
import { i18n } from '@/i18n';
import { Route } from '@/router/routes';
import { RailUserMenu, nextScheduledLabel, userDisplayName } from '../RailUserMenu';

const chat = i18n.getFixedT('en', 'chat');

const openSettingsAt = vi.fn().mockResolvedValue(undefined);
vi.mock('@/utils/openSettingsAt', () => ({ openSettingsAt: (route: unknown) => openSettingsAt(route) }));

const openGuide = vi.fn();
vi.mock('@/utils/openGuide', () => ({ openGuide: () => openGuide() }));

const openWhatsNew = vi.fn();
let notes: unknown = null;
vi.mock('../../WhatsNew/whatsNewStore', () => ({ openWhatsNew: () => openWhatsNew(), useWhatsNew: () => notes }));

const openSchedulePanel = vi.fn();
const openTasksPanel = vi.fn();
let hasScheduled = true;
let hasWorkflow = true;
let reservations: Array<{ sendAt: string; paused?: boolean }> = [];
let running = 0;
let finished = 0;
let nativeTasks: unknown = null;
const setBoardOpen = vi.fn();
vi.mock('@/contexts/NativeTasksContext', () => ({ useNativeTasks: () => nativeTasks }));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContextOrNull: () => ({ currentSessionId: 'chat-1' }) }));
vi.mock('@/pages/ChatPage/taskBoard/boardState', () => ({ setBoardOpen: (...args: unknown[]) => setBoardOpen(...args) }));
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
  notes = null;
  running = 0;
  finished = 0;
  nativeTasks = null;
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
    expect(screen.getByRole('button', { name: 'Settings' })).toHaveAttribute('title', 'Settings (Ctrl+,)');
    expect(screen.queryByRole('button', { name: /Guide|scheduled messages|Background tasks/ })).not.toBeInTheDocument();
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
  const rows = (menu: HTMLElement) => Array.from(menu.children)
    .map((child) => child.getAttribute('role') === 'separator' ? '---' : child.textContent);

  it('lists settings, the guide, a line, then the tasks of the chat on screen', () => {
    renderMenu();
    const menu = openMenu();
    expect(userButton()).toHaveAttribute('aria-expanded', 'true');
    expect(menu).toHaveAccessibleName('Menu');
    expect(rows(menu)).toEqual(['Settings', 'Guide', '---', 'Background tasks']);
  });

  it('has the notes of this version under the guide, only while there are any', () => {
    notes = { version: '1.2.0', notes: 'New', date: null, seen: true };
    const { onNavigate } = renderMenu();
    expect(rows(openMenu())).toEqual(['Settings', 'Guide', 'What\'s new in this version', '---', 'Background tasks']);
    fireEvent.click(item('What\'s new in this version'));
    expect(openWhatsNew).toHaveBeenCalledTimes(1);
    expect(onNavigate).toHaveBeenCalledTimes(1);
  });

  it('has the chat\'s scheduled messages only while one waits, with the next time beside it', () => {
    const at = (hours: number) => new Date(Date.now() + hours * 3600_000).toISOString();
    reservations = [{ sendAt: at(3) }, { sendAt: at(1), paused: true }];
    renderMenu();
    expect(rows(openMenu())).toEqual([
      'Settings', 'Guide', '---', `This chat's scheduled messages${nextScheduledLabel([at(3)], 'en')}`, 'Background tasks',
    ]);
  });

  it('draws nothing of a chat, and no line, where there is no chat to show it in', () => {
    reservations = [{ sendAt: new Date(Date.now() + 3600_000).toISOString() }];
    for (const path of ['/', '/settings/general', '/board']) {
      const { unmount } = renderMenu(path);
      expect(rows(openMenu())).toEqual(['Settings', 'Guide']);
      unmount();
    }
    // A window whose contexts are not there yet.
    hasScheduled = false;
    hasWorkflow = false;
    renderMenu();
    expect(rows(openMenu())).toEqual(['Settings', 'Guide']);
  });

  it('never has a row that cannot be used', () => {
    renderMenu('/');
    for (const row of within(openMenu()).getAllByRole('menuitem')) expect(row).toBeEnabled();
  });

  it('says how many tasks run', () => {
    running = 2;
    finished = 1;
    renderMenu();
    openMenu('ada 2 running');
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
  });

  it('opens settings and leaves the drawer open, which is then the list of the settings pages', () => {
    const { onNavigate } = renderMenu();
    openMenu();
    fireEvent.click(item('Settings'));
    expect(openSettingsAt).toHaveBeenLastCalledWith(Route.SETTINGS_MODEL);
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
    expect(openSettingsAt).toHaveBeenCalledTimes(2);
    expect(onNavigate).not.toHaveBeenCalled();
  });

  it('opens the guide and lets the drawer close', () => {
    const { onNavigate } = renderMenu();
    openMenu();
    fireEvent.click(item('Guide'));
    expect(openGuide).toHaveBeenCalledTimes(1);
    expect(onNavigate).toHaveBeenCalledTimes(1);
  });

  it('opens the panels in the conversation', () => {
    reservations = [{ sendAt: new Date(Date.now() + 3600_000).toISOString() }];
    const { onNavigate } = renderMenu();
    openMenu();
    fireEvent.click(item(/scheduled messages/));
    expect(openSchedulePanel).toHaveBeenCalledTimes(1);
    openMenu();
    fireEvent.click(item(/Background tasks/));
    expect(openTasksPanel).toHaveBeenCalledTimes(1);
    expect(onNavigate).toHaveBeenCalledTimes(2);
    expect(openSettingsAt).not.toHaveBeenCalled();
  });

  it('opens the task board of a chat on the built-in agent, under the board\'s own name', () => {
    nativeTasks = { isNative: true, runningCount: 2, group: { tasks: [1, 2, 3] } };
    const { onNavigate } = renderMenu();
    openMenu('ada 2 running');
    expect(screen.queryByRole('menuitem', { name: /Background tasks/ })).not.toBeInTheDocument();
    fireEvent.click(item(new RegExp(chat('taskBoard.title'))));
    expect(setBoardOpen).toHaveBeenCalledWith(true, 'chat-1');
    expect(openTasksPanel).not.toHaveBeenCalled();
    expect(onNavigate).toHaveBeenCalledTimes(1);
  });

  it('opens settings from the project selector too', () => {
    renderMenu('/');
    openMenu();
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
      expect(menu).toBeVisible();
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

  it('walks the items with the arrows, over the line and round, and Home and End jump', () => {
    renderMenu();
    fireEvent.keyDown(userButton(), { key: 'ArrowUp' });
    const menu = screen.getByRole('menu');
    expect(item('Settings')).toHaveFocus();
    fireEvent.keyDown(menu, { key: 'ArrowDown' });
    expect(item('Guide')).toHaveFocus();
    fireEvent.keyDown(menu, { key: 'ArrowDown' });
    expect(item(/Background tasks/)).toHaveFocus();
    fireEvent.keyDown(menu, { key: 'ArrowDown' });
    expect(item('Settings')).toHaveFocus();
    fireEvent.keyDown(menu, { key: 'ArrowUp' });
    expect(item(/Background tasks/)).toHaveFocus();
    fireEvent.keyDown(menu, { key: 'Home' });
    expect(item('Settings')).toHaveFocus();
    fireEvent.keyDown(menu, { key: 'End' });
    expect(item(/Background tasks/)).toHaveFocus();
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
