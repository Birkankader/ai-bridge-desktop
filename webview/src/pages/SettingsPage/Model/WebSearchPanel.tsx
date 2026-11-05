import { useEffect, useState } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useBridge } from '@/hooks/useBridge';
import {
  MessageType,
  type NativeWebSearchFile,
  type NativeWebSearchProvider,
  type NativeWebSearchReranker,
  type NativeWebSearchScraper,
  type NativeWebSearchService,
  type NativeWebSearchTest,
} from '@/shared';
import { useTranslation } from '@/i18n';
import { SettingRow, SettingSection, TestConnectionButton } from '../common';

const PROVIDERS: NativeWebSearchProvider[] = ['serper', 'exa', 'tavily', 'searxng'];
const SCRAPERS: NativeWebSearchScraper[] = ['builtin', 'firecrawl', 'tavily', 'serper', 'off'];
const RERANKERS: NativeWebSearchReranker[] = ['local', 'jina', 'cohere', 'off'];
/** Brand names are not translated. */
const SERVICE_NAMES: Record<NativeWebSearchService, string> = {
  serper: 'Serper',
  exa: 'Exa',
  tavily: 'Tavily',
  searxng: 'SearXNG',
  firecrawl: 'Firecrawl',
  jina: 'Jina',
  cohere: 'Cohere',
};
const SCRAPER_SERVICE: Partial<Record<NativeWebSearchScraper, NativeWebSearchService>> = {
  firecrawl: 'firecrawl',
  tavily: 'tavily',
  serper: 'serper',
};
const RERANKER_SERVICE: Partial<Record<NativeWebSearchReranker, NativeWebSearchService>> = {
  jina: 'jina',
  cohere: 'cohere',
};
const SELECT = 'rounded border border-border-default bg-surface-overlay px-3 py-1.5 text-sm';
const INPUT = 'min-w-0 flex-1 rounded border border-border-default bg-surface-overlay px-3 py-1.5 text-sm';

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** The services the current choices reach, in the order a search uses them. */
function servicesInUse(view: NativeWebSearchFile): NativeWebSearchService[] {
  const services: NativeWebSearchService[] = [];
  const add = (service: NativeWebSearchService | undefined | null) => {
    if (service && !services.includes(service)) services.push(service);
  };
  if (view.provider !== 'off') add(view.provider);
  add(view.fallback);
  add(SCRAPER_SERVICE[view.scraper]);
  add(RERANKER_SERVICE[view.reranker]);
  return services;
}

/** A service that does nothing without its key. Exa, SearXNG and Tavily search work without one. */
function needsKey(service: NativeWebSearchService, view: NativeWebSearchFile): boolean {
  if (service === 'tavily') return view.scraper === 'tavily';
  return service === 'serper' || service === 'firecrawl' || service === 'jina' || service === 'cohere';
}

