import { useQuery } from '@tanstack/react-query';
import { Select } from '@/components/Select';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useTranslation } from '@/i18n';
import { MessageType, type NativeModelList, type NativeProviderFile } from '@/shared';
import { chatModels } from '@/utils/chatModels';
import { SavedField } from './SavedField';
import { useVoicePanel } from './useVoicePanel';
import { VoiceCostFields } from './VoiceCostFields';
import { VoiceLiveFields } from './VoiceLiveFields';
import { VoiceSetting } from './VoiceSetting';

/** The model that works out what the built-in commands do not know, and its limits. */

/** Tokens the model may use while the bar is open; 0 is no limit. */
const TOKEN_LIMITS = [0, 50_000, 200_000, 500_000, 1_000_000, 5_000_000];

function useProviders(): NativeProviderFile | undefined {
  const { send, isConnected } = useBridgeContext();
  return useQuery({
    queryKey: [MessageType.GET_NATIVE_PROVIDER],
    enabled: isConnected,
    queryFn: () => send<NativeProviderFile>(MessageType.GET_NATIVE_PROVIDER),
  }).data;
}

export function VoiceModelRow() {
  const { t } = useTranslation('voice');
  const { send, isConnected } = useBridgeContext();
  const { config } = useVoicePanel();
  const providers = useProviders();
  const profile = config?.profileId ?? providers?.activeProfileId;
  const models = useQuery({
    queryKey: [MessageType.GET_NATIVE_MODELS, 'voice', profile],
    enabled: isConnected && Boolean(profile),
    queryFn: () => send<NativeModelList>(MessageType.GET_NATIVE_MODELS, { profileId: profile }),
    retry: false,
  }).data;
  const chosen = providers?.profiles.find(entry => entry.id === profile);
  const missing = !providers || !config ? null
    : !chosen ? 'settings.modelProfileGone'
      : !chosen.hasApiKey || !(config.model || chosen.model) ? 'settings.modelNone' : null;
  return (
    <VoiceSetting label={t('settings.modelTitle')} description={(
      <>
        {t('settings.modelAbout')} {t('settings.modelHint')}
        {missing && <span className="block text-state-warning-fg">{t(missing)}</span>}
      </>
    )}>
      {({ config: { model }, set }) => (
        <Select ariaLabel={t('settings.modelTitle')} value={model ?? ''} onChange={id => set({ model: id || null })}
          options={[
            { value: '', label: t('settings.modelOwn', { model: chosen?.model || '\u2014' }) },
            ...[...new Set([...(model ? [model] : []), ...chatModels(models?.models ?? [], chosen, model)])].map(id => ({ value: id, label: id })),
          ]} />
      )}
    </VoiceSetting>
  );
}

export function VoiceProfileRow() {
  const { t } = useTranslation('voice');
  const providers = useProviders();
  return (
    <VoiceSetting label={t('settings.profile')} description={t('settings.profileHint')}>
      {({ config, set }) => (
        <Select ariaLabel={t('settings.profile')} value={config.profileId ?? ''} onChange={id => set({ profileId: id || null, model: null })}
          options={[
            { value: '', label: t('settings.profileActive') },
            ...(providers?.profiles ?? []).map(entry => ({ value: entry.id, label: entry.name })),
            // A profile deleted since is still the choice, and the field is not left empty.
            ...(providers && config.profileId && !providers.profiles.some(entry => entry.id === config.profileId)
              ? [{ value: config.profileId, label: t('settings.profileGone') }] : []),
          ]} />
      )}
    </VoiceSetting>
  );
}

export function VoiceInstructionsRow() {
  const { t } = useTranslation('voice');
  return (
    <VoiceSetting label={t('settings.instructions')} description={t('settings.instructionsHint')} stacked>
      {({ config, set }) => (
        <SavedField lines={3} value={config.instructions} ariaLabel={t('settings.instructions')} placeholder={t('settings.instructionsExample')}
          onSave={instructions => set({ instructions })} />
      )}
    </VoiceSetting>
  );
}

export function VoiceLiveModelRow() {
  const { data, config, saveProblem, set } = useVoicePanel();
  const providers = useProviders();
  if (!data || !config) return null;
  return <VoiceLiveFields config={config} works={data.state.live} profiles={providers?.profiles ?? []} set={set} problem={saveProblem} />;
}

export function VoiceTokenLimitRow() {
  const { t, i18n } = useTranslation('voice');
  const count = (tokens: number) => tokens.toLocaleString(i18n.language);
  return (
    <VoiceSetting label={t('settings.tokenLimit')} description={({ data }) => {
      const used = data.state.session?.tokens ?? 0;
      return `${t('settings.tokenLimitHint')}${used > 0 ? ` ${t('settings.tokenUsed', { tokens: count(used) })}` : ''}`;
    }}>
      {({ config, set }) => (
        <Select ariaLabel={t('settings.tokenLimit')} value={String(config.tokenLimit)} onChange={limit => set({ tokenLimit: Number(limit) })}
          options={[...new Set([...TOKEN_LIMITS, config.tokenLimit])].sort((a, b) => a - b)
            .map(limit => ({ value: String(limit), label: limit === 0 ? t('settings.tokenLimitNone') : t('settings.tokens', { tokens: count(limit) }) }))} />
      )}
    </VoiceSetting>
  );
}

export function VoiceCostRow() {
  const { data, config, saveProblem, set } = useVoicePanel();
  if (!data || !config) return null;
  return <VoiceCostFields config={config} cost={data.state.session?.cost ?? null} set={set} problem={saveProblem} />;
}
