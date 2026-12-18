import { act, fireEvent, render, screen } from '@testing-library/react';
import { MemoryRouter, useLocation } from 'react-router-dom';
import { expect, it } from 'vitest';
import { useSettingsNavigation } from '../useSettingsNavigation';
import { Route, useRouter } from '@/router';
import { openSettingsAt } from '@/utils/openSettingsAt';
import { SettingsSearchProvider, useSettingsSearch } from '@/pages/SettingsPage/SettingsSearch';
import { SettingsNavigation } from '@/pages/SettingsPage/SettingsNavigation';
import { categoryForRoute, SETTINGS_ENTRIES } from '@/pages/SettingsPage/catalog';

function Destination() {
  const { route } = useRouter();
  const { target } = useSettingsSearch();
  const category = categoryForRoute(route);
  const entry = SETTINGS_ENTRIES.find(row => row.category === category.id && row.id === target?.id);
  return <>
    <SettingsNavigation current={category} />
    <output>{entry?.id}</output>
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
  ['/office', Route.SETTINGS_SYSTEM, 'office-server'],
  ['/board?tab=pullRequests', Route.SETTINGS_INTEGRATIONS, 'bitbucket-connection'],
  ['/board', Route.SETTINGS_INTEGRATIONS, 'jira-connection'],
] as const)('opens the requested entry and returns to %s', async (source, route, settingId) => {
  render(<MemoryRouter initialEntries={[source]}><Frame /></MemoryRouter>);
  await act(async () => { await openSettingsAt(route, { settingId }); });
  expect(screen.getByText(settingId)).toBeInTheDocument();
  fireEvent.click(screen.getByRole('button', { name: 'Back' }));
  expect(screen.getByText(source)).toBeInTheDocument();
});
