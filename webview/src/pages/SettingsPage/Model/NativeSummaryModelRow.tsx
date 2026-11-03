import { useTranslation } from '@/i18n';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { SettingRow, SettingSaveStatus } from '../common';
import { useNativeProvider } from './useNativeProvider';
import { useProviderSave } from './useProviderSave';

/** Whether summaries go to the side model too. Off by default: the chat's model reads most of a summary from its cache. */
export function NativeSummaryModelRow() {
  const { t } = useTranslation('settings');
  const { data } = useNativeProvider();
  const save = useProviderSave();
  return <SettingRow label={t('native.summariesUseSideModel')} description={t('native.summariesUseSideModelDescription')}>
    <div>
      <ToggleSwitch
        checked={data?.summariesUseSideModel === true}
        ariaLabel={t('native.summariesUseSideModel')}
        disabled={save.state === 'saving' || !data?.sideModel}
        onChange={(checked) => { void save.save({ summariesUseSideModel: checked }); }}
      />
      <SettingSaveStatus state={save.state} detail={save.detail} label={t('native.summariesUseSideModel')} onRetry={save.retry} />
    </div>
  </SettingRow>;
}
