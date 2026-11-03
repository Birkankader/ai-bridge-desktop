import { useTranslation } from '@/i18n';
import { Select, type SelectOption } from '@/components/Select';
import type { NativeReasoningEffort } from '@/shared';
import { SettingRow, SettingSaveStatus } from '../common';
import { useNativeProvider } from './useNativeProvider';
import { useProviderSave } from './useProviderSave';

const DEFAULT = 'default';
const EFFORTS = [DEFAULT, 'low', 'high', 'max'] as const;

/** `reasoning_effort` of the active profile. A gateway that refuses it is cured here, by Default. */
export function NativeReasoningEffortRow() {
  const { t } = useTranslation('settings');
  const { data } = useNativeProvider();
  const save = useProviderSave();
  const options: SelectOption[] = EFFORTS.map(effort => ({
    value: effort,
    label: t(`native.reasoningEffortOptions.${effort}`),
  }));
  return <SettingRow label={t('native.reasoningEffort')} description={t('native.reasoningEffortDescription')}>
    <div>
      <Select
        ariaLabel={t('native.reasoningEffort')}
        value={data?.reasoningEffort ?? DEFAULT}
        options={options}
        disabled={save.state === 'saving'}
        onChange={value => {
          void save.save({ reasoningEffort: value === DEFAULT ? null : value as NativeReasoningEffort });
        }}
      />
      {data?.protocol === 'anthropic_messages' && <p className="mt-1 text-xs text-text-tertiary">
        {t('native.requestOptionOpenAiOnly')}
      </p>}
      <SettingSaveStatus state={save.state} detail={save.detail} label={t('native.reasoningEffort')} onRetry={save.retry} />
    </div>
  </SettingRow>;
}
