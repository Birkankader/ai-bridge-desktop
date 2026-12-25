import { useCallback, useState, type ReactNode } from 'react';
import { useTranslation } from '@/i18n';
import type { ConversationSearchResult } from '@/shared';
import type { Environment } from './environments';
import { RailTextMatches } from './RailTextMatches';
import type { RailContentSearch } from './useRailContentSearch';

/** What one project's list is given: whom to tell which chats it has, and the row that is the Tab stop until the keyboard moves. */
export interface SearchedList {
  onListed: (sessionIds: readonly string[]) => void;
  firstId: string | null;
}

interface Props {
  environments: readonly Environment[];
  /** The chats of one project whose title answers, or nothing. */
  renderChats: (environment: Environment, list: SearchedList) => ReactNode;
  /** The pinned chats that answer: the group above lists them. */
  pinnedIds: ReadonlySet<string>;
  matches: readonly ConversationSearchResult[];
  /** The search inside the chats still reads. */
  reading: boolean;
  more: RailContentSearch['more'];
  onMore: () => void;
  projectOf: (match: ConversationSearchResult) => string;
  onOpenMatch: (match: ConversationSearchResult) => void;
  /** The list of the matches goes away with the focus in it. */
  onLost: () => void;
}

function ProjectChats({ environment, renderChats, note, firstId }: Pick<Props, 'renderChats'> & {
  environment: Environment;
  note: (key: string, sessionIds: readonly string[]) => void;
  firstId: string | null;
}) {
  const { key } = environment;
  const onListed = useCallback((sessionIds: readonly string[]) => note(key, sessionIds), [note, key]);
  return <>{renderChats(environment, { onListed, firstId })}</>;
}

/**
 * The rail's search of every project: the chats whose title answers, under the name of their
 * project, then the ones that only say the words inside. A project with neither is not drawn.
 */
export function RailSearchAll({ environments, renderChats, pinnedIds, matches, reading, more, onMore, projectOf, onOpenMatch, onLost }: Props) {
  const { t } = useTranslation('shell');
  // Each project's list asks the core for its own chats, so each says which of them it has.
  const [listed, setListed] = useState<ReadonlyMap<string, readonly string[]>>(new Map());
  const note = useCallback((key: string, sessionIds: readonly string[]) => {
    setListed((previous) => new Map(previous).set(key, sessionIds));
  }, []);
  const byTitle = environments.flatMap(({ key }) => listed.get(key) ?? []);
  const inside = matches.filter(({ sessionId }) => !byTitle.includes(sessionId) && !pinnedIds.has(sessionId));
  const busy = reading || environments.some(({ key }) => !listed.has(key));

  return (
    <>
      {environments.map((environment) => (
        <ProjectChats key={environment.key} environment={environment} renderChats={renderChats} note={note} firstId={byTitle[0] ?? null} />
      ))}
      {inside.length > 0 || busy || more !== 'none'
        ? <RailTextMatches matches={inside} reading={busy} more={more} onMore={onMore} projectOf={projectOf} onOpen={onOpenMatch} onLost={onLost} />
        : byTitle.length === 0 && pinnedIds.size === 0 && (
          <p role="status" className="px-2.5 py-1.5 text-body text-text-tertiary">{t('rail.noMatchesAnywhere')}</p>
        )}
    </>
  );
}
