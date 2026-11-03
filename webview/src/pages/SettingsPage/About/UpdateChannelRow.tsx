import { SettingRow } from '../common';
import { useSaveSetting } from '../common/useSaveSetting';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';

/**
 * Which releases AI Bridge offers: stable (the default) or beta as well. Global only, as a cloned
 * repository must not move the app onto another release track. The core withdraws what the other
 * channel had on offer and asks the new one when this is saved, so the row has nothing more to do.
 */
export function UpdateChannelRow() {
  const { t } = useTranslation('aibridge');
  const { settings } = useSettings();
  const save = useSaveSetting();
  const value = settings[SettingKey.UPDATE_CHANNEL] === 'beta' ? 'beta' : 'stable';

  return (
    <SettingRow label={t('updates.channelLabel')} description={t('updates.channelDescription')}>
      <select
        aria-label={t('updates.channelLabel')}
        value={value}
        onChange={(event) => void save(SettingKey.UPDATE_CHANNEL, event.target.value === 'beta' ? 'beta' : 'stable')}
        className="rounded border border-border-default bg-surface-raised px-2 py-1 text-sm text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
      >
        <option value="stable">{t('updates.channelStable')}</option>
        <option value="beta">{t('updates.channelBeta')}</option>
      </select>
    </SettingRow>
  );
}
