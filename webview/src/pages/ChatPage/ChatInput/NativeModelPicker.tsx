import { useEffect, useMemo, useRef, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { ArrowPathIcon, CheckIcon, ChevronRightIcon } from '@heroicons/react/16/solid';
import { useTranslation } from '@/i18n';
import { useBridge } from '@/hooks/useBridge';
import { useKeepsFocus } from '@/hooks/useKeepsFocus';
import { useSessionContext } from '@/contexts/SessionContext';
import { useChatStreamContext } from '@/contexts/ChatStreamContext';
import { useEscapeLayer } from '@/components/escapeLayer';
import { useChoiceKeys } from './hooks/useChoiceKeys';
import { useNativeProvider } from '@/pages/SettingsPage/Model/useNativeProvider';
import { editProfile } from '@/pages/SettingsPage/Model/useShownProfile';
import { Route } from '@/router';
import { chatModels } from '@/utils/chatModels';
import { openNativeSetup } from '@/utils/openNativeSetup';
import { openSettingsAt } from '@/utils/openSettingsAt';
import {
  MessageType,
  type NativeModelList,
  type NativeProviderFile,
  type NativeProviderProfile,
  type NativeReasoningEffort,
} from '@/shared';
import { Button } from '@/components/Button';

const FOCUS = 'focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus';
const HEADING = 'm-0 px-3 pt-1 text-label font-semibold text-text-primary';
const EFFORTS = ['default', 'low', 'high', 'max'] as const;

interface NativeModelPickerProps {
  onClose: () => void;
}

/**
 * The composer's model picker for the built-in agent, under two headings that say what a choice
 * reaches. This chat: its profile and model, from the models the provider itself lists, a typed ID
 * or another profile; a choice applies from the next request, and picking another profile says once,
 * in one line, that the conversation goes there. All chats of the profile: their default model,
 * which leads to its settings row, and the reasoning effort, so a gateway that refuses it is cured
 * here as well.
 */
export function NativeModelPicker({ onClose }: NativeModelPickerProps) {
  useEscapeLayer(true);
  // The protocol names are the Settings row's own words, so both catalogs load here.
  const { t } = useTranslation(['chat', 'settings']);
  const { send, isConnected } = useBridge();
  const { currentSessionId, workingDirectory } = useSessionContext();
  const { nativeModel, nativeModelChoice, setNativeModel, setNativeModelChoice } = useChatStreamContext();
  const { update } = useNativeProvider();
  const panelRef = useRef<HTMLDivElement>(null);
  // Mounted only while open: it closes on Escape and on a press outside itself, and tells the
  // waiting card in the stream to leave Escape to it.
  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        onClose();
      }
    };
    const handleClickOutside = (event: MouseEvent) => {
      if (panelRef.current && !panelRef.current.contains(event.target as Node)) onClose();
    };
    window.addEventListener('keydown', handleKeyDown);
    document.addEventListener('mousedown', handleClickOutside);
    return () => {
      window.removeEventListener('keydown', handleKeyDown);
      document.removeEventListener('mousedown', handleClickOutside);
    };
  }, [onClose]);
  const [selectedProfileId, setSelectedProfileId] = useState('');
  const [typed, setTyped] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const providers = useQuery({
    queryKey: [MessageType.GET_NATIVE_PROVIDER],
    enabled: isConnected,
    queryFn: () => send<NativeProviderFile>(MessageType.GET_NATIVE_PROVIDER),
    staleTime: 30_000,
  });
  const profiles = useMemo(() => providers.data?.profiles ?? [], [providers.data]);
  const activeProfileId = providers.data?.activeProfileId ?? '';
  // What the next message goes to: picked before the first one, the chat's own, or the default.
  const chosen = nativeModelChoice ?? nativeModel;
  const currentProfileId = chosen?.profileId ?? activeProfileId;
  const profileId = selectedProfileId || currentProfileId;
  const profile = profiles.find(candidate => candidate.id === profileId);
  const currentModel = profileId === currentProfileId ? chosen?.model ?? profile?.model : undefined;
  // Without an address or a key there is no model to list or to use: the way on is the setup.
  const unconnected = !!profile && !(profile.endpoint && profile.hasApiKey);
  const [listed, setListed] = useState<string[]>([]);
  const [listing, setListing] = useState(false);
  const [listError, setListError] = useState('');
  // The profile the list is of. Another one may be picked while an answer is on its way, and must
  // not be offered this one's models.
  const listedFor = useRef('');
  const list = async (refresh: boolean) => {
    if (!profileId) return;
    if (listedFor.current !== profileId) setListed([]);
    listedFor.current = profileId;
    setListing(true);
    setListError('');
    try {
      const result = await send<NativeModelList>(MessageType.GET_NATIVE_MODELS,
        refresh ? { profileId, refresh: true } : { profileId });
      if (listedFor.current !== profileId) return;
      setListed(result.models);
      // A list the gateway could not give still offers the default; the reason stays beside it.
      setListError(result.error ?? '');
    } catch (failure) {
      if (listedFor.current !== profileId) return;
      setListed([]);
      setListError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      if (listedFor.current === profileId) setListing(false);
    }
  };
  // One bounded listing per profile the picker shows; the button repeats it on request.
  useEffect(() => {
    if (!profileId || providers.isPending || unconnected || listedFor.current === profileId) return;
    void list(false);
    // The listing belongs to the profile it was asked for; the ref keeps it to one per profile.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [profileId, providers.isPending, unconnected]);
  const apply = async (model: string) => {
    const modelID = model.trim();
    if (!modelID || !profileId || busy) return;
    setError('');
    if (!currentSessionId) {
      // Nothing is stored yet: the choice travels with this chat's first send.
      setNativeModelChoice({ profileId, model: modelID });
      onClose();
      return;
    }
    setBusy(true);
    try {
      const switched = await send<{ type: string; profileId: string; profileName: string; protocol: NativeProviderProfile['protocol']; model: string }>(
        MessageType.SET_NATIVE_MODEL,
        { workingDir: workingDirectory ?? '', sessionId: currentSessionId, profileId, model: modelID },
      );
      setNativeModel({
        profileId: switched.profileId,
        profileName: switched.profileName,
        protocol: switched.protocol,
        model: switched.model,
        imageInput: profiles.find(candidate => candidate.id === switched.profileId)?.imageInput === true,
        contextWindow: profiles.find(candidate => candidate.id === switched.profileId)?.contextWindow,
        choiceMissing: false,
      });
      // Not when it was closed meanwhile: the user has gone on elsewhere.
      if (panelRef.current) onClose();
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      setBusy(false);
    }
  };
  const [savingEffort, setSavingEffort] = useState(false);
  const chooseEffort = async (effort: (typeof EFFORTS)[number]) => {
    if (!profileId || savingEffort) return;
    setSavingEffort(true);
    setError('');
    try {
      await update({ profileId, reasoningEffort: effort === 'default' ? null : effort as NativeReasoningEffort });
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      setSavingEffort(false);
    }
  };
  const openDefaultModel = () => {
    onClose();
    // The row there shows the active profile unless told otherwise.
    editProfile(profileId === activeProfileId ? null : profileId);
    void openSettingsAt(Route.SETTINGS_MODEL, { agent: 'native', settingId: 'native-model' });
  };
  const connect = () => {
    onClose();
    // The setup's steps are the active profile's; another one is filled in on its own rows.
    if (profileId === activeProfileId) { openNativeSetup(); return; }
    editProfile(profileId);
    void openSettingsAt(Route.SETTINGS_MODEL, { agent: 'native', settingId: 'native-endpoint' });
  };
  const offered = chatModels(listed, profile, profile?.model, currentModel);
  const switching = !!profileId && profileId !== currentProfileId;
  const known = providers.data !== undefined;
  // The models come from the provider a moment later: the keyboard starts at the profile over them.
  const moveFocus = useChoiceKeys(panelRef, known);
  const refreshRef = useRef<HTMLButtonElement>(null);
  useKeepsFocus(refreshRef, listing);
  const missing = !!nativeModel?.choiceMissing
    || (known && !!nativeModel && !profiles.some(candidate => candidate.id === nativeModel.profileId));

  return (
    <div
      ref={panelRef}
      role="dialog"
      aria-label={t('native.modelPickerTitle')}
      onKeyDown={moveFocus}
      className="flex max-h-[70vh] w-full min-w-0 flex-col gap-1 overflow-y-auto rounded-lg border border-border-subtle bg-surface-raised py-1.5 shadow-lg"
    >
      <h3 className={HEADING}>{t('native.modelPickerChat')}</h3>
      {missing && (
        <p role="status" className="mx-3 mb-1 rounded border border-state-warning-border bg-state-warning-bg px-2 py-1 text-2xs text-state-warning-fg">
          {t('native.modelPickerMissing')}
        </p>
      )}
      {profiles.map(candidate => (
        <button
          key={candidate.id}
          type="button"
          aria-pressed={candidate.id === profileId}
          data-chosen={candidate.id === profileId || undefined}
          onClick={() => { setSelectedProfileId(candidate.id); setTyped(''); setError(''); }}
          className={`mx-1 flex items-start gap-2.5 rounded-md px-2.5 py-2 text-start transition-colors ${FOCUS} ${
            candidate.id === profileId ? 'bg-surface-hover' : 'hover:bg-surface-hover'
          }`}
        >
          <div className="min-w-0 flex-1">
            <div className="text-label font-medium text-text-primary">{candidate.name}</div>
            <div className="truncate text-2xs text-text-tertiary" dir="ltr">{candidate.model || candidate.endpoint}</div>
          </div>
          {candidate.id === profileId && <CheckIcon className="mt-0.5 h-4 w-4 flex-shrink-0 text-text-secondary" />}
        </button>
      ))}
      {switching && profile && !unconnected && (
        <p role="status" className="mx-3 my-1 rounded border border-border-subtle bg-surface-hover px-2 py-1 text-2xs text-text-secondary">
          {t('native.modelPickerProviderSwitch', { profile: profile.name, protocol: t(`native.protocols.${profile.protocol}`, { ns: 'settings' }) })}
        </p>
      )}
      <div className="mx-1 my-1 border-t border-border-subtle" />
      {unconnected ? (
        <div className="mx-3 my-1 flex flex-col items-start gap-2">
          <p className="m-0 text-label text-text-secondary">{t('native.modelPickerUnconnected')}</p>
          <Button variant="primary" size="sm" onClick={connect}>{t('native.modelPickerConnect')}</Button>
        </div>
      ) : (<>
      <div className="flex items-center justify-between px-3 py-1">
        <span className="text-caption text-text-tertiary">{t('native.modelPickerModels')}</span>
        <Button ref={refreshRef} variant="line" size="sm"
          disabled={!profileId || listing}
          onClick={() => void list(true)}
        >
          <ArrowPathIcon className={`h-3.5 w-3.5 ${listing ? 'animate-spin' : ''}`} aria-hidden="true" />
          {listing ? t('native.modelPickerRefreshing') : t('native.modelPickerRefresh')}
        </Button>
      </div>
      {listError && (
        <p role="alert" className="mx-3 mb-1 text-2xs text-state-error-fg">{listError}</p>
      )}
      {!listError && !listing && offered.length === 0 && (
        <p className="mx-3 mb-1 text-2xs text-text-tertiary">{t('native.modelPickerEmpty')}</p>
      )}
      {offered.map(model => (
        <button
          key={model}
          type="button"
          aria-pressed={model === currentModel}
          // Not `disabled`: that would take the keyboard from the row just pressed.
          aria-disabled={busy || undefined}
          onClick={() => void apply(model)}
          className={`mx-1 flex items-center gap-2 rounded-md px-2.5 py-1.5 text-start text-label hover:bg-surface-hover aria-disabled:opacity-45 ${FOCUS}`}
        >
          <span className="min-w-0 flex-1 truncate" dir="ltr">{model}</span>
          {model === currentModel && <CheckIcon className="h-4 w-4 flex-shrink-0 text-text-secondary" />}
        </button>
      ))}
      <form
        className="mx-3 my-1 flex items-end gap-2"
        onSubmit={event => { event.preventDefault(); void apply(typed); }}
      >
        <label className="min-w-0 flex-1 text-2xs text-text-tertiary">
          {t('native.modelPickerTyped')}
          <input
            type="text"
            value={typed}
            dir="ltr"
            onChange={event => setTyped(event.target.value)}
            className={`mt-0.5 w-full rounded border border-border-control bg-surface-overlay px-2 py-1 text-label text-text-primary ${FOCUS}`}
          />
        </label>
        <Button variant="line" size="sm"
          type="submit"
          disabled={busy || !typed.trim()}
        >
          {t('native.modelPickerUse')}
        </Button>
      </form>
      </>)}
      {profile && (
        <>
          <div className="mt-1 border-t border-border-default" />
          <h3 className={HEADING}>{t('native.modelPickerProfileChats')}</h3>
          <button
            type="button"
            onClick={openDefaultModel}
            className={`mx-1 flex items-center gap-2 rounded-md px-2.5 py-1.5 text-start text-label hover:bg-surface-hover ${FOCUS}`}
          >
            <span className="min-w-0 flex-1 truncate">
              {profile.model ? t('native.modelPickerDefault', { model: profile.model }) : t('native.modelPickerNoDefault')}
            </span>
            <span className="flex-shrink-0 text-2xs text-text-tertiary">{t('native.modelPickerDefaultOpen')}</span>
            <ChevronRightIcon className="h-4 w-4 flex-shrink-0 text-text-tertiary rtl:rotate-180" aria-hidden="true" />
          </button>
        </>
      )}
      {profile?.protocol === 'openai_chat_completions' && (
        <div role="group" aria-label={t('native.reasoningEffort', { ns: 'settings' })} className="px-3 py-1">
          <div className="text-caption text-text-tertiary">{t('native.reasoningEffort', { ns: 'settings' })}</div>
          <div className="mt-1 flex flex-wrap gap-1">
            {EFFORTS.map(effort => (
              <button
                key={effort}
                type="button"
                aria-pressed={(profile.reasoningEffort ?? 'default') === effort}
                aria-disabled={savingEffort || undefined}
                onClick={() => void chooseEffort(effort)}
                className={`rounded border border-border-default px-2 py-0.5 text-2xs aria-disabled:opacity-45 ${FOCUS} ${
                  (profile.reasoningEffort ?? 'default') === effort ? 'bg-surface-hover text-text-primary' : 'text-text-secondary hover:bg-surface-hover'
                }`}
              >
                {t(`native.reasoningEffortOptions.${effort}`, { ns: 'settings' })}
              </button>
            ))}
          </div>
          <p className="mt-1 text-2xs text-text-tertiary">{t('native.modelPickerEffortHint')}</p>
        </div>
      )}
      {error && <p role="alert" className="mx-3 mb-1 text-2xs text-state-error-fg">{error}</p>}
      <div className="flex justify-end px-3 py-1">
        <Button variant="line" size="sm" onClick={onClose}>
          {t('native.modelPickerClose')}
        </Button>
      </div>
    </div>
  );
}
