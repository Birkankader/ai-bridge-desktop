/**
 * The Jira, Bitbucket and Confluence Data Center connections, as the core's `atlassian` module answers them.
 * A token is never sent to the webview; `hasToken` says whether one is stored.
 */

export type AtlassianProduct = 'jira' | 'bitbucket' | 'confluence';

export interface AtlassianServer {
  /** The saved address with its context path and no trailing slash, or null. */
  url: string | null;
  hasToken: boolean;
  /**
   * A token is stored, for another server than the address the office's server gave since: it is not
   * sent there, and the user has to enter one again. Absent otherwise.
   */
  tokenForAnotherServer?: boolean;
}

/**
 * Where the board's issues come from. `query`: what the JQL finds. `board`: the chosen board's
 * own issues: its active sprint's when it has one, else every issue of the board.
 */
export type JiraIssueSource = 'query' | 'board';

/** A JQL the user saved under a name, to come back to. */
export interface JiraSavedQuery {
  id: string;
  name: string;
  jql: string;
}

/** The Jira entry carries the board's saved view too. */
export interface AtlassianJiraServer extends AtlassianServer {
  /**
   * The board's own JQL. In the `query` source null means the default (my open issues); in the
   * `board` source it narrows the board's issues and null means no narrowing.
   */
  jql: string | null;
  /** The Jira Software board whose columns the board uses; null groups by status category. */
  boardId: number | null;
  /** Where the issues come from. `board` only while a board is chosen; left out means `query`. */
  issueSource?: JiraIssueSource;
  /** The sprint the user picked among the board's active sprints; null means the first one. */
  sprintId?: number | null;
  /** In the `board` source, only the issues assigned to the user. Kept when the board changes. */
  onlyMine?: boolean;
  /** The saved queries, in the order they were saved. */
  queries?: JiraSavedQuery[];
}

/** The Bitbucket entry carries the user's choice about reviews the app starts by itself. */
export interface AtlassianBitbucketServer extends AtlassianServer {
  /** The app reviews the listed pull requests by itself. On unless the user turned it off. */
  autoReview?: boolean;
}

export interface AtlassianConnections {
  jira: AtlassianJiraServer;
  bitbucket: AtlassianBitbucketServer;
  /** Where a release's changelog goes. */
  confluence: AtlassianServer;
  tokenLocation: 'windows_credential_manager' | 'file_private' | 'unknown';
  /** `atlassian.json` could not be read; nothing is connected until an address is saved. */
  notice?: string | null;
}

/**
 * TEST_ATLASSIAN_CONNECTION's answer. `server` and `user` are the server's own JSON as it came:
 * Jira's `serverInfo` and `myself`, Bitbucket's `application-properties` and the token's user.
 */
export interface AtlassianTest {
  product: AtlassianProduct;
  status: 'ok';
  server: Record<string, unknown> | null;
  user: Record<string, unknown> | null;
  /** Bitbucket only: the user name the server gave for the token. */
  userName?: string | null;
}

/** The repository of a folder, from its git remotes. */
export interface BitbucketRepositoryRef {
  projectKey: string;
  slug: string;
  /** The remote it was found on (`origin` first). */
  remote: string;
}

export interface BitbucketRepositoryAnswer {
  repository: BitbucketRepositoryRef | null;
  /** The server's repository JSON as it came, when the token could read it. */
  api?: Record<string, unknown>;
  /** Why the server could not be asked about it. */
  error?: string;
}

/*
 * Jira's own JSON, as `/rest/api/2` and `/rest/agile/1.0` answer it. Only the fields the board
 * reads are typed; every other field is still there.
 */

export interface JiraStatus {
  id: string;
  name: string;
  statusCategory?: { id?: number; key: string; name?: string; colorName?: string };
}

export interface JiraUser {
  name?: string;
  key?: string;
  displayName?: string;
  emailAddress?: string;
}

export interface JiraComment {
  id: string;
  author?: JiraUser;
  body?: string;
  created?: string;
  updated?: string;
}

export interface JiraIssueFields {
  summary?: string;
  status?: JiraStatus;
  issuetype?: { id?: string; name?: string; iconUrl?: string; subtask?: boolean };
  priority?: { id?: string; name?: string; iconUrl?: string } | null;
  assignee?: JiraUser | null;
  reporter?: JiraUser | null;
  project?: { id?: string; key?: string; name?: string };
  labels?: string[];
  created?: string;
  updated?: string;
  /** Wiki markup as the user typed it. Shown as plain text, never as HTML. */
  description?: string | null;
  comment?: { comments?: JiraComment[]; total?: number };
  /** Present when time tracking is on and the field is on the issue's screen. */
  timetracking?: JiraTimeTracking;
  [field: string]: unknown;
}

