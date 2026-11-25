import { SettingRow } from '../common';
import { useSaveSetting } from '../common/useSaveSetting';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { Select } from '@/components/Select';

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
      <Select
        ariaLabel={t('updates.channelLabel')}
        value={value}
        onChange={(next) => void save(SettingKey.UPDATE_CHANNEL, next === 'beta' ? 'beta' : 'stable')}
        options={[
          { value: 'stable', label: t('updates.channelStable') },
          { value: 'beta', label: t('updates.channelBeta') },
        ]}
      />
    </SettingRow>
  );
}
