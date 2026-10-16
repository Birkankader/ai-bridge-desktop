import { useTranslation } from '@/i18n';
import { Route, useRouter } from '@/router';
import { isBrowser } from '@/config/environment';
import { CliSettings } from './Cli';
import { AdvancedSettings } from './Advanced';
import { AboutSettings } from './About';
import { PrivacySettings } from './Privacy';
import { BrowserSettings } from './Browser';
import { IdeSettings } from './Ide';
import { UserEnvironment } from './UserEnvironment';
import { McpModal } from '@/components/McpModal';
import { SettingsDetails } from './SettingsDetails';
import { ScopeTabs } from './ScopeTabs';

export function ConnectionSettings() {
  const { t } = useTranslation('settings');
  const { route } = useRouter();
  return <div>
    <h2 className="text-xl font-semibold text-text-primary mb-6">{t('nav.cli')}</h2>
    <UserEnvironment />
    <McpModal embedded onClose={() => {}} />
    <div className="workbench-settings-group"><AboutSettings versionOnly /></div>
    <SettingsDetails title={t('office.connectionDetails')} initiallyOpen={route === Route.SETTINGS_ADVANCED || route === Route.SETTINGS_BROWSER}>
      <ScopeTabs />
      <CliSettings />
      <AdvancedSettings />
      <IdeSettings diagnosticsOnly />
      {isBrowser() && <BrowserSettings />}
    </SettingsDetails>
    <SettingsDetails title={t('office.aboutDetails')} initiallyOpen={[Route.SETTINGS_ABOUT, Route.SETTINGS_PRIVACY, Route.SETTINGS_RELEASES].includes(route)}>
      <AboutSettings /><PrivacySettings />
    </SettingsDetails>
  </div>;
}