/** An issue's time tracking, in Jira's duration text and in seconds. */
export interface JiraTimeTracking {
  originalEstimate?: string;
  remainingEstimate?: string;
  timeSpent?: string;
  originalEstimateSeconds?: number;
  remainingEstimateSeconds?: number;
  timeSpentSeconds?: number;
  [field: string]: unknown;
}

/** One worklog of an issue, as `/rest/api/2/issue/{key}/worklog` answers it. */
export interface JiraWorklog {
  id: string;
  author?: JiraUser;
  updateAuthor?: JiraUser;
  comment?: string;
  created?: string;
  updated?: string;
  /** When the work started, as Jira wrote it (`2026-11-16T12:00:00.000+0000`). */
  started?: string;
  timeSpent?: string;
  timeSpentSeconds?: number;
  [field: string]: unknown;
}

/** GET_JIRA_WORKLOGS: Jira's answer as it came, oldest first. */
export interface JiraWorklogsAnswer {
  worklogs: { startAt?: number; maxResults?: number; total?: number; worklogs?: JiraWorklog[]; [field: string]: unknown };
}

/** CREATE_JIRA_WORKLOG: the worklog Jira made, and the proposals of chats still waiting. */
export interface JiraWorklogCreated {
  status: 'ok';
  worklog: JiraWorklog;
  worklogs: unknown[];
}

export interface JiraIssue {
  id: string;
  key: string;
  self?: string;
  fields: JiraIssueFields;
  renderedFields?: Record<string, unknown>;
  [field: string]: unknown;
}

export interface JiraSearch {
  startAt: number;
  maxResults: number;
  total: number;
  issues: JiraIssue[];
  [field: string]: unknown;
}

/** A pull request opened for an issue's branch, as `atlassian-work.json` keeps it. */
export interface JiraWorkPullRequest {
  projectKey: string;
  slug: string;
  id: number;
  url?: string | null;
}

/** What the user started from an issue: the folder, the branch, and the pull request once opened. */
export interface JiraWork {
  /** The folder, or the main folder of the environment the work was started in. */
  workingDir: string;
  branch?: string;
  /** The environment of several folders (a workspace's id) the work was started in. */
  workspace?: string;
  /** The other folders of that environment that were put on the branch too. */
  folders?: string[];
  startedAt: string;
  pullRequest?: JiraWorkPullRequest;
}

export interface JiraWorkView {
  issues: Record<string, JiraWork>;
  /** `atlassian-work.json` could not be read. */
  notice?: string | null;
}

/**
 * A sprint of a Jira Software board, as `/rest/agile/1.0/board/{id}/sprint` answers it. Only the
 * fields the board reads are typed; every other field is still there.
 */
export interface JiraSprint {
  id?: number;
  name?: string;
  /** `active`, `future` or `closed`. */
  state?: string;
  /** ISO date-times, as Jira wrote them. */
  startDate?: string;
  endDate?: string;
  /** What the team set out to do in the sprint, in the words they typed. */
  goal?: string;
  [field: string]: unknown;
}

/** GET_JIRA_ISSUES: the JQL that ran, where the issues came from, Jira's answer, and the started work. */
export interface JiraIssuesAnswer {
  /**
   * In the `query` source the JQL that ran (the saved one or the default). In the other two the
   * JQL that narrows the board's issues (the saved one, with `assignee = currentUser()` in front
   * of it when only the user's own are asked for), or null when nothing narrows them.
   */
  jql: string | null;
  /** Whether the board's issues were narrowed to the user's own. Left out by an older core. */
  onlyMine?: boolean;
  /**
   * Where these issues came from. `query`: the JQL's search. `sprint`: an active sprint of the
   * chosen board. `board`: the board's own issues, because it has no active sprint (a Kanban
   * board, or between sprints). Left out by a core that only searches: read it as `query`.
   */
  source?: 'query' | 'sprint' | 'board';
  /** The sprint the issues are of, as Jira gave it; null in the other two sources. */
  sprint?: JiraSprint | null;
  /** Every active sprint of the board, as Jira gave them. Usually one. */
  sprints?: JiraSprint[];
  search: JiraSearch;
  work?: JiraWorkView;
}

/** GET_JIRA_ISSUE: Jira's issue, the branch the board suggests for it, and its started work. */
export interface JiraIssueAnswer {
  issue: JiraIssue;
  branch: string;
  work: JiraWork | null;
}

