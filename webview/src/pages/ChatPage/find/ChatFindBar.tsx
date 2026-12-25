import { memo, useEffect, useRef, type KeyboardEvent, type ReactNode, type RefObject } from 'react';
import { ChevronDownIcon, ChevronUpIcon, XMarkIcon } from '@heroicons/react/20/solid';
import { useEscapeLayer } from '@/components/escapeLayer';
import { useTranslation } from '@/i18n';
import { useChatFind } from './useChatFind';
import './chatFind.css';

interface Props {
  transcript: RefObject<HTMLElement>;
  sessionId: string | null;
  /** Below the top bar, which is drawn over the transcript. */
  top: number;
  /** Where the focus goes when the bar closes. */
  onClosed: () => void;
}

/**
 * Ctrl+F: finds in what the chat has loaded. Enter and Shift+Enter (or F3 and
 * Shift+F3) walk the matches, Esc closes. Memoised: the chat page renders on every
 * streamed frame, and this bar has nothing to do with them.
 */
export const ChatFindBar = memo(function ChatFindBar({ transcript, sessionId, top, onClosed }: Props) {
  const { t } = useTranslation('chat');
  const find = useChatFind(transcript, sessionId, onClosed);
  const input = useRef<HTMLInputElement>(null);
  // The composer and the question waiting in the stream stand aside for Esc. The bar stays open
  // while the user goes on in the chat, so it has the keyboard only while the focus is in it.
  useEscapeLayer(find.open, true);

  useEffect(() => {
    if (!find.open) return;
    input.current?.focus();
    input.current?.select();
  }, [find.open, find.focusRequest]);

  if (!find.open) return null;

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.nativeEvent.isComposing || event.key !== 'Enter') return;
    event.preventDefault();
    if (event.shiftKey) find.previous();
    else find.next();
  };

  const hasQuery = find.query.length > 0;
  const none = hasQuery && find.count === 0;
  const countText = !hasQuery ? '' : none
    ? t('chatFind.noResults')
    : t(find.truncated ? 'chatFind.countTruncated' : 'chatFind.count', { current: find.active + 1, total: find.count });

  return (
    <div
      role="search"
      aria-label={t('chatFind.label')}
      data-chat-find-bar
      data-escape-beside
      // A press on the bar's blank space stays here: the page gives it to the composer.
      onMouseDown={event => event.stopPropagation()}
      style={{ top: top + 8 }}
      className="absolute end-4 z-20 flex h-8 max-w-[calc(100%-2rem)] items-center gap-1 rounded-lg border border-border-default bg-surface-raised ps-2.5 pe-1 shadow-md"
    >
      <input
        ref={input}
        type="text"
        value={find.query}
        onChange={event => find.setQuery(event.target.value)}
        onKeyDown={onKeyDown}
        placeholder={t('chatFind.placeholder')}
        aria-label={t('chatFind.placeholder')}
        className="w-44 min-w-0 bg-transparent text-xs text-text-primary outline-none placeholder:text-text-tertiary"
      />
      <span role="status" className={`shrink-0 px-1 text-xs tabular-nums ${none ? 'text-state-error-fg' : 'text-text-tertiary'}`}>
        {countText}
      </span>
      <FindButton label={t('chatFind.previous')} disabled={find.count === 0} onClick={find.previous}>
        <ChevronUpIcon className="h-4 w-4" />
      </FindButton>
      <FindButton label={t('chatFind.next')} disabled={find.count === 0} onClick={find.next}>
        <ChevronDownIcon className="h-4 w-4" />
      </FindButton>
      <FindButton label={t('chatFind.close')} onClick={find.close}>
        <XMarkIcon className="h-4 w-4" />
      </FindButton>
    </div>
  );
});

function FindButton({ label, disabled, onClick, children }: { label: string; disabled?: boolean; onClick: () => void; children: ReactNode }) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      disabled={disabled}
      onClick={onClick}
      className="grid h-6 w-6 shrink-0 place-items-center rounded-md text-text-secondary hover:bg-surface-hover hover:text-text-primary disabled:opacity-40 focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
    >
      {children}
    </button>
  );
}
