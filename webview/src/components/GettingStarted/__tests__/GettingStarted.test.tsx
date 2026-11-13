import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { OPEN_FOLDER_EVENT } from '@/components/AppShell/railState';
import { INSERT_INTO_COMPOSER_EVENT, type InsertIntoComposerDetail } from '@/pages/ChatPage/ChatInput/composerEvents';
import { Route } from '@/router';

const openSettingsAt = vi.fn();
vi.mock('@/utils/openSettingsAt', () => ({ openSettingsAt: (route: unknown) => openSettingsAt(route) }));
const openTeams = vi.fn();
vi.mock('@/utils/openTeams', () => ({ openTeams: () => openTeams() }));

import { GettingStarted, GETTING_STARTED_STEPS } from '../GettingStarted';
import {
  GETTING_STARTED_KEY, hideGettingStarted, markGettingStarted, resetGettingStartedForTests,
} from '../gettingStartedStore';

const NEW = { connected: false, inProject: false, hasChats: false, inPlanMode: false };
const stored = () => JSON.parse(localStorage.getItem(GETTING_STARTED_KEY) ?? 'null');
/** A step's row; the steps are behind the arrow until it is pressed. */
const row = (step: string) => {
  if (!document.querySelector('[data-step]')) fireEvent.click(screen.getByRole('button', { name: 'Show all steps' }));
  return document.querySelector<HTMLElement>(`[data-step="${step}"]`)!;
};
const doneSteps = () => GETTING_STARTED_STEPS.filter(step => row(step).dataset.done === 'true');

beforeEach(() => {
  localStorage.clear();
  resetGettingStartedForTests();
  vi.clearAllMocks();
});
afterEach(cleanup);

