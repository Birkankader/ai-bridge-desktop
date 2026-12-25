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
import { Button } from '@/components/Button';
import { Select } from '@/components/Select';

const PROVIDERS: NativeWebSearchProvider[] = ['serper', 'exa', 'parallel', 'tinyfish', 'firecrawl', 'tavily', 'searxng'];
/** What Automatic asks in turn, without a key. */
const FREE: NativeWebSearchProvider[] = ['parallel', 'exa', 'tinyfish', 'firecrawl', 'tavily'];
const SCRAPERS: NativeWebSearchScraper[] = ['builtin', 'firecrawl', 'tavily', 'serper', 'off'];
const RERANKERS: NativeWebSearchReranker[] = ['local', 'jina', 'cohere', 'off'];
/** Brand names are not translated. */
const SERVICE_NAMES: Record<NativeWebSearchService, string> = {
  serper: 'Serper',
  exa: 'Exa',
  parallel: 'Parallel',
  tinyfish: 'TinyFish',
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
const INPUT = 'min-w-0 flex-1 rounded border border-border-control bg-surface-overlay px-3 py-1.5 text-sm';
/** A test may wait for every free service in turn, then for the pages and the ranking service. */
const TEST_TIMEOUT_MS = 120_000;

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** The services the current choices reach, in the order a search uses them. */
function servicesInUse(view: NativeWebSearchFile): NativeWebSearchService[] {
  const services: NativeWebSearchService[] = [];
  const add = (service: NativeWebSearchService | undefined | null) => {
    if (service && !services.includes(service)) services.push(service);
  };
  if (view.provider !== 'off' && view.provider !== 'auto') add(view.provider);
  add(view.fallback);
  add(SCRAPER_SERVICE[view.scraper]);
  add(RERANKER_SERVICE[view.reranker]);
  return services;
}

/** A service that does nothing without its key. The free services and SearXNG search without one. */
function needsKey(service: NativeWebSearchService, view: NativeWebSearchFile): boolean {
  if (service === 'tavily' || service === 'firecrawl') return view.scraper === service;
  return service === 'serper' || service === 'jina' || service === 'cohere';
}

/** What a key row says. Firecrawl and Tavily search without the key that they need to read pages. */
function keyDescription(service: NativeWebSearchService, view: NativeWebSearchFile) {
  if (!needsKey(service, view)) return 'webSearch.keyOptional';
  if (view.keys?.[service]) return 'webSearch.keyRequired';
  return service === 'tavily' || service === 'firecrawl' ? 'webSearch.keyNeededToRead' : 'webSearch.keyNeeded';
}

/**
 * The built-in agent's web search: Automatic, or one provider, with an optional fallback,
 * a page reader and a ranker. Every choice is global; a key is per service, written to the host's
 * secret store and never rendered back. A chat that asks for permissions shows the exact query first.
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
  const provider = data?.provider ?? 'auto';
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
      const result = await send<NativeWebSearchTest>(MessageType.TEST_NATIVE_WEB_SEARCH, {}, { timeout: TEST_TIMEOUT_MS });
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
    : provider === 'auto'
      ? t('webSearch.providerAutoDescription')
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
        <Select
          ariaLabel={t('webSearch.provider')}
          value={provider}
          disabled={saving}
          onChange={(value) => update({ provider: value })}
          options={[
            { value: 'auto', label: t('webSearch.providers.auto') },
            ...PROVIDERS.map(id => ({ value: id, label: t(`webSearch.providers.${id}`) })),
            { value: 'off', label: t('webSearch.providers.off') },
          ]}
        />
      </SettingRow>
      {/* Nothing else does anything while search is off, so nothing else is drawn. */}
      {data && provider !== 'off' && <>
        <SettingRow label={t('webSearch.fallback')} description={t('webSearch.fallbackDescription')}>
          <Select
            ariaLabel={t('webSearch.fallback')}
            value={data.fallback ?? ''}
            disabled={saving}
            onChange={(value) => update({ fallback: value || null })}
            options={[
              { value: '', label: t('webSearch.fallbackNone') },
              ...PROVIDERS.filter(id => provider === 'auto' ? !FREE.includes(id) : id !== provider).map(id => ({ value: id, label: t(`webSearch.providers.${id}`) })),
            ]}
          />
        </SettingRow>
        <SettingRow label={t('webSearch.scraper')} description={t('webSearch.scraperDescription')}>
          <Select
            ariaLabel={t('webSearch.scraper')}
            value={data.scraper}
            disabled={saving}
            onChange={(value) => update({ scraper: value })}
            options={SCRAPERS.map(id => ({ value: id, label: t(`webSearch.scrapers.${id}`) }))}
          />
        </SettingRow>
        <SettingRow label={t('webSearch.reranker')} description={t('webSearch.rerankerDescription')}>
          <Select
            ariaLabel={t('webSearch.reranker')}
            value={data.reranker}
            disabled={saving}
            onChange={(value) => update({ reranker: value })}
            options={RERANKERS.map(id => ({ value: id, label: t(`webSearch.rerankers.${id}`) }))}
          />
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
            description={t(keyDescription(service, data), { service: SERVICE_NAMES[service] })}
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
              <Button variant="line" size="sm"
                disabled={!stored || saving}
                onClick={() => saveKey(service, null)}
              >
                {t('webSearch.clearKey')}
              </Button>
            </div>
          </SettingRow>;
        })}
        {services.length > 0 && <p className="pb-2 text-xs text-text-tertiary">
          {anyKey
            ? t('webSearch.keyStoredIn', { location: t(`native.credentialLocation.${data.keyLocation}`) })
            : t(`webSearch.keyStoragePlanned.${data.keyLocation}`)}
        </p>}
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
