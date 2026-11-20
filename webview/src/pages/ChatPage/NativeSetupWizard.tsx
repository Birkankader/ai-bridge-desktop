import { useId, useRef, useState, type FormEvent } from 'react';
import { useTranslation } from '@/i18n';
import { useNativeProvider } from '@/pages/SettingsPage/Model/useNativeProvider';
import { PROVIDER_PRESETS } from '@/pages/SettingsPage/Model/providerPresets';
import type { HarnessId, NativeProviderFile } from '@/shared';

const FOCUS = 'focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus';
const SECONDARY = `rounded-md border border-border-default px-3 py-1.5 text-sm text-text-primary hover:bg-surface-hover disabled:opacity-60 ${FOCUS}`;
const PRIMARY = `rounded-md bg-accent-primary px-3 py-1.5 text-sm font-semibold text-accent-primary-fg hover:bg-accent-primary-hover disabled:opacity-60 ${FOCUS}`;
const FIELD = 'mt-1 w-full rounded border border-border-control bg-surface-overlay px-3 py-1.5 text-sm text-text-primary';

/**
 * Whether the first-run setup is offered: a chat on the built-in agent, on an install with no
 * connection at all, where the user has not finished or skipped it. Any key on any profile, or an
 * endpoint the user typed, is an existing setup, even an unfinished one, and Settings is its place.
 * The endpoint a new profile starts on (`defaultEndpoint`) was typed by nobody: an install that has
 * only that still needs its key, so the setup is offered with the address already filled in.
 */
export function offersNativeSetup(
  provider: NativeProviderFile | undefined,
  harness: HarnessId,
  closed: boolean,
): boolean {
  if (closed || harness !== 'native' || !provider) return false;
  const untouched = (endpoint: string | undefined) =>
    !endpoint || (Boolean(provider.defaultEndpoint) && endpoint === provider.defaultEndpoint);
  if (!untouched(provider.endpoint) || provider.hasApiKey) return false;
  return (provider.profiles ?? []).every((profile) => untouched(profile.endpoint) && !profile.hasApiKey);
}

/** The path tells the protocol: a Messages API URL ends in /messages, as the core requires. */
const protocolOf = (endpoint: string) =>
  endpoint.endsWith('/messages') ? 'anthropic_messages' as const : 'openai_chat_completions' as const;

const reason = (failure: unknown) => (failure instanceof Error ? failure.message : String(failure));

/**
 * The short guided setup on the welcome screen: endpoint, key, then a model from the gateway's own
 * list. Endpoint and key are saved together, so there is never a half-made profile, and the key
 * goes the way it goes in Settings: sent once, cleared at once, never rendered back.
 */
