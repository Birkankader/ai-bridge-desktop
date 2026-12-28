import { useEffect, useMemo, useRef } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useBridge } from '@/hooks/useBridge';
import { ATLASSIAN_QUERY_KEY } from '@/hooks/useAtlassianConnections';
import {
  MessageType,
  type AtlassianConnections,
  type BitbucketPullRequest,
  type BitbucketReviewView,
  type BitbucketReviewsAnswer,
} from '@/shared';
import { reviewKey } from './readiness';
import { pullRequestKey, type PullRequestRef } from './useWork';

export const REVIEWS_QUERY_KEY = [MessageType.GET_BITBUCKET_REVIEWS];

/** The repository and number a dashboard row names. */
export function refOf(pullRequest: BitbucketPullRequest): PullRequestRef | null {
  const repository = pullRequest.toRef?.repository;
  const projectKey = repository?.project?.key;
  if (!repository?.slug || !projectKey) return null;
  return { projectKey, slug: repository.slug, id: pullRequest.id };
}

/**
 * Every review the app has of a pull request, kept current: the core pushes each change of a
 * review's state (in line, reading, done, failed) and the list follows without asking again. Nobody
 * listens while no page is open, so a page that opens passes `askOnMount`, whatever the cache holds.
 */
export function useReviews(enabled: boolean, askOnMount = false) {
  const { send, subscribe, isConnected } = useBridge();
  const client = useQueryClient();
  const query = useQuery({
    queryKey: REVIEWS_QUERY_KEY,
    enabled: isConnected && enabled,
    retry: false,
    staleTime: 60_000,
    refetchOnMount: askOnMount ? 'always' : true,
    queryFn: () => send<BitbucketReviewsAnswer>(MessageType.GET_BITBUCKET_REVIEWS),
  });
  useEffect(() => {
    if (!enabled) return undefined;
    return subscribe(MessageType.BITBUCKET_REVIEW_CHANGED, message => {
      const view = message.payload as BitbucketReviewView | undefined;
      if (!view?.key) return;
      const before = client.getQueryData<BitbucketReviewsAnswer>(REVIEWS_QUERY_KEY)?.reviews?.[view.key]?.review?.reviewedAt;
      client.setQueryData<BitbucketReviewsAnswer>(REVIEWS_QUERY_KEY, previous => ({
        // What the answer said beside the reviews (how many run at once) stays.
        ...previous,
        autoReview: previous?.autoReview ?? true,
        reviews: { ...(previous?.reviews ?? {}), [view.key]: view },
      }));
      // A review just saved saw the branch, its builds and the merge check as they are now: what the
      // page and the lists hold may be older. Only then, as a running review is pushed many times
      // with the saved one in it, and a saved one again when a draft of it is posted.
      const saved = view.state === 'done' ? view.review?.reviewedAt : undefined;
      if (!saved || saved === before) return;
      const [projectKey, slug, id] = view.key.split('/');
      for (const queryKey of [pullRequestKey({ projectKey, slug, id: Number(id) }), [MessageType.GET_BITBUCKET_PULL_REQUESTS]]) {
        void client.invalidateQueries({ queryKey }, { cancelRefetch: false });
      }
    });
  }, [client, enabled, subscribe]);
  return query;
}

/** One pull request's review out of the list, or what its own answer carried until the list has it. */
export function useReviewOf(ref: PullRequestRef, fallback?: BitbucketReviewView | null): BitbucketReviewView | null {
  const reviews = useReviews(true);
  return reviews.data?.reviews?.[reviewKey(ref)] ?? fallback ?? null;
}

/**
 * Hand the listed pull requests to the core for a review, once per pull request and commit. The
 * core decides what is new work; while automatic review is off it queues nothing.
 */
export function useAutoReview(pullRequests: BitbucketPullRequest[], enabled: boolean) {
  const { send, isConnected } = useBridge();
  const asked = useRef(new Set<string>());
  const wanted = useMemo(() => pullRequests.flatMap(pullRequest => {
    const ref = refOf(pullRequest);
    if (!ref || pullRequest.state !== 'OPEN') return [];
    return [{ ...ref, commit: pullRequest.fromRef?.latestCommit ?? null }];
  }), [pullRequests]);
  useEffect(() => {
    if (!enabled || !isConnected) return;
    const fresh = wanted.filter(each => !asked.current.has(`${reviewKey(each)}@${each.commit}`));
    if (fresh.length === 0) return;
    for (const each of fresh) asked.current.add(`${reviewKey(each)}@${each.commit}`);
    // A refusal (not connected, an older core) leaves the rows without a review; nothing to say.
    void send(MessageType.QUEUE_BITBUCKET_REVIEWS, { pullRequests: fresh }).catch(() => undefined);
  }, [enabled, isConnected, send, wanted]);
}

/** Turn the reviews the app starts by itself on or off. */
export function useSetAutoReview() {
  const { send } = useBridge();
  const client = useQueryClient();
  return async (enabled: boolean) => {
    const view = await send<AtlassianConnections>(MessageType.SET_BITBUCKET_AUTO_REVIEW, { enabled });
    client.setQueryData(ATLASSIAN_QUERY_KEY, view);
    client.setQueryData<BitbucketReviewsAnswer>(REVIEWS_QUERY_KEY, previous => (
      previous ? { ...previous, autoReview: enabled } : previous
    ));
  };
}
