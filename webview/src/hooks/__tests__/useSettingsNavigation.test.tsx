import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { BrowserRouter, MemoryRouter, useLocation } from 'react-router-dom';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { useSettingsNavigation } from '../useSettingsNavigation';
import { historyIndex, Route, useRouter } from '@/router';
import { CLOSE_SETTINGS_EVENT, openSettingsAt } from '@/utils/openSettingsAt';
import { SettingsSearchProvider, useSettingsSearch } from '@/pages/SettingsPage/SettingsSearch';
import { SettingsNavigation } from '@/pages/SettingsPage/SettingsNavigation';
import { categoryForRoute, SETTINGS_ENTRIES } from '@/pages/SettingsPage/catalog';

const saved = vi.fn();
beforeEach(() => saved.mockClear());

function Destination() {
  const { route } = useRouter();
  const { target } = useSettingsSearch();
  const category = categoryForRoute(route);
  const entry = SETTINGS_ENTRIES.find(row => row.category === category.id && row.id === target?.id);
  return <>
    <SettingsNavigation current={category} />
    <output>{entry?.id}</output>
    <input aria-label="Saved when it is left" onBlur={saved} />
  </>;
}

function Frame() {
  useSettingsNavigation();
  const { isSettings } = useRouter();
  const location = useLocation();
  return isSettings
    ? <SettingsSearchProvider><Destination /></SettingsSearchProvider>
    : <p>{location.pathname}{location.search}</p>;
}

it.each([
  ['/office', Route.SETTINGS_INTEGRATIONS, 'office-server'],
  ['/board?tab=pullRequests', Route.SETTINGS_INTEGRATIONS, 'bitbucket-connection'],
  ['/board', Route.SETTINGS_INTEGRATIONS, 'jira-connection'],
] as const)('opens the requested entry and returns to %s', async (source, route, settingId) => {
  render(<MemoryRouter initialEntries={[source]}><Frame /></MemoryRouter>);
  await act(async () => { await openSettingsAt(route, { settingId }); });
  expect(screen.getByText(settingId)).toBeInTheDocument();
  fireEvent.click(screen.getByRole('button', { name: 'Back' }));
  expect(screen.getByText(source)).toBeInTheDocument();
});

it('leaves the field being typed in before its page goes, so what was typed is saved', async () => {
  render(<MemoryRouter initialEntries={['/office']}><Frame /></MemoryRouter>);
  await act(async () => { await openSettingsAt(Route.SETTINGS_INTEGRATIONS); });
  screen.getByRole('textbox', { name: 'Saved when it is left' }).focus();
  await act(async () => { await openSettingsAt(Route.SETTINGS_CHAT); });
  expect(saved).toHaveBeenCalledTimes(1);
  screen.getByRole('textbox', { name: 'Saved when it is left' }).focus();
  act(() => { window.dispatchEvent(new Event(CLOSE_SETTINGS_EVENT)); });
  expect(saved).toHaveBeenCalledTimes(2);
  expect(screen.getByText('/office')).toBeInTheDocument();
});

describe('in the window\'s own history', () => {
  beforeEach(() => window.history.replaceState(null, '', '/office?workingDir=%2Fproject'));

  it('goes back to the very page it was opened from, over every settings page seen since', async () => {
    render(<BrowserRouter><Frame /></BrowserRouter>);
    const from = window.history.state as unknown;
    await act(async () => { await openSettingsAt(Route.SETTINGS_MODEL); });
    await act(async () => { await openSettingsAt(Route.SETTINGS_CHAT); });
    await act(async () => { await openSettingsAt(Route.SETTINGS_TOOLS); });
    expect(historyIndex()).toBe(3);
    fireEvent.click(screen.getByRole('button', { name: 'Back' }));
    // The same entry, not a copy of it in place of the settings page.
    await waitFor(() => expect(screen.getByText('/office?workingDir=%2Fproject')).toBeInTheDocument());
    expect(window.history.state).toEqual(from);
  });

  it('puts one entry for a page that is asked for again while it is open', async () => {
    render(<BrowserRouter><Frame /></BrowserRouter>);
    await act(async () => { await openSettingsAt(Route.SETTINGS_INTEGRATIONS); });
    await act(async () => { await openSettingsAt(Route.SETTINGS_INTEGRATIONS, { settingId: 'office-server' }); });
    expect(screen.getByText('office-server')).toBeInTheDocument();
    expect(historyIndex()).toBe(1);
  });

  it('saves what is being typed when the web view itself goes back', async () => {
    render(<BrowserRouter><Frame /></BrowserRouter>);
    await act(async () => { await openSettingsAt(Route.SETTINGS_INTEGRATIONS); });
    screen.getByRole('textbox', { name: 'Saved when it is left' }).focus();
    act(() => window.history.back());
    await waitFor(() => expect(screen.getByText('/office?workingDir=%2Fproject')).toBeInTheDocument());
    expect(saved).toHaveBeenCalledTimes(1);
  });
});
