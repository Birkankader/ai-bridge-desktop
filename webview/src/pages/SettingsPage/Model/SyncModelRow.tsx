import { ScopedSwitch, SettingRow } from '../common';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

/**
 * Whether a model switch in a chat also becomes Claude Code's default, like the CLI's /model. It is
 * read in every chat on Claude Code (`useModelSwitch`), whichever agent is the default one.
 */
export function SyncModelRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');

  return (
    <SettingRow
      label={t('cli.model.syncToDefault.label')}
      description={t('cli.model.syncToDefault.description')}
      isOverridden={isOverridden(SettingKey.SYNC_MODEL_TO_DEFAULT)}
    >
      <ScopedSwitch settingKey={SettingKey.SYNC_MODEL_TO_DEFAULT} label={t('cli.model.syncToDefault.label')} />
    </SettingRow>
  );
}
