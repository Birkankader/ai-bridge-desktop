import { useEffect, useMemo, useState, type FormEvent } from 'react';
import { useNavigate } from 'react-router-dom';
import { Dialog } from '@/components/Dialog';
import { Select, type SelectOption } from '@/components/Select';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { displayNameOf, useProjectsList } from '@/hooks/useProjectsList';
import { useTranslation } from '@/i18n';
import { setPendingComposerText } from '@/pages/ChatPage/ChatInput/composerEvents';
import { Route, routeToPath, withWorkingDir } from '@/router/routes';
import { useIssue } from './useBoard';
import { messageOf, useWorkActions } from './useWork';

const FIELD = 'w-full rounded border border-border-default bg-surface-overlay px-2 py-1.5 text-sm text-text-primary';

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
    <Dialog label={t('start.label', { key: issueKey })} onClose={onClose} className="w-[min(520px,100%)]">
      <form onSubmit={start} className="space-y-3 rounded-lg border border-border-default bg-surface-raised p-4 shadow-xl">
        <div>
          <h2 className="text-base font-semibold text-text-primary">{t('start.title', { key: issueKey })}</h2>
          <p className="mt-1 text-xs text-text-secondary">{t('start.hint')}</p>
        </div>
        <div className="space-y-1">
          <span className="text-xs font-medium text-text-secondary">{t('start.folder')}</span>
          {options.length === 0
            ? <p className="text-sm text-text-tertiary">{isLoading ? t('loading') : t('start.noFolders')}</p>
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
        <div className="space-y-1">
          <label className="flex items-center gap-2 text-xs font-medium text-text-secondary">
            <input type="checkbox" checked={useBranch} onChange={event => setUseBranch(event.target.checked)} />
            {t('start.useBranch')}
          </label>
          <input
            value={branch}
            onChange={event => setBranch(event.target.value)}
            disabled={!useBranch}
            aria-label={t('start.branch')}
            spellCheck={false}
            className={`${FIELD} font-mono text-xs disabled:opacity-50`}
          />
          <p className="text-[11px] text-text-tertiary">{t('start.branchHint')}</p>
        </div>
        {error && <p role="alert" className="whitespace-pre-wrap text-sm text-state-error-fg">{error}</p>}
        <div className="flex justify-end gap-2 pt-1">
          <button type="button" onClick={onClose} className="rounded px-3 py-1.5 text-sm text-text-secondary hover:bg-surface-hover">{t('cancel')}</button>
          <button type="submit" disabled={!folder || busy || !issue.data} className="rounded bg-accent-primary px-3 py-1.5 text-sm text-accent-primary-fg hover:bg-accent-primary-hover disabled:opacity-50">
            {busy ? t('start.starting') : t('start.start')}
          </button>
        </div>
      </form>
    </Dialog>
  );
}