/** START_JIRA_ISSUE_WORK's answer. */
export interface JiraStartWorkAnswer {
  status: 'ok';
  key: string;
  /** The first message of the chat. */
  prompt: string;
  work: JiraWork;
  branch: 'created' | 'switched' | 'current' | null;
  /** Started in an environment: what became of each other folder it put on the branch. */
  folders?: Array<{ workingDir: string; branch: 'created' | 'switched' | 'current' }>;
}

/** One attachment of an issue a chat is started from, and what became of it (`WRITE_JIRA_ISSUE_PROMPT`). */
export interface JiraIssuePromptAttachment {
  /** Jira's entry, as it came (`id`, `filename`, `mimeType`, `size`, `content`, ...). */
  attachment: { filename?: string; mimeType?: string; size?: number; [field: string]: unknown };
  /** The copy on this computer, under `~/.ai-bridge/jira-attachments/<KEY>/`; null when it was not copied. */
  path: string | null;
  /** How the first message carries it: a picture the model is shown, or a file whose text it reads. */
  attach?: 'image' | 'file';
  /** A picture's type, read from its bytes. */
  mimeType?: string;
  /** A picture's bytes, for the composer's image attachment. */
  base64?: string;
  /** Why the message does not carry it. */
  reason?: string;
}

export interface JiraIssuePromptAnswer {
  status: 'ok';
  key: string;
  /** The chat's first message: the model's words and the app's footer, or the issue's own text when `written` is false. */
  prompt: string;
  /** Whether the model wrote `prompt`. */
  written: boolean;
  /** Why the model did not write it. */
  error?: string;
  attachments: JiraIssuePromptAttachment[];
}

export interface JiraTransitionField {
  required?: boolean;
  name?: string;
  [field: string]: unknown;
}

export interface JiraTransition {
  id: string;
  name: string;
  to: JiraStatus;
  hasScreen?: boolean;
  fields?: Record<string, JiraTransitionField>;
  [field: string]: unknown;
}

export interface JiraTransitionsAnswer {
  transitions: { transitions: JiraTransition[]; [field: string]: unknown };
}

export interface JiraBoard {
  id: number;
  name: string;
  type?: string;
  location?: { projectKey?: string; projectName?: string; [field: string]: unknown };
  [field: string]: unknown;
}

export interface JiraBoardsAnswer {
  boards: { values: JiraBoard[]; startAt?: number; maxResults?: number; total?: number; isLast?: boolean };
}

export interface JiraBoardColumn {
  name: string;
  statuses: Array<{ id: string; self?: string }>;
  [field: string]: unknown;
}

export interface JiraBoardConfigurationAnswer {
  configuration: {
    id: number;
    name?: string;
    columnConfig?: { columns?: JiraBoardColumn[]; [field: string]: unknown };
    [field: string]: unknown;
  };
}

/*
 * Bitbucket's own JSON, as `/rest/api/1.0` answers it. Only the fields the board reads are typed.
 */

export interface BitbucketUser {
  name: string;
  slug?: string;
  displayName?: string;
  emailAddress?: string;
  [field: string]: unknown;
}

export interface BitbucketRef {
  id: string;
  displayId: string;
  latestCommit?: string;
  repository?: { slug: string; name?: string; project?: { key: string; name?: string } };
  [field: string]: unknown;
}

export interface BitbucketParticipant {
  user: BitbucketUser;
  role?: 'AUTHOR' | 'REVIEWER' | 'PARTICIPANT';
  approved?: boolean;
  status?: 'APPROVED' | 'UNAPPROVED' | 'NEEDS_WORK';
  [field: string]: unknown;
}

export interface BitbucketPullRequest {
  id: number;
  title: string;
  description?: string;
  state: 'OPEN' | 'MERGED' | 'DECLINED' | string;
  /** Bitbucket's version of the pull request, which a merge or a decline names. */
  version?: number;
  createdDate?: number;
  updatedDate?: number;
  fromRef: BitbucketRef;
  toRef: BitbucketRef;
  author?: BitbucketParticipant;
  reviewers?: BitbucketParticipant[];
  /** The people who took part without being asked to review; a verdict makes one of them. */
  participants?: BitbucketParticipant[];
  properties?: { commentCount?: number; openTaskCount?: number; [field: string]: unknown };
  links?: { self?: Array<{ href: string }> };
  [field: string]: unknown;
}

export interface BitbucketPage<T> {
  values: T[];
  size?: number;
  start?: number;
  limit?: number;
  isLastPage?: boolean;
  nextPageStart?: number;
}

export interface BitbucketDiffLine {
  source: number;
  destination: number;
  line: string;
  truncated?: boolean;
  commentIds?: number[];
}

export interface BitbucketDiffSegment {
  type: 'ADDED' | 'REMOVED' | 'CONTEXT';
  lines: BitbucketDiffLine[];
  truncated?: boolean;
}

