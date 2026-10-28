import { describe, expect, it, vi, beforeEach } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { Route } from '@/router/routes';
import { RailFooter, nextScheduledLabel } from '../RailFooter';

const openSettingsAt = vi.fn().mockResolvedValue(undefined);
vi.mock('@/utils/openSettingsAt', () => ({ openSettingsAt: (route: unknown) => openSettingsAt(route) }));

const openSchedulePanel = vi.fn();
const openTasksPanel = vi.fn();
let reservations: Array<{ sendAt: string }> = [];
let running = 0;
let finished = 0;
vi.mock('@/contexts/ScheduledMessagesContext', () => ({
  useScheduledMessagesOrNull: () => ({ reservations, openPanel: openSchedulePanel }),
}));
vi.mock('@/contexts/WorkflowStateContext', () => ({
  useWorkflowStateOrNull: () => ({
    runningTasks: Array.from({ length: running }),
    finishedTasks: Array.from({ length: finished }),
    openPanel: openTasksPanel,
  }),
}));

function renderFooter(path = '/sessions/new') {
  const onNavigate = vi.fn();
  const view = render(<MemoryRouter initialEntries={[path]}><RailFooter onNavigate={onNavigate} /></MemoryRouter>);
  return { onNavigate, ...view };
}

beforeEach(() => {
  vi.clearAllMocks();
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

describe('RailFooter', () => {
  it('shows the rows of board 2A: scheduled messages, background tasks, MCP servers, settings', () => {
    renderFooter();
    for (const name of [/Scheduled messages/, /Background tasks/, /MCP servers/, /Settings/]) {
      expect(screen.getByRole('button', { name })).toBeInTheDocument();
    }
  });

  it('says what each has to tell from data the window holds', () => {
    reservations = [{ sendAt: new Date(Date.now() + 2 * 3600_000).toISOString() }];
    running = 2;
    finished = 1;
    renderFooter();
    expect(screen.getByRole('button', { name: /Scheduled messages/ })).toHaveTextContent(/\d/);
    expect(screen.getByRole('button', { name: /Background tasks/ })).toHaveTextContent('2 running');
  });

  it('counts the finished tasks when none is running, and says nothing with none at all', () => {
    finished = 3;
    const first = renderFooter();
    expect(screen.getByRole('button', { name: /Background tasks/ })).toHaveTextContent('3 done');
    first.unmount();
    finished = 0;
    renderFooter();
    expect(screen.getByRole('button', { name: /Background tasks/ }).textContent).toBe('Background tasks');
  });

  it('opens the panels in the conversation and the MCP page in settings, then lets the drawer close', () => {
    const { onNavigate } = renderFooter();
    fireEvent.click(screen.getByRole('button', { name: /Scheduled messages/ }));
    expect(openSchedulePanel).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByRole('button', { name: /Background tasks/ }));
    expect(openTasksPanel).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByRole('button', { name: /MCP servers/ }));
    expect(openSettingsAt).toHaveBeenCalledWith(Route.SETTINGS_MCP);
    fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
    expect(openSettingsAt).toHaveBeenCalledWith(Route.SETTINGS_GENERAL);
    expect(onNavigate).toHaveBeenCalledTimes(4);
  });

  it('leaves the two panels off where there is no conversation to show them in', () => {
    renderFooter('/settings/general');
    expect(screen.getByRole('button', { name: /Scheduled messages/ })).toBeDisabled();
    expect(screen.getByRole('button', { name: /Background tasks/ })).toBeDisabled();
    expect(screen.getByRole('button', { name: /MCP servers/ })).toBeEnabled();
  });
});
