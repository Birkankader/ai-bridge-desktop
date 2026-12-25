import { SettingRow } from '../common';
import { useInheritLabel } from '../common/useInheritLabel';
import { Select, type SelectOption } from '@/components/Select';
import { useClaudeSettings } from '@/contexts/ClaudeSettingsContext';
import { SettingBadge, SettingBadgeVariant } from '@/components';
import { type InputMode, InputModeValues, INPUT_MODES, getAvailableModes, resolveInitialInputMode, INPUT_MODE_TO_CLI_FLAG } from '@/types/chatInput';
import type { PermissionsConfig } from '@/types/claude-settings';
import { useCliConfig } from '@/contexts/CliConfigContext';
import { useChatStreamContext } from '@/contexts/ChatStreamContext';
import { isAutoModeAvailable } from '@/types/models';
import { useTranslation } from '@/i18n';
import { usePermissionsSetting } from './usePermissionsSetting';

const NOT_SET_VALUE = '__NOT_SET__';

/**
 * Claude's native `permissions.defaultMode`: the mode a new chat on an external agent starts in.
 * A built-in chat never reads it (`SessionContext`), because a repository can set it.
 */
export function DefaultModeRow() {
  const { t } = useTranslation('settings');
  const inheritLabel = useInheritLabel();
  const { settings, scope } = useClaudeSettings();
  const { controlResponse } = useCliConfig();
  const { sessionModel } = useChatStreamContext();
  const { permissions, savePermissionsKey, deletePermissionsKey } = usePermissionsSetting();
  const mergedPermissions = (settings.permissions ?? {}) as PermissionsConfig;
  const models = controlResponse?.response?.response?.models ?? [];

  const rawDefaultMode = permissions.defaultMode;
  const isNotSet = rawDefaultMode === undefined && scope === 'project';

  // Auto mode is offered under the same rule the chat input's mode panel uses:
  // the model's `supportsAutoMode` plus the `disableAutoMode` admin policy. The
  // running model wins when a session is live; before that, the configured one
  // is the best prediction of what a new session will use (#272).
  const autoModeAvailable = isAutoModeAvailable(
    models,
    sessionModel ?? (settings.model as string | undefined),
    mergedPermissions.disableAutoMode,
  );
  // Until the catalog arrives, availability is unknown rather than false: a
  // default already saved as "auto" stays listed, or the dropdown would show
  // something other than what is stored.
  const autoAlreadySaved = rawDefaultMode === INPUT_MODE_TO_CLI_FLAG[InputModeValues.AUTO];
  const showAuto = autoModeAvailable || (models.length === 0 && autoAlreadySaved);
  // Claude Code's own policy; the app no longer offers a switch for it.
  const bypassDisabled = mergedPermissions.disableBypassPermissionsMode === 'disable';

  // The composer's own words, so a mode has one name in both places.
  const nameOf = (modeId: InputMode) => t(`aibridge:modes.${modeId}.label`, { defaultValue: INPUT_MODES[modeId].label });
  const inEffect = resolveInitialInputMode(mergedPermissions.defaultMode, bypassDisabled);
  const options: SelectOption[] = [
    ...(scope === 'project'
      ? [{ value: NOT_SET_VALUE, label: inheritLabel(isNotSet, nameOf(inEffect)) }]
      : []),
    ...getAvailableModes(bypassDisabled, showAuto).map((modeId) => ({ value: modeId, label: nameOf(modeId) })),
  ];

  return (
    <SettingRow
      label={t('permissions.defaultMode.label')}
      description={t('permissions.defaultMode.description')}
      badge={
        <SettingBadge
          variant={SettingBadgeVariant.ClaudeNative}
          docHref="https://code.claude.com/docs/en/settings#permissions"
        />
      }
    >
      <Select
        value={isNotSet ? NOT_SET_VALUE : resolveInitialInputMode(rawDefaultMode, bypassDisabled)}
        options={options}
        ariaLabel={t('permissions.defaultMode.label')}
        onChange={(value) => {
          if (value === NOT_SET_VALUE) {
            void deletePermissionsKey('defaultMode');
            return;
          }
          const cliFlag = INPUT_MODE_TO_CLI_FLAG[value as InputMode];
          if (cliFlag) void savePermissionsKey('defaultMode', cliFlag);
        }}
      />
    </SettingRow>
  );
}
