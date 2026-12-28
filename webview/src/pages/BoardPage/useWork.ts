import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useBridge } from '@/hooks/useBridge';
import {
  MessageType,
  type BitbucketAnchor,
  type BitbucketBuildCounts,
  type BitbucketCheckDraftsAnswer,
  type BitbucketCommentAnswer,
  type BitbucketPage,
  type BitbucketPullRequest,
  type BitbucketPullRequestAnswer,
  type BitbucketPullRequestDraft,
  type BitbucketPullRequestsAnswer,
  type BitbucketRepositoryRef,
  type BitbucketReviewAnswer,
  type BitbucketReviewView,
  type BitbucketUser,
  type JiraIssuePromptAnswer,
  type JiraStartWorkAnswer,
} from '@/shared';
import type { GoneDrafts } from './reviewDrafts';
import { ISSUES_QUERY_KEY } from './useBoard';

/** The pull request a request names. */
export interface PullRequestRef {
  projectKey: string;
  slug: string;
  id: number;
}

/**
 * Where a review asked for by hand reads the branch: a clone of the user's (its path), the app's
 * own copy of the repository (`null`, as automatic reviews do), or the diff alone.
 */
export const DIFF_ONLY = '\u0000diff';
export type ReviewPlace = string | null;

/**
 * The core sets a review no time limit, and the first one in the app's own copy fetches the whole
 * repository before the agent reads it, so the page waits as long as a long review can take; the
 * review goes on in the core even if the page stops waiting, and the list shows where it stands.
 */
const REVIEW_TIMEOUT_MS = 2 * 60 * 60_000;

export function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** The git panel's answers say a failure in the answer, not as an error. */
interface GitAnswer { status: 'ok' | 'error'; error?: string; output?: string }

/** What a pull request from a folder's branch would be. Asked again whenever the dialog opens. */
export function usePullRequestDraft(workingDir: string | null, key: string | null) {
  const { send, isConnected } = useBridge();
  return useQuery({
    queryKey: [MessageType.GET_BITBUCKET_PULL_REQUEST_DRAFT, workingDir, key],
    enabled: isConnected && workingDir !== null,
    retry: false,
    staleTime: 0,
    queryFn: () => send<BitbucketPullRequestDraft>(MessageType.GET_BITBUCKET_PULL_REQUEST_DRAFT, { workingDir, key }),
  });
}

/** The pull requests out of one branch, for the state a card shows. */
export function useBranchPullRequests(workingDir: string | undefined, branch: string | undefined, enabled: boolean) {
  const { send, isConnected } = useBridge();
  return useQuery({
    queryKey: [MessageType.GET_BITBUCKET_BRANCH_PULL_REQUESTS, workingDir, branch],
    enabled: isConnected && enabled && Boolean(workingDir && branch),
    retry: false,
    staleTime: 60_000,
    queryFn: () => send<{ repository: BitbucketRepositoryRef; pullRequests: BitbucketPage<BitbucketPullRequest> }>(
      MessageType.GET_BITBUCKET_BRANCH_PULL_REQUESTS, { workingDir, branch }),
  });
}

/** A pull request of a list, with how the builds of its latest commit went: null when that is not known. */
export interface ListedPullRequest extends BitbucketPullRequest {
  builds: BitbucketBuildCounts | null;
}

/** The token user's open pull requests in one role, each with its builds. */
export function usePullRequests(role: 'REVIEWER' | 'AUTHOR', enabled: boolean) {
  const { send, isConnected } = useBridge();
  return useQuery({
    queryKey: [MessageType.GET_BITBUCKET_PULL_REQUESTS, role],
    enabled: isConnected && enabled,
    retry: false,
    staleTime: 30_000,
    queryFn: () => send<BitbucketPullRequestsAnswer>(MessageType.GET_BITBUCKET_PULL_REQUESTS, { role })
      .then(({ pullRequests, builds }): BitbucketPage<ListedPullRequest> => ({
        ...pullRequests,
        values: (pullRequests.values ?? []).map(pullRequest => {
          const commit = pullRequest.fromRef?.latestCommit;
          // Bitbucket leaves a commit out that nothing was reported for: no builds, which is known.
          return { ...pullRequest, builds: builds && commit ? builds[commit] ?? {} : null };
        }),
      })),
  });
}

