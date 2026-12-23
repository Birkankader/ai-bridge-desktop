import { useQuery } from '@tanstack/react-query';
import { Select } from '@/components/Select';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useTranslation } from '@/i18n';
import { MessageType, type NativeModelList, type NativeProviderFile } from '@/shared';
import { SettingRow, SettingSection } from '../common';
import { SavedField } from './SavedField';
import { useVoicePanel } from './useVoicePanel';
import { VoiceCostFields } from './VoiceCostFields';
import { VoiceLiveFields } from './VoiceLiveFields';

/** Tokens the model may use while the bar is open; 0 is no limit. */
const TOKEN_LIMITS = [0, 50_000, 200_000, 500_000, 1_000_000, 5_000_000];

/** The model that works out what the built-in commands do not know, and what it should keep in mind. */
export function VoiceModelPanel() {
  const { t, i18n } = useTranslation('voice');
  const { send, isConnected } = useBridgeContext();
  const { data, config, problem, set } = useVoicePanel();
  const providers = useQuery({
    queryKey: [MessageType.GET_NATIVE_PROVIDER],
    enabled: isConnected,
    queryFn: () => send<NativeProviderFile>(MessageType.GET_NATIVE_PROVIDER),
  }).data;
  const profile = config?.profileId ?? providers?.activeProfileId;
  const models = useQuery({
    queryKey: [MessageType.GET_NATIVE_MODELS, 'voice', profile],
    enabled: isConnected && Boolean(profile),
    queryFn: () => send<NativeModelList>(MessageType.GET_NATIVE_MODELS, { profileId: profile }),
    retry: false,
  }).data;
  const own = providers?.profiles.find(entry => entry.id === profile)?.model;
  const limits = [...new Set([...TOKEN_LIMITS, config?.tokenLimit ?? 0])].sort((a, b) => a - b);
  const used = data?.state.session?.tokens ?? 0;
  const ids = [...new Set([...(config?.model ? [config.model] : []), ...(models?.models ?? [])])];
  return (
    <SettingSection title={t('settings.modelTitle')} description={t('settings.modelAbout')}>
      {problem && <p role="alert" className="py-2 text-sm text-status-error">{problem}</p>}
      {config && (
        <>
          <SettingRow label={t('settings.profile')}>
            <Select ariaLabel={t('settings.profile')} value={config.profileId ?? ''} onChange={id => set({ profileId: id || null, model: null })}
              options={[{ value: '', label: t('settings.profileActive') }, ...(providers?.profiles ?? []).map(entry => ({ value: entry.id, label: entry.name }))]} />
          </SettingRow>
          <SettingRow label={t('settings.model')} description={t('settings.modelHint')}>
            <Select ariaLabel={t('settings.model')} value={config.model ?? ''} onChange={model => set({ model: model || null })}
              options={[{ value: '', label: t('settings.modelOwn', { model: own ?? '—' }) }, ...ids.map(id => ({ value: id, label: id }))]} />
          </SettingRow>
          <VoiceLiveFields config={config} works={data?.state.live ?? false} profiles={providers?.profiles ?? []} set={set} />
          <SettingRow label={t('settings.tokenLimit')}
            description={`${t('settings.tokenLimitHint')}${used > 0 ? ` ${t('settings.tokenUsed', { tokens: used.toLocaleString(i18n.language) })}` : ''}`}>
            <Select ariaLabel={t('settings.tokenLimit')} value={String(config.tokenLimit)} onChange={limit => set({ tokenLimit: Number(limit) })}
              options={limits.map(limit => ({ value: String(limit), label: limit === 0 ? t('settings.tokenLimitNone') : t('settings.tokens', { tokens: limit.toLocaleString(i18n.language) }) }))} />
          </SettingRow>
          <VoiceCostFields config={config} cost={data?.state.session?.cost ?? null} set={set} />
          <SettingRow label={t('settings.instructions')} description={t('settings.instructionsHint')} stacked>
            <SavedField lines={3} value={config.instructions} ariaLabel={t('settings.instructions')} placeholder={t('settings.instructionsExample')} onSave={instructions => set({ instructions })} />
          </SettingRow>
        </>
      )}
    </SettingSection>
  );
}
