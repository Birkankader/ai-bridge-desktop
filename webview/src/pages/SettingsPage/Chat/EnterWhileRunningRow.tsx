import { SettingRow } from '../common';
import { useInheritLabel } from '../common/useInheritLabel';
import { useSaveSetting } from '../common/useSaveSetting';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey, type EnterWhileRunning } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';
import { Select } from '@/components/Select';

const CHOICES: readonly EnterWhileRunning[] = ['queue', 'steer', 'interrupt'];

/** Reads a saved value as one of the three choices; anything else is the default, which queues. */
function choiceOf(value: unknown): EnterWhileRunning {
  return CHOICES.find((choice) => choice === value) ?? 'queue';
}

/**
 * What the send key does while a reply is running: add the message to the queue (the default), send
 * it now, or stop the reply and send it. Alt+Enter always stops the reply and sends, whatever this
 * says. The same send key as the row above it, so Ctrl/Cmd+Enter does it too when that is on.
 */
export function EnterWhileRunningRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');
  const inheritLabel = useInheritLabel();
  const { scope, settings, scopeSettings, resetToGlobal } = useSettings();
  const save = useSaveSetting();
  const label = t('general.enterWhileRunning.label');
  const saved = scopeSettings[SettingKey.ENTER_WHILE_RUNNING];
  const inherits = scope === 'project' && saved === undefined;
  const nameOf = (choice: EnterWhileRunning) => t(`general.enterWhileRunning.options.${choice}`);

  return (
    <SettingRow
      label={label}
      description={t('general.enterWhileRunning.description')}
      isOverridden={isOverridden(SettingKey.ENTER_WHILE_RUNNING)}
    >
      <Select
        ariaLabel={label}
        value={inherits ? 'inherit' : choiceOf(saved)}
        onChange={(next) => void (next === 'inherit'
          ? resetToGlobal(SettingKey.ENTER_WHILE_RUNNING)
          : save(SettingKey.ENTER_WHILE_RUNNING, choiceOf(next)))}
        options={[
          ...(scope === 'project' ? [{ value: 'inherit', label: inheritLabel(inherits, nameOf(choiceOf(settings[SettingKey.ENTER_WHILE_RUNNING]))) }] : []),
          ...CHOICES.map((choice) => ({ value: choice, label: nameOf(choice) })),
        ]}
      />
    </SettingRow>
  );
}
