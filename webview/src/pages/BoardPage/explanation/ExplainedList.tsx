import { BookOpenIcon } from '@heroicons/react/24/outline';
import { Button } from '@/components/Button';
import { useTranslation } from '@/i18n';
import type { BitbucketExplanationSummary } from '@/shared';
import { allIn } from '../boardFilter';
import { ago } from '../ReviewMarks';
import type { PullRequestRef } from '../useWork';
import { refOfKey } from './chapters';

/** The one pull request the search field names: any the server has, merged ones and other people's too. */
export function NamedPullRequest({ pullRequest, onOpen, onExplain }: {
  pullRequest: PullRequestRef; onOpen: () => void; onExplain: () => void;
}) {
  const { t } = useTranslation('board');
  const name = `${pullRequest.projectKey}/${pullRequest.slug} #${pullRequest.id}`;
  return (
    <div className="explain-named" data-pr-named={name}>
      <span className="min-w-0 flex-1 truncate">{t('explain.named', { name })}</span>
      <Button size="sm" onClick={onOpen}>{t('explain.openNamed')}</Button>
      <Button size="sm" variant="primary" onClick={onExplain} title={t('explain.openHint')}>
        <BookOpenIcon width={14} height={14} aria-hidden="true" />{t('explain.open')}
      </Button>
    </div>
  );
}

/** The search's words against what a row of the list shows. */
export function explanationMatches(each: BitbucketExplanationSummary, words: readonly string[]): boolean {
  return allIn(words, [each.key, `#${each.key.split('/').pop()}`, each.title, each.author, each.headline]);
}

/** The explanations on this computer, under the lists: a merged pull request is in none of those. */
export function ExplainedList({ explanations, onOpen }: { explanations: BitbucketExplanationSummary[]; onOpen: (ref: PullRequestRef) => void }) {
  const { t, i18n } = useTranslation('board');
  if (explanations.length === 0) return null;
  return (
    <section aria-label={t('explain.list')} className="min-w-0 basis-full" data-explained="">
      <h2 className="mb-2.5 flex items-center gap-2 text-body font-semibold text-text-primary">
        {t('explain.list')}
        <span className="board-column__count text-caption font-normal text-text-secondary">{explanations.length}</span>
      </h2>
      <ul className="explain-list">
        {explanations.map(each => {
          const ref = refOfKey(each.key);
          return (
            <li key={each.key}>
              <button type="button" disabled={!ref} onClick={() => ref && onOpen(ref)} data-explained-key={each.key}>
                <span className="explain-list__meta">
                  <span dir="ltr">{ref ? `${ref.projectKey}/${ref.slug} #${ref.id}` : each.key}</span>
                  {each.author && <span>{each.author}</span>}
                  {each.explainedAt && <span>{ago(each.explainedAt, i18n.language)}</span>}
                </span>
                <strong>{each.title || each.key}</strong>
                {each.headline && <span>{each.headline}</span>}
              </button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