export interface BitbucketDiffHunk {
  sourceLine: number;
  sourceSpan: number;
  destinationLine: number;
  destinationSpan: number;
  segments: BitbucketDiffSegment[];
  truncated?: boolean;
}

export interface BitbucketDiffFile {
  source?: { toString: string } | null;
  destination?: { toString: string } | null;
  hunks?: BitbucketDiffHunk[];
  binary?: boolean;
  truncated?: boolean;
  [field: string]: unknown;
}

export interface BitbucketDiff {
  diffs: BitbucketDiffFile[];
  truncated?: boolean;
  [field: string]: unknown;
}

/** Where a comment sits in a diff, as the comment request takes it. */
export interface BitbucketAnchor {
  path: string;
  line?: number;
  lineType?: 'ADDED' | 'REMOVED' | 'CONTEXT';
  fileType?: 'FROM' | 'TO';
}

export interface BitbucketComment {
  id: number;
  text: string;
  author?: BitbucketUser;
  createdDate?: number;
  /** `OPEN` or `RESOLVED`. */
  state?: string;
  /** `NORMAL`, or `BLOCKER` for a task. */
  severity?: string;
  comments?: BitbucketComment[];
  [field: string]: unknown;
}

export interface BitbucketActivity {
  id: number;
  action: string;
  /** For `COMMENTED`: `ADDED`, `REPLIED`, `EDITED` or `DELETED`. */
  commentAction?: string;
  createdDate?: number;
  user?: BitbucketUser;
  comment?: BitbucketComment;
  commentAnchor?: { path?: string; line?: number; lineType?: string; fileType?: string; orphaned?: boolean };
  [field: string]: unknown;
}

/** GET_BITBUCKET_PULL_REQUEST_DRAFT's answer. */
export interface BitbucketPullRequestDraft {
  repository: BitbucketRepositoryRef;
  branch: string;
  /** The branch's upstream (`origin/feature/x`), or null when it was never pushed. */
  upstream: string | null;
  /** Commits the branch has that its upstream does not. */
  ahead: number;
  target: { id?: string; displayId?: string; [field: string]: unknown };
  title: string;
  pullRequests: BitbucketPage<BitbucketPullRequest>;
}

/**
 * Bitbucket's answer to "can this pull request be merged now" (`GET .../pull-requests/{id}/merge`),
 * as it came. A veto is one of the repository's merge checks the pull request does not pass yet.
 */
export interface BitbucketMergeCheck {
  canMerge?: boolean;
  conflicted?: boolean;
  outcome?: string;
  vetoes?: Array<{ summaryMessage?: string; detailedMessage?: string }>;
  [field: string]: unknown;
}

/**
 * What a build server reported for a commit, as Bitbucket keeps it (the latest of each `key`).
 * Bitbucket Data Center knows SUCCESSFUL, FAILED and INPROGRESS; any other word is shown as it came.
 */
export interface BitbucketBuildStatus {
  state?: string;
  key?: string;
  name?: string;
  url?: string;
  description?: string;
  dateAdded?: number;
  [field: string]: unknown;
}

/**
 * How the builds of one commit went, in numbers, as Bitbucket counts them for several commits at
 * once. A server that knows more kinds counts those too.
 */
export interface BitbucketBuildCounts {
  successful?: number;
  inProgress?: number;
  failed?: number;
  [kind: string]: number | undefined;
}

/** GET_BITBUCKET_PULL_REQUESTS's answer. */
export interface BitbucketPullRequestsAnswer {
  pullRequests: BitbucketPage<BitbucketPullRequest>;
  /**
   * The builds of the pull requests' latest commits, by commit; a commit no build server reported
   * for is not in it. Null when the server did not say.
   */
  builds?: Record<string, BitbucketBuildCounts> | null;
}

export interface BitbucketPullRequestAnswer {
  pullRequest: BitbucketPullRequest;
  diff: BitbucketDiff;
  activities: BitbucketPage<BitbucketActivity>;
  /** Null when the server did not say; `mergeError` then has its words. */
  merge?: BitbucketMergeCheck | null;
  mergeError?: string | null;
  /** The builds of the branch's latest commit. Null when the server did not say; `buildsError` then has its words. */
  builds?: BitbucketPage<BitbucketBuildStatus> | null;
  buildsError?: string | null;
  /** The app's review of this pull request, saved or under way. */
  review?: BitbucketReviewView;
  /**
   * The name of the user the token belongs to, as Bitbucket sent it; null when it did not, and
   * absent from an older core. The user's own verdict is the one of the reviewer by this name.
   */
  me?: string | null;
}

