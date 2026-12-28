import { useEffect, useRef, useState, type ReactNode } from 'react';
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
import { Button } from '@/components/Button';
import { BitbucketAutoReview } from './BitbucketAutoReview';
import { BitbucketClones } from './BitbucketClones';

/** Brand names are not translated. */
const NAMES: Record<AtlassianProduct, string> = { jira: 'Jira', bitbucket: 'Bitbucket', confluence: 'Confluence' };
const PLACEHOLDERS: Record<AtlassianProduct, string> = {
  jira: 'https://jira.example.com',
  bitbucket: 'https://bitbucket.example.com',
  confluence: 'https://confluence.example.com',
};
const INPUT = 'min-w-0 flex-1 rounded border border-border-control bg-surface-overlay px-3 py-1.5 text-sm';

type Field = 'address' | 'token';

export { ATLASSIAN_QUERY_KEY, useAtlassianConnections };

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function text(value: unknown): string | null {
  return typeof value === 'string' && value.trim() ? value : null;
}

/**
 * One Data Center server: its address, a personal access token that is written to the host's
 * secret store and never shown again, a test beside it that asks the server who the token belongs
 * to, and below them what only this product has.
 */
export function AtlassianConnectionPanel({ product, children }: { product: AtlassianProduct; children?: ReactNode }) {
  const { t } = useTranslation('settings');
  const { send } = useBridge();
  const client = useQueryClient();
  const data = useAtlassianConnections().data;
  const server = data?.[product];
  const name = NAMES[product];
  const [address, setAddress] = useState('');
  const [token, setToken] = useState('');
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<{ field: Field; text: string } | null>(null);
  const [testing, setTesting] = useState(false);
  const [outcome, setOutcome] = useState<{ ok: boolean; text: string } | null>(null);
  // The last save under way, and whether it worked: the click that leaves a field to test is the one
  // that saves it, so the test waits.
  const pending = useRef<Promise<boolean> | null>(null);
  useEffect(() => { setAddress(server?.url ?? ''); }, [server?.url]);

  // A refused address stays in its field, so what was wrong with it stays while a token is saved.
  const clearError = (field: Field) => setError((last) => (last?.field === field ? null : last));
  const save = (field: Field, call: () => Promise<AtlassianConnections>) => {
    setSaving(true);
    clearError(field);
    setOutcome(null);
    const run = call().then(
      (view) => { client.setQueryData(ATLASSIAN_QUERY_KEY, view); return true; },
      (caught: unknown) => { setError({ field, text: messageOf(caught) }); return false; },
    ).finally(() => {
      if (pending.current !== run) return;
      pending.current = null;
      setSaving(false);
    });
    pending.current = run;
  };
  const saveAddress = () => {
    const url = address.trim();
    if (url === (server?.url ?? '')) { clearError('address'); return; }
    save('address', () => send<AtlassianConnections>(MessageType.UPDATE_ATLASSIAN_CONNECTION, { product, url: url || null }));
  };
  // The typed value is sent and cleared at once: the field never renders a stored token.
  const saveToken = (value: string | null) => {
    setToken('');
    save('token', () => send<AtlassianConnections>(MessageType.SET_ATLASSIAN_TOKEN, { product, token: value }));
  };
  const test = async () => {
    setTesting(true);
    setError(null);
    setOutcome(null);
    // An address that was refused is still in the field: it is tried again, not the stored one in its place.
    if (!pending.current || error?.field === 'address') saveAddress();
    try {
      if (await pending.current === false) return;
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
      {error && <p role="alert" className="pb-2 text-sm text-state-error-fg">{error.text}</p>}
      <SettingRow stacked label={t('integrations.address')} description={t('integrations.addressDescription', { path: `/${product}` })}>
        <input
          type="url"
          aria-label={t('integrations.addressOf', { product: name })}
          value={address}
          disabled={!data}
          placeholder={PLACEHOLDERS[product]}
          className={`w-full ${INPUT}`}
          onChange={(event) => setAddress(event.target.value)}
          onBlur={saveAddress}
        />
      </SettingRow>
      <SettingRow stacked label={tokenLabel} description={t(`integrations.${product}TokenDescription`)}>
        <div className="flex w-full flex-wrap gap-2">
          <input
            type="password"
            autoComplete="new-password"
            aria-label={t('integrations.tokenOf', { product: name })}
            value={token}
            disabled={!data}
            placeholder={hasToken ? t('integrations.tokenStored') : t('integrations.tokenMissing')}
            className={`basis-56 ${INPUT}`}
            onChange={(event) => setToken(event.target.value)}
            onBlur={() => { if (token.trim()) saveToken(token); }}
          />
          <TestConnectionButton
            label={t('integrations.test')}
            busyLabel={t('integrations.testing')}
            title={t('integrations.testDescription', { product: name })}
            busy={testing}
            disabled={!server?.url || !(hasToken || saving || token.trim())}
            onClick={() => void test()}
          />
          <Button variant="line"
            disabled={!hasToken || saving}
            onClick={() => saveToken(null)}
          >
            {t('integrations.clearToken')}
          </Button>
        </div>
        {outcome && <p
          role="status"
          className={`mt-1.5 text-xs ${outcome.ok ? 'text-text-secondary' : 'text-state-error-fg'}`}
        >
          {outcome.text}
        </p>}
        {server?.tokenForAnotherServer && <p role="status" className="mt-1.5 text-xs text-state-warning-fg">
          {t('integrations.tokenForAnotherServer', { product: name })}
        </p>}
        {hasToken && data && <p className="mt-1.5 text-xs text-text-tertiary">
          {t(`native.credentialLocation.${data.tokenLocation}`)}
        </p>}
      </SettingRow>
      {children}
    </SettingSection>
  );
}

export function JiraConnectionPanel() {
  return <AtlassianConnectionPanel product="jira" />;
}

export function BitbucketConnectionPanel() {
  return (
    <AtlassianConnectionPanel product="bitbucket">
      <BitbucketAutoReview />
      <BitbucketClones />
    </AtlassianConnectionPanel>
  );
}

export function ConfluenceConnectionPanel() {
  return <AtlassianConnectionPanel product="confluence" />;
}