/**
 * The built-in agent's web search, as LibreChat builds it: a provider with an optional fallback,
 * a page reader and a ranker. Every choice is global; a key is per service, written to the host's
 * secret store and never rendered back. Every search still shows the user the exact query first.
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
  const provider = data?.provider ?? 'exa';
  const [drafts, setDrafts] = useState<Partial<Record<NativeWebSearchService, string>>>({});
  const [address, setAddress] = useState('');
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const [testing, setTesting] = useState(false);
  const [testMessage, setTestMessage] = useState<string[]>([]);
  useEffect(() => { setAddress(data?.searxngUrl ?? ''); }, [data?.searxngUrl]);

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
  const update = (changes: Record<string, unknown>) => {
    setTestMessage([]);
    void run(() => send<NativeWebSearchFile>(MessageType.UPDATE_NATIVE_WEB_SEARCH, changes));
  };
  // The typed value is sent and cleared at once: the field never renders a stored key.
  const saveKey = (service: NativeWebSearchService, apiKey: string | null) => {
    setDrafts(current => ({ ...current, [service]: '' }));
    void run(() => send<NativeWebSearchFile>(MessageType.SET_NATIVE_WEB_SEARCH_KEY, { service, apiKey }));
  };
  const test = async () => {
    setTesting(true);
    setTestMessage([]);
    try {
      const result = await send<NativeWebSearchTest>(MessageType.TEST_NATIVE_WEB_SEARCH);
      setTestMessage([
        t('webSearch.testOutcome', {
          provider: SERVICE_NAMES[result.provider] ?? result.provider,
          count: result.results,
          pages: result.pagesRead,
        }),
        ...(result.notes ?? []),
      ]);
    } catch (caught) {
      setTestMessage([messageOf(caught)]);
    } finally {
      setTesting(false);
    }
  };

  const services = data ? servicesInUse(data) : [];
  const anyKey = data ? Object.values(data.keys ?? {}).some(Boolean) : false;
  const providerDescription = provider === 'off'
    ? t('webSearch.providerOffDescription')
    : provider === 'serper'
      ? t('webSearch.providerSerperDescription')
      : provider === 'searxng'
        ? t('webSearch.providerSearxngDescription')
        : t('webSearch.providerDescription', { provider: SERVICE_NAMES[provider] });
  const showAddress = provider === 'searxng' || data?.fallback === 'searxng';

  return (
    <SettingSection title={t('webSearch.title')} description={t('webSearch.description')}>
      {data?.notice && <p role="status" className="pb-2 text-sm text-state-warning-fg">{data.notice}</p>}
      {error && <p role="alert" className="pb-2 text-sm text-state-error-fg">{error}</p>}
      <SettingRow label={t('webSearch.provider')} description={providerDescription}>
        <select
          aria-label={t('webSearch.provider')}
          value={provider}
          disabled={saving}
          onChange={(event) => update({ provider: event.target.value })}
          className={SELECT}
        >
          {PROVIDERS.map(id => <option key={id} value={id}>{t(`webSearch.providers.${id}`)}</option>)}
          <option value="off">{t('webSearch.providers.off')}</option>
        </select>
      </SettingRow>
      {/* Nothing else does anything while search is off, so nothing else is drawn. */}
      {data && provider !== 'off' && <>
        <SettingRow label={t('webSearch.fallback')} description={t('webSearch.fallbackDescription')}>
          <select
            aria-label={t('webSearch.fallback')}
            value={data.fallback ?? ''}
            disabled={saving}
            onChange={(event) => update({ fallback: event.target.value || null })}
            className={SELECT}
          >
            <option value="">{t('webSearch.fallbackNone')}</option>
            {PROVIDERS.filter(id => id !== provider).map(id =>
              <option key={id} value={id}>{t(`webSearch.providers.${id}`)}</option>)}
          </select>
        </SettingRow>
        <SettingRow label={t('webSearch.scraper')} description={t('webSearch.scraperDescription')}>
          <select
            aria-label={t('webSearch.scraper')}
            value={data.scraper}
            disabled={saving}
            onChange={(event) => update({ scraper: event.target.value })}
            className={SELECT}
          >
            {SCRAPERS.map(id => <option key={id} value={id}>{t(`webSearch.scrapers.${id}`)}</option>)}
          </select>
        </SettingRow>
        <SettingRow label={t('webSearch.reranker')} description={t('webSearch.rerankerDescription')}>
          <select
            aria-label={t('webSearch.reranker')}
            value={data.reranker}
            disabled={saving}
            onChange={(event) => update({ reranker: event.target.value })}
            className={SELECT}
          >
            {RERANKERS.map(id => <option key={id} value={id}>{t(`webSearch.rerankers.${id}`)}</option>)}
          </select>
        </SettingRow>
        {showAddress && <SettingRow stacked label={t('webSearch.searxngUrl')} description={t('webSearch.searxngUrlDescription')}>
          <input
            type="url"
            aria-label={t('webSearch.searxngUrl')}
            value={address}
            disabled={saving}
            placeholder="http://localhost:8080"
            className={`w-full ${INPUT}`}
            onChange={(event) => setAddress(event.target.value)}
            onBlur={() => {
              if (address.trim() !== (data.searxngUrl ?? '')) update({ searxngUrl: address.trim() || null });
            }}
          />
        </SettingRow>}
        {services.map(service => {
          const label = t('webSearch.serviceKey', { service: SERVICE_NAMES[service] });
          const stored = data.keys?.[service] === true;
          const required = needsKey(service, data);
          const draft = drafts[service] ?? '';
          return <SettingRow
            key={service}
            stacked
            label={label}
            description={required
              ? (stored ? t('webSearch.keyRequired') : t('webSearch.keyNeeded', { service: SERVICE_NAMES[service] }))
              : t('webSearch.keyOptional')}
          >
            <div className="flex w-full gap-2">
              <input
                type="password"
                autoComplete="new-password"
                aria-label={label}
                value={draft}
                disabled={saving}
                placeholder={stored ? t('webSearch.keyStored') : t('webSearch.keyMissing')}
                className={`${INPUT} ${required && !stored ? 'border-state-warning-fg' : ''}`}
                onChange={(event) => setDrafts(current => ({ ...current, [service]: event.target.value }))}
                onBlur={() => { if (draft) saveKey(service, draft); }}
              />
              <button
                type="button"
                disabled={!stored || saving}
                onClick={() => saveKey(service, null)}
                className="rounded border border-border-default px-2 py-1 text-xs disabled:opacity-45"
              >
                {t('webSearch.clearKey')}
              </button>
            </div>
          </SettingRow>;
        })}
        <p className="pb-2 text-xs text-text-tertiary">
          {anyKey
            ? t('webSearch.keyStoredIn', { location: t(`native.credentialLocation.${data.keyLocation}`) })
            : t(`webSearch.keyStoragePlanned.${data.keyLocation}`)}
        </p>
        <SettingRow label={t('webSearch.test')} description={t('webSearch.testDescription')}>
          <div>
            <TestConnectionButton
              label={t('webSearch.test')}
              busyLabel={t('webSearch.testing')}
              busy={testing}
              disabled={saving}
              onClick={() => void test()}
            />
            {testMessage.map((line, index) =>
              <p key={index} role="status" className="mt-1 text-xs text-text-secondary">{line}</p>)}
          </div>
        </SettingRow>
      </>}
    </SettingSection>
  );
}