export function pullRequestKey(ref: PullRequestRef) {
  return [MessageType.GET_BITBUCKET_PULL_REQUEST, ref.projectKey, ref.slug, ref.id];
}

/**
 * One pull request with its diff and activities. Asked again whenever it is opened: its builds, its
 * merge check and its branch move on without a word to the app.
 */
export function usePullRequest(ref: PullRequestRef | null) {
  const { send, isConnected } = useBridge();
  return useQuery({
    queryKey: ref ? pullRequestKey(ref) : [MessageType.GET_BITBUCKET_PULL_REQUEST],
    enabled: isConnected && ref !== null,
    retry: false,
    staleTime: 30_000,
    refetchOnMount: 'always',
    queryFn: () => send<BitbucketPullRequestAnswer>(MessageType.GET_BITBUCKET_PULL_REQUEST, { ...ref }),
  });
}

/** The board's requests that start work, open a pull request or review one. */
export function useWorkActions() {
  const { send } = useBridge();
  const client = useQueryClient();
  const refreshIssues = (key?: string) => {
    void client.invalidateQueries({ queryKey: ISSUES_QUERY_KEY });
    if (key) void client.invalidateQueries({ queryKey: [MessageType.GET_JIRA_ISSUE, key] });
  };
  return {
    /** [place]: the environment of several folders [workingDir] is the main folder of, and its other folders to put on the branch too. */
    async startWork(key: string, workingDir: string, branch: string | null, place?: { workspace: string; folders: string[] }) {
      const answer = await send<JiraStartWorkAnswer>(MessageType.START_JIRA_ISSUE_WORK, { key, workingDir, branch, ...place }, { timeout: 2 * 60_000 });
      refreshIssues(key);
      return answer;
    },
    /**
     * The chat's first message, written by the model from the issue, its comments and attachments.
     * Copies every attachment and may wait for a thinking model that looks at pictures: no request
     * timeout shorter than the core's own.
     */
    writePrompt(key: string, language: string | null) {
      const payload = language ? { key, language } : { key };
      return send<JiraIssuePromptAnswer>(MessageType.WRITE_JIRA_ISSUE_PROMPT, payload, { timeout: 15 * 60_000 });
    },
    async forgetWork(key: string) {
      await send(MessageType.FORGET_JIRA_ISSUE_WORK, { key });
      refreshIssues(key);
    },
    /** The Git panel's own push of the folder's branch. */
    async push(workingDir: string) {
      const answer = await send<GitAnswer>(MessageType.PUSH_GIT_BRANCH, { workingDir }, { timeout: 10 * 60_000 });
      if (answer.status !== 'ok') throw new Error(answer.error || 'git push failed');
      await client.invalidateQueries({ queryKey: [MessageType.GET_BITBUCKET_PULL_REQUEST_DRAFT, workingDir] });
    },
    writeDescription(workingDir: string, target: string, key: string | null) {
      return send<{ description: string }>(MessageType.WRITE_BITBUCKET_PULL_REQUEST_DESCRIPTION, { workingDir, target, key }, { timeout: 7 * 60_000 })
        .then(answer => answer.description);
    },
    users(filter: string) {
      return send<{ users: BitbucketPage<BitbucketUser> }>(MessageType.GET_BITBUCKET_USERS, { filter })
        .then(answer => answer.users?.values ?? []);
    },
    async createPullRequest(input: { workingDir: string; title: string; description: string; target: string; reviewers: string[]; key: string | null }) {
      const answer = await send<{ pullRequest: BitbucketPullRequest }>(MessageType.CREATE_BITBUCKET_PULL_REQUEST, input);
      refreshIssues(input.key ?? undefined);
      void client.invalidateQueries({ queryKey: [MessageType.GET_BITBUCKET_BRANCH_PULL_REQUESTS] });
      void client.invalidateQueries({ queryKey: [MessageType.GET_BITBUCKET_PULL_REQUESTS] });
      return answer.pullRequest;
    },
    /**
     * `draftId`: the draft of the saved review made at `reviewedAt` this comment is; the core then
     * marks it posted. `commit`, `code` and `codeRepeated`: where and on what the draft was written, so the core
     * puts it on that line when the branch moved on, or answers `moved` and posts nothing.
     */
    async comment(
      ref: PullRequestRef, text: string, anchor?: BitbucketAnchor,
      draft: { draftId?: number; reviewedAt?: string; commit?: string; code?: string; codeRepeated?: boolean } = {},
    ) {
      const { draftId, reviewedAt, commit, code, codeRepeated } = draft;
      const answer = await send<BitbucketCommentAnswer>(MessageType.CREATE_BITBUCKET_PULL_REQUEST_COMMENT, {
        ...ref, text, anchor,
        ...(draftId === undefined ? {} : { draftId, reviewedAt }),
        ...(anchor && commit ? { commit, ...(code ? { code } : {}), ...(codeRepeated ? { codeRepeated } : {}) } : {}),
      });
      await client.invalidateQueries({ queryKey: pullRequestKey(ref) });
      return answer;
    },
    /**
     * Drafts the user discarded leave the saved review too, so they do not come back. `remember`:
     * discarded one by one as not worth raising, so the next reviews of the pull request leave
     * them out; clearing every draft remembers nothing. The answer is the saved review with its
     * number worked out again, or null when nothing was asked or the core refused.
     */
    async discardDrafts(ref: PullRequestRef, gone: GoneDrafts, remember = false) {
      if (gone.draftIds.length === 0) return null;
      const payload = remember ? { ...ref, ...gone, remember } : { ...ref, ...gone };
      try {
        const answer = await send<{ review?: BitbucketReviewView }>(MessageType.DELETE_BITBUCKET_REVIEW_DRAFTS, payload);
        return answer?.review?.review ?? null;
      } catch {
        return null;
      }
    },
    /**
     * Before posting: the core compares the open drafts with what people said on the pull request
     * since, and marks the ones already said. A thinking model may answer slowly.
     */
    checkDrafts(ref: PullRequestRef) {
      return send<BitbucketCheckDraftsAnswer>(MessageType.CHECK_BITBUCKET_REVIEW_DRAFTS, { ...ref }, { timeout: 5 * 60_000 });
    },
    async setStatus(ref: PullRequestRef, status: 'APPROVED' | 'NEEDS_WORK' | 'UNAPPROVED') {
      await send(MessageType.SET_BITBUCKET_PULL_REQUEST_STATUS, { ...ref, status });
      await client.invalidateQueries({ queryKey: pullRequestKey(ref) });
      void client.invalidateQueries({ queryKey: [MessageType.GET_BITBUCKET_PULL_REQUESTS] });
    },
    /** Merge at the version the window shows; Bitbucket refuses one that moved or a check vetoes. */
    async merge(ref: PullRequestRef, version: number) {
      const answer = await send<{ pullRequest: BitbucketPullRequest }>(MessageType.MERGE_BITBUCKET_PULL_REQUEST, { ...ref, version }, { timeout: 2 * 60_000 });
      await client.invalidateQueries({ queryKey: pullRequestKey(ref) });
      void client.invalidateQueries({ queryKey: [MessageType.GET_BITBUCKET_PULL_REQUESTS] });
      void client.invalidateQueries({ queryKey: [MessageType.GET_BITBUCKET_BRANCH_PULL_REQUESTS] });
      return answer.pullRequest;
    },
    /**
     * A review can take the agent many minutes: no request timeout shorter than the core's own.
     * `teamId` names a team template of the user's to review instead of the default reviewers; it
     * reads the branch, so it is never sent with the diff alone.
     */
    review(ref: PullRequestRef, place: ReviewPlace, teamId: string | null = null) {
      const where = place === DIFF_ONLY ? { diffOnly: true } : place ? { workingDir: place } : {};
      const team = teamId && place !== DIFF_ONLY ? { teamId } : {};
      return send<BitbucketReviewAnswer>(MessageType.REVIEW_BITBUCKET_PULL_REQUEST, { ...ref, ...where, ...team }, { timeout: REVIEW_TIMEOUT_MS });
    },
  };
}
