import type { InfiniteData } from '@tanstack/react-query';
import type { AtlassianJiraServer, JiraBoardConfigurationAnswer, JiraIssuesAnswer } from '@/shared';

/**
 * The Board's last answers from Jira (its issues and the board's columns), kept in this browser
 * so a Board opened again (or after a restart) draws what it showed last time at once, while the
 * same requests run behind it and replace them when they come. The connections are not kept: they
 * are the core's own file and come at once, and the view they name decides which issues may be
 * drawn. Nothing here is ever sent anywhere; a cache that cannot be read or written only means the
 * Board waits for Jira as it did before.
 */
const STORAGE_KEY = 'aibridge:boardCache';
/** Jira's first pages only: enough to fill the screen, small enough for the storage. */
const MAX_PAGES = 2;

interface Stored {
  version: 1;
  issues?: { view: string; pages: JiraIssuesAnswer[]; pageParams: unknown[] };
  configurations?: Record<string, JiraBoardConfigurationAnswer>;
}

function read(): Stored {
  try {
    const parsed = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? 'null') as Stored | null;
    return parsed && parsed.version === 1 ? parsed : { version: 1 };
  } catch {
    return { version: 1 };
  }
}

function write(change: (stored: Stored) => Stored): void {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(change(read())));
  } catch {
    // Full or blocked storage: the issues are the large part, so try once without them.
    try {
      const { issues: _dropped, ...rest } = change(read());
      localStorage.setItem(STORAGE_KEY, JSON.stringify(rest));
    } catch {
      /* The Board works without it. */
    }
  }
}

/**
 * Which issues a Jira connection asks for: the server and everything of the saved view that
 * changes the search. Issues kept under another view are never drawn under this one.
 */
export function issuesViewOf(jira: AtlassianJiraServer | undefined): string | null {
  if (!jira?.url) return null;
  return JSON.stringify([jira.url, jira.jql ?? null, jira.boardId ?? null, jira.issueSource ?? 'query', jira.sprintId ?? null, jira.onlyMine ?? false]);
}

export function rememberedIssues(view: string | null): InfiniteData<JiraIssuesAnswer, unknown> | undefined {
  if (!view) return undefined;
  const issues = read().issues;
  return issues && issues.view === view && issues.pages.length > 0
    ? { pages: issues.pages, pageParams: issues.pageParams }
    : undefined;
}

export function rememberIssues(view: string, data: InfiniteData<JiraIssuesAnswer, unknown>): void {
  write((stored) => ({
    ...stored,
    issues: { view, pages: data.pages.slice(0, MAX_PAGES), pageParams: data.pageParams.slice(0, MAX_PAGES) },
  }));
}

/** The view changed: the issues kept for the old one are not the new one's. */
export function forgetIssues(): void {
  write(({ issues: _dropped, ...rest }) => rest);
}

export function rememberedConfiguration(boardId: number | null): JiraBoardConfigurationAnswer | undefined {
  return boardId === null ? undefined : read().configurations?.[String(boardId)];
}

export function rememberConfiguration(boardId: number, answer: JiraBoardConfigurationAnswer): void {
  // Only the board on screen is kept: another board's columns are asked for when it is chosen.
  write((stored) => ({ ...stored, configurations: { [String(boardId)]: answer } }));
}
