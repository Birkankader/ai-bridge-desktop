import { useEffect, useState } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import { useBridge } from '@/hooks/useBridge';
import { ATLASSIAN_QUERY_KEY, useAtlassianConnections } from '@/hooks/useAtlassianConnections';
import {
  MessageType,
  type AtlassianConnections,
  type AtlassianProduct,
  type AtlassianTest,
} from '@/shared';
import { useTranslation } from '@/i18n';
import { SettingRow, SettingSection, TestConnectionButton } from '../common';

/** Brand names are not translated. */
const NAMES: Record<AtlassianProduct, string> = { jira: 'Jira', bitbucket: 'Bitbucket' };
const PLACEHOLDERS: Record<AtlassianProduct, string> = {
  jira: 'https://jira.example.com',
  bitbucket: 'https://bitbucket.example.com',
};
const INPUT = 'min-w-0 flex-1 rounded border border-border-control bg-surface-overlay px-3 py-1.5 text-sm';

export { ATLASSIAN_QUERY_KEY, useAtlassianConnections };

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function text(value: unknown): string | null {
  return typeof value === 'string' && value.trim() ? value : null;
}

/**
 * One Data Center server: its address, a personal access token that is written to the host's
 * secret store and never shown again, and a test that asks the server who the token belongs to.
 */
export function AtlassianConnectionPanel({ product }: { product: AtlassianProduct }) {
  const { t } = useTranslation('settings');
  const { send } = useBridge();
  const client = useQueryClient();
  const data = useAtlassianConnections().data;
  const server = data?.[product];
  const name = NAMES[product];
  const [address, setAddress] = useState('');
  const [token, setToken] = useState('');
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const [testing, setTesting] = useState(false);
  const [outcome, setOutcome] = useState<{ ok: boolean; text: string } | null>(null);
  useEffect(() => { setAddress(server?.url ?? ''); }, [server?.url]);

  const run = async (call: () => Promise<AtlassianConnections>) => {
    setSaving(true);
    setError('');
    setOutcome(null);
    try {
      client.setQueryData(ATLASSIAN_QUERY_KEY, await call());
    } catch (caught) {
      setError(messageOf(caught));
    } finally {
      setSaving(false);
    }
  };
  const saveAddress = () => {
    const url = address.trim();
    if (url === (server?.url ?? '')) return;
    void run(() => send<AtlassianConnections>(MessageType.UPDATE_ATLASSIAN_CONNECTION, { product, url: url || null }));
  };
  // The typed value is sent and cleared at once: the field never renders a stored token.
  const saveToken = (value: string | null) => {
    setToken('');
    void run(() => send<AtlassianConnections>(MessageType.SET_ATLASSIAN_TOKEN, { product, token: value }));
  };
  const test = async () => {
    setTesting(true);
    setOutcome(null);
    try {
      const result = await send<AtlassianTest>(MessageType.TEST_ATLASSIAN_CONNECTION, { product });
      const user = text(result.user?.displayName) ?? text(result.user?.name) ?? text(result.userName);
      const version = text(result.server?.version);
      setOutcome({
        ok: true,
        text: [
          user ? t('integrations.connectedAs', { user }) : t('integrations.connected'),
          version ? t('integrations.serverVersion', { product: name, version }) : null,
        ].filter(Boolean).join(' · '),
      });
    } catch (caught) {
      setOutcome({ ok: false, text: messageOf(caught) });
    } finally {
      setTesting(false);
    }
  };

  const hasToken = server?.hasToken === true;
  const tokenLabel = t('integrations.token');
  return (
    <SettingSection title={name} description={t(`integrations.${product}Description`)}>
      {data?.notice && <p role="status" className="pb-2 text-sm text-state-warning-fg">{data.notice}</p>}
      {error && <p role="alert" className="pb-2 text-sm text-state-error-fg">{error}</p>}
      <SettingRow stacked label={t('integrations.address')} description={t('integrations.addressDescription')}>
        <input
          type="url"
          aria-label={t('integrations.addressOf', { product: name })}
          value={address}
          disabled={saving || !data}
          placeholder={PLACEHOLDERS[product]}
          className={`w-full ${INPUT}`}
          onChange={(event) => setAddress(event.target.value)}
          onBlur={saveAddress}
        />
      </SettingRow>
      <SettingRow stacked label={tokenLabel} description={t(`integrations.${product}TokenDescription`)}>
        <div className="flex w-full gap-2">
          <input
            type="password"
            autoComplete="new-password"
            aria-label={t('integrations.tokenOf', { product: name })}
            value={token}
            disabled={saving || !data}
            placeholder={hasToken ? t('integrations.tokenStored') : t('integrations.tokenMissing')}
            className={INPUT}
            onChange={(event) => setToken(event.target.value)}
            onBlur={() => { if (token.trim()) saveToken(token); }}
          />
          <button
            type="button"
            disabled={!hasToken || saving}
            onClick={() => saveToken(null)}
            className="rounded border border-border-default px-2 py-1 text-xs disabled:opacity-45"
          >
            {t('integrations.clearToken')}
          </button>
        </div>
      </SettingRow>
      {hasToken && data && <p className="pb-2 text-xs text-text-tertiary">
        {t(`native.credentialLocation.${data.tokenLocation}`)}
      </p>}
      <SettingRow label={t('integrations.test')} description={t('integrations.testDescription', { product: name })}>
        <div>
          <TestConnectionButton
            label={t('integrations.test')}
            busyLabel={t('integrations.testing')}
            busy={testing}
            disabled={saving || !server?.url || !hasToken}
            onClick={() => void test()}
          />
          {outcome && <p
            role="status"
            className={`mt-1 text-xs ${outcome.ok ? 'text-text-secondary' : 'text-state-error-fg'}`}
          >
            {outcome.text}
          </p>}
        </div>
      </SettingRow>
    </SettingSection>
  );
}

export function JiraConnectionPanel() {
  return <AtlassianConnectionPanel product="jira" />;
}

export function BitbucketConnectionPanel() {
  return <AtlassianConnectionPanel product="bitbucket" />;
}
