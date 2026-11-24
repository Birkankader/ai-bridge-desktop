import { ArrowPathIcon, CheckIcon, ClipboardDocumentIcon } from '@heroicons/react/20/solid';
import { useTranslation } from '@/i18n';
import { useCopyToClipboard } from './message-renderers/hooks/useCopyToClipboard';

interface Props {
  /** Take the last turn back and send its message again; absent where the core cannot. */
  onRegenerate?: () => void;
  /** The text of the last reply, as the chat shows it; absent or empty when it has none. */
  text?: string;
}

const ACTION = 'inline-flex items-center gap-1.5 py-2 text-body text-text-primary/60 hover:text-text-primary transition-colors cursor-pointer focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-border-focus';

/**
 * The quiet line under the last reply: copy its text, and in a built-in chat take that turn back
 * and send the message again. It is drawn like the notice of a collapsed reply, a remark about the
 * conversation rather than a message in it. Regenerate is there only where the core can honour it
 * (`canRegenerate`): the chat is idle and the last send has ended.
 */
export function LastReplyActions({ onRegenerate, text }: Props) {
  const { t } = useTranslation('chat');
  const { copied, copy } = useCopyToClipboard();
  if (!onRegenerate && !text) return null;
  return (
    <div className="px-4 pb-2 flex justify-start gap-4">
      {text && (
        <button type="button" onClick={() => void copy(text)} aria-label={t('lastReply.copyLabel')} className={ACTION}>
          {copied
            ? <CheckIcon className="h-3.5 w-3.5" aria-hidden="true" />
            : <ClipboardDocumentIcon className="h-3.5 w-3.5" aria-hidden="true" />}
          <span aria-live="polite">{t(copied ? 'lastReply.copied' : 'lastReply.copy')}</span>
        </button>
      )}
      {onRegenerate && (
        <button type="button" onClick={onRegenerate} aria-label={t('regenerate.buttonLabel')} className={ACTION}>
          <ArrowPathIcon className="h-3.5 w-3.5" aria-hidden="true" />
          {t('regenerate.button')}
        </button>
      )}
    </div>
  );
}
