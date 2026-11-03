import { useTranslation } from '@/i18n';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { SettingRow, SettingSaveStatus } from '../common';
import { useNativeProvider } from './useNativeProvider';
import { useProviderSave } from './useProviderSave';

/** `cache_control` markers on the OpenAI wire, for a gateway that declares them. Off by default. */
export function NativeCacheMarkersRow() {
  const { t } = useTranslation('settings');
  const { data } = useNativeProvider();
  const save = useProviderSave();
  return <SettingRow label={t('native.cacheMarkers')} description={t('native.cacheMarkersDescription')}>
    <div>
      <ToggleSwitch
        checked={data?.cacheMarkers === true}
        ariaLabel={t('native.cacheMarkers')}
        disabled={save.state === 'saving'}
        onChange={(checked) => { void save.save({ cacheMarkers: checked }); }}
      />
      {data?.protocol === 'anthropic_messages' && <p className="mt-1 text-xs text-text-tertiary">
        {t('native.requestOptionOpenAiOnly')}
      </p>}
      <SettingSaveStatus state={save.state} detail={save.detail} label={t('native.cacheMarkers')} onRetry={save.retry} />
    </div>
  </SettingRow>;
}
