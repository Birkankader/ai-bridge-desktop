import { useTranslation } from '@/i18n';
import { pullRequestUrl } from '../PullRequestDialog';
import { reviewKey } from '../readiness';
import { usePullRequest, type PullRequestRef } from '../useWork';
import type { ShowInDiff } from './ExplanationCode';
import { ExplanationReader } from './ExplanationReader';
import { useExplanation, useExplanationActions } from './useExplanations';

/** The explanation of one pull request. */
export function ExplanationView({ pullRequest, onClose, onShowInDiff }: {
  pullRequest: PullRequestRef;
  onClose: () => void;
  /** Shows a line in the pull request's diff, when it was opened from there. */
  onShowInDiff?: ShowInDiff;
}) {
  const { t } = useTranslation('explanation');
  const query = useExplanation(pullRequest);
  const live = usePullRequest(pullRequest);
  const actions = useExplanationActions(pullRequest);
  const written = query.data?.explanation;
  const now = live.data?.pullRequest;
  const head = now?.fromRef?.latestCommit;
  return (
    <ExplanationReader
      explained={{
        kind: 'pullRequest',
        key: reviewKey(pullRequest),
        label: t('label', { id: pullRequest.id }),
        title: now?.title ?? written?.title ?? '',
        name: `${pullRequest.projectKey}/${pullRequest.slug} #${pullRequest.id}`,
        url: now ? pullRequestUrl(now) : null,
        fileName: `${pullRequest.slug}-${pullRequest.id}`,
        stale: Boolean(query.data?.state !== 'explaining' && written?.commit && head && written.commit !== head),
        view: query.data,
        loading: query.isLoading,
        error: query.error,
        actions,
      }}
      onClose={onClose}
      onShowInDiff={onShowInDiff}
    />
  );
}
