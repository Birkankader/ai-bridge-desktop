import { ArrowPathIcon } from '@heroicons/react/20/solid';
import { useTranslation } from '@/i18n';

interface Props {
  onRegenerate: () => void;
}

/**
 * The quiet line under the last reply of a built-in chat: take that turn back and send the message
 * again. It is drawn like the notice of a collapsed reply, a remark about the conversation rather than
 * a message in it, and only where the core can honour it (`canRegenerate`): the chat is idle and the
 * last send has ended.
 */
export function LastReplyActions({ onRegenerate }: Props) {
  const { t } = useTranslation('chat');
  return (
    <div className="px-4 pb-2 flex justify-start">
      <button
        type="button"
        onClick={onRegenerate}
        aria-label={t('regenerate.buttonLabel')}
        className="inline-flex items-center gap-1.5 py-2 text-[1rem] text-text-primary/60 hover:text-text-primary transition-colors cursor-pointer"
      >
        <ArrowPathIcon className="h-3.5 w-3.5" aria-hidden="true" />
        {t('regenerate.button')}
      </button>
    </div>
  );
}
