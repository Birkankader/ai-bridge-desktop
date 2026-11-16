import { useEffect, useRef, useState, type FormEvent } from 'react';
import { CheckCircleIcon, XMarkIcon } from '@heroicons/react/16/solid';
import { getAdapter } from '@/adapters';
import { Dialog } from '@/components/Dialog';
import { useTranslation } from '@/i18n';
import type { BitbucketPullRequest, BitbucketUser } from '@/shared';
import { FormSkeleton, LoadingStatus } from './BoardSkeletons';
import { BTN_LINE, BTN_PRIMARY, BTN_QUIET, FIELD } from './boardLook';
import { GrowingTextarea } from './GrowingTextarea';
import { BranchGlyph } from './IssueMarks';
import { Avatar } from './ReviewMarks';
import { messageOf, usePullRequestDraft, useWorkActions } from './useWork';

export function pullRequestUrl(pullRequest: Pick<BitbucketPullRequest, 'links'>): string | null {
  return pullRequest.links?.self?.[0]?.href ?? null;
}

function openUrl(url: string) {
  void getAdapter().openUrl(url).catch(() => undefined);
}

/**
 * Open a Bitbucket pull request from a folder's branch: the title (`KEY-123: summary`), a
 * description the model can draft from the branch's commits, the target branch and reviewers.
 * A branch that was not pushed is pushed with the Git panel's own push, on a click.
 */
