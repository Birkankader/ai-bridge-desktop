import { useEffect, useMemo, useState, type FormEvent } from 'react';
import { useNavigate } from 'react-router-dom';
import { Dialog } from '@/components/Dialog';
import { Select, type SelectOption } from '@/components/Select';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { displayNameOf, useProjectsList } from '@/hooks/useProjectsList';
import { useTranslation } from '@/i18n';
import { setPendingComposerText } from '@/pages/ChatPage/ChatInput/composerEvents';
import { Route, routeToPath, withWorkingDir } from '@/router/routes';
import { LoadingStatus } from './BoardSkeletons';
import { BTN_PRIMARY, BTN_QUIET, FIELD } from './boardLook';
import { useIssue } from './useBoard';
import { messageOf, useWorkActions } from './useWork';

/**
 * Start a chat from an issue: pick the project folder, optionally put it on the issue's branch
 * (`feature/KEY-123-summary`, made when it does not exist), and open a new chat there whose
 * composer holds the issue's title, description and acceptance criteria. Nothing is sent: the
 * user reads the message and sends it.
 */
export function StartWorkDialog({ issueKey, onClose }: { issueKey: string; onClose: () => void }) {
  const { t } = useTranslation('board');
  const navigate = useNavigate();
  const actions = useWorkActions();
  const issue = useIssue(issueKey);
  const here = useWorkingDirOrNull()?.workingDirectory ?? null;
  const { projects, projectMeta, isLoading } = useProjectsList();
  const [folder, setFolder] = useState('');
  const [branch, setBranch] = useState('');
  const [useBranch, setUseBranch] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');

  const options = useMemo<SelectOption[]>(() => projects.map(project => ({
    value: project.path,
    label: `${displayNameOf(project, projectMeta)} · ${project.path}`,
  })), [projects, projectMeta]);

  // The folder the issue was started in before, else the window's own, else the first project.
  const work = issue.data?.work ?? null;
  useEffect(() => {
    if (folder || options.length === 0) return;
    const wanted = [work?.workingDir, here].find(path => path && options.some(option => option.value === path));
    setFolder(wanted ?? options[0].value);
  }, [folder, options, work?.workingDir, here]);
  useEffect(() => {
    if (!branch && issue.data) setBranch(work?.branch ?? issue.data.branch);
  }, [branch, issue.data, work?.branch]);

  const start = async (event: FormEvent) => {
    event.preventDefault();
    if (!folder || busy) return;
    setBusy(true);
    setError('');
    try {
      const answer = await actions.startWork(issueKey, folder, useBranch && branch.trim() ? branch.trim() : null);
      // The new chat's composer takes the text once its own draft has loaded.
      setPendingComposerText(answer.prompt, true);
      navigate(withWorkingDir(routeToPath(Route.NEW_SESSION), folder));
      onClose();
    } catch (caught) {
      setError(messageOf(caught));
      setBusy(false);
    }
  };

  return (
    <Dialog label={t('start.label', { key: issueKey })} onClose={onClose} className="flex !max-h-full w-[min(520px,100%)] flex-col">
      <form onSubmit={start} className="board-dialog">
        <div className="board-dialog__head">
          <div className="min-w-0 flex-1">
            <h2 className="board-dialog__title">{t('start.title', { key: issueKey })}</h2>
            <p className="board-hint mt-1.5 !text-[0.9231rem] !text-text-secondary">{t('start.hint')}</p>
          </div>
        </div>
        <div className="board-dialog__body space-y-4">
          <div className="space-y-1.5">
            <span className="board-label block">{t('start.folder')}</span>
            {options.length === 0
              ? isLoading
                ? <><LoadingStatus text={t('loading')} /><span className="board-skel h-8 w-full !rounded-lg" aria-hidden="true" /></>
                : <p className="text-base text-text-tertiary">{t('start.noFolders')}</p>
              : (
                <Select
                  value={folder}
                  options={options}
                  onChange={setFolder}
                  ariaLabel={t('start.folder')}
                  searchPlaceholder={t('start.searchFolders')}
                  noMatchLabel={t('start.noFolders')}
                  className={`${FIELD} text-start`}
                />
              )}
          </div>
          <div className="space-y-1.5">
            <label className="board-label flex items-center gap-2">
              <input type="checkbox" className="board-check" checked={useBranch} onChange={event => setUseBranch(event.target.checked)} />
              {t('start.useBranch')}
            </label>
            <input
              value={branch}
              onChange={event => setBranch(event.target.value)}
              disabled={!useBranch}
              aria-label={t('start.branch')}
              spellCheck={false}
              dir="ltr"
              data-code=""
              className={FIELD}
            />
            <p className="board-hint">{t('start.branchHint')}</p>
          </div>
          {error && <p role="alert" className="board-note whitespace-pre-wrap px-3 py-2 text-base" data-tone="blocked">{error}</p>}
        </div>
        <div className="board-dialog__foot justify-end">
          <button type="button" onClick={onClose} className={BTN_QUIET} data-size="lg">{t('cancel')}</button>
          <button type="submit" disabled={!folder || busy || !issue.data} className={BTN_PRIMARY} data-size="lg">
            {busy ? t('start.starting') : t('start.start')}
          </button>
        </div>
      </form>
    </Dialog>
  );
}
