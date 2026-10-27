import { useRouter, Route } from '@/router';
import { ROUTE_META, settingsGroupForRoute } from '@/router/routes';
import { useTranslation } from '@/i18n';
import { SettingsDetails } from './SettingsDetails';
import { ConnectionSettings } from './ConnectionSettings';
import { useStaticDocumentTitle } from '@/hooks';
import { SettingsLayout } from './SettingsLayout';
import { GeneralSettings } from './General';
import { AppearanceSettings } from './Appearance';
import { ModelSettings } from './Model';
import { PermissionsSettings } from './Permissions';
import { IdeSettings } from './Ide';
import { SettingsTarget } from './SettingsSearch';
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
 * Settings main component: renders the settings page for the current route
 */
export function SettingsPage({ asOverlay = false }: SettingsPageProps = {}) {
  const { route } = useRouter();
  const { t } = useTranslation('settings');

  useStaticDocumentTitle(settingsTabTitle(asOverlay));
  // The rows edit one scope at a time, so they need that scope's own values.
  useLoadScopeSettings();
  useLoadScopeClaudeSettings();

  const renderContent = () => {
    switch (settingsGroupForRoute(route)) {
      case Route.SETTINGS_APPEARANCE:
        return <SettingsTarget id="appearance"><AppearanceSettings /></SettingsTarget>;
      case Route.SETTINGS_CLI:
        return <SettingsTarget id="connection"><ConnectionSettings key={route} /></SettingsTarget>;
      default:
        return <div>
          <h2 className="text-xl font-semibold text-text-primary mb-6">{t('nav.general')}</h2>
          <div className="workbench-settings-group">
            <ModelSettings />
            <GeneralSettings />
            <SettingsTarget id="permissions"><PermissionsSettings /></SettingsTarget>
          </div>
          <SettingsDetails title={t('office.editorDetails')} initiallyOpen={route === Route.SETTINGS_IDE}>
            <IdeSettings />
          </SettingsDetails>
        </div>;
    }
  };

  return (
    <SettingsLayout>
      {renderContent()}
    </SettingsLayout>
  );
}

export { SettingsOverlay } from './SettingsOverlay';
