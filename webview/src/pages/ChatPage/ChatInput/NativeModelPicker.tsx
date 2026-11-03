import { useEffect, useId, useMemo, useRef, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { CheckIcon, ArrowPathIcon } from '@heroicons/react/16/solid';
import { useTranslation } from '@/i18n';
import { useBridge } from '@/hooks/useBridge';
import { useSessionContext } from '@/contexts/SessionContext';
import { useChatStreamContext } from '@/contexts/ChatStreamContext';
import { useEscapeLayer } from '@/components/escapeLayer';
import { useNativeProvider } from '@/pages/SettingsPage/Model/useNativeProvider';
import {
  MessageType,
  type NativeModelList,
  type NativeProviderFile,
  type NativeProviderProfile,
  type NativeReasoningEffort,
} from '@/shared';

const FOCUS = 'focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus';
const EFFORTS = ['default', 'low', 'high', 'max'] as const;

interface NativeModelPickerProps {
  onClose: () => void;
}

/**
 * The composer's model picker for the built-in agent: the chat's profile and model, the models
 * the provider itself lists, a typed ID, and every other profile. A choice applies from the next
 * request; picking another profile says once, in one line, that the conversation goes there. The
 * reasoning effort belongs to the profile, so a gateway that refuses it is cured here as well.
 */
export function NativeModelPicker({ onClose }: NativeModelPickerProps) {
  useEscapeLayer(true);
  // The protocol names are the Settings row's own words, so both catalogs load here.
  const { t } = useTranslation(['chat', 'settings']);
  const { send, isConnected } = useBridge();
  const { currentSessionId, workingDirectory } = useSessionContext();
  const { nativeModel, setNativeModel, setNativeModelChoice } = useChatStreamContext();
  const { update } = useNativeProvider();
  const titleId = useId();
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
  const currentProfileId = nativeModel?.profileId ?? activeProfileId;
  const profileId = selectedProfileId || currentProfileId;
  const profile = profiles.find(candidate => candidate.id === profileId);
  const [listed, setListed] = useState<string[]>([]);
  const [listing, setListing] = useState(false);
  const [listError, setListError] = useState('');
  const list = async (refresh: boolean) => {
    if (!profileId) return;
    setListing(true);
    setListError('');
    try {
      const result = await send<NativeModelList>(MessageType.GET_NATIVE_MODELS,
        refresh ? { profileId, refresh: true } : { profileId });
      setListed(result.models);
      // A list the gateway could not give still offers the default; the reason stays beside it.
      setListError(result.error ?? '');
    } catch (failure) {
      setListed([]);
      setListError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      setListing(false);
    }
  };
  const listedFor = useRef('');
  // One bounded listing per profile the picker shows; the button repeats it on request.
  useEffect(() => {
    if (!profileId || listedFor.current === profileId) return;
    listedFor.current = profileId;
    void list(false);
    // The listing belongs to the profile it was asked for; the ref keeps it to one per profile.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [profileId]);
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
      onClose();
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
  const switching = !!profileId && profileId !== currentProfileId;
  const known = providers.data !== undefined;
  const missing = !!nativeModel?.choiceMissing
    || (known && !!nativeModel && !profiles.some(candidate => candidate.id === nativeModel.profileId));

  return (
    <div
      ref={panelRef}
      role="dialog"
      aria-labelledby={titleId}
      className="flex max-h-[22rem] w-full min-w-0 flex-col gap-1 overflow-y-auto rounded-lg border border-border-subtle bg-surface-raised py-1.5 shadow-lg"
    >
      <div id={titleId} className="px-3 py-1.5 text-[0.8461rem] text-text-tertiary">
        {t('native.modelPickerTitle')}
      </div>
      {missing && (
        <p role="status" className="mx-3 mb-1 rounded border border-state-warning-border bg-state-warning-bg px-2 py-1 text-[0.8rem] text-state-warning-fg">
          {t('native.modelPickerMissing')}
        </p>
      )}
      {profiles.map(candidate => (
        <button
          key={candidate.id}
          type="button"
          aria-pressed={candidate.id === profileId}
          onClick={() => { setSelectedProfileId(candidate.id); setTyped(''); setError(''); }}
          className={`mx-1 flex items-start gap-2.5 rounded-md px-2.5 py-2 text-start transition-colors ${FOCUS} ${
            candidate.id === profileId ? 'bg-surface-hover' : 'hover:bg-surface-hover'
          }`}
        >
          <div className="min-w-0 flex-1">
            <div className="text-[0.9rem] font-medium text-text-primary">{candidate.name}</div>
            <div className="truncate text-[0.8rem] text-text-tertiary" dir="ltr">{candidate.model || candidate.endpoint}</div>
          </div>
          {candidate.id === profileId && <CheckIcon className="mt-0.5 h-4 w-4 flex-shrink-0 text-text-secondary" />}
        </button>
      ))}
      {switching && profile && (
        <p role="status" className="mx-3 my-1 rounded border border-border-subtle bg-surface-hover px-2 py-1 text-[0.8rem] text-text-secondary">
          {t('native.modelPickerProviderSwitch', { profile: profile.name, protocol: t(`native.protocols.${profile.protocol}`, { ns: 'settings' }) })}
        </p>
      )}
      <div className="mx-1 my-1 border-t border-border-subtle" />
      <div className="flex items-center justify-between px-3 py-1">
        <span className="text-[0.8461rem] text-text-tertiary">{t('native.modelPickerModels')}</span>
        <button
          type="button"
          disabled={!profileId || listing}
          onClick={() => void list(true)}
          className={`inline-flex items-center gap-1 rounded border border-border-default px-2 py-0.5 text-[0.8rem] disabled:opacity-45 ${FOCUS}`}
        >
          <ArrowPathIcon className={`h-3.5 w-3.5 ${listing ? 'animate-spin' : ''}`} aria-hidden="true" />
          {listing ? t('native.modelPickerRefreshing') : t('native.modelPickerRefresh')}
        </button>
      </div>
      {listError && (
        <p role="alert" className="mx-3 mb-1 text-[0.8rem] text-state-error-fg">{listError}</p>
      )}
      {!listError && !listing && listed.length === 0 && (
        <p className="mx-3 mb-1 text-[0.8rem] text-text-tertiary">{t('native.modelPickerEmpty')}</p>
      )}
      {listed.map(model => (
        <button
          key={model}
          type="button"
          disabled={busy}
          onClick={() => void apply(model)}
          className={`mx-1 flex items-center gap-2 rounded-md px-2.5 py-1.5 text-start text-[0.9rem] hover:bg-surface-hover disabled:opacity-45 ${FOCUS}`}
        >
          <span className="min-w-0 flex-1 truncate" dir="ltr">{model}</span>
          {model === nativeModel?.model && profileId === currentProfileId && (
            <CheckIcon className="h-4 w-4 flex-shrink-0 text-text-secondary" />
          )}
        </button>
      ))}
      <div className="mx-1 mt-1 border-t border-border-subtle" />
      <form
        className="mx-3 my-1 flex items-end gap-2"
        onSubmit={event => { event.preventDefault(); void apply(typed); }}
      >
        <label className="min-w-0 flex-1 text-[0.8rem] text-text-tertiary">
          {t('native.modelPickerTyped')}
          <input
            type="text"
            value={typed}
            dir="ltr"
            onChange={event => setTyped(event.target.value)}
            className={`mt-0.5 w-full rounded border border-border-default bg-surface-overlay px-2 py-1 text-[0.9rem] text-text-primary ${FOCUS}`}
          />
        </label>
        <button
          type="submit"
          disabled={busy || !typed.trim()}
          className={`rounded border border-border-default px-2 py-1 text-[0.8rem] disabled:opacity-45 ${FOCUS}`}
        >
          {t('native.modelPickerUse')}
        </button>
      </form>
      {profile?.protocol === 'openai_chat_completions' && (
        <>
          <div className="mx-1 mt-1 border-t border-border-subtle" />
          <div role="group" aria-label={t('native.reasoningEffort', { ns: 'settings' })} className="px-3 py-1">
            <div className="text-[0.8461rem] text-text-tertiary">{t('native.reasoningEffort', { ns: 'settings' })}</div>
            <div className="mt-1 flex flex-wrap gap-1">
              {EFFORTS.map(effort => (
                <button
                  key={effort}
                  type="button"
                  aria-pressed={(profile.reasoningEffort ?? 'default') === effort}
                  disabled={savingEffort}
                  onClick={() => void chooseEffort(effort)}
                  className={`rounded border border-border-default px-2 py-0.5 text-[0.8rem] disabled:opacity-45 ${FOCUS} ${
                    (profile.reasoningEffort ?? 'default') === effort ? 'bg-surface-hover text-text-primary' : 'text-text-secondary hover:bg-surface-hover'
                  }`}
                >
                  {t(`native.reasoningEffortOptions.${effort}`, { ns: 'settings' })}
                </button>
              ))}
            </div>
            <p className="mt-1 text-[0.8rem] text-text-tertiary">{t('native.modelPickerEffortHint')}</p>
          </div>
        </>
      )}
      {error && <p role="alert" className="mx-3 mb-1 text-[0.8rem] text-state-error-fg">{error}</p>}
      <div className="flex justify-end px-3 py-1">
        <button type="button" onClick={onClose} className={`rounded border border-border-default px-2 py-0.5 text-[0.8rem] ${FOCUS}`}>
          {t('native.modelPickerClose')}
        </button>
      </div>
    </div>
  );
}
