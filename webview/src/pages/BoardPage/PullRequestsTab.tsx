import { useState } from 'react';
import { useTranslation } from '@/i18n';
import type { BitbucketPullRequest } from '@/shared';
import { Route } from '@/router/routes';
import { openSettingsAt } from '@/utils/openSettingsAt';
import { PullRequestView } from './PullRequestView';
import { messageOf, usePullRequests, type PullRequestRef } from './useWork';

/** The repository and number a dashboard row names. */
export function refOf(pullRequest: BitbucketPullRequest): PullRequestRef | null {
  const repository = pullRequest.toRef?.repository;
  const projectKey = repository?.project?.key;
  if (!repository?.slug || !projectKey) return null;
  return { projectKey, slug: repository.slug, id: pullRequest.id };
}

function Row({ pullRequest, onOpen, language }: { pullRequest: BitbucketPullRequest; onOpen: (ref: PullRequestRef) => void; language: string }) {
  const { t } = useTranslation('board');
  const ref = refOf(pullRequest);
  const reviewers = pullRequest.reviewers ?? [];
  const approved = reviewers.filter(each => each.status === 'APPROVED').length;
  const needsWork = reviewers.filter(each => each.status === 'NEEDS_WORK').length;
  return (
    <li>
      <button
        type="button"
        disabled={!ref}
        onClick={() => ref && onOpen(ref)}
        className="block w-full rounded-md border border-border-subtle bg-surface-raised px-3 py-2 text-start hover:border-border-default"
      >
        <span className="block font-mono text-[11px] text-text-tertiary">{ref ? `${ref.projectKey}/${ref.slug} #${ref.id}` : `#${pullRequest.id}`}</span>
        <span className="mt-0.5 block break-words text-sm text-text-primary">{pullRequest.title}</span>
        <span className="mt-1 flex flex-wrap gap-x-3 text-[11px] text-text-tertiary">
          <span className="font-mono">{pullRequest.fromRef?.displayId} → {pullRequest.toRef?.displayId}</span>
          <span>{pullRequest.author?.user.displayName ?? pullRequest.author?.user.name}</span>
          {pullRequest.updatedDate && <span>{new Date(pullRequest.updatedDate).toLocaleString(language)}</span>}
          {reviewers.length > 0 && <span>{t('prs.verdicts', { approved, needsWork, total: reviewers.length })}</span>}
          {(pullRequest.properties?.commentCount ?? 0) > 0 && <span>{t('prs.comments', { comments: pullRequest.properties!.commentCount })}</span>}
        </span>
      </button>
    </li>
  );
}

function List({ role, title, onOpen }: { role: 'REVIEWER' | 'AUTHOR'; title: string; onOpen: (ref: PullRequestRef) => void }) {
  const { t, i18n } = useTranslation('board');
  const query = usePullRequests(role, true);
  const values = query.data?.values ?? [];
  return (
    <section aria-label={title} className="min-w-0 flex-1 basis-[320px]">
      <h2 className="mb-2 flex items-center gap-2 text-xs font-semibold uppercase tracking-wide text-text-secondary">
        {title}
        {query.data && <span className="font-normal text-text-tertiary">{values.length}</span>}
      </h2>
      {query.isLoading && <p className="text-sm text-text-secondary">{t('prs.loading')}</p>}
      {query.error && <p role="alert" className="whitespace-pre-wrap text-sm text-state-error-fg">{messageOf(query.error)}</p>}
      {query.data && values.length === 0 && <p className="text-sm text-text-tertiary">{t('prs.none')}</p>}
      <ul className="space-y-2">
        {values.map(pullRequest => (
          <Row key={`${pullRequest.toRef?.repository?.slug}:${pullRequest.id}`} pullRequest={pullRequest} onOpen={onOpen} language={i18n.language} />
        ))}
      </ul>
    </section>
  );
}

/**
 * The user's open pull requests on the Bitbucket server: those waiting for their review and those
 * they opened. A row opens the pull request for reading, commenting, a verdict and a review.
 */
export function PullRequestsTab({ connected, url }: { connected: boolean; url: string | null }) {
  const { t } = useTranslation('board');
  const [open, setOpen] = useState<PullRequestRef | null>(null);
  if (!connected) {
    return (
      <div className="mx-auto mt-16 max-w-md space-y-3 px-4 text-center">
        <h2 className="text-base font-semibold text-text-primary">{t('prs.setupTitle')}</h2>
        <p className="text-sm text-text-secondary">{url ? t('setup.noToken', { url }) : t('prs.noAddress')}</p>
        <button type="button" onClick={() => void openSettingsAt(Route.SETTINGS_INTEGRATIONS)} className="rounded bg-accent-primary px-3 py-1.5 text-sm text-accent-primary-fg hover:bg-accent-primary-hover">
          {t('setup.open')}
        </button>
      </div>
    );
  }
  return (
    <div className="flex min-h-0 flex-1 flex-wrap content-start gap-4 overflow-y-auto px-4 py-3">
      <List role="REVIEWER" title={t('prs.toReview')} onOpen={setOpen} />
      <List role="AUTHOR" title={t('prs.mine')} onOpen={setOpen} />
      {open && <PullRequestView pullRequest={open} onClose={() => setOpen(null)} />}
    </div>
  );
}
