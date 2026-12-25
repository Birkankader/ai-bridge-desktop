import { Select } from '@/components/Select';
import { useTranslation } from '@/i18n';
import type { VoiceConfig } from '@/pages/VoiceControlPage/types';
import { SettingRow } from '../common';
import { SavedField } from './SavedField';
import { AboutRow, OnComputer } from './VoiceSetting';

interface Props {
  config: VoiceConfig;
  /** Whether the core can open a line to the chosen model. */
  works: boolean;
  profiles: readonly { id: string; name: string }[];
  set: (patch: Partial<VoiceConfig>) => void;
  /** Why the last choice could not be saved. */
  problem?: string;
}

/** The model that hears the user and sees the screen itself. Off while it has no name. */
export function VoiceLiveFields({ config, works, profiles, set, problem }: Props) {
  const { t } = useTranslation('voice');
  const { liveModel, liveProfileId } = config;
  return (
    <OnComputer>
      <SettingRow label={t('settings.liveModel')} description={<AboutRow problem={problem}>{t('settings.liveModelHint')}</AboutRow>}>
        <SavedField value={liveModel} ariaLabel={t('settings.liveModel')} placeholder={t('settings.liveModelNone')} maxLength={200}
          onSave={value => set({ liveModel: value })} />
      </SettingRow>
      {liveModel && (
        <SettingRow label={t('settings.liveProfile')} description={t(works ? 'settings.liveProfileHint' : 'settings.liveNot')}>
          <Select ariaLabel={t('settings.liveProfile')} value={liveProfileId ?? ''} onChange={id => set({ liveProfileId: id || null })}
            options={[{ value: '', label: t('settings.liveProfileSame') }, ...profiles.map(({ id, name }) => ({ value: id, label: name }))]} />
        </SettingRow>
      )}
    </OnComputer>
  );
}
