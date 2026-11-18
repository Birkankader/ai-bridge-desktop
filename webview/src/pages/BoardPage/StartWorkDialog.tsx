import { useEffect, useMemo, useState, type FormEvent } from 'react';
import { useNavigate } from 'react-router-dom';
import { Dialog } from '@/components/Dialog';
import { Select, type SelectOption } from '@/components/Select';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { displayNameOf, useProjectsList } from '@/hooks/useProjectsList';
import { useTranslation } from '@/i18n';
import { setPendingFirstMessage, type PendingFirstMessage } from '@/pages/ChatPage/ChatInput/composerEvents';
import { Route, routeToPath, withWorkingDir } from '@/router/routes';
import type { JiraIssuePromptAnswer } from '@/shared';
import { LoadingStatus } from './BoardSkeletons';
import { BTN_PRIMARY, BTN_QUIET, FIELD } from './boardLook';
import { useIssue } from './useBoard';
import { messageOf, useWorkActions } from './useWork';

/** The language the model writes the task in: the one the app is shown in. */
export function languageOf(locale: string | undefined): string | null {
  if (!locale) return null;
  try {
    return new Intl.DisplayNames(['en'], { type: 'language' }).of(locale) ?? null;
  } catch {
    return null;
  }
}

/** The answer's text and the pictures and files its message carries, for the new chat. */
export function firstMessageOf(workingDir: string, answer: JiraIssuePromptAnswer): PendingFirstMessage {
  const images: PendingFirstMessage['images'] = [];
  const files: PendingFirstMessage['files'] = [];
  for (const item of answer.attachments) {
    const fileName = item.attachment.filename || 'file';
    if (item.attach === 'image' && item.base64 && item.mimeType) {
      images.push({ fileName, mimeType: item.mimeType, base64: item.base64, size: Math.floor(item.base64.length * 3 / 4) });
    } else if (item.attach === 'file' && item.path) {
      files.push({ fileName, absolutePath: item.path, size: item.attachment.size });
    }
  }
  return { workingDir, text: answer.prompt, images, files };
}

type Stage = 'idle' | 'branch' | 'prompt';

/**
 * Start a chat from an issue: pick the project folder, optionally put it on the issue's branch
 * (`feature/KEY-123-summary`, made when it does not exist), and open a new chat there that starts at
 * once. Its first message is the task as the model wrote it from the issue, its comments and its
 * attachments, with the pictures and text files attached; when the model cannot be reached the
 * dialog says why and the user chooses to try again or to start with the issue's own text.
 */
export function StartWorkDialog({ issueKey, onClose }: { issueKey: string; onClose: () => void }) {
  const { t, i18n } = useTranslation('board');
  const navigate = useNavigate();
  const actions = useWorkActions();
  const issue = useIssue(issueKey);
  const here = useWorkingDirOrNull()?.workingDirectory ?? null;
  const { projects, projectMeta, isLoading } = useProjectsList();
  const [folder, setFolder] = useState('');
  const [branch, setBranch] = useState('');
  const [useBranch, setUseBranch] = useState(true);
  const [stage, setStage] = useState<Stage>('idle');
  const [error, setError] = useState('');
  // The issue's own text, kept when the model did not write the task, for the user to choose.
  const [unwritten, setUnwritten] = useState<JiraIssuePromptAnswer | null>(null);
  const busy = stage !== 'idle';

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

  const open = (workingDir: string, answer: JiraIssuePromptAnswer) => {
    // The new chat's composer sends it once its own draft has loaded.
    setPendingFirstMessage(firstMessageOf(workingDir, answer));
    navigate(withWorkingDir(routeToPath(Route.NEW_SESSION), workingDir));
    onClose();
  };

  const writeAndOpen = async (workingDir: string) => {
    setStage('prompt');
    const answer = await actions.writePrompt(issueKey, languageOf(i18n.language));
    if (answer.written) {
      open(workingDir, answer);
      return;
    }
    setUnwritten(answer);
    setError(t('start.notWritten', { error: answer.error ?? '' }));
    setStage('idle');
  };

  const start = async (event: FormEvent) => {
    event.preventDefault();
    if (!folder || busy) return;
    setError('');
    setUnwritten(null);
    try {
      setStage('branch');
      await actions.startWork(issueKey, folder, useBranch && branch.trim() ? branch.trim() : null);
      await writeAndOpen(folder);
    } catch (caught) {
      setError(messageOf(caught));
      setStage('idle');
    }
  };

  const tryAgain = async () => {
    if (busy) return;
    setError('');
    setUnwritten(null);
    try {
      await writeAndOpen(folder);
    } catch (caught) {
      setError(messageOf(caught));
      setStage('idle');
    }
  };

  const progress = stage === 'branch' ? t('start.switching') : stage === 'prompt' ? t('start.writing') : '';

  return (
    <Dialog label={t('start.label', { key: issueKey })} onClose={onClose} className="flex !max-h-full w-[min(520px,100%)] flex-col">
      <form onSubmit={start} className="board-dialog">
        <div className="board-dialog__head">
          <div className="min-w-0 flex-1">
            <h2 className="board-dialog__title">{t('start.title', { key: issueKey })}</h2>
            <p className="board-hint mt-1.5 !text-label !text-text-secondary">{t('start.hint')}</p>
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
                  onChange={value => { setFolder(value); setUnwritten(null); }}
                  ariaLabel={t('start.folder')}
                  searchPlaceholder={t('start.searchFolders')}
                  noMatchLabel={t('start.noFolders')}
                  className={`${FIELD} text-start`}
                />
              )}
          </div>
          <div className="space-y-1.5">
            <label className="board-label flex items-center gap-2">
              <input type="checkbox" className="board-check" checked={useBranch} disabled={busy} onChange={event => { setUseBranch(event.target.checked); setUnwritten(null); }} />
              {t('start.useBranch')}
            </label>
            <input
              value={branch}
              onChange={event => { setBranch(event.target.value); setUnwritten(null); }}
              disabled={!useBranch || busy}
              aria-label={t('start.branch')}
              spellCheck={false}
              dir="ltr"
              data-code=""
              className={FIELD}
            />
            <p className="board-hint">{t('start.branchHint')}</p>
          </div>
          {stage === 'prompt' && (
            <div className="space-y-1">
              <LoadingStatus text={progress} />
              <p className="board-hint">{t('start.writingHint')}</p>
            </div>
          )}
          {error && <p role="alert" className="board-note whitespace-pre-wrap px-3 py-2 text-base" data-tone="blocked">{error}</p>}
        </div>
        <div className="board-dialog__foot justify-end">
          <button type="button" onClick={onClose} className={BTN_QUIET} data-size="lg">{t('cancel')}</button>
          {unwritten ? (
            <>
              <button type="button" onClick={() => open(folder, unwritten)} className={BTN_QUIET} data-size="lg">{t('start.useIssueText')}</button>
              <button type="button" onClick={() => { void tryAgain(); }} className={BTN_PRIMARY} data-size="lg">{t('start.tryAgain')}</button>
            </>
          ) : (
            <button type="submit" disabled={!folder || busy || !issue.data} className={BTN_PRIMARY} data-size="lg">
              {busy ? progress : t('start.start')}
            </button>
          )}
        </div>
      </form>
    </Dialog>
  );
}
