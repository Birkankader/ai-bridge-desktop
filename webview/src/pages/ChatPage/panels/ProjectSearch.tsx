import { useEffect, useRef, useState, type ReactNode } from 'react';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { MessageType } from '@/shared';
import { useTranslation } from '@/i18n';

/** Typing pauses this long before a search starts. */
const DEBOUNCE_MS = 250;

interface Match {
  path: string;
  line: number;
  column: number;
  snippet: string;
}

interface SearchAnswer {
  status?: string;
  error?: string;
  matches?: Match[];
  truncated?: boolean;
  timedOut?: boolean;
  skippedLarge?: number;
}

/**
 * The search box over the file tree. While it holds text the results take the tree's place, so
 * clearing it brings the tree back as it was. A newer query cancels the one running in the core.
 */
export function ProjectSearch({
  workingDir,
  onOpen,
  children,
}: {
  workingDir: string | null;
  onOpen: (path: string, line: number) => void;
  children: ReactNode;
}) {
  const { t } = useTranslation('chat');
  const { send } = useBridgeContext();
  const [query, setQuery] = useState('');
  const [regex, setRegex] = useState(false);
  const [answer, setAnswer] = useState<SearchAnswer | null>(null);
  const [searching, setSearching] = useState(false);
  const generation = useRef(0);
  const running = useRef(false);

  // Another project's results would open files this one does not have.
  useEffect(() => {
    setQuery('');
  }, [workingDir]);

  useEffect(() => {
    const current = ++generation.current;
    if (!workingDir || !query) {
      setAnswer(null);
      setSearching(false);
      // An empty query asks for nothing and cancels what is running.
      if (workingDir && running.current) void send(MessageType.SEARCH_PROJECT_CONTENT, { workingDir, query: '' }).catch(() => undefined);
      running.current = false;
      return;
    }
    setSearching(true);
    const timer = setTimeout(() => {
      running.current = true;
      void send<SearchAnswer>(MessageType.SEARCH_PROJECT_CONTENT, { workingDir, query, regex })
        .then((result) => {
          if (current !== generation.current || result?.status === 'cancelled') return;
          running.current = false;
          setAnswer(result ?? {});
          setSearching(false);
        })
        .catch((error: unknown) => {
          if (current !== generation.current) return;
          running.current = false;
          setAnswer({ status: 'error', error: error instanceof Error ? error.message : String(error) });
          setSearching(false);
        });
    }, DEBOUNCE_MS);
    return () => clearTimeout(timer);
  }, [query, regex, send, workingDir]);

  const matches = answer?.status === 'ok' ? answer.matches ?? [] : [];

  return (
    <>
      <div className="flex shrink-0 items-center gap-1 border-b border-border-subtle p-1">
        <input
          type="search"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === 'Escape' && query) {
              event.stopPropagation();
              setQuery('');
            }
          }}
          placeholder={t('files.searchPlaceholder')}
          aria-label={t('files.searchPlaceholder')}
          disabled={!workingDir}
          className="min-w-0 flex-1 rounded-sm bg-transparent px-1.5 py-0.5 text-[0.8461rem] text-text-primary outline-none placeholder:text-text-secondary focus-visible:outline focus-visible:outline-1 focus-visible:outline-border-focus"
        />
        <button
          type="button"
          aria-pressed={regex}
          aria-label={t('files.searchRegex')}
          title={t('files.searchRegex')}
          onClick={() => setRegex((current) => !current)}
          className={`shrink-0 rounded-sm px-1.5 py-0.5 font-mono text-[0.8461rem] hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus ${
            regex ? 'bg-surface-hover text-text-primary' : 'text-text-tertiary'
          }`}
        >
          .*
        </button>
      </div>
      {!query ? children : (
        <div className="workbench-panel-scroll min-h-0 flex-1 overflow-auto py-1">
          {answer?.status === 'error' && (
            <p role="alert" className="px-2 py-1 text-[0.8461rem] text-state-error-fg">{answer.error}</p>
          )}
          {searching && <p role="status" className="px-2 py-1 text-[0.8461rem] text-text-secondary">{t('files.searching')}</p>}
          {!searching && answer?.status === 'ok' && matches.length === 0 && (
            <p role="status" className="px-2 py-1 text-[0.8461rem] text-text-secondary">{t('files.searchEmpty')}</p>
          )}
          {!searching && answer?.truncated && <Notice text={t('files.searchTruncated', { count: matches.length })} />}
          {!searching && answer?.timedOut && <Notice text={t('files.searchTimedOut')} />}
          {!searching && !!answer?.skippedLarge && <Notice text={t('files.searchSkippedLarge', { count: answer.skippedLarge })} />}
          {matches.map((match) => (
            <button
              key={`${match.path}:${match.line}:${match.column}`}
              type="button"
              onClick={() => onOpen(match.path, match.line)}
              title={`${match.path}:${match.line}`}
              className="block w-full px-2 py-0.5 text-start text-[0.8461rem] hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
            >
              <span className="block truncate font-mono text-text-secondary" dir="ltr">{match.path}:{match.line}</span>
              <span className="block truncate whitespace-pre font-mono text-text-tertiary" dir="ltr">{match.snippet}</span>
            </button>
          ))}
        </div>
      )}
    </>
  );
}

function Notice({ text }: { text: string }) {
  return <p role="status" className="px-2 py-1 text-[0.8461rem] text-state-warning-fg">{text}</p>;
}
