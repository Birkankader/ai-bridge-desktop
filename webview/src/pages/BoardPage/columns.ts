import type {
  JiraBoardConfigurationAnswer,
  JiraIssue,
  JiraTransition,
} from '@/shared';

/**
 * One column of the board. With a Jira Software board chosen, its columns as the board's
 * configuration lists them, each holding a set of status ids; with none, one column per status
 * category (To Do, In Progress, Done), the grouping every Jira status has.
 */
export interface BoardColumn {
  id: string;
  /** The board's own column name; null for a category column, which the page names. */
  name: string | null;
  /** The status ids the column holds (a board column). */
  statusIds?: string[];
  /** The status category the column holds (no board). */
  category?: StatusCategory;
}

export type StatusCategory = 'new' | 'indeterminate' | 'done';

/** The id of the column for issues in a status no column of the board holds. */
export const OTHER_COLUMN = 'other';

const CATEGORIES: StatusCategory[] = ['new', 'indeterminate', 'done'];

/** The columns of the board: the configuration's, or the three status categories. */
export function columnsOf(configuration: JiraBoardConfigurationAnswer['configuration'] | null | undefined): BoardColumn[] {
  const columns = configuration?.columnConfig?.columns ?? [];
  // A board whose configuration names no columns is shown by category, so it is never empty.
  if (columns.length === 0) {
    return CATEGORIES.map(category => ({ id: `category:${category}`, name: null, category }));
  }
  return columns.map((column, index) => ({
    id: `column:${index}`,
    name: column.name,
    statusIds: (column.statuses ?? []).map(status => String(status.id)),
  }));
}

function holds(column: BoardColumn, statusId: string | undefined, category: string | undefined): boolean {
  if (column.statusIds) return statusId !== undefined && column.statusIds.includes(statusId);
  return column.category !== undefined && column.category === category;
}

/**
 * The issues of each column, in the order the search answered them. An issue whose status no
 * column holds goes to {@link OTHER_COLUMN}, so the board never hides an issue the search found;
 * Jira's own board leaves such an issue out.
 */
export function placeIssues(columns: BoardColumn[], issues: JiraIssue[]): Map<string, JiraIssue[]> {
  const placed = new Map<string, JiraIssue[]>(columns.map(column => [column.id, []]));
  for (const issue of issues) {
    const status = issue.fields?.status;
    const column = columns.find(each => holds(each, status?.id, status?.statusCategory?.key));
    const id = column?.id ?? OTHER_COLUMN;
    if (!placed.has(id)) placed.set(id, []);
    placed.get(id)!.push(issue);
  }
  return placed;
}

/** The column an issue is in, by its status. */
export function columnOf(columns: BoardColumn[], issue: JiraIssue): string {
  const status = issue.fields?.status;
  return columns.find(each => holds(each, status?.id, status?.statusCategory?.key))?.id ?? OTHER_COLUMN;
}

/**
 * The transitions that take an issue into [column]: those whose target status the column holds.
 * A transition to the status the issue is already in is left out, so dropping a card into its own
 * column does nothing.
 */
export function transitionsInto(column: BoardColumn, transitions: JiraTransition[], currentStatusId?: string): JiraTransition[] {
  return transitions.filter(transition => {
    const to = transition.to;
    if (!to) return false;
    if (currentStatusId !== undefined && String(to.id) === currentStatusId) return false;
    return holds(column, String(to.id), to.statusCategory?.key);
  });
}

/** The fields a transition's screen requires, by name. Jira refuses the transition without them. */
export function requiredFields(transition: JiraTransition): string[] {
  return Object.entries(transition.fields ?? {})
    .filter(([, field]) => field?.required === true)
    .map(([id, field]) => (typeof field.name === 'string' && field.name ? field.name : id));
}

/** The issue's page on the server. */
export function issueUrl(base: string, key: string): string {
  return `${base.replace(/\/+$/, '')}/browse/${encodeURIComponent(key)}`;
}
