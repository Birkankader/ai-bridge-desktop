import { useTranslation } from '@/i18n';

type Hit = Record<string, unknown>;

function hits(value: unknown): Hit[] {
  return Array.isArray(value)
    ? value.filter((hit): hit is Hit => !!hit && typeof hit === 'object' && typeof (hit as Hit).url === 'string' && (hit as Hit).url !== '')
    : [];
}

function HitList({ items }: { items: Hit[] }) {
  return (
    <ul className="m-0 list-none space-y-1 p-0">
      {items.map((hit) => {
        const url = String(hit.url);
        let host = url;
        try { host = new URL(url).host || url; } catch { /* the raw URL is the host then */ }
        return (
          <li key={url} className="flex min-w-0 items-baseline gap-2">
            <a
              href={url}
              target="_blank"
              rel="noopener noreferrer"
              className="min-w-0 truncate text-text-primary hover:underline"
            >
              {typeof hit.title === 'string' && hit.title !== '' ? hit.title : url}
            </a>
            <span className="shrink-0 text-[0.9615rem] text-text-tertiary" dir="ltr">{host}</span>
          </li>
        );
      })}
    </ul>
  );
}

/** Whether a web search result has anything to list: a source or a note. */
export function hasWebSearchResult(result: unknown): boolean {
  if (!result || typeof result !== 'object') return false;
  const value = result as Record<string, unknown>;
  return hits(value.results).length > 0 || hits(value.newsResults).length > 0
    || (Array.isArray(value.notes) && value.notes.length > 0);
}

/**
 * A search's outcome: where the results came from and how many pages were read, any notes (a
 * fallback, a reader or ranker that failed), then the sources as title + host, the news after
 * the web results. Each opens through the ordinary external link path, and nothing opens by itself.
 */
export function WebSearchResult({ result }: { result: Record<string, unknown> }) {
  const { t } = useTranslation('chat');
  const web = hits(result.results);
  const news = hits(result.newsResults);
  const notes = Array.isArray(result.notes) ? result.notes.filter((note): note is string => typeof note === 'string') : [];
  const provider = typeof result.providerName === 'string' ? result.providerName : '';
  return (
    <div className="space-y-1">
      {provider && <p className="m-0 text-[0.9615rem] text-text-secondary">
        {t('native.webSearchOutcome', { provider, count: Number(result.pagesRead ?? 0) })}
      </p>}
      {notes.map((note, index) => <p key={index} className="m-0 text-[0.9615rem] text-state-warning-fg">{note}</p>)}
      {web.length > 0 && <HitList items={web} />}
      {news.length > 0 && <>
        <p className="m-0 pt-1 text-[0.9615rem] font-semibold text-text-secondary">{t('native.webSearchNewsResults')}</p>
        <HitList items={news} />
      </>}
    </div>
  );
}
