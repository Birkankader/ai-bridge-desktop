import { SettingRow } from '../common';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useClaudeSettings } from '@/contexts/ClaudeSettingsContext';
import { SettingBadge, SettingBadgeVariant } from '@/components';
import { useTranslation } from '@/i18n';
import { usePermissionsSetting } from './usePermissionsSetting';

/** Claude's native `permissions.disableBypassPermissionsMode`. */
export function DisableBypassRow() {
  const { t } = useTranslation('settings');
  const { scope } = useClaudeSettings();
  const { permissions, savePermissionsKey, deletePermissionsKey } = usePermissionsSetting();
  const isNotSet = permissions.disableBypassPermissionsMode === undefined && scope === 'project';

  return (
    <SettingRow
      label={t('permissions.bypassMode.label')}
      description={t('permissions.bypassMode.description')}
      badge={
        <SettingBadge
          variant={SettingBadgeVariant.ClaudeNative}
          docHref="https://code.claude.com/docs/en/settings#permissions"
        />
      }
    >
      {isNotSet ? (
        <div className="flex items-center gap-2">
          <span className="text-xs text-text-tertiary italic">{t('permissions.notSet')}</span>
          <ToggleSwitch
            checked={false}
            onChange={() => void savePermissionsKey('disableBypassPermissionsMode', 'disable')}
            ariaLabel={t('permissions.bypassMode.label')}
          />
        </div>
      ) : (
        <ToggleSwitch
          checked={permissions.disableBypassPermissionsMode === 'disable'}
          onChange={(checked) => void (checked
            ? savePermissionsKey('disableBypassPermissionsMode', 'disable')
            : deletePermissionsKey('disableBypassPermissionsMode'))}
          ariaLabel={t('permissions.bypassMode.label')}
        />
      )}
    </SettingRow>
  );
}
