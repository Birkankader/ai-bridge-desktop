import { FolderIcon } from '@heroicons/react/24/outline';
import { ChevronDownIcon } from '@heroicons/react/20/solid';
import { ProjectTag } from '@/components/Workspaces/ProjectTag';
import { WorkspaceGlyph } from '@/components/Workspaces/WorkspaceGlyph';
import { useTranslation } from '@/i18n';
import type { ChatWorkspace } from '@/workspaces/types';

interface Props {
  isOpen: boolean;
  disabled: boolean;
  title: string;
  onClick: () => void;
  /**
   * `icon` is the folder button of the top bar. `rail` is the project switcher at
   * the head of the session rail: the project's name, where it is, and a chevron.
   */
  variant?: 'icon' | 'rail';
  /** Rail variant: the project's name. */
  label?: string;
  /** Rail variant: a line under the name, normally the folder's path. */
  hint?: string;
  /** Rail variant: the workspace this window works in. It replaces the project's name and path. */
  workspace?: ChatWorkspace | null;
}

export function WorkingDirToggle(props: Props) {
  const { isOpen, disabled, title, onClick, variant = 'icon', label, hint, workspace } = props;
  const { t: tw } = useTranslation('workspaces');

  if (variant === 'rail' && workspace) {
    return (
      <button
        type="button"
        onClick={disabled ? undefined : onClick}
        disabled={disabled}
        className={[
          'flex w-full items-start gap-2.5 rounded-lg px-2 py-1.5 text-start transition-colors',
          'focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus',
          disabled ? 'opacity-50 cursor-not-allowed' : 'hover:bg-surface-hover',
          isOpen ? 'bg-surface-hover' : '',
        ].join(' ')}
        title={title}
        aria-label={tw('rail.switcher', { name: workspace.workspace.name })}
        aria-haspopup="menu"
        aria-expanded={isOpen}
      >
        <WorkspaceGlyph size={20} projectCount={workspace.projects.length} className="mt-px" />
        <span className="min-w-0 flex-1">
          <span className="block truncate text-[1.077rem] font-semibold leading-tight text-text-primary">{workspace.workspace.name}</span>
          <span className="mt-1 flex flex-wrap gap-1">
            {workspace.projects.map((project) => (
              <ProjectTag key={project.path} name={project.name} colorIndex={project.colorIndex} title={project.path} />
            ))}
          </span>
        </span>
        <ChevronDownIcon className={`mt-0.5 h-4 w-4 shrink-0 text-text-tertiary transition-transform ${isOpen ? 'rotate-180' : ''}`} aria-hidden="true" />
      </button>
    );
  }

  if (variant === 'rail') {
    return (
      <button
        type="button"
        onClick={disabled ? undefined : onClick}
        disabled={disabled}
        className={[
          'flex w-full items-center gap-2.5 rounded-lg px-2 py-1.5 text-start transition-colors',
          'focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus',
          disabled ? 'opacity-50 cursor-not-allowed' : 'hover:bg-surface-hover',
          isOpen ? 'bg-surface-hover' : '',
        ].join(' ')}
        title={title}
        aria-label={label ? `${title}: ${label}` : title}
        aria-haspopup="menu"
        aria-expanded={isOpen}
      >
        <span className="min-w-0 flex-1">
          <span className="block truncate text-[1.077rem] font-semibold leading-tight text-text-primary">{label}</span>
          {hint && <span className="mt-0.5 block truncate text-[0.923rem] text-text-secondary" dir="ltr">{hint}</span>}
        </span>
        <ChevronDownIcon className={`h-4 w-4 shrink-0 text-text-tertiary transition-transform ${isOpen ? 'rotate-180' : ''}`} aria-hidden="true" />
      </button>
    );
  }

  return (
    <button
      onClick={disabled ? undefined : onClick}
      disabled={disabled}
      className={[
        'relative p-1 rounded transition-colors text-text-secondary',
        disabled
          ? 'opacity-50 cursor-not-allowed'
          : 'hover:text-text-primary hover:bg-surface-hover',
        isOpen ? 'bg-surface-hover text-text-primary' : '',
      ].join(' ')}
      title={title}
      aria-haspopup="menu"
      aria-expanded={isOpen}
    >
      <FolderIcon className="w-5 h-5" />
    </button>
  );
}