/** One draft of a review: a comment that is posted only when the user chooses it. */
export interface BitbucketReviewDraft {
  /** Its number in the saved review. A draft of a review that was never saved has none. */
  id?: number;
  text: string;
  severity?: string;
  /**
   * In a review after a fix: the changed file that brings the finding about, when the reviewer
   * named one. It is why a new finding in a file that did not change is kept.
   */
  cause?: string;
  /**
   * The number this finding had in the review this one replaced (the one `previous.reviewedAt`
   * names), when it is the same finding, in any words. Absent on a new finding.
   */
  earlier?: number;
  anchor?: BitbucketAnchor;
  /**
   * What the anchor's line said at the reviewed commit, so a draft posted after the branch moved
   * on goes to that line and not to another with its number. Absent without a line, and from an
   * older record.
   */
  code?: string;
  /** Another line of the file in the diff said the same as `code` then, so the words alone do not find the line again. */
  codeRepeated?: boolean;
  /**
   * Where the reviewer said the draft is, when no anchor can say it: the diff has no such file, and
   * the draft is posted on the pull request, or it does not show that line, and the draft is posted
   * on the file. Its text starts with this place, and it is listed under the file. Absent on a draft
   * whose anchor says it all and on one about the whole change.
   */
  place?: BitbucketDraftPlace;
  /** The user posted it as a comment. */
  posted?: boolean;
  /** The number Bitbucket gave the comment it was posted as; absent from an older record. */
  commentId?: number;
  /**
   * Somebody already said it on the pull request, in any words: the comment that says it. It is
   * still a finding, but it is never posted again.
   */
  said?: BitbucketDraftSaid;
  /**
   * The review before this one found it (`earlier`), and this one did not check it again: it read
   * the diff alone, or its reviewers said nothing of it. It stays until a review does.
   */
  carriedOver?: boolean;
  /**
   * On a review of the diff alone: the last commit at which a review that read the branch had this
   * finding. Such a one goes only when a review says that it is settled.
   */
  branchCommit?: string;
  /** The finding's file changed since a review last had the finding on the branch: it may be fixed. */
  branchChanged?: boolean;
  /**
   * The finding was made on a file outside the diff, which has the file by now. A draft on a file
   * the diff does not have says so by its `place`.
   */
  outside?: boolean;
}

/**
 * CREATE_BITBUCKET_PULL_REQUEST_COMMENT's answer. `ok`: posted, on `anchor` (null: on the pull
 * request), which has another line number than was asked when the draft's line moved since. `moved`:
 * nothing was posted, because the draft's line cannot be told for certain in the diff now; what is left for it is
 * the file (`anchor`) or, for a file the diff no longer has, the pull request, with the `place`
 * said at the start of the `text`.
 */
export type BitbucketCommentAnswer =
  | { status: 'ok'; comment?: unknown; anchor?: BitbucketAnchor | null }
  | { status: 'moved'; anchor?: BitbucketAnchor; place?: BitbucketDraftPlace; text?: string };

/** The comment on a pull request that already says what a draft says. */
export interface BitbucketDraftSaid {
  commentId: number;
  /** Who wrote it, as Bitbucket gave it. */
  author?: BitbucketUser | null;
  /** The start of what they wrote. */
  text?: string;
}

/** A finding the user dismissed in a review of the pull request, which its next reviews leave out. */
export interface BitbucketDismissedFinding {
  text: string;
  severity?: string;
  path?: string;
  line?: number;
}

/** A file, and a line of it, a reviewer named that the pull request's diff does not have. */
export interface BitbucketDraftPlace {
  path: string;
  line?: number;
}

/** What the reviewer concluded: nothing to change, things to change, or a reason not to merge. */
export type BitbucketReviewVerdict = 'ready' | 'changes' | 'blocked';

/**
 * The user's team a review was asked of (one of their team templates), as it was when the review
 * started: its agents that read the pull request, the ones it named that were turned off or
 * removed (left out), and its look.
 */
export interface BitbucketReviewTeam {
  id: string;
  name: string;
  agents: string[];
  unavailable?: string[];
  color?: string;
  icon?: string;
}

/** What a saved review says of the one it replaced (`BitbucketReviewRecord.previous`). */
export interface BitbucketReviewPrevious {
  commit?: string | null;
  score?: number | null;
  verdict?: BitbucketReviewVerdict | null;
  reviewedAt?: string | null;
  kept: number;
  /** How many of its findings are in this review without having been checked again (`carriedOver`). Absent when none. */
  carried?: number;
  gone: number;
  new: number;
}