describe('the getting-started list', () => {
  it('is one line until it is opened: how far the user is, and the next step as a button', () => {
    const view = render(<GettingStarted {...NEW} onPlanMode={() => {}} />);
    const list = screen.getByRole('region', { name: 'Getting started' });
    expect(within(list).queryAllByRole('listitem')).toHaveLength(0);
    expect(within(list).getByText('0 of 5')).toBeInTheDocument();
    fireEvent.click(within(list).getByRole('button', { name: 'Next: Connect a model' }));
    expect(openSettingsAt).toHaveBeenCalledWith(Route.SETTINGS_MODEL);

    // The next step is the first one left, and one that can be pressed.
    view.rerender(<GettingStarted connected inProject hasChats inPlanMode={false} />);
    expect(within(list).getByRole('button', { name: 'Next: Start a job with a team' })).toBeInTheDocument();

    const toggle = within(list).getByRole('button', { name: 'Show all steps' });
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(toggle);
    expect(within(list).getByRole('button', { name: 'Hide the steps' })).toHaveAttribute('aria-expanded', 'true');
    expect(within(list).getAllByRole('listitem')).toHaveLength(5);
  });

  it('lists five steps for a new install, none done, each a button', () => {
    render(<GettingStarted {...NEW} onPlanMode={() => {}} />);
    const list = screen.getByRole('region', { name: 'Getting started' });
    row('connect');
    expect(within(list).getAllByRole('listitem')).toHaveLength(5);
    expect(within(list).getByText('0 of 5')).toBeInTheDocument();
    expect(doneSteps()).toEqual([]);
    for (const step of GETTING_STARTED_STEPS) expect(within(row(step)).getByRole('button')).toBeEnabled();
  });

  it('ticks what the app can see done, and keeps it ticked when the window moves elsewhere', () => {
    const view = render(<GettingStarted connected inProject hasChats inPlanMode={false} onPlanMode={() => {}} />);
    expect(doneSteps()).toEqual(['connect', 'folder', 'message']);
    expect(screen.getByText('3 of 5')).toBeInTheDocument();
    // A done step is a line, not a button, and says so to a screen reader.
    expect(within(row('folder')).queryByRole('button')).toBeNull();
    expect(row('folder')).toHaveTextContent('Done');
    expect(stored().done).toEqual(['folder', 'message']);

    // In the folder of the chats without a project, with no chat there: still done.
    view.rerender(<GettingStarted connected inProject={false} hasChats={false} inPlanMode={false} onPlanMode={() => {}} />);
    expect(doneSteps()).toEqual(['connect', 'folder', 'message']);
  });

  it('reads the connection each time: a model that is gone is a step to do again', () => {
    const view = render(<GettingStarted {...NEW} connected onPlanMode={() => {}} />);
    expect(doneSteps()).toEqual(['connect']);
    view.rerender(<GettingStarted {...NEW} onPlanMode={() => {}} />);
    expect(doneSteps()).toEqual([]);
  });

  it('leads to each step: settings, the folder picker, a draft, plan mode, the teams', () => {
    const onPlanMode = vi.fn();
    render(<GettingStarted {...NEW} onPlanMode={onPlanMode} />);

    fireEvent.click(within(row('connect')).getByRole('button'));
    expect(openSettingsAt).toHaveBeenCalledWith(Route.SETTINGS_MODEL);

    const asked = vi.fn();
    window.addEventListener(OPEN_FOLDER_EVENT, asked);
    fireEvent.click(within(row('folder')).getByRole('button'));
    window.removeEventListener(OPEN_FOLDER_EVENT, asked);
    expect(asked).toHaveBeenCalledTimes(1);

    const drafts: string[] = [];
    const onInsert = (event: Event) => drafts.push((event as CustomEvent<InsertIntoComposerDetail>).detail.text);
    window.addEventListener(INSERT_INTO_COMPOSER_EVENT, onInsert);
    fireEvent.click(within(row('message')).getByRole('button'));
    window.removeEventListener(INSERT_INTO_COMPOSER_EVENT, onInsert);
    // Outside a project there is no project to explain.
    expect(drafts).toEqual(['What can you help me with?']);

    fireEvent.click(within(row('plan')).getByRole('button'));
    expect(onPlanMode).toHaveBeenCalledTimes(1);
    fireEvent.click(within(row('team')).getByRole('button'));
    expect(openTeams).toHaveBeenCalledTimes(1);
    // Looking at a step is not doing it.
    expect(doneSteps()).toEqual([]);
  });

  it('offers the project starter as the first message inside a project', () => {
    render(<GettingStarted {...NEW} inProject onPlanMode={() => {}} />);
    const drafts: string[] = [];
    const onInsert = (event: Event) => drafts.push((event as CustomEvent<InsertIntoComposerDetail>).detail.text);
    window.addEventListener(INSERT_INTO_COMPOSER_EVENT, onInsert);
    fireEvent.click(within(row('message')).getByRole('button'));
    window.removeEventListener(INSERT_INTO_COMPOSER_EVENT, onInsert);
    expect(drafts[0]).toMatch(/^Explain this project/);
  });

  it('has nothing to press on the plan step where the mode cannot be picked', () => {
    render(<GettingStarted {...NEW} />);
    expect(within(row('plan')).queryByRole('button')).toBeNull();
    expect(row('plan').dataset.done).toBe('false');
  });

  it('ticks plan mode and a picked team when they happen, in whichever window', () => {
    render(<GettingStarted {...NEW} onPlanMode={() => {}} />);
    act(() => markGettingStarted('plan'));
    act(() => markGettingStarted('team'));
    expect(doneSteps()).toEqual(['plan', 'team']);
    // Marking twice writes nothing new.
    act(() => markGettingStarted('team'));
    expect(stored().done).toEqual(['plan', 'team']);
  });

  it('goes away for good when the last step is done', () => {
    markGettingStarted('team');
    const view = render(<GettingStarted connected inProject hasChats inPlanMode={false} onPlanMode={() => {}} />);
    expect(screen.getByText('4 of 5')).toBeInTheDocument();
    act(() => markGettingStarted('plan'));
    expect(screen.queryByRole('region')).toBeNull();
    expect(stored().hidden).toBe(true);
    // Not back when the connection is lost later: the list was finished.
    view.rerender(<GettingStarted {...NEW} onPlanMode={() => {}} />);
    expect(screen.queryByRole('region')).toBeNull();
  });

  it('goes away for good when the user closes it', () => {
    const view = render(<GettingStarted {...NEW} onPlanMode={() => {}} />);
    fireEvent.click(screen.getByRole('button', { name: 'Hide this list' }));
    expect(screen.queryByRole('region')).toBeNull();
    view.unmount();
    resetGettingStartedForTests();
    render(<GettingStarted {...NEW} onPlanMode={() => {}} />);
    expect(screen.queryByRole('region')).toBeNull();
  });

  it('reads a stored value that is not its own as a fresh list', () => {
    for (const bad of ['not json', '[]', '{"done":"plan"}', '{"done":["plan","nonsense",3]}']) {
      localStorage.setItem(GETTING_STARTED_KEY, bad);
      resetGettingStartedForTests();
      const view = render(<GettingStarted {...NEW} onPlanMode={() => {}} />);
      expect(screen.getByRole('region'), bad).toBeInTheDocument();
      expect(doneSteps(), bad).toEqual(bad.includes('"plan",') ? ['plan'] : []);
      view.unmount();
    }
    hideGettingStarted();
    expect(stored().hidden).toBe(true);
  });
});
