import { useTranslation } from '@/i18n';
import { Route, useRouter } from '@/router';
import { isBrowser } from '@/config/environment';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { isAcpHarness } from '@/shared';
import { CliSettings } from './Cli';
import { AdvancedSettings } from './Advanced';
import { AboutSettings } from './About';
import { PrivacySettings } from './Privacy';
import { BrowserSettings } from './Browser';
import { IdeSettings } from './Ide';
import { UserEnvironment } from './UserEnvironment';
import { HarnessStatusSection } from './Harnesses';
import { McpModal } from '@/components/McpModal';
import { SettingsDetails } from './SettingsDetails';
import { ScopeTabs } from './ScopeTabs';

export function ConnectionSettings() {
  const { t } = useTranslation('settings');
  const { route } = useRouter();
  const { settings } = useSettings();
  // The API variables and MCP servers below are Claude Code's own; with another
  // harness selected they stay reachable, folded, instead of reading as its setup.
  const claudeOnly = <>
    <UserEnvironment />
    <McpModal embedded onClose={() => {}} />
  </>;
  return <div>
    <h2 className="text-xl font-semibold text-text-primary mb-6">{t('nav.cli')}</h2>
    <HarnessStatusSection />
    {isAcpHarness(settings[SettingKey.HARNESS])
      ? <SettingsDetails title={t('harnesses.claudeConnection')}>{claudeOnly}</SettingsDetails>
      : claudeOnly}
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