/** What a review may not have read in full, of the lines a reviewer reads. */
export interface BitbucketReviewUnread {
  /** The files, by path: at most 100 of them. */
  files: string[];
  /** How many files they are. Absent when it is not known which part of the change is missing. */
  count?: number;
  /**
   * Why: the server cut its diff short (`server`), it was longer than the reviewer is given
   * (`length`), or a reviewer was stopped before it was done (`stopped`).
   */
  why?: string[];
}

/**
 * A finished review as `~/.ai-bridge/atlassian-reviews.json` keeps it. The app's own reading of
 * the pull request at `commit`: nothing in it is on Bitbucket.
 */
export interface BitbucketReviewRecord {
  /** `agent`: the built-in agent read the branch in a checkout. `model`: the diff alone was read. */
  source: 'agent' | 'model';
  /** The agent file whose instructions the reviewer followed, when there was one. */
  agent?: string | null;
  /**
   * Why the diff alone was read when the agent was to read the branch (no git, no helper program,
   * a fetch the server refused, an agent that gave no review). Absent when it was not so.
   */
  fallback?: string | null;
  /**
   * A review of the agent: how many of its reviewers read the pull request (two to four, by the
   * size of the change, or one per agent of the user's team). Absent on a review of the diff and
   * on an older record.
   */
  reviewers?: number;
  /**
   * The user's team the review was asked of. Absent on the default review, on every review the app
   * started by itself and on an older record. With `fallback` the team could not read the branch
   * and the model read the diff alone.
   */
  team?: BitbucketReviewTeam | null;
  /**
   * With `reviewers`: true when the auditor checked their findings and wrote the review, false
   * when it could not finish and their reports were merged unchecked. Absent when no auditor ran,
   * because every reviewer reported and none found anything an auditor checks (a bug, a risk or
   * unused code): their reports are the review.
   */
  audited?: boolean;
  /**
   * With `audited`: true when a limit stopped the auditor before it was done and what it had
   * written so far is the review, so some findings may not have been checked. Absent otherwise.
   */
  auditCutShort?: boolean;
  /** The models that were asked, each once. Absent from an older record. */
  models?: string[];
  /**
   * What became of the review this one replaced: the commit that one was of, its number and
   * verdict, and how many of its findings are still found (`kept`, in any words: see `earlier` of
   * a draft), no longer found (`gone`), and how many of this one's it did not have (`new`). Absent
   * on the first review of a pull request and on an older record.
   */
  previous?: BitbucketReviewPrevious | null;
  /**
   * In a review after one of an earlier commit that read the branch: how many new findings that
   * were not a bug, in files that have not changed since and with no changed file as their `cause`,
   * the app left out. Absent when none.
   */
  heldBack?: number;
  summary: string;
  drafts: BitbucketReviewDraft[];
  /** 0 to 100: how ready the change is to merge as it stands, in the reviewer's opinion. */
  score?: number;
  verdict?: BitbucketReviewVerdict;
  counts?: { bug: number; risk: number; nit: number; unused?: number };
  /** The commit of the branch that was reviewed. */
  commit?: string | null;
  /** Bitbucket's merge check as it answered when the review ended. */
  merge?: BitbucketMergeCheck | null;
  /**
   * The builds of the reviewed commit as they were when the review ended. Null when Bitbucket did
   * not say; absent from an older record.
   */
  builds?: BitbucketPage<BitbucketBuildStatus> | null;
  /** How many reviewers asked for changes on Bitbucket when the review ended. Absent when none did. */
  needsWork?: number;
  /** The branch's commit when the review ended, when it was not the one that was reviewed any more. */
  newerCommit?: string;
  /** What the review may not have read in full. Absent when it read all of the change. */
  unread?: BitbucketReviewUnread | null;
  reviewedAt?: string;
  /** How long the review took, from its start to its saving, in milliseconds. */
  durationMs?: number;
  /** The newest comment on the pull request the drafts were compared with (see `said`). */
  saidChecked?: number;
  /** The findings the user dismissed one by one in this pull request's reviews. */
  dismissed?: BitbucketDismissedFinding[];
  projectKey?: string;
  slug?: string;
  id?: number;
  title?: string;
}

/**
 * What a running review is doing now. `pullRequest`: reading the pull request from Bitbucket.
 * `diff`: reading its diff. `fetch` and `checkout`: only when the agent reads the branch in a
 * checkout (`source: 'agent'`): fetching the branch into the app's copy of the repository or the
 * user's clone, making the checkout. `model`: the model is working on the diff (`source:
 * 'model'`), or the agent's reviewers are reading the branch (`source: 'agent'`). `verify`: the
 * auditor is checking the reviewers' findings against the code and merging them into one review.
 * `drafts`: checking the comments against the diff. `merge`: asking Bitbucket whether it can be
 * merged.
 */
