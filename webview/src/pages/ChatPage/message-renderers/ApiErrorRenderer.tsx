import { useState } from 'react';
import { useTranslation } from '@/i18n';
import { classifyApiFailure } from '@/shared';
import { LoadedMessageDto, getTextContent } from '../../../types';

interface Props {
  message: LoadedMessageDto;
}

/**
 * One line for the CLI's synthetic API-error entry, instead of an answer-sized
 * "Claude" message that reads like a fatal failure.
 *
 * A temporary failure (dropped connection, overloaded provider, rate limit) is
 * summarized with the provider's own text one click away: automatic recovery
 * continues the turn, which the lines after it show. Anything else keeps the
 * provider's wording in full, since that wording is the actionable part.
 */
export function ApiErrorRenderer({ message }: Props) {
  const { t } = useTranslation('chat');
  const [expanded, setExpanded] = useState(false);
  const text = getTextContent(message).trim();
  const kind = classifyApiFailure(text, message.error, message.apiErrorStatus);
  const summarized = kind !== null;

  return (
    <div className="group pt-1 pb-3 ps-6 pe-3" data-api-error={kind ?? 'other'}>
      <div className="flex items-start gap-3">
        {/* Counted as a message like any other bullet — see `ToolWrapper`. */}
        <span data-message-bullet aria-hidden="true"
          className={`mt-[3px] text-[0.6923rem] ${summarized && kind !== 'context' ? 'text-state-warning-fg' : 'text-state-error-fg'}`}>●</span>
        <div className="flex-1 min-w-0 text-[0.9230rem] leading-relaxed">
          {summarized ? (
            <>
              <span className="text-text-secondary">{t(`apiError.${kind}`)}</span>
              {(message.apiRetryCount ?? 1) > 1 && (
                <span className="ms-1.5 text-xs text-text-tertiary tabular-nums">· {t('apiError.attempts', { count: message.apiRetryCount })}</span>
              )}
              {text && (
                <button type="button" aria-expanded={expanded} onClick={() => setExpanded(value => !value)}
                  className="ms-2 text-xs text-text-tertiary hover:text-text-secondary underline-offset-2 hover:underline">
                  {expanded ? t('apiError.hideDetails') : t('apiError.showDetails')}
                </button>
              )}
              {expanded && (
                <p className="mt-1 whitespace-pre-wrap break-words font-mono text-xs text-text-tertiary">{text}</p>
              )}
            </>
          ) : (
            <span className="text-text-secondary whitespace-pre-wrap break-words">{text}</span>
          )}
        </div>
      </div>
    </div>
  );
}
