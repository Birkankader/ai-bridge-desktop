import { useEffect, useState } from 'react';
import { useTranslation } from '@/i18n';
import { Select, type SelectOption } from '@/components/Select';
import { SettingRow, SettingSaveStatus } from '../common';
import { perProfile, useShownProfile } from './useShownProfile';
import { useProviderSave } from './useProviderSave';
import { CUSTOM_PROVIDER, PROVIDER_PRESETS, providerOf } from './providerPresets';

/**
 * The shortest way to a working connection: pick who the provider is and the URL and
 * protocol below fill in. The value is read back from that pair, so typing another URL
 * turns this to Custom. Custom itself changes nothing: it only means "I will type them".
 */
export const NativeProviderPresetRow = perProfile(function NativeProviderPresetRow() {
  const { t } = useTranslation('settings');
  const { data } = useShownProfile();
  const save = useProviderSave();
  const known = providerOf(data?.protocol, data?.endpoint);
  // Custom is a choice of its own, shown until the pair says otherwise, even for a
  // profile that still holds a known provider's URL.
  const [customChosen, setCustomChosen] = useState(false);
  const [switched, setSwitched] = useState(false);
  useEffect(() => { setCustomChosen(false); setSwitched(false); }, [data?.id]);
  const options: SelectOption[] = [
    ...PROVIDER_PRESETS.map(preset => ({ value: preset.id, label: preset.label })),
    { value: CUSTOM_PROVIDER, label: t('native.presetCustom') },
  ];
  const choose = (value: string) => {
    const preset = PROVIDER_PRESETS.find(candidate => candidate.id === value);
    setCustomChosen(!preset);
    if (!preset || value === known) return;
    setSwitched(true);
    void save.save({ protocol: preset.protocol, endpoint: preset.endpoint });
  };
  return <SettingRow label={t('native.preset')} description={t('native.presetDescription')}>
    <div>
      <Select
        ariaLabel={t('native.preset')}
        value={customChosen ? CUSTOM_PROVIDER : known}
        options={options}
        disabled={save.state === 'saving'}
        onChange={choose}
      />
      {/* The key belongs to the profile, not to the URL: it is never moved or cleared for the user. */}
      {switched && data?.hasApiKey && <p role="status" className="mt-1 text-xs text-state-warning-fg">{t('native.presetKeyNote')}</p>}
      <SettingSaveStatus state={save.state} detail={save.detail} label={t('native.preset')} onRetry={save.retry} />
    </div>
  </SettingRow>;
});