export type BitbucketReviewStage = 'pullRequest' | 'diff' | 'fetch' | 'checkout' | 'model' | 'verify' | 'drafts' | 'merge';

/** The size of a pull request's diff, as the review counted it. */
export interface BitbucketReviewDiffStats {
  files: number;
  added: number;
  removed: number;
}

/** REVIEW_BITBUCKET_PULL_REQUEST's answer: the saved review. */
export interface BitbucketReviewAnswer extends BitbucketReviewRecord {
  status: 'ok';
}

/** Where one pull request's review stands, as BITBUCKET_REVIEW_CHANGED carries it. */
/** A review that waits out a provider failure before it asks the model again. */
export interface BitbucketReviewWaiting {
  error: string;
  retryAt: string;
  attempt: number;
  /** `rate`, `server` or `network`; a kind a newer core names is said plainly. */
  kind: string;
}

export interface BitbucketReviewView {
  /** `<projectKey>/<slug>/<id>`. */
  key: string;
  state: 'none' | 'queued' | 'reviewing' | 'done' | 'failed';
  /** The saved review; it stays while a new one runs. */
  review: BitbucketReviewRecord | null;
  /** While reviewing: who reads, and since when. */
  source?: 'agent' | 'model';
  agent?: string | null;
  /** While reviewing: the user's team the review was asked of, when it was. */
  team?: BitbucketReviewTeam | null;
  since?: string;
  /** While reviewing: the step the review is at. An older core names none. */
  stage?: BitbucketReviewStage;
  /** While reviewing: the ISO time the current step began. */
  stageSince?: string;
  /**
   * While reviewing in a checkout, from the moment the agent's reviewers started: how many there
   * are and how many have answered. It stays while the auditor works.
   */
  reviewers?: { total: number; done: number };
  /** While reviewing: the size of the diff, once it was read. */
  diffStats?: BitbucketReviewDiffStats;
  /**
   * While reviewing, at the step `model` of a diff review: the characters of the model's reply
   * received so far. Only a provider that streams reports it, so it may never appear.
   */
  received?: number;
  /**
   * While reviewing, at the step `model` of a diff review: the ISO time the provider last sent
   * anything, a frame without text included. Absent until the first frame came.
   */
  heardAt?: string;
  /**
   * While reviewing, at the step `model` of a diff review: the provider failed in a way time can
   * fix (a 429, a gateway that is down, a broken connection) and the review waits to ask again.
   * `error` is the provider's words, `retryAt` the ISO time of the next request, `attempt` how many
   * times in a row it failed so, `kind` `rate`, `server` or `network`. Gone once it asks again.
   */
  waiting?: BitbucketReviewWaiting;
  /** While queued: the ISO time it joined the line. */
  queuedAt?: string;
  /** While queued: its place in the line; 1 is the next to start. */
  position?: number;
  /**
   * While queued and the line rests: the ISO time until which no automatic review starts, because
   * the gateway asked a review to wait longer than a minute (out of quota for a while).
   */
  restUntil?: string;
  /** Why the last try failed. */
  error?: string;
}

/** GET_BITBUCKET_PULL_REQUEST_ACTIVITIES's answer: Bitbucket's first page of activities, as it came. */
export interface BitbucketActivitiesAnswer {
  activities: BitbucketPage<BitbucketActivity>;
}

/** CHECK_BITBUCKET_REVIEW_DRAFTS's answer: whether a draft was found already said, and the review now. */
export interface BitbucketCheckDraftsAnswer {
  status: 'ok';
  marked: boolean;
  review: BitbucketReviewView;
}

export interface BitbucketReviewsAnswer {
  reviews: Record<string, BitbucketReviewView>;
  autoReview: boolean;
  /**
   * How many of the reviews the app starts by itself run at the same time: one. Up to 0.63 the
   * core answered its "Subagents at once", and an older one does not say.
   */
  atOnce?: number;
}

/** The parts of an explanation, in the order they are written and read. */
export type BitbucketExplanationPart = 'overview' | 'concepts' | 'flows' | 'decisions' | 'quiz';

/** A place in code. The app read these lines itself, the new side from the branch, the old one from the diff. */
export interface ExplanationPlace {
  path: string;
  side: 'new' | 'old';
  from: number;
  to: number;
  lines: Array<{ n: number; text: string; change?: 'added' | 'removed' }>;
  /** What the model says about single lines, by their number. */
  notes?: Array<{ line: number; text: string }>;
}

/** Where a reason is written down; `code` when nobody wrote it and it is the model's own reading. */
export type ExplanationReasonSource = 'description' | 'issue' | 'commits' | 'comments' | 'code';

