import { useCallback, useEffect, useRef, useState } from 'react';
import { useApi } from '@/contexts/ApiContext';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useWorkspacesOrNull } from '@/contexts/WorkspacesContext';
import type { SessionMetaDto } from '@/dto';
import { MessageType, isInsideWorkingDir, isSameWorkingDir } from '@/shared';
import type { Environment } from './environments';

const PAGE_SIZE = 20;

/**
 * The chats of an environment this window is not in, loaded when it is opened.
 *
 * The environment the window IS in reads the session context instead: that list
 * carries the new chat that has not reached the disk yet. This one asks the same
 * question of the backend for somewhere else, and follows the same push.
 */
export function useEnvironmentSessions(environment: Environment, includeNested: boolean) {
  const api = useApi();
  const { subscribe, isConnected } = useBridgeContext();
  // The map of which chat is where decides this list: a chat moved or a workspace deleted changes it.
  const mapping = useWorkspacesOrNull()?.sessions;
  const { mainProject } = environment;
  const workspaceId = environment.workspace?.id ?? null;
  const nested = includeNested && !workspaceId;

  const [sessions, setSessions] = useState<SessionMetaDto[]>([]);
  const [isLoading, setIsLoading] = useState(true);
  const [loadFailed, setLoadFailed] = useState(false);
  const [nextOffset, setNextOffset] = useState<number | null>(null);
  // A later request wins: an answer for a list that has since been asked for again is dropped.
  const request = useRef(0);
  // A reload asks for as many chats as are shown, so a push does not cut a list the user opened further.
  const shown = useRef(PAGE_SIZE);
  useEffect(() => { shown.current = PAGE_SIZE; }, [mainProject, nested, workspaceId]);
  useEffect(() => { shown.current = Math.max(PAGE_SIZE, sessions.length); }, [sessions]);

  const load = useCallback(async () => {
    const ticket = ++request.current;
    try {
      const result = await api.sessions.index(mainProject, nested, { limit: shown.current }, workspaceId);
      if (ticket !== request.current) return;
      setLoadFailed(false);
      setSessions(result.sessions);
      setNextOffset(result.hasMore ? result.nextOffset : null);
    } catch (error) {
      console.error('[useEnvironmentSessions] Failed to load chats of', mainProject, error);
      if (ticket === request.current) setLoadFailed(true);
    } finally {
      if (ticket === request.current) setIsLoading(false);
    }
  }, [api, mainProject, nested, workspaceId]);

  useEffect(() => {
    if (isConnected) void load();
  }, [isConnected, load, mapping]);

  const loadMore = useCallback(async () => {
    if (nextOffset === null) return;
    const ticket = ++request.current;
    try {
      const result = await api.sessions.index(mainProject, nested, { offset: nextOffset, limit: PAGE_SIZE }, workspaceId);
      if (ticket !== request.current) return;
      setSessions((previous) => {
        const known = new Set(previous.map((session) => session.id));
        return [...previous, ...result.sessions.filter((session) => !known.has(session.id))];
      });
      setNextOffset(result.hasMore ? result.nextOffset : null);
    } catch (error) {
      console.error('[useEnvironmentSessions] Failed to load more chats of', mainProject, error);
    }
  }, [api, mainProject, nested, nextOffset, workspaceId]);

  // Everything that is left, in one request: an order other than the last activity needs the whole
  // list, as a search does.
  const loadAll = useCallback(async () => {
    if (nextOffset === null) return;
    const ticket = ++request.current;
    try {
      const result = await api.sessions.index(mainProject, nested, { offset: nextOffset }, workspaceId);
      if (ticket !== request.current) return;
      setSessions((previous) => {
        const known = new Set(previous.map((session) => session.id));
        return [...previous, ...result.sessions.filter((session) => !known.has(session.id))];
      });
      setNextOffset(null);
    } catch (error) {
      console.error('[useEnvironmentSessions] Failed to load all chats of', mainProject, error);
    }
  }, [api, mainProject, nested, nextOffset, workspaceId]);

  useEffect(() => subscribe(MessageType.SESSIONS_UPDATED, (message) => {
    const { action, session } = message.payload as {
      action: string;
      session?: { sessionId: string; title?: string; sessionDir?: string };
    };
    if (!session?.sessionId) return;
    if (action === 'rename' && session.title) {
      setSessions((previous) => previous.map((row) => (row.id === session.sessionId
        ? Object.assign(Object.create(Object.getPrototypeOf(row)), row, { title: session.title }) as SessionMetaDto
        : row)));
    } else if (action === 'delete') {
      setSessions((previous) => previous.filter((row) => row.id !== session.sessionId));
    } else if (action === 'upsert') {
      const dir = session.sessionDir;
      const covered = !dir || isSameWorkingDir(dir, mainProject) || (nested && isInsideWorkingDir(dir, mainProject));
      if (covered) void load();
    }
  }), [subscribe, load, mainProject, nested]);

  const dirOf = useCallback((session: SessionMetaDto) => session.sessionDir ?? mainProject, [mainProject]);

  const rename = useCallback(async (session: SessionMetaDto, title: string) => {
    await api.sessions.rename(session.id, title, dirOf(session));
    setSessions((previous) => previous.map((row) => (row.id === session.id
      ? Object.assign(Object.create(Object.getPrototypeOf(row)), row, { title }) as SessionMetaDto
      : row)));
  }, [api, dirOf]);

  const remove = useCallback(async (session: SessionMetaDto) => {
    await api.sessions.destroy(session.id, dirOf(session));
    setSessions((previous) => previous.filter((row) => row.id !== session.id));
  }, [api, dirOf]);

  return { sessions, isLoading, loadFailed, hasMore: nextOffset !== null, loadMore, loadAll, rename, remove };
}
