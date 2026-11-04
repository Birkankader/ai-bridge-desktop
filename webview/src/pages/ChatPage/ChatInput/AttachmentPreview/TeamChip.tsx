import { UserGroupIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import type { TeamAttachment } from '../../../../types';

interface Props {
  attachment: TeamAttachment;
  onRemove: (id: string) => void;
}

/** The team template picked for this message. */
export function TeamChip({ attachment, onRemove }: Props) {
  const { t } = useTranslation('chat');
  return (
    <div data-team-chip className="relative group flex items-center gap-1.5 rounded-md bg-surface-overlay border border-border-default px-2 py-1">
      <UserGroupIcon className="w-3.5 h-3.5 text-text-secondary shrink-0" aria-hidden="true" />
      <span className="text-[0.8461rem] text-text-secondary truncate max-w-[160px]">
        {t('native.team.chip', { name: attachment.name })}
      </span>
      <button
        type="button"
        onClick={() => onRemove(attachment.id)}
        aria-label={t('native.team.remove', { name: attachment.name })}
        className="w-3.5 h-3.5 flex items-center justify-center rounded-full text-text-tertiary hover:text-state-error-fg text-[0.7692rem] shrink-0"
      >
        ×
      </button>
    </div>
  );
}
