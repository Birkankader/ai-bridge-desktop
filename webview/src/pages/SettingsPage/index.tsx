import { useRouter, Route } from '@/router';
import { ROUTE_META } from '@/router/routes';
import { useStaticDocumentTitle } from '@/hooks';
import { SettingsLayout } from './SettingsLayout';
import { SettingsSearchProvider } from './SettingsSearch';
import { categoryForRoute } from './catalog';
import { useLoadScopeSettings } from '@/contexts/SettingsContext';
import { useLoadScopeClaudeSettings } from '@/contexts/ClaudeSettingsContext';

interface SettingsPageProps {
  /**
   * True when rendered inside {@link SettingsOverlay} (the "Open Settings as:
   * Overlay" mode) rather than as a page of its own. The overlay leaves the
   * underlying tab in place, so the page must not claim the tab title.
   */
  asOverlay?: boolean;
}

/**
 * The tab label this screen should report to the IDE.
 *
 * As a page of its own it claims the tab: without a title the JetBrains editor
 * tab falls back to the raw URL (e.g. "localhost:PORT/settings...").
 *
 * As an overlay it claims nothing — the settings sit *on top of* the chat,
 * which still owns the tab. Renaming it to "Settings" would relabel a tab the
 * user never navigated away from, and since the IDE derives the editor tab's
 * title (and its persisted label) from document.title, the wrong name outlives
 * the overlay. `useStaticDocumentTitle` ignores an empty string, so returning
 * one leaves the existing title untouched.
 */
export function settingsTabTitle(asOverlay: boolean): string {
  return asOverlay ? '' : ROUTE_META[Route.SETTINGS].label;
}

/**
 * Settings: the category the URL names, or the first one for the landing route.
 */
export function SettingsPage({ asOverlay = false }: SettingsPageProps = {}) {
  const { route } = useRouter();

  useStaticDocumentTitle(settingsTabTitle(asOverlay));
  // The rows edit one scope at a time, so they need that scope's own values.
  useLoadScopeSettings();
  useLoadScopeClaudeSettings();

  return (
    <SettingsSearchProvider>
      <SettingsLayout category={categoryForRoute(route)} />
    </SettingsSearchProvider>
  );
}

export { SettingsOverlay } from './SettingsOverlay';
