import { useState } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useBridge } from '@/hooks/useBridge';
import { MessageType, type NativeWebSearchFile } from '@/shared';
import { useTranslation } from '@/i18n';
import { SettingRow, SettingSection, TestConnectionButton } from '../common';

type ProviderChoice = NativeWebSearchFile['provider'];

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/**
 * The built-in agent's web search. The provider is global only; a key is per provider, optional,
 * written to the host's secret store and never rendered back. Every search still shows the user
 * the exact query before it leaves the machine.
 */
export function WebSearchPanel() {
  const { t } = useTranslation('settings');
  const { send, isConnected } = useBridge();
  const client = useQueryClient();
  const query = useQuery({
    queryKey: [MessageType.GET_NATIVE_WEB_SEARCH],
    enabled: isConnected,
    queryFn: () => send<NativeWebSearchFile>(MessageType.GET_NATIVE_WEB_SEARCH),
  });
  const data = query.data;
  const provider: ProviderChoice = data?.provider ?? 'exa';
  const [draft, setDraft] = useState('');
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const [testing, setTesting] = useState(false);
  const [testMessage, setTestMessage] = useState('');
  const providerName = provider === 'tavily' ? t('webSearch.providerTavily') : t('webSearch.providerExa');

  const run = async (call: () => Promise<NativeWebSearchFile>) => {
    setSaving(true);
    setError('');
    try {
      client.setQueryData([MessageType.GET_NATIVE_WEB_SEARCH], await call());
    } catch (caught) {
      setError(messageOf(caught));
    } finally {
      setSaving(false);
    }
  };
  const chooseProvider = (next: ProviderChoice) => {
    setTestMessage('');
    void run(() => send<NativeWebSearchFile>(MessageType.UPDATE_NATIVE_WEB_SEARCH, { provider: next }));
  };
  // The typed value is sent and cleared at once: the field never renders a stored key.
  const saveKey = (apiKey: string | null) => {
    setDraft('');
    void run(() => send<NativeWebSearchFile>(MessageType.SET_NATIVE_WEB_SEARCH_KEY, { apiKey }));
  };
  const test = async () => {
    setTesting(true);
    setTestMessage('');
    try {
      const result = await send<{ status: string; results: number }>(MessageType.TEST_NATIVE_WEB_SEARCH);
      setTestMessage(t('webSearch.testResults', { count: result.results }));
    } catch (caught) {
      setTestMessage(messageOf(caught));
    } finally {
      setTesting(false);
    }
  };

  return (
    <SettingSection title={t('webSearch.title')} description={t('webSearch.description')}>
      {data?.notice && <p role="status" className="pb-2 text-sm text-state-warning-fg">{data.notice}</p>}
      {error && <p role="alert" className="pb-2 text-sm text-state-error-fg">{error}</p>}
      <SettingRow label={t('webSearch.provider')} description={provider === 'off'
        ? t('webSearch.providerOffDescription')
        : t('webSearch.providerDescription', { provider: providerName })}>
        <select
          aria-label={t('webSearch.provider')}
          value={provider}
          disabled={saving}
          onChange={(event) => chooseProvider(event.target.value as ProviderChoice)}
          className="rounded border border-border-default bg-surface-overlay px-3 py-1.5 text-sm"
        >
          <option value="exa">{t('webSearch.providerExa')}</option>
          <option value="tavily">{t('webSearch.providerTavily')}</option>
          <option value="off">{t('webSearch.providerOff')}</option>
        </select>
      </SettingRow>
      {/* Neither a key nor a test does anything while search is off, so they are not shown. */}
      {provider !== 'off' && <>
        <SettingRow stacked label={t('webSearch.key')} description={t('webSearch.keyDescription')}>
          <div className="w-full space-y-1">
            <div className="flex gap-2">
              <input
                type="password"
                autoComplete="new-password"
                aria-label={t('webSearch.key')}
                value={draft}
                disabled={saving}
                placeholder={data?.hasKey ? t('webSearch.keyStored') : t('webSearch.keyMissing')}
                className="min-w-0 flex-1 rounded border border-border-default bg-surface-overlay px-3 py-1.5 text-sm"
                onChange={(event) => setDraft(event.target.value)}
                onBlur={() => { if (draft) saveKey(draft); }}
              />
              <button
                type="button"
                disabled={!data?.hasKey || saving}
                onClick={() => saveKey(null)}
                className="rounded border border-border-default px-2 py-1 text-xs disabled:opacity-45"
              >
                {t('webSearch.clearKey')}
              </button>
            </div>
            {data && <p className="text-xs text-text-tertiary">
              {data.hasKey
                ? t('webSearch.keyStoredIn', { location: t(`native.credentialLocation.${data.keyLocation}`) })
                : t(`webSearch.keyStoragePlanned.${data.keyLocation}`)}
            </p>}
          </div>
        </SettingRow>
        <SettingRow label={t('webSearch.test')} description={t('webSearch.testDescription')}>
          <div>
            <TestConnectionButton
              label={t('webSearch.test')}
              busyLabel={t('webSearch.testing')}
              busy={testing}
              disabled={saving}
              onClick={() => void test()}
            />
            {testMessage && <p role="status" className="mt-1 text-xs text-text-secondary">{testMessage}</p>}
          </div>
        </SettingRow>
      </>}
    </SettingSection>
  );
}
