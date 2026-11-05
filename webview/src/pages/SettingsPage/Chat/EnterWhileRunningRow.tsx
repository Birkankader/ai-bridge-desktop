import { SettingRow } from '../common';
import { useSaveSetting } from '../common/useSaveSetting';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey, type EnterWhileRunning } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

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
  const { scopeSettings } = useSettings();
  const save = useSaveSetting();
  const label = t('general.enterWhileRunning.label');

  return (
    <SettingRow
      label={label}
      description={t('general.enterWhileRunning.description')}
      isOverridden={isOverridden(SettingKey.ENTER_WHILE_RUNNING)}
    >
      <select
        aria-label={label}
        value={choiceOf(scopeSettings[SettingKey.ENTER_WHILE_RUNNING])}
        onChange={(event) => void save(SettingKey.ENTER_WHILE_RUNNING, choiceOf(event.target.value))}
        className="rounded border border-border-default bg-surface-raised px-2 py-1 text-sm text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
      >
        {CHOICES.map((choice) => (
          <option key={choice} value={choice}>{t(`general.enterWhileRunning.options.${choice}`)}</option>
        ))}
      </select>
    </SettingRow>
  );
}
