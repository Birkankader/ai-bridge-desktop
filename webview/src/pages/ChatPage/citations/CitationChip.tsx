import { Tooltip } from '@/components/Tooltip';
import { sourceHost, type Citation } from './citations';
import { useWebSearchSource } from './WebSearchSourcesContext';

/**
 * A cited web source inside a reply: a small chip naming its site, which opens the page through
 * the ordinary external link path. Hovering shows the title, the snippet the model read, the site
 * and the date. An anchor that names no search result of this chat draws nothing.
 */
export function CitationChip({ citation }: { citation: Citation }) {
  const source = useWebSearchSource(citation);
  if (!source) return null;
  const host = sourceHost(source.url);
  const card = (
    <span className="block max-w-[22rem] space-y-1 whitespace-normal break-words py-0.5">
      <span className="block font-semibold">{source.title || host}</span>
      {source.content && <span className="line-clamp-4 block text-text-secondary">{source.content}</span>}
      <span className="block text-text-tertiary" dir="ltr">
        {[source.attribution || host, source.published].filter(Boolean).join(' · ')}
      </span>
    </span>
  );
  return (
    <Tooltip content={card} interactive>
      <a
        href={source.url}
        target="_blank"
        rel="noreferrer"
        data-citation={`${citation.kind}${citation.index}`}
        aria-label={source.title ? `${source.title} (${host})` : host}
        className="mx-0.5 inline-flex max-w-[12rem] items-center rounded-full border border-border-default bg-surface-hover px-1.5 align-baseline text-[0.75em] font-medium leading-[1.5] text-text-secondary no-underline hover:bg-surface-overlay hover:text-text-primary"
      >
        <span className="truncate" dir="ltr">{host}</span>
      </a>
    </Tooltip>
  );
}
