import { useInfiniteQuery, useQuery, useQueryClient } from '@tanstack/react-query';
import { useBridge } from '@/hooks/useBridge';
import {
  MessageType,
  type AtlassianConnections,
  type JiraBoardConfigurationAnswer,
  type JiraBoardsAnswer,
  type JiraIssue,
  type JiraIssueAnswer,
  type JiraIssueSource,
  type JiraIssuesAnswer,
  type JiraTransitionsAnswer,
} from '@/shared';
import { ATLASSIAN_QUERY_KEY, useAtlassianConnections } from '@/hooks/useAtlassianConnections';

export { useAtlassianConnections };

export const ISSUES_QUERY_KEY = [MessageType.GET_JIRA_ISSUES];

/** The board's issues, a page of Jira's search at a time, with the JQL that ran. */
export function useBoardIssues(enabled: boolean) {
  const { send, isConnected } = useBridge();
  return useInfiniteQuery({
    queryKey: ISSUES_QUERY_KEY,
    enabled: isConnected && enabled,
    initialPageParam: 0,
    queryFn: ({ pageParam }) => send<JiraIssuesAnswer>(MessageType.GET_JIRA_ISSUES, { startAt: pageParam }),
    getNextPageParam: (last) => {
      const { startAt, issues, total } = last.search;
      const next = startAt + issues.length;
      return issues.length > 0 && next < total ? next : undefined;
    },
    // Issues change on the server; a board left open is asked again when it comes back.
    staleTime: 30_000,
  });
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
  return useQuery({
    queryKey: [MessageType.GET_JIRA_BOARD_CONFIGURATION, boardId],
    enabled: isConnected && boardId !== null,
    queryFn: () => send<JiraBoardConfigurationAnswer>(MessageType.GET_JIRA_BOARD_CONFIGURATION, { boardId }),
    staleTime: 5 * 60_000,
  });
}

/** The Jira Software boards the user can see, narrowed by name when one is typed. */
export function useBoards(enabled: boolean, name: string) {
  const { send, isConnected } = useBridge();
  return useQuery({
    queryKey: [MessageType.GET_JIRA_BOARDS, name],
    enabled: isConnected && enabled,
    queryFn: () => send<JiraBoardsAnswer>(MessageType.GET_JIRA_BOARDS, name ? { name } : {}),
    staleTime: 5 * 60_000,
  });
}

/** The requests of the board that change something, each keeping the cached answers right. */
export function useBoardActions() {
  const { send } = useBridge();
  const client = useQueryClient();
  return {
    /**
     * Save the JQL, the board, where the issues come from or the sprint. The issues are asked
     * for again from nothing, so the cards of the old view are never shown under the new one.
     */
    async updateView(changes: { jql?: string | null; boardId?: number | null; issueSource?: JiraIssueSource; sprintId?: number | null }) {
      const connections = await send<AtlassianConnections>(MessageType.UPDATE_JIRA_BOARD_VIEW, changes);
      client.setQueryData(ATLASSIAN_QUERY_KEY, connections);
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
  };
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