export interface ExplanationOverview {
  headline: string;
  summary: string;
  why?: string;
  whySource?: ExplanationReasonSource;
  changes?: Array<{ topic: string; before?: string; after: string; code?: ExplanationPlace[] }>;
  files?: Array<{ path: string; kind: 'new' | 'deleted' | 'renamed' | 'changed'; added: number; removed: number; was?: string; role?: string }>;
  /** The flows to explain, by name: each is a page of its own once it is written. */
  flows?: Array<{ name: string; about?: string }>;
  unsure?: string[];
}

export type ExplanationStepKind = 'start' | 'read' | 'process' | 'decision' | 'external' | 'write' | 'end';

export interface ExplanationStep {
  title: string;
  text: string;
  kind: ExplanationStepKind;
  code?: ExplanationPlace[];
  /** How the step was done before the change, with the old code. */
  before?: { text: string; code?: ExplanationPlace[] };
}

export interface ExplanationFlow {
  name: string;
  goal?: string;
  starts?: string;
  input?: string;
  output?: string;
  steps: ExplanationStep[];
}

export interface ExplanationConcept {
  term: string;
  simple: string;
  detail?: string;
  here?: string;
  kind: 'domain' | 'technology' | 'pattern' | 'project';
  code?: ExplanationPlace[];
}

export interface ExplanationDecisions {
  decisions?: Array<{ title: string; choice?: string; reason: string; reasonSource: ExplanationReasonSource; alternative?: string; cost?: string; code?: ExplanationPlace[] }>;
  /** `handled` is absent when the code does nothing about it. */
  risks?: Array<{ title: string; text: string; handled?: string; code?: ExplanationPlace[] }>;
  questions?: Array<{ question: string; answer: string; code?: ExplanationPlace[] }>;
}

export interface ExplanationChoice {
  type: 'choice';
  question: string;
  options: Array<{ text: string; right: boolean; why?: string }>;
  code?: ExplanationPlace[];
}

export interface ExplanationOpenQuestion {
  type: 'open';
  question: string;
  expected: string;
  code?: ExplanationPlace[];
}

export interface ExplanationQuiz {
  questions?: Array<ExplanationChoice | ExplanationOpenQuestion>;
  tasks?: Array<{ title: string; text: string; answer?: string; code?: ExplanationPlace[] }>;
}

/** The app's explanation of a pull request, as `~/.ai-bridge/atlassian-explanations/` keeps it. */
export interface BitbucketExplanation {
  key: string;
  title?: string | null;
  author?: string | null;
  from?: string | null;
  to?: string | null;
  /** The commit that was explained. */
  commit?: string | null;
  /** Absent while it is being written. */
  explainedAt?: string;
  durationMs?: number;
  language?: string;
  focus?: string;
  /** `agent`: it read the branch; `model`: the diff alone, and `fallback` says why. */
  source?: 'agent' | 'model';
  fallback?: string;
  parts: {
    overview?: ExplanationOverview;
    concepts?: { concepts: ExplanationConcept[] };
    flows?: { flows: ExplanationFlow[] };
    decisions?: ExplanationDecisions;
    quiz?: ExplanationQuiz;
  };
  /** Why a part is not there, or not whole; `stopped` when the user stopped the run. */
  missing?: Partial<Record<BitbucketExplanationPart, string>>;
  /** How many places in code the model named that are not there; they are not shown. */
  leftOut?: number;
  questions?: Array<{ id: string; question: string; answer: string; place?: string; askedAt?: string }>;
}

/** What a run waits for before the parts: `change` reads a local change, the first two a pull request. */
export type BitbucketExplanationStep = 'pullRequest' | 'fetch' | 'change' | 'checkout' | BitbucketExplanationPart;

/** Where the explanation of one pull request stands: `BITBUCKET_EXPLANATION_CHANGED` and the answers. */
export interface BitbucketExplanationView {
  key: string;
  state: 'none' | 'explaining' | 'done' | 'failed';
  /** What there is to read: the saved one, or the one being written once it has its overview. */
  explanation: BitbucketExplanation | null;
  since?: string;
  step?: BitbucketExplanationStep;
  stepSince?: string;
  /** The parts this run writes. */
  wanted?: BitbucketExplanationPart[];
  source?: 'agent' | 'model';
  flows?: { done: number; total: number };
  diffStats?: { files: number; added: number; removed: number };
  /** Why the last run left nothing to read. */
  error?: string;
}

/** A saved explanation without its parts, as `GET_BITBUCKET_EXPLANATIONS` lists it. */
export interface BitbucketExplanationSummary {
  key: string;
  title?: string | null;
  author?: string | null;
  commit?: string | null;
  explainedAt?: string | null;
  headline?: string | null;
}
