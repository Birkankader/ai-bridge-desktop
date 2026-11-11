import { useEffect, useRef, useState, type FormEvent } from 'react';
import { getAdapter } from '@/adapters';
import { Dialog } from '@/components/Dialog';
import { useTranslation } from '@/i18n';
import type { BitbucketPullRequest, BitbucketUser } from '@/shared';
import { messageOf, usePullRequestDraft, useWorkActions } from './useWork';

const FIELD = 'w-full rounded border border-border-default bg-surface-overlay px-2 py-1.5 text-sm text-text-primary';
const QUIET = 'rounded border border-border-default px-2 py-1 text-xs text-text-primary hover:bg-surface-hover disabled:opacity-50';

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
    <Dialog label={t('pr.label')} onClose={onClose} className="w-[min(640px,100%)]">
      <form onSubmit={create} className="max-h-[calc(100dvh-2rem)] space-y-3 overflow-y-auto rounded-lg border border-border-default bg-surface-raised p-4 shadow-xl">
        <h2 className="text-base font-semibold text-text-primary">{t('pr.title')}</h2>
        {draft.isLoading && <p className="text-sm text-text-secondary">{t('pr.loading')}</p>}
        {draft.error && <p role="alert" className="whitespace-pre-wrap text-sm text-state-error-fg">{messageOf(draft.error)}</p>}
        {made && (
          <div className="space-y-2">
            <p className="text-sm text-text-primary">{t('pr.made', { id: made.id })}</p>
            {pullRequestUrl(made) && <button type="button" className={QUIET} onClick={() => openUrl(pullRequestUrl(made)!)}>{t('pr.openInBitbucket')}</button>}
          </div>
        )}
        {data && !made && (
          <>
            <p className="text-xs text-text-secondary">
              <span className="font-mono">{data.repository.projectKey}/{data.repository.slug}</span>
              {' · '}
              <span className="font-mono">{data.branch}</span>
            </p>
            {open.length > 0 && (
              <div className="rounded border border-state-warning-border bg-state-warning-bg px-3 py-2 text-xs text-state-warning-fg">
                {t('pr.alreadyOpen')}
                {open.map(each => (
                  <button key={each.id} type="button" className="ms-2 underline" onClick={() => { const url = pullRequestUrl(each); if (url) openUrl(url); }}>
                    #{each.id} {each.title}
                  </button>
                ))}
              </div>
            )}
            {unpushed && (
              <div className="flex items-center gap-2 rounded border border-border-default px-3 py-2 text-xs text-text-secondary">
                <span className="min-w-0 flex-1">{data.upstream === null ? t('pr.neverPushed') : t('pr.ahead', { ahead: data.ahead })}</span>
                <button type="button" className={QUIET} disabled={busy !== null} onClick={() => void run('push', () => actions.push(workingDir))}>
                  {busy === 'push' ? t('pr.pushing') : t('pr.push')}
                </button>
              </div>
            )}
            <label className="block space-y-1">
              <span className="text-xs font-medium text-text-secondary">{t('pr.titleField')}</span>
              <input value={title} onChange={event => setTitle(event.target.value)} className={FIELD} maxLength={255} />
            </label>
            <label className="block space-y-1">
              <span className="text-xs font-medium text-text-secondary">{t('pr.target')}</span>
              <input value={target} onChange={event => setTarget(event.target.value)} className={`${FIELD} font-mono text-xs`} spellCheck={false} />
            </label>
            <div className="space-y-1">
              <div className="flex items-center gap-2">
                <label htmlFor="pr-description" className="flex-1 text-xs font-medium text-text-secondary">{t('pr.description')}</label>
                <button
                  type="button"
                  className={QUIET}
                  disabled={busy !== null || !target.trim()}
                  onClick={() => void run('write', async () => setDescription(await actions.writeDescription(workingDir, target.trim(), issueKey)))}
                >
                  {busy === 'write' ? t('pr.writing') : t('pr.write')}
                </button>
              </div>
              <textarea id="pr-description" value={description} onChange={event => setDescription(event.target.value)} rows={8} className={`${FIELD} font-mono text-xs`} />
            </div>
            <div className="space-y-1">
              <label htmlFor="pr-reviewers" className="text-xs font-medium text-text-secondary">{t('pr.reviewers')}</label>
              {reviewers.length > 0 && (
                <div className="flex flex-wrap gap-1">
                  {reviewers.map(user => (
                    <button key={user.name} type="button" title={t('pr.removeReviewer', { name: user.displayName ?? user.name })} onClick={() => setReviewers(list => list.filter(each => each.name !== user.name))} className="rounded-full border border-border-default px-2 py-0.5 text-xs text-text-primary hover:bg-surface-hover">
                      {user.displayName ?? user.name} ×
                    </button>
                  ))}
                </div>
              )}
              <input id="pr-reviewers" value={search} onChange={event => setSearch(event.target.value)} placeholder={t('pr.searchReviewers')} className={FIELD} />
              {found.length > 0 && (
                <ul className="max-h-32 overflow-y-auto rounded border border-border-subtle">
                  {found.filter(user => !reviewers.some(each => each.name === user.name)).map(user => (
                    <li key={user.name}>
                      <button type="button" onClick={() => { setReviewers(list => [...list, user]); setSearch(''); setFound([]); }} className="block w-full px-2 py-1 text-start text-sm text-text-primary hover:bg-surface-hover">
                        {user.displayName ?? user.name} <span className="text-xs text-text-tertiary">{user.name}</span>
                      </button>
                    </li>
                  ))}
                </ul>
              )}
            </div>
          </>
        )}
        {error && <p role="alert" className="whitespace-pre-wrap text-sm text-state-error-fg">{error}</p>}
        <div className="flex justify-end gap-2 pt-1">
          <button type="button" onClick={onClose} className="rounded px-3 py-1.5 text-sm text-text-secondary hover:bg-surface-hover">{made ? t('detail.close') : t('cancel')}</button>
          {data && !made && (
            <button type="submit" disabled={busy !== null || !title.trim() || !target.trim() || data.upstream === null} className="rounded bg-accent-primary px-3 py-1.5 text-sm text-accent-primary-fg hover:bg-accent-primary-hover disabled:opacity-50">
              {busy === 'create' ? t('pr.creating') : t('pr.create')}
            </button>
          )}
        </div>
      </form>
    </Dialog>
  );
}
