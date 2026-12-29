import { useEffect, useMemo, useState } from 'react';
import toast from 'react-hot-toast';
import { useNavigate } from 'react-router-dom';
import { DIALOG_REQUEST_TIMEOUT_MS } from '@/api/bridge/Bridge';
import { Dialog } from '@/components/Dialog';
import { Select, type SelectOption } from '@/components/Select';
import { isRemotePage } from '@/config/environment';
import { useBridge } from '@/hooks/useBridge';
import { useGone } from '@/hooks/useGone';
import { displayNameOf, useProjectsList } from '@/hooks/useProjectsList';
import { useTranslation } from '@/i18n';
import { setPendingFirstMessage } from '@/pages/ChatPage/ChatInput/composerEvents';
import { Route, routeToPath, withWorkingDir } from '@/router/routes';
import { MessageType, type BitbucketPullRequest, type BitbucketRepositoryAnswer } from '@/shared';
import { LoadingStatus } from './BoardSkeletons';
import { GrowingTextarea } from '@/components/GrowingTextarea';
import { FIELD } from './boardLook';
import { isCloneOf, useCloneOptions } from './cloneOptions';
import type { ExportEntry } from './commentExport';
import { fixDefaults, fixMessage, type FixBranch } from './commentFix';
import { EntryRow } from './ExportCommentsDialog';
import { rememberedFolders, rememberFolder } from './reviewFolders';
import { messageOf, type PullRequestRef } from './useWork';
import { Button } from '@/components/Button';

/** SWITCH_TO_BITBUCKET_PULL_REQUEST_BRANCH's answer. */
interface SwitchAnswer {
  status: 'ok';
  branch: string;
  switched: 'current' | 'switched' | 'created';
  updated: boolean;
  ahead: number;
  behind: number;
  updateError?: string;
}

/** The picker's last entry: not a folder, it opens the folder dialog. */
const CHOOSE_FOLDER = '\u0000choose';

/**
 * Tick the pull request's failed builds and comments (Bitbucket's, replies included, and the
 * review's drafts as this window holds them) and fix them in a new chat: pick a clone of the
 * repository, put it on the pull request's branch, and the chat starts at once with the ticked
 * ones as its first message. Nothing goes to Bitbucket; the chat commits and pushes nothing unless
 * the user asks it to. Opened from the builds gate (`focus`), only the builds are ticked at first;
 * from the Review drafts tab, the drafts chosen there (`initial`).
 */
