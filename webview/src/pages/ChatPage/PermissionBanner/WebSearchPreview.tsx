import { useTranslation } from '@/i18n';
import { VisibleText } from './HiddenChars';

const SCRAPER_NAMES: Record<string, string> = { firecrawl: 'Firecrawl', tavily: 'Tavily Extract', serper: 'Serper Scrape' };
const RERANKER_NAMES: Record<string, string> = { jina: 'Jina', cohere: 'Cohere' };
const FREE_TIER = new Set(['exa', 'tavily']);
const DATES = new Set(['h', 'd', 'w', 'm', 'y']);

interface Service { id: string; name: string; hasKey: boolean }

function services(value: unknown): Service[] {
  if (!Array.isArray(value)) return [];
  return value.flatMap((item) => {
    if (!item || typeof item !== 'object') return [];
    const service = item as Record<string, unknown>;
    return typeof service.id === 'string' && typeof service.name === 'string'
      ? [{ id: service.id, name: service.name, hasKey: service.hasKey === true }]
      : [];
  });
}

/**
 * What a web search approval sends where: the exact query, every service it may reach in the
 * order it reaches them, which of them use the user's key, and the options the model chose.
 */
export function WebSearchPreview({ proposal }: { proposal: Record<string, unknown> }) {
  const { t } = useTranslation('chat');
  const provider = String(proposal.provider ?? '');
  const fallback = typeof proposal.fallback === 'string' ? proposal.fallback : '';
  // A preview without its services list names only the provider and whether its key is used.
  const used = Array.isArray(proposal.services)
    ? services(proposal.services)
    : [{ id: String(proposal.providerId ?? ''), name: provider, hasKey: proposal.hasKey === true }];
  const keyed = used.filter(service => service.hasKey).map(service => service.name);
  // A provider with a shared free tier and no key of the user's: say the free tier is used.
  const keyless = used.filter(service => FREE_TIER.has(service.id) && !service.hasKey
    && (service.id === proposal.providerId || service.id === proposal.fallbackId));
  const scraper = String(proposal.scraper ?? '');
  const reranker = String(proposal.reranker ?? '');
  const date = typeof proposal.date === 'string' && DATES.has(proposal.date) ? proposal.date : '';
  const options = [
    date ? t(`native.webSearchDate.${date}`) : '',
    typeof proposal.country === 'string' && proposal.country ? t('native.webSearchCountry', { country: proposal.country.toUpperCase() }) : '',
    proposal.news === true ? t('native.webSearchAlsoNews') : '',
  ].filter(Boolean);
  return <>
    <p className="break-all font-mono" dir="ltr"><VisibleText text={String(proposal.query)} /></p>
    {options.length > 0 && <p>{options.join(' · ')}</p>}
    <p>{fallback
      ? t('native.webSearchWithFallback', { provider, fallback })
      : t('native.webSearchWith', { provider })}</p>
    {proposal.readsPages === true && <p>{SCRAPER_NAMES[scraper]
      ? t('native.webSearchReadsPagesWith', { service: SCRAPER_NAMES[scraper] })
      : t('native.webSearchReadsPages')}</p>}
    {RERANKER_NAMES[reranker] && <p>{t('native.webSearchRanksWith', { service: RERANKER_NAMES[reranker] })}</p>}
    {keyed.length > 0 && <p>{t('native.webSearchKeysUsed', { services: keyed.join(', ') })}</p>}
    {keyless.map(service => <p key={service.id}>{t('native.webSearchKeyless', { provider: service.name })}</p>)}
    <p className="text-state-warning-fg">{t('native.webSearchUntrusted')}</p>
  </>;
}
