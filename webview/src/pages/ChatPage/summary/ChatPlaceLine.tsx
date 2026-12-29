import { FolderIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import { showChangesInDock } from '../changes/changesDock';
import { setPanelOpen } from '../panels/panelState';
import { BranchIcon } from './BranchIcon';
import { isRepository, useGitSummary } from './gitSummary';
import type { SummaryFolder } from './SummaryColumn';

const BUTTON = 'flex min-w-0 items-center gap-1 rounded px-1 py-0.5 hover:bg-surface-hover hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus';

/**
 * Where the chat works, under the composer: the folder and its branch, whatever else is open or
 * closed. The folder opens the project's files, the branch its changes.
 */
export function ChatPlaceLine({ folder, name }: { folder: SummaryFolder; name?: string }) {
  const { t } = useTranslation('chat');
  const summary = useGitSummary(folder.path);
  return (
    <div data-chat-place className="mx-auto flex w-full max-w-column items-center gap-2 px-4 pb-1.5 text-caption text-text-tertiary">
      <button type="button" className={BUTTON} title={folder.path} aria-label={t('summary.openFiles', { folder: name ?? folder.name })} onClick={() => setPanelOpen('files', true)}>
        <FolderIcon aria-hidden className="h-3.5 w-3.5 shrink-0" />
        <span className="truncate">{name ?? folder.name}</span>
      </button>
      {summary && isRepository(summary) && (
        <button
          type="button"
          className={BUTTON}
          title={t('summary.openChanges')}
          aria-label={t('summary.openBranch', { branch: summary.branch ?? t('git.detached') })}
          onClick={() => showChangesInDock({ view: 'tree', folder: folder.path })}
        >
          <BranchIcon className="h-3.5 w-3.5 shrink-0" />
          <span dir="ltr" className="truncate font-mono">{summary.branch ?? t('git.detached')}</span>
        </button>
      )}
    </div>
  );
}
