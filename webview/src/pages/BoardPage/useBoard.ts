import { useEffect, useRef } from 'react';
import { useInfiniteQuery, useQuery, useQueryClient } from '@tanstack/react-query';
import { useBridge } from '@/hooks/useBridge';
import {
  MessageType,
  type AtlassianConnections,
  type AtlassianJiraServer,
  type JiraBoardConfigurationAnswer,
  type JiraBoardsAnswer,
  type JiraIssue,
  type JiraIssueAnswer,
  type JiraIssueSource,
  type JiraIssuesAnswer,
  type JiraTransitionsAnswer,
  type JiraWorklogCreated,
  type JiraWorklogsAnswer,
} from '@/shared';
import { ATLASSIAN_QUERY_KEY, useAtlassianConnections } from '@/hooks/useAtlassianConnections';
import {
  forgetIssues,
  issuesViewOf,
  rememberConfiguration,
  rememberedConfiguration,
  rememberedIssues,
  rememberIssues,
} from './boardCache';

export { useAtlassianConnections };

export const ISSUES_QUERY_KEY = [MessageType.GET_JIRA_ISSUES];

/**
 * The board's issues, a page of Jira's search at a time, with the JQL that ran. The issues the
 * same view showed last time are drawn at once while Jira is asked again, and Jira's answer
 * replaces them when it comes.
 */
export function useBoardIssues(enabled: boolean, jira?: AtlassianJiraServer) {
  const { send, isConnected } = useBridge();
  const view = issuesViewOf(jira);
  // The view the answer on hand was asked under, so it is kept under that one and no other.
  const askedView = useRef<string | null>(null);
  const query = useInfiniteQuery({
    queryKey: ISSUES_QUERY_KEY,
    enabled: isConnected && enabled,
    initialPageParam: 0,
    queryFn: ({ pageParam }) => {
      if (pageParam === 0) askedView.current = view;
      return send<JiraIssuesAnswer>(MessageType.GET_JIRA_ISSUES, { startAt: pageParam });
    },
    getNextPageParam: (last) => {
      const { startAt, issues, total } = last.search;
      const next = startAt + issues.length;
      return issues.length > 0 && next < total ? next : undefined;
    },
    placeholderData: () => rememberedIssues(view),
    // Issues change on the server; a board left open is asked again when it comes back.
    staleTime: 30_000,
    // Kept for the whole session: coming back to the Board draws them while they are asked again.
    gcTime: Infinity,
  });
  const fresh = query.isPlaceholderData ? undefined : query.data;
  useEffect(() => {
    if (fresh && askedView.current) rememberIssues(askedView.current, fresh);
  }, [fresh]);
  return query;
}

/** Every issue of every page so far, once each (a page can repeat an issue that moved). */
export function issuesOf(pages: JiraIssuesAnswer[] | undefined): JiraIssue[] {
  const seen = new Set<string>();
  const out: JiraIssue[] = [];
  for (const page of pages ?? []) {
    for (const issue of page.search?.issues ?? []) {
      if (seen.has(issue.key)) continue;
      seen.add(issue.key);
      out.push(issue);
    }
  }
  return out;
}

/** The chosen board's configuration: its columns. */
export function useBoardConfiguration(boardId: number | null) {
  const { send, isConnected } = useBridge();
  const query = useQuery({
    queryKey: [MessageType.GET_JIRA_BOARD_CONFIGURATION, boardId],
    enabled: isConnected && boardId !== null,
    queryFn: () => send<JiraBoardConfigurationAnswer>(MessageType.GET_JIRA_BOARD_CONFIGURATION, { boardId }),
    placeholderData: () => rememberedConfiguration(boardId),
    staleTime: 5 * 60_000,
    gcTime: Infinity,
  });
  const fresh = query.isPlaceholderData ? undefined : query.data;
  useEffect(() => {
    if (fresh && boardId !== null) rememberConfiguration(boardId, fresh);
  }, [fresh, boardId]);
  return query;
}

/** How many pages of boards are asked for at most: 40 pages of 50, 2,000 boards. */
export const MAX_BOARD_PAGES = 40;

type SendBoards = (type: MessageType, payload: Record<string, unknown>) => Promise<JiraBoardsAnswer>;

/**
 * Every Jira Software board the user can see, narrowed by name when one is typed. Jira gives 50
 * a page, so the pages are asked for one after another until Jira says the last one came (`isLast`,
 * else `total`), a page is empty, or {@link MAX_BOARD_PAGES} were read; each board stays as Jira
 * sent it. `isLast` of the answer is false only when the pages ran out before the boards did.
 */
