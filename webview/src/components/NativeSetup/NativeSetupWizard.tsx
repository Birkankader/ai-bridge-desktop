import { useEffect, useId, useRef, useState, type FormEvent } from 'react';
import { useTranslation } from '@/i18n';
import { useNativeProvider } from '@/pages/SettingsPage/Model/useNativeProvider';
import { PROVIDER_PRESETS } from '@/pages/SettingsPage/Model/providerPresets';
import type { HarnessId, NativeProviderFile } from '@/shared';
import { chatModels } from '@/utils/chatModels';
import { Button } from '@/components/Button';

const FOCUS = 'focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus';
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

/** The host of an address, for a line that names where the key goes; the address itself when it is not one. */
const hostOf = (endpoint: string) => {
  try {
    return new URL(endpoint).host || endpoint;
  } catch {
    return endpoint;
  }
};

const CARD = 'w-full max-w-md rounded-lg border border-border-default bg-surface-raised p-4 text-start';

/**
 * The short guided setup: endpoint, key, then a model from the gateway's own list. Inline on the
 * welcome screen of a built-in chat, and in a dialog from the first screen and the Guide. Endpoint
 * and key are saved together, so there is never a half-made profile, and the key goes the way it
 * goes in Settings: sent once, cleared at once, never rendered back.
 *
 * It waits for the provider's answer before it draws a step: the step it starts on depends on it.
 */
export function NativeSetupWizard({ onClose, className = 'mt-4' }: { onClose: () => void; className?: string }) {
  const { t } = useTranslation('chat');
  const { data } = useNativeProvider();
  if (!data) {
    return (
      <div aria-label={t('setupWizard.title')} role="group" className={`${className} ${CARD}`}>
        <h2 className="m-0 text-sm font-semibold text-text-primary">{t('setupWizard.title')}</h2>
        <p role="status" className="m-0 mt-3 text-xs text-text-secondary">{t('setupWizard.loading')}</p>
        <div className="mt-4">
          <Button variant="quiet" onClick={onClose}>{t('setupWizard.skip')}</Button>
        </div>
      </div>
    );
  }
  return <WizardSteps provider={data} onClose={onClose} className={className} />;
}