export function FixCommentsDialog({ pullRequestRef, pullRequest, url, entries, focus, initial, onClose }: {
  pullRequestRef: PullRequestRef;
  pullRequest: BitbucketPullRequest;
  url: string | null;
  entries: ExportEntry[];
  focus?: 'builds';
  /** The entries ticked at first, by id, instead of the defaults. */
  initial?: ReadonlySet<string>;
  onClose: () => void;
}) {
  const { t, i18n } = useTranslation('board');
  const { send } = useBridge();
  const navigate = useNavigate();
  const { projects, projectMeta, isLoading } = useProjectsList();
  const clones = useCloneOptions(pullRequestRef, projects, project => displayNameOf(project, projectMeta));
  const [picked, setPicked] = useState(() => rememberedFolders(pullRequestRef));
  const [folder, setFolder] = useState('');
  const [useBranch, setUseBranch] = useState(true);
  const [note, setNote] = useState('');
  const [chosen, setChosen] = useState<Set<string>>(() => (
    initial ? new Set(entries.filter(entry => initial.has(entry.id)).map(entry => entry.id)) : fixDefaults(entries, focus)
  ));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const closed = useGone();
  /** Why the folder chosen in the dialog was not taken, said under the picker. */
  const [folderError, setFolderError] = useState('');
  const builds = useMemo(() => entries.filter(entry => entry.kind === 'build'), [entries]);
  const comments = useMemo(() => entries.filter(entry => entry.kind === 'comment'), [entries]);
  const drafts = useMemo(() => entries.filter(entry => entry.kind === 'draft'), [entries]);
  const count = entries.filter(entry => chosen.has(entry.id)).length;
  const branch = pullRequest.fromRef.displayId;
  const remote = isRemotePage();

  // The project folders that are clones, then the folders chosen by hand before, then the dialog.
  const options = useMemo<SelectOption[]>(() => {
    const chosenByHand = picked
      .filter(path => !clones.some(option => option.value === path))
      .map(path => ({ value: path, label: path }));
    const list: SelectOption[] = [...clones, ...chosenByHand];
    // The folder dialog opens on the computer, so a paired device is not offered it.
    if (!remote) list.push({ value: CHOOSE_FOLDER, label: t('review.chooseFolder'), italic: true });
    return list;
  }, [clones, picked, remote, t]);
  const folders = options.filter(option => option.value !== CHOOSE_FOLDER);
  useEffect(() => {
    if (!folder && folders.length > 0) setFolder(folders[0].value);
  }, [folder, folders]);

  const toggle = (id: string, on: boolean) => setChosen(current => {
    const next = new Set(current);
    if (on) next.add(id); else next.delete(id);
    return next;
  });

  // A folder outside the list is taken only when it is a clone of this repository.
  const chooseFolder = async () => {
    setFolderError('');
    try {
      const answer = await send<{ path?: string | null }>(MessageType.OPEN_FOLDER_DIALOG, {}, { timeout: DIALOG_REQUEST_TIMEOUT_MS });
      const path = answer?.path;
      if (!path) return;
      const found = await send<BitbucketRepositoryAnswer>(MessageType.GET_BITBUCKET_REPOSITORY, { workingDir: path });
      if (!isCloneOf(found?.repository, pullRequestRef)) {
        setFolderError(t('review.notAClone', { path, repository: `${pullRequestRef.projectKey}/${pullRequestRef.slug}` }));
        return;
      }
      setPicked(rememberFolder(pullRequestRef, path));
      setFolder(path);
    } catch (caught) {
      setFolderError(messageOf(caught));
    }
  };

  const start = async () => {
    if (!folder || busy || count === 0) return;
    setBusy(true);
    setError('');
    try {
      let on: FixBranch | null = null;
      if (useBranch) {
        // A fetch first: no request timeout shorter than a slow remote takes.
        const answer = await send<SwitchAnswer>(
          MessageType.SWITCH_TO_BITBUCKET_PULL_REQUEST_BRANCH,
          { ...pullRequestRef, workingDir: folder },
          { timeout: 10 * 60_000 },
        );
        if (closed.current) {
          // Git could not be called back: whoever works on in that folder has to know the branch it is on.
          if (answer.switched !== 'current') toast(t('fix.switchedAnyway', { folder, branch: answer.branch }));
          return;
        }
        on = { name: answer.branch, ahead: answer.ahead, behind: answer.behind };
      }
      const text = fixMessage({ t, ref: pullRequestRef, pullRequest, url, entries, chosen, note, branch: on });
      // The new chat's composer sends it once its own draft has loaded.
      setPendingFirstMessage({ workingDir: folder, text, images: [], files: [] });
      navigate(withWorkingDir(routeToPath(Route.NEW_SESSION), folder));
      onClose();
    } catch (caught) {
      setError(messageOf(caught));
      setBusy(false);
    }
  };

  const title = focus === 'builds' ? 'fix.titleBuilds' : 'fix.title';
  const group = (heading: string, list: ExportEntry[]) => list.length > 0 && (
    <section aria-label={heading}>
      <h3 className="board-label mb-1">{heading}</h3>
      <ul className="space-y-0.5">
        {list.map(entry => <EntryRow key={entry.id} entry={entry} checked={chosen.has(entry.id)} onChange={on => toggle(entry.id, on)} language={i18n.language} />)}
      </ul>
    </section>
  );

  return (
    <Dialog label={t(title)} onClose={onClose} className="flex !max-h-full w-[min(640px,100%)] flex-col">
      <div className="board-dialog">
        <div className="board-dialog__head">
          <div className="min-w-0 flex-1">
            <h2 className="board-dialog__title">{t(title)}</h2>
            <p className="mt-1 text-caption text-text-secondary">{t('fix.hint')}</p>
          </div>
        </div>
        <div className="board-dialog__body space-y-4">
          <div className="space-y-1.5">
            <span className="board-label block">{t('fix.folder')}</span>
            {folders.length > 0 ? (
              <Select
                value={folders.some(option => option.value === folder) ? folder : folders[0].value}
                options={options}
                onChange={next => (next === CHOOSE_FOLDER ? void chooseFolder() : setFolder(next))}
                ariaLabel={t('fix.folder')}
                className={`${FIELD} text-start`}
              />
            ) : remote ? (
              isLoading
                ? <LoadingStatus text={t('loading')} />
                : <p className="text-base text-text-tertiary">{t('fix.noClone', { repository: `${pullRequestRef.projectKey}/${pullRequestRef.slug}` })}</p>
            ) : (
              // No clone known yet: nothing to choose from, only the folder dialog.
              <Button onClick={() => void chooseFolder()} disabled={busy}>{t('review.chooseFolder')}</Button>
            )}
            {folders.length === 0 && !remote && !isLoading && (
              <p className="board-hint">{t('fix.noClone', { repository: `${pullRequestRef.projectKey}/${pullRequestRef.slug}` })}</p>
            )}
            {folderError && <p role="alert" className="board-note whitespace-pre-wrap px-3 py-2 text-base" data-tone="blocked">{folderError}</p>}
          </div>
          <div className="space-y-1">
            <label className="board-label flex items-center gap-2">
              <input type="checkbox" className="board-check" checked={useBranch} disabled={busy} onChange={event => setUseBranch(event.target.checked)} />
              {t('fix.useBranch', { branch })}
            </label>
            <p className="board-hint">{t('fix.branchHint')}</p>
          </div>
          {entries.length === 0 && <p className="text-sm text-text-tertiary">{t('fix.none')}</p>}
          {entries.length > 0 && (
            <div className="flex flex-wrap items-center gap-2">
              <Button variant="quiet" onClick={() => setChosen(new Set(entries.map(entry => entry.id)))} disabled={count === entries.length}>{t('export.all')}</Button>
              <Button variant="quiet" onClick={() => setChosen(new Set())} disabled={count === 0}>{t('export.noneChosen')}</Button>
              <span className="text-caption text-text-tertiary" aria-live="polite">{t('export.chosenCount', { n: count, total: entries.length })}</span>
            </div>
          )}
          {group(t('fix.buildsGroup'), builds)}
          {group(t('export.commentsGroup'), comments)}
          {group(t('export.draftsGroup'), drafts)}
          <div className="space-y-1.5">
            <span className="board-label block">{t('fix.note')}</span>
            <GrowingTextarea
              value={note}
              onChange={event => setNote(event.target.value)}
              minRows={2}
              aria-label={t('fix.note')}
              placeholder={t('fix.notePlaceholder')}
              className="w-full rounded-lg border border-border-control bg-surface-overlay px-2 py-1.5 text-sm text-text-primary"
            />
          </div>
          {busy && useBranch && <LoadingStatus text={t('fix.switching', { branch })} />}
          {error && <p role="alert" className="board-note whitespace-pre-wrap px-3 py-2 text-base" data-tone="blocked">{error}</p>}
        </div>
        <div className="board-dialog__foot justify-end">
          <Button variant="quiet" size="lg" onClick={onClose}>{t('cancel')}</Button>
          <Button variant="primary" size="lg" onClick={() => void start()} disabled={busy || count === 0 || !folder}>
            {busy ? t('fix.starting') : t('fix.start', { n: count })}
          </Button>
        </div>
      </div>
    </Dialog>
  );
}
