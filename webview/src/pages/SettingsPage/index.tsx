import { useEffect, useState } from 'react';
import { createPortal } from 'react-dom';
import { useRouter, Route } from '@/router';
import { ROUTE_META } from '@/router/routes';
import { useStaticDocumentTitle } from '@/hooks';
import { SETTINGS_NAV_HOST_ID } from '@/components/AppShell/railState';
import { SettingsLayout } from './SettingsLayout';
import { SettingsNavigation } from './SettingsNavigation';
import { SettingsSearchProvider } from './SettingsSearch';
import { categoryForRoute } from './catalog';
import { useLoadScopeSettings } from '@/contexts/SettingsContext';
import { useLoadScopeClaudeSettings } from '@/contexts/ClaudeSettingsContext';

/**
 * Settings: the page the URL names, or the first one for the landing route.
 *
 * A page of the app shell: while it is open the shell's rail is the settings
 * navigation, drawn here through a portal so the page list, the search and the
 * results share one state without the shell importing the whole settings
 * module. The session rail stays mounted (hidden) behind it, so going back
 * restores the same session, list and scroll.
 */
export function SettingsPage() {
  const { route } = useRouter();
  const category = categoryForRoute(route);
  const [railHost, setRailHost] = useState<HTMLElement | null>(null);

  useStaticDocumentTitle(ROUTE_META[Route.SETTINGS].label);
  // The rows edit one scope at a time, so they need that scope's own values.
  useLoadScopeSettings();
  useLoadScopeClaudeSettings();

  // The rail is mounted before this page; read its host once it is in the DOM.
  useEffect(() => { setRailHost(document.getElementById(SETTINGS_NAV_HOST_ID)); }, []);

  return (
    <SettingsSearchProvider>
      {railHost && createPortal(<SettingsNavigation current={category} />, railHost)}
      <SettingsLayout category={category} />
    </SettingsSearchProvider>
  );
}