export async function loadAllBoards(send: SendBoards, name: string): Promise<JiraBoardsAnswer> {
  const values: JiraBoardsAnswer['boards']['values'] = [];
  let startAt = 0;
  for (let page = 0; page < MAX_BOARD_PAGES; page += 1) {
    const answer = await send(MessageType.GET_JIRA_BOARDS, name ? { name, startAt } : { startAt });
    const boards = answer?.boards;
    const got = boards?.values ?? [];
    values.push(...got);
    const done = got.length === 0
      || boards?.isLast === true
      || (boards?.isLast === undefined && (boards?.total === undefined || startAt + got.length >= boards.total));
    if (done) return { boards: { values, startAt: 0, total: values.length, isLast: true } };
    startAt += got.length;
  }
  return { boards: { values, startAt: 0, isLast: false } };
}

/** Every Jira Software board the user can see (see {@link loadAllBoards}). */
export function useBoards(enabled: boolean, name: string) {
  const { send, isConnected } = useBridge();
  return useQuery({
    queryKey: [MessageType.GET_JIRA_BOARDS, name],
    enabled: isConnected && enabled,
    queryFn: () => loadAllBoards((type, payload) => send<JiraBoardsAnswer>(type, payload), name),
    staleTime: 5 * 60_000,
  });
}

/** The requests of the board that change something, each keeping the cached answers right. */
export function useBoardActions() {
  const { send } = useBridge();
  const client = useQueryClient();
  return {
    /**
     * Save the JQL, the board, where the issues come from, the sprint or whether only the user's
     * own issues of the board are shown. The issues are asked
     * for again from nothing, so the cards of the old view are never shown under the new one.
     */
    async updateView(changes: { jql?: string | null; boardId?: number | null; issueSource?: JiraIssueSource; sprintId?: number | null; onlyMine?: boolean }) {
      const connections = await send<AtlassianConnections>(MessageType.UPDATE_JIRA_BOARD_VIEW, changes);
      client.setQueryData(ATLASSIAN_QUERY_KEY, connections);
      forgetIssues();
      await client.resetQueries({ queryKey: ISSUES_QUERY_KEY });
      return connections;
    },
    /** Save a JQL under a name. A name that exists (whatever its case) gets the new JQL. */
    async createQuery(name: string, jql: string) {
      const connections = await send<AtlassianConnections>(MessageType.CREATE_JIRA_QUERY, { name, jql });
      client.setQueryData(ATLASSIAN_QUERY_KEY, connections);
      return connections;
    },
    /** Forget one saved query. The board's own JQL stays as it is. */
    async deleteQuery(id: string) {
      const connections = await send<AtlassianConnections>(MessageType.DELETE_JIRA_QUERY, { id });
      client.setQueryData(ATLASSIAN_QUERY_KEY, connections);
      return connections;
    },
    transitions(key: string) {
      return send<JiraTransitionsAnswer>(MessageType.GET_JIRA_TRANSITIONS, { key })
        .then(answer => answer.transitions?.transitions ?? []);
    },
    /** Make a transition, then search again: the issue's new status is the server's to say. */
    async transition(key: string, transitionId: string) {
      await send(MessageType.TRANSITION_JIRA_ISSUE, { key, transitionId });
      await client.invalidateQueries({ queryKey: ISSUES_QUERY_KEY });
      await client.invalidateQueries({ queryKey: [MessageType.GET_JIRA_ISSUE, key] });
    },
    refresh() {
      return client.invalidateQueries({ queryKey: ISSUES_QUERY_KEY });
    },
    /**
     * Add the worklog the user wrote to the issue in Jira, then read the issue's worklogs and time
     * tracking again: what Jira made of it is Jira's to say.
     */
    async logWork(key: string, worklog: { timeSpent: string; date: string; comment: string }) {
      const answer = await send<JiraWorklogCreated>(MessageType.CREATE_JIRA_WORKLOG, { key, ...worklog });
      client.setQueryData([MessageType.GET_JIRA_WORKLOG_DRAFTS], answer.worklogs ?? []);
      await Promise.all([
        client.invalidateQueries({ queryKey: [MessageType.GET_JIRA_WORKLOGS, key] }),
        client.invalidateQueries({ queryKey: [MessageType.GET_JIRA_ISSUE, key] }),
      ]);
      return answer.worklog;
    },
  };
}

/** Every worklog of one issue, as Jira sent them. */
export function useWorklogs(key: string | null) {
  const { send, isConnected } = useBridge();
  return useQuery({
    queryKey: [MessageType.GET_JIRA_WORKLOGS, key],
    enabled: isConnected && key !== null,
    queryFn: () => send<JiraWorklogsAnswer>(MessageType.GET_JIRA_WORKLOGS, { key }),
  });
}

/** One issue in full, for the detail: Jira's issue, the suggested branch and its started work. */
export function useIssue(key: string | null) {
  const { send, isConnected } = useBridge();
  return useQuery({
    queryKey: [MessageType.GET_JIRA_ISSUE, key],
    enabled: isConnected && key !== null,
    queryFn: () => send<JiraIssueAnswer>(MessageType.GET_JIRA_ISSUE, { key }),
  });
}