export function PullRequestDialog({ workingDir, issueKey, onClose }: { workingDir: string; issueKey: string | null; onClose: () => void }) {
  const { t } = useTranslation('board');
  const actions = useWorkActions();
  const draft = usePullRequestDraft(workingDir, issueKey);
  const [title, setTitle] = useState('');
  const [target, setTarget] = useState('');
  const [description, setDescription] = useState('');
  const [reviewers, setReviewers] = useState<BitbucketUser[]>([]);
  const [search, setSearch] = useState('');
  const [found, setFound] = useState<BitbucketUser[]>([]);
  const [busy, setBusy] = useState<'push' | 'write' | 'create' | null>(null);
  const [error, setError] = useState('');
  const [made, setMade] = useState<BitbucketPullRequest | null>(null);
  const filled = useRef(false);

  useEffect(() => {
    if (!draft.data || filled.current) return;
    filled.current = true;
    setTitle(draft.data.title);
    setTarget(draft.data.target?.displayId ?? '');
  }, [draft.data]);

  // Reviewers are searched as the user types, a moment after the last key.
  useEffect(() => {
    const text = search.trim();
    if (text.length < 2) { setFound([]); return; }
    let live = true;
    const timer = window.setTimeout(() => {
      actions.users(text).then(users => { if (live) setFound(users); }, () => { if (live) setFound([]); });
    }, 250);
    return () => { live = false; window.clearTimeout(timer); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [search]);

  const run = async (kind: 'push' | 'write' | 'create', work: () => Promise<void>) => {
    setBusy(kind);
    setError('');
    try { await work(); } catch (caught) { setError(messageOf(caught)); } finally { setBusy(null); }
  };
  const data = draft.data;
  const open = (data?.pullRequests?.values ?? []).filter(each => each.state === 'OPEN');
  const unpushed = data ? data.upstream === null || data.ahead > 0 : false;
  const offered = found.filter(user => !reviewers.some(each => each.name === user.name));
  const create = (event: FormEvent) => {
    event.preventDefault();
    void run('create', async () => {
      setMade(await actions.createPullRequest({
        workingDir, title: title.trim(), description, target: target.trim(),
        reviewers: reviewers.map(user => user.name), key: issueKey,
      }));
    });
  };

  return (
    <Dialog label={t('pr.label')} onClose={onClose} className="flex !max-h-full w-[min(640px,100%)] flex-col">
      <form onSubmit={create} className="board-dialog">
        <div className="board-dialog__head">
          <div className="min-w-0 flex-1">
            <h2 className="board-dialog__title">{t('pr.title')}</h2>
            {data && !made && (
              <p className="mt-2 flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1 font-mono text-caption text-text-secondary">
                <span dir="ltr">{data.repository.projectKey}/{data.repository.slug}</span>
                <span className="inline-flex min-w-0 items-center gap-1">
                  <BranchGlyph className="shrink-0 text-text-tertiary" />
                  <span className="truncate" dir="ltr">{data.branch}</span>
                </span>
              </p>
            )}
          </div>
        </div>
        <div className="board-dialog__body space-y-4">
          {draft.isLoading && <><LoadingStatus text={t('pr.loading')} /><FormSkeleton fields={3} /></>}
          {draft.error && <p role="alert" className="board-note whitespace-pre-wrap px-3 py-2 text-base" data-tone="blocked">{messageOf(draft.error)}</p>}
          {made && (
            <div className="flex flex-col items-start gap-3 py-2">
              <p className="flex items-center gap-2 text-body font-medium text-text-primary">
                <CheckCircleIcon width={16} height={16} className="shrink-0 text-state-success-fg" aria-hidden="true" />
                {t('pr.made', { id: made.id })}
              </p>
              {pullRequestUrl(made) && <button type="button" className={BTN_LINE} onClick={() => openUrl(pullRequestUrl(made)!)}>{t('pr.openInBitbucket')}</button>}
            </div>
          )}
          {data && !made && (
            <>
              {open.length > 0 && (
                <div className="board-note px-3 py-2 text-label" data-tone="caution">
                  {t('pr.alreadyOpen')}
                  {open.map(each => (
                    <button key={each.id} type="button" className="ms-2 rounded underline underline-offset-2 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus" onClick={() => { const url = pullRequestUrl(each); if (url) openUrl(url); }}>
                      #{each.id} {each.title}
                    </button>
                  ))}
                </div>
              )}
              {unpushed && (
                <div className="board-note flex items-center gap-2 py-1.5 pe-1.5 ps-3 text-label">
                  <span className="min-w-0 flex-1">{data.upstream === null ? t('pr.neverPushed') : t('pr.ahead', { ahead: data.ahead })}</span>
                  <button type="button" className={BTN_LINE} disabled={busy !== null} onClick={() => void run('push', () => actions.push(workingDir))}>
                    {busy === 'push' ? t('pr.pushing') : t('pr.push')}
                  </button>
                </div>
              )}
              <div className="grid gap-4 sm:grid-cols-[minmax(0,1fr)_minmax(0,200px)]">
                <label className="block space-y-1.5">
                  <span className="board-label block">{t('pr.titleField')}</span>
                  <input value={title} onChange={event => setTitle(event.target.value)} className={FIELD} maxLength={255} />
                </label>
                <label className="block space-y-1.5">
                  <span className="board-label block">{t('pr.target')}</span>
                  <input value={target} onChange={event => setTarget(event.target.value)} className={FIELD} data-code="" dir="ltr" spellCheck={false} />
                </label>
              </div>
              <div className="space-y-1.5">
                <div className="flex items-end gap-2">
                  <label htmlFor="pr-description" className="board-label flex-1">{t('pr.description')}</label>
                  <button
                    type="button"
                    className={`${BTN_QUIET} !min-h-[22px] !px-2`}
                    disabled={busy !== null || !target.trim()}
                    onClick={() => void run('write', async () => setDescription(await actions.writeDescription(workingDir, target.trim(), issueKey)))}
                  >
                    {busy === 'write' ? t('pr.writing') : t('pr.write')}
                  </button>
                </div>
                <GrowingTextarea id="pr-description" value={description} onChange={event => setDescription(event.target.value)} minRows={8} maxHeight={560} className={FIELD} data-code="" />
              </div>
              <div className="space-y-1.5">
                <label htmlFor="pr-reviewers" className="board-label block">{t('pr.reviewers')}</label>
                {reviewers.length > 0 && (
                  <div className="flex flex-wrap gap-1.5">
                    {reviewers.map(user => (
                      <button key={user.name} type="button" title={t('pr.removeReviewer', { name: user.displayName ?? user.name })} onClick={() => setReviewers(list => list.filter(each => each.name !== user.name))} className={`${BTN_LINE} !gap-1.5 !pe-2 !ps-1`} data-shape="pill">
                        <Avatar name={user.displayName ?? user.name} size={18} />
                        {user.displayName ?? user.name}
                        <XMarkIcon width={12} height={12} className="text-text-tertiary" aria-hidden="true" />
                      </button>
                    ))}
                  </div>
                )}
                <input id="pr-reviewers" value={search} onChange={event => setSearch(event.target.value)} placeholder={t('pr.searchReviewers')} className={FIELD} />
                {offered.length > 0 && (
                  <ul className="max-h-36 overflow-y-auto rounded-lg border border-border-default p-1">
                    {offered.map(user => (
                      <li key={user.name}>
                        <button type="button" onClick={() => { setReviewers(list => [...list, user]); setSearch(''); setFound([]); }} className="flex w-full items-center gap-2 rounded-md px-2 py-1 text-start text-body text-text-primary hover:bg-surface-hover focus-visible:bg-surface-hover focus-visible:outline-none">
                          <Avatar name={user.displayName ?? user.name} size={18} />
                          <span className="min-w-0 truncate">{user.displayName ?? user.name}</span>
                          <span className="font-mono text-caption text-text-tertiary">{user.name}</span>
                        </button>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            </>
          )}
          {error && <p role="alert" className="board-note whitespace-pre-wrap px-3 py-2 text-base" data-tone="blocked">{error}</p>}
        </div>
        <div className="board-dialog__foot justify-end">
          <button type="button" onClick={onClose} className={BTN_QUIET} data-size="lg">{made ? t('detail.close') : t('cancel')}</button>
          {data && !made && (
            <button type="submit" disabled={busy !== null || !title.trim() || !target.trim() || data.upstream === null} className={BTN_PRIMARY} data-size="lg">
              {busy === 'create' ? t('pr.creating') : t('pr.create')}
            </button>
          )}
        </div>
      </form>
    </Dialog>
  );
}