function WizardSteps({ provider, onClose, className }: { provider: NativeProviderFile; onClose: () => void; className: string }) {
  // The answer of a test is said in the words of the Settings row, so both catalogs load here.
  const { t } = useTranslation(['chat', 'settings']);
  const { data: fresh, update, models, test } = useNativeProvider();
  const data = fresh ?? provider;
  // The address a new profile starts on was typed by nobody but is the company's gateway: the setup
  // keeps it and starts at the key, with a way back to change it.
  const [prefilled, setPrefilled] = useState(() => Boolean(provider.defaultEndpoint) && provider.endpoint === provider.defaultEndpoint);
  const [endpointEdited, setEndpointEdited] = useState(false);
  const skipsEndpoint = prefilled && !endpointEdited;
  const [step, setStep] = useState<1 | 2 | 3>(prefilled ? 2 : 1);
  const [endpoint, setEndpoint] = useState(provider.endpoint ?? '');
  const [apiKey, setApiKey] = useState('');
  const [model, setModel] = useState(provider.model ?? '');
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

  // The office's server gave the organization's gateway while the setup waits for an address nobody has
  // begun to type: it goes on at the key.
  const given = data.defaultEndpoint && data.endpoint === data.defaultEndpoint ? data.endpoint : '';
  const waiting = !prefilled && step === 1 && endpoint.trim() === '';
  useEffect(() => {
    if (!given || !waiting) return;
    setPrefilled(true);
    setEndpoint(given);
    setModel(data.model ?? '');
    setStep(2);
  }, [given, waiting, data.model]);

  const profileId = data.id;
  const offered = chatModels(listed, data, model);

  const listModels = async () => {
    if (!profileId) return;
    setListing(true);
    setListError('');
    try {
      const answer = await models(profileId, true);
      setListed(answer.models);
      setListError(answer.error ?? '');
      if (modelTouched.current) return;
      const first = chatModels(answer.models, data)[0];
      // The default stays only where the gateway could not say, or offers it too.
      setModel((current) => {
        if (answer.source === 'gateway') return answer.models.includes(current) ? current : first ?? current;
        return current || (first ?? '');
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
    if (chosen !== data.model) await update({ profileId, model: chosen });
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
      ? apiKey.trim().length > 0 || data.hasApiKey === true
      : model.trim().length > 0;

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (!canAdvance || saving) return;
    setError('');
    if (step === 1) setStep(2);
    else if (step === 2) void saveConnection();
    else void finish();
  };

  // On the path that keeps the address, the key is step 1 of 2; Change puts the address back as step 1 of 3.
  const total = skipsEndpoint ? 2 : 3;
  const shownStep = skipsEndpoint ? step - 1 : step;
  const changeEndpoint = () => {
    setError('');
    setEndpointEdited(true);
    setStep(1);
  };

  return (
    <form onSubmit={submit} aria-label={t('setupWizard.title')} className={`${className} ${CARD}`}>
      <div className="flex items-baseline justify-between gap-3">
        <h2 className="m-0 text-sm font-semibold text-text-primary">{t('setupWizard.title')}</h2>
        <span className="shrink-0 text-xs text-text-tertiary">{t('setupWizard.step', { step: shownStep, total })}</span>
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
              <Button variant="line" size="sm" key={preset.id} onClick={() => setEndpoint(preset.endpoint)}>
                {preset.label}
              </Button>
            ))}
          </div>
        </div>
      )}

      {step === 2 && (
        <div className="mt-3">
          {skipsEndpoint && (
            <div className="mb-3 flex min-w-0 items-center justify-between gap-2">
              <p className="m-0 min-w-0 truncate text-xs text-text-secondary" title={endpoint}>
                {t('setupWizard.endpointKept', { host: hostOf(endpoint) })}
              </p>
              <Button variant="quiet" size="sm" onClick={changeEndpoint}>{t('setupWizard.changeEndpoint')}</Button>
            </div>
          )}
          <label htmlFor={fieldId} className="block text-sm text-text-primary">{t('setupWizard.keyLabel')}</label>
          <input id={fieldId} type="password" autoFocus autoComplete="new-password" value={apiKey}
            aria-describedby={hintId} className={FIELD}
            placeholder={data.hasApiKey ? t('setupWizard.keyStored') : undefined}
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
          {offered.length > 0 && (
            <ul className="m-0 mt-2 max-h-32 list-none overflow-y-auto p-0">
              {offered.map((name) => (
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
            <Button variant="line" disabled={testing || !model.trim()} onClick={() => void runTest()}>
              {testing ? t('setupWizard.testing') : t('setupWizard.test')}
            </Button>
            {result && (
              <p role={result.ok ? 'status' : 'alert'}
                className={`m-0 mt-1 break-words text-xs ${result.ok ? 'text-text-secondary' : 'text-state-error-fg'}`}>
                {result.ok ? t('native.testPassed', { ns: 'settings' }) : result.message}
              </p>
            )}
          </div>
        </div>
      )}

      {error && <p role="alert" className="m-0 mt-2 break-words text-xs text-state-error-fg">{error}</p>}

      <div className="mt-4 flex items-center justify-between gap-2">
        {/* Never disabled: a request that hangs must not hold the chat behind this card. */}
        <Button variant="quiet" onClick={onClose}>{t('setupWizard.skip')}</Button>
        <div className="flex gap-2">
          {/* The key is the first step while the address is kept: there is nothing behind it. */}
          {step > 1 && !(step === 2 && skipsEndpoint) && (
            <Button variant="line" disabled={saving}
              onClick={() => { setError(''); setStep(step === 3 ? 2 : 1); }}>
              {t('setupWizard.back')}
            </Button>
          )}
          <Button variant="primary" type="submit" disabled={!canAdvance || saving}>
            {step === 3 ? t('setupWizard.done') : t('setupWizard.next')}
          </Button>
        </div>
      </div>
    </form>
  );
}
