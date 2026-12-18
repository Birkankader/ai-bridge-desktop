import { XMarkIcon } from '@heroicons/react/20/solid';
import { useTranslation } from '@/i18n';
import type { GitReview, GitReviewDraft } from '@/shared';

const VERDICT_TEXT: Record<GitReview['verdict'], string> = {
  ready: 'text-state-success-fg',
  changes: 'text-state-warning-fg',
  blocked: 'text-state-error-fg',
};
const VERDICT_RING: Record<GitReview['verdict'], string> = {
  ready: 'border-state-success-fg',
  changes: 'border-state-warning-fg',
  blocked: 'border-state-error-fg',
};

const SEVERITY_TONE: Record<string, string> = {
  bug: 'text-state-error-fg',
  risk: 'text-state-warning-fg',
  unused: 'text-text-tertiary',
};

/** Bugs first, then risks, then small things, then unused code, each in the reviewer's order. */
export function orderDrafts(drafts: readonly GitReviewDraft[]): GitReviewDraft[] {
  const rank = (draft: GitReviewDraft) => (draft.severity === 'bug' ? 0 : draft.severity === 'risk' ? 1 : draft.severity === 'unused' ? 3 : 2);
  return drafts.map((draft, index) => ({ draft, index }))
    .sort((a, b) => rank(a.draft) - rank(b.draft) || a.index - b.index)
    .map(({ draft }) => draft);
}

/**
 * The review of the working tree's changes: the score and verdict the Board would give a pull
 * request, the reviewer's summary and its comments, a comment on a changed file opening that file's
 * diff. Nothing in it is saved or posted; it stays until it is closed or the folder changes.
 */
export function GitReviewResult({ review, files, onOpen, onClose }: {
  review: GitReview;
  /** The changed files' paths: a comment on one of them opens its diff. */
  files: ReadonlySet<string>;
  onOpen: (path: string) => void;
  onClose: () => void;
}) {
  const { t } = useTranslation('chat');
  const drafts = orderDrafts(review.drafts);
  return (
    <section aria-label={t('git.reviewTitle')} className="flex shrink-0 flex-col gap-1.5 rounded-md border border-border-subtle p-2">
      <div className="flex items-center gap-2">
        <span
          className={`grid h-8 w-8 shrink-0 place-items-center rounded-full border-2 text-label font-semibold tabular-nums ${VERDICT_RING[review.verdict]} ${VERDICT_TEXT[review.verdict]}`}
          role="img"
          aria-label={t('git.reviewScore', { score: review.score })}
        >
          {review.score}
        </span>
        <span className="min-w-0 flex-1">
          <span className={`block text-label font-semibold ${VERDICT_TEXT[review.verdict]}`}>
            {t(`git.verdict.${review.verdict}`)}
          </span>
          <span className="block text-caption text-text-tertiary">
            {t('git.reviewOf', { count: review.files })}
          </span>
        </span>
        <button
          type="button"
          onClick={onClose}
          aria-label={t('git.reviewClose')}
          title={t('git.reviewClose')}
          className="grid h-5 w-5 shrink-0 place-items-center rounded text-text-secondary hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
        >
          <XMarkIcon className="h-3.5 w-3.5" aria-hidden />
        </button>
      </div>
      {review.summary && <p dir="auto" className="m-0 whitespace-pre-wrap text-caption text-text-primary">{review.summary}</p>}
      {drafts.length === 0 && <p className="m-0 text-caption text-text-secondary">{t('git.reviewNoComments')}</p>}
      {drafts.length > 0 && (
        <ul className="m-0 flex list-none flex-col gap-1 p-0">
          {drafts.map((draft, index) => {
            const path = draft.anchor?.path;
            const place = path ? (draft.anchor?.line ? `${path}:${draft.anchor.line}` : path) : null;
            const severity = draft.severity && ['bug', 'risk', 'nit', 'unused'].includes(draft.severity) ? draft.severity : 'nit';
            return (
              <li key={index} className="flex flex-col gap-0.5 rounded-sm px-1 py-0.5 hover:bg-surface-hover">
                <span className="flex min-w-0 items-center gap-1.5 text-caption">
                  <span className={`shrink-0 font-semibold ${SEVERITY_TONE[severity] ?? 'text-text-tertiary'}`}>
                    {t(`git.severity.${severity}`)}
                  </span>
                  {place && (path && files.has(path)
                    ? (
                      <button
                        type="button"
                        dir="ltr"
                        onClick={() => onOpen(path)}
                        className="min-w-0 truncate font-mono text-text-link hover:underline focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
                        title={t('git.reviewOpenFile', { path })}
                      >
                        {place}
                      </button>
                    )
                    : <span dir="ltr" className="min-w-0 truncate font-mono text-text-tertiary">{place}</span>)}
                </span>
                <span dir="auto" className="whitespace-pre-wrap text-caption text-text-primary">{draft.text}</span>
              </li>
            );
          })}
        </ul>
      )}
      {review.withheld.length > 0 && (
        <p className="m-0 text-caption text-text-tertiary" title={review.withheld.join('\n')}>
          {t('git.reviewWithheld', { count: review.withheld.length })}
        </p>
      )}
    </section>
  );
}
