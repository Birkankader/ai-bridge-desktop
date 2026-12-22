import type { BitbucketActivity, BitbucketComment } from '@/shared';

/** An activity that carries a comment. */
export type CommentActivity = BitbucketActivity & { comment: BitbucketComment };

/**
 * The comments of a page of activities, each thread once, in the page's order. Bitbucket gives a
 * reply twice, nested under the comment it answers and as an activity of its own (`REPLIED`): the
 * second is left out, unless the comment it answers is not on the page.
 */
export function commentActivities(activities: readonly BitbucketActivity[]): CommentActivity[] {
  const commented = activities.filter((activity): activity is CommentActivity => (
    activity.action === 'COMMENTED' && Boolean(activity.comment)));
  const nested = new Set<number>();
  const walk = (comment: BitbucketComment) => {
    for (const reply of comment.comments ?? []) {
      nested.add(reply.id);
      walk(reply);
    }
  };
  for (const activity of commented) walk(activity.comment);
  const seen = new Set<number>();
  return commented.filter(({ comment }) => {
    if (nested.has(comment.id) || seen.has(comment.id)) return false;
    seen.add(comment.id);
    return true;
  });
}
