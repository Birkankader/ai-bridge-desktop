import { useTranslation } from '@/i18n';
import { togglePanel, usePanelOpen } from '@/pages/ChatPage/panels/panelState';

/** The branch glyph: the icon set has none, and the review's project headers draw the same one. */
export function GitBranchIcon({ className }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.25" aria-hidden="true">
      <circle cx="5" cy="4" r="1.6" />
      <circle cx="5" cy="12" r="1.6" />
      <circle cx="11" cy="6" r="1.6" />
      <path d="M5 5.6v4.8M11 7.6c0 2-2 2.4-6 3" />
    </svg>
  );
}

/** Toggles the Git panel: the branch, the changed files, Commit, Push and Create PR. */
export function GitDockButton() {
  const { t } = useTranslation('chat');
  const open = usePanelOpen('git');
  const label = t('git.title');
  return (
    <button
      type="button"
      onClick={() => togglePanel('git')}
      aria-pressed={open}
      className={`p-1 rounded transition-colors hover:bg-surface-hover ${
        open ? 'text-text-link' : 'text-text-secondary hover:text-text-primary'
      }`}
      title={label}
      aria-label={label}
    >
      <GitBranchIcon className="w-5 h-5" />
    </button>
  );
}
