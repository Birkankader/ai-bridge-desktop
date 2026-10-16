import { useIdeSelectionContext } from '@/contexts/IdeSelectionContext';
import { useClaudeSettingsOrNull } from '@/contexts/ClaudeSettingsContext';
import { basename } from '../basename';
import { useTranslation } from '@/i18n';

/** A compact attachment row next to the question, never a separate preview panel. */
export function IdeSelectionTag() {
  const { currentSelection, includeSelection, toggleIncludeSelection } = useIdeSelectionContext();
  const settings = useClaudeSettingsOrNull()?.settings;
  const { t } = useTranslation('chat');
  if (!currentSelection) return null;

  const fileOnly = !currentSelection.selectedText || currentSelection.startLine === null ||
    currentSelection.endLine === null ||
    (settings?.respectGitignore && currentSelection.isGitignored && !currentSelection.isExplicit);
  const name = basename(currentSelection.relativePath);
  const label = fileOnly ? name : name + ':' + currentSelection.startLine + '-' + currentSelection.endLine;
  const kind = t(fileOnly ? 'codeSelection.file' : 'codeSelection.code');
  const action = t(includeSelection ? 'codeSelection.remove' : 'codeSelection.include', { kind });

  return (
    <div className="workbench-code-selection" data-included={includeSelection}>
      <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor"
        strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"
        className="shrink-0 text-accent-primary">
        {fileOnly ? <><path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8Z" /><path d="M14 2v6h6" /></>
          : <><path d="m8 6-6 6 6 6m8-12 6 6-6 6m-3-14-2 16" /></>}
      </svg>
      <div className="min-w-0 flex-1" role="status" aria-live="polite" aria-atomic="true">
        <div className="flex min-w-0 items-baseline gap-2">
          <span className="workbench-code-selection-kind">{kind}</span>
          <span className="truncate text-xs text-text-primary" title={currentSelection.relativePath}>{label}</span>
        </div>
      </div>
      <button type="button" onClick={toggleIncludeSelection} aria-pressed={includeSelection}
        aria-label={action} title={action} className="workbench-code-selection-toggle">
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor"
          strokeWidth="1.5" strokeLinecap="round" aria-hidden="true">
          <path d={includeSelection ? 'm6 6 12 12M6 18 18 6' : 'M12 5v14M5 12h14'} />
        </svg>
      </button>
    </div>
  );
}
