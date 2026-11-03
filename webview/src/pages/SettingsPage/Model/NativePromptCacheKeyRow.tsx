import { useTranslation } from '@/i18n';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { SettingRow, SettingSaveStatus } from '../common';
import { useNativeProvider } from './useNativeProvider';
import { useProviderSave } from './useProviderSave';

/** The per-chat `prompt_cache_key` and session headers. On unless this profile turned it off. */
export function NativePromptCacheKeyRow() {
  const { t } = useTranslation('settings');
  const { data } = useNativeProvider();
  const save = useProviderSave();
  return <SettingRow label={t('native.promptCacheKey')} description={t('native.promptCacheKeyDescription')}>
    <div>
      <ToggleSwitch
        checked={data?.promptCacheKey !== false}
        ariaLabel={t('native.promptCacheKey')}
        disabled={save.state === 'saving'}
        onChange={(checked) => { void save.save({ promptCacheKey: checked }); }}
      />
      {data?.protocol === 'anthropic_messages' && <p className="mt-1 text-xs text-text-tertiary">
        {t('native.requestOptionOpenAiOnly')}
      </p>}
      <SettingSaveStatus state={save.state} detail={save.detail} label={t('native.promptCacheKey')} onRetry={save.retry} />
    </div>
  </SettingRow>;
}
