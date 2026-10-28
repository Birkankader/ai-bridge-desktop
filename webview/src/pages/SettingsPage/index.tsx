import { useRouter, Route } from '@/router';
import { ROUTE_META } from '@/router/routes';
import { useStaticDocumentTitle } from '@/hooks';
import { SettingsLayout } from './SettingsLayout';
import { SettingsSearchProvider } from './SettingsSearch';
import { categoryForRoute } from './catalog';
import { useLoadScopeSettings } from '@/contexts/SettingsContext';
import { useLoadScopeClaudeSettings } from '@/contexts/ClaudeSettingsContext';
import { useCloseSettingsOnEscape } from './useCloseSettingsOnEscape';

/**
 * Settings: the category the URL names, or the first one for the landing route.
 *
 * A page of the app shell: the rail stays beside it and it fills the main area. It is a page
 * of its own, so it claims the window title, and Escape leaves it.
 */
export function SettingsPage() {
  const { route } = useRouter();
  useCloseSettingsOnEscape(true);

  useStaticDocumentTitle(ROUTE_META[Route.SETTINGS].label);
  // The rows edit one scope at a time, so they need that scope's own values.
  useLoadScopeSettings();
  useLoadScopeClaudeSettings();

  return (
    <SettingsSearchProvider>
      <SettingsLayout category={categoryForRoute(route)} />
    </SettingsSearchProvider>
  );
}
