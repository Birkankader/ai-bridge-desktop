import { useTranslation } from '@/i18n';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { SettingRow, SettingSaveStatus } from '../common';
import { useNativeProvider } from './useNativeProvider';
import { useProviderSave } from './useProviderSave';

export function NativeReplayReasoningRow() {
  const { t } = useTranslation('settings');
  const { data } = useNativeProvider();
  const save = useProviderSave();
  return <SettingRow label={t('native.replayReasoning')} description={t('native.replayReasoningDescription')}>
    <div>
      <ToggleSwitch
        checked={data?.replayReasoning === true}
        ariaLabel={t('native.replayReasoning')}
        disabled={save.state === 'saving'}
        onChange={(checked) => { void save.save({ replayReasoning: checked }); }}
      />
      <SettingSaveStatus state={save.state} detail={save.detail} label={t('native.replayReasoning')} onRetry={save.retry} />
    </div>
  </SettingRow>;
}