export function NativeSetupWizard({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation('chat');
  const { data, update, models, test } = useNativeProvider();
  const [step, setStep] = useState<1 | 2 | 3>(1);
  const [endpoint, setEndpoint] = useState(data?.endpoint ?? '');
  const [apiKey, setApiKey] = useState('');
  const [model, setModel] = useState(data?.model ?? '');
  const [listed, setListed] = useState<string[]>([]);
  const [listing, setListing] = useState(false);
  const [listError, setListError] = useState('');
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const [testing, setTesting] = useState(false);
  const [result, setResult] = useState<{ ok: boolean; message: string } | null>(null);
  const modelTouched = useRef(false);
  // A test answers for the model it asked about; typing another one drops the answer.
  const testRun = useRef(0);
  const fieldId = useId();
  const hintId = `${fieldId}-hint`;

  const profileId = data?.id;

  const listModels = async () => {
    if (!profileId) return;
    setListing(true);
    setListError('');
    try {
      const answer = await models(profileId, true);
      setListed(answer.models);
      setListError(answer.error ?? '');
      if (modelTouched.current) return;
      // The default stays only where the gateway could not say, or offers it too.
      setModel((current) => {
        if (answer.source === 'gateway') return answer.models.includes(current) ? current : answer.models[0] ?? current;
        return current || (answer.models[0] ?? '');
      });
    } catch (failure) {
      setListError(reason(failure));
    } finally {
      setListing(false);
    }
  };

  const saveConnection = async () => {
    const url = endpoint.trim();
    const key = apiKey.trim();
    setSaving(true);
    setError('');
    try {
      await update({
        profileId,
        endpoint: url,
        protocol: protocolOf(url),
        ...(key ? { apiKey: key } : {}),
      });
      setApiKey('');
      setStep(3);
      void listModels();
    } catch (failure) {
      setError(reason(failure));
    } finally {
      setSaving(false);
    }
  };

  /** The model as typed is what a test asks about and what Done keeps. */
  const saveModel = async () => {
    const chosen = model.trim();
    if (chosen !== data?.model) await update({ profileId, model: chosen });
  };

  const finish = async () => {
    setSaving(true);
    setError('');
    try {
      await saveModel();
      onClose();
    } catch (failure) {
      setError(reason(failure));
      setSaving(false);
    }
  };

  const runTest = async () => {
    const run = testRun.current + 1;
    testRun.current = run;
    setTesting(true);
    setResult(null);
    setError('');
    try {
      await saveModel();
      const answer = await test(profileId);
      if (testRun.current === run) setResult({ ok: answer.status === 'ok', message: answer.message });
    } catch (failure) {
      if (testRun.current === run) setResult({ ok: false, message: reason(failure) });
    } finally {
      setTesting(false);
    }
  };

  const chooseModel = (next: string) => {
    modelTouched.current = true;
    testRun.current += 1;
    setResult(null);
    setModel(next);
  };

  const canAdvance = step === 1
    ? endpoint.trim().length > 0
    : step === 2
      ? apiKey.trim().length > 0 || data?.hasApiKey === true
      : model.trim().length > 0;

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (!canAdvance || saving) return;
    setError('');
    if (step === 1) setStep(2);
    else if (step === 2) void saveConnection();
    else void finish();
  };

  return (
    <form onSubmit={submit} aria-label={t('setupWizard.title')}
      className="mt-4 w-full max-w-md rounded-lg border border-border-default bg-surface-raised p-4 text-start">
      <div className="flex items-baseline justify-between gap-3">
        <h2 className="m-0 text-sm font-semibold text-text-primary">{t('setupWizard.title')}</h2>
        <span className="shrink-0 text-xs text-text-tertiary">{t('setupWizard.step', { step })}</span>
      </div>

      {step === 1 && (
        <div className="mt-3">
          <label htmlFor={fieldId} className="block text-sm text-text-primary">{t('setupWizard.endpointLabel')}</label>
          <input id={fieldId} type="url" autoFocus dir="ltr" value={endpoint} aria-describedby={hintId}
            placeholder="https://gateway.example/v1/chat/completions" className={FIELD}
            onChange={(event) => setEndpoint(event.target.value)} />
          <p id={hintId} className="m-0 mt-1 text-xs text-text-secondary">{t('setupWizard.endpointHint')}</p>
          <div className="mt-2 flex flex-wrap items-center gap-1" role="group" aria-label={t('setupWizard.presets')}>
            {PROVIDER_PRESETS.map((preset) => (
              <button key={preset.id} type="button" onClick={() => setEndpoint(preset.endpoint)}
                className={`rounded border border-border-default px-2 py-0.5 text-xs text-text-secondary hover:bg-surface-hover ${FOCUS}`}>
                {preset.label}
              </button>
            ))}
          </div>
        </div>
      )}

      {step === 2 && (
        <div className="mt-3">
          <label htmlFor={fieldId} className="block text-sm text-text-primary">{t('setupWizard.keyLabel')}</label>
          <input id={fieldId} type="password" autoFocus autoComplete="new-password" value={apiKey}
            aria-describedby={hintId} className={FIELD}
            placeholder={data?.hasApiKey ? t('setupWizard.keyStored') : undefined}
            onChange={(event) => setApiKey(event.target.value)} />
          <p id={hintId} className="m-0 mt-1 text-xs text-text-secondary">{t('setupWizard.keyHint')}</p>
        </div>
      )}

      {step === 3 && (
        <div className="mt-3">
          <label htmlFor={fieldId} className="block text-sm text-text-primary">{t('setupWizard.modelLabel')}</label>
          <input id={fieldId} autoFocus dir="ltr" value={model} aria-describedby={hintId} className={FIELD}
            onChange={(event) => chooseModel(event.target.value)} />
          <p id={hintId} role="status" className="m-0 mt-1 text-xs text-text-secondary">
            {listing ? t('setupWizard.modelListing') : t('setupWizard.modelHint')}
          </p>
          {listError && (
            <p role="alert" className="m-0 mt-1 break-words text-xs text-state-error-fg">
              {t('setupWizard.modelListFailed', { error: listError })}
            </p>
          )}
          {listed.length > 0 && (
            <ul className="m-0 mt-2 max-h-32 list-none overflow-y-auto p-0">
              {listed.map((name) => (
                <li key={name}>
                  <button type="button" dir="ltr" aria-pressed={name === model} onClick={() => chooseModel(name)}
                    className={`w-full rounded px-2 py-1 text-start text-xs hover:bg-surface-hover ${FOCUS} ${name === model ? 'font-semibold text-text-primary' : 'text-text-secondary'}`}>
                    {name}
                  </button>
                </li>
              ))}
            </ul>
          )}
          <div className="mt-2">
            <button type="button" disabled={testing || !model.trim()} onClick={() => void runTest()} className={SECONDARY}>
              {testing ? t('setupWizard.testing') : t('setupWizard.test')}
            </button>
            {result && (
              <p role={result.ok ? 'status' : 'alert'}
                className={`m-0 mt-1 break-words text-xs ${result.ok ? 'text-text-secondary' : 'text-state-error-fg'}`}>
                {result.message}
              </p>
            )}
          </div>
        </div>
      )}

      {error && <p role="alert" className="m-0 mt-2 break-words text-xs text-state-error-fg">{error}</p>}

      <div className="mt-4 flex items-center justify-between gap-2">
        {/* Never disabled: a request that hangs must not hold the chat behind this card. */}
        <button type="button" onClick={onClose}
          className={`rounded px-1 py-1 text-sm text-text-secondary hover:text-text-primary ${FOCUS}`}>
          {t('setupWizard.skip')}
        </button>
        <div className="flex gap-2">
          {step > 1 && (
            <button type="button" disabled={saving} className={SECONDARY}
              onClick={() => { setError(''); setStep(step === 3 ? 2 : 1); }}>
              {t('setupWizard.back')}
            </button>
          )}
          <button type="submit" disabled={!canAdvance || saving} className={PRIMARY}>
            {step === 3 ? t('setupWizard.done') : t('setupWizard.next')}
          </button>
        </div>
      </div>
    </form>
  );
}
