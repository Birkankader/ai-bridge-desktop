import { ScopedSwitch, SettingRow } from '../common';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

/**
 * Experimental: hands an external agent, such as Claude Code, the bundled web
 * page and shader MCP server, which runs in a headless Chrome or Edge. Each
 * call still goes through that agent's own permission flow. The built-in agent
 * has web tools of its own and never reads this, so its being the default agent
 * does not lock the switch for the chats of the others.
 */
export function WebToolsRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');

  return (
    <SettingRow
      label={t('general.webTools.label')}
      description={t('general.webTools.description')}
      isOverridden={isOverridden(SettingKey.WEB_TOOLS)}
    >
      <ScopedSwitch settingKey={SettingKey.WEB_TOOLS} label={t('general.webTools.label')} />
    </SettingRow>
  );
}
