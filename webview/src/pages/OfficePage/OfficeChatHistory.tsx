import { useLayoutEffect, useRef } from 'react';
import { useTranslation } from '@/i18n';
import { isEmojiOnly } from './emojis';
import { lineParts, type Taggable } from './mentions';
import type { OfficeChatMessage } from './useOfficeChat';

/** How close to the end of the list counts as being at its end, in pixels. */
const AT_END_PX = 12;
/** Where this computer keeps whether the recent lines are open. */
export const HISTORY_OPEN_KEY = 'aibridge:officeChatHistory';
const OPEN = 'open';

/** Whether the recent lines were left open on this computer (closed unless they were). */
export function readHistoryOpen(storage: Pick<Storage, 'getItem'> | undefined = safeStorage()): boolean {
  try {
    return storage?.getItem(HISTORY_OPEN_KEY) === OPEN;
  } catch {
    return false;
  }
}

export function writeHistoryOpen(open: boolean, storage: Pick<Storage, 'setItem' | 'removeItem'> | undefined = safeStorage()): void {
  try {
    if (open) storage?.setItem(HISTORY_OPEN_KEY, OPEN);
    else storage?.removeItem(HISTORY_OPEN_KEY);
  } catch {
    // Private or full storage: the choice lasts until the page closes.
  }
}

function safeStorage(): Storage | undefined {
  try {
    return typeof window === 'undefined' ? undefined : window.localStorage;
  } catch {
    return undefined;
  }
}

const NOBODY: readonly Taggable[] = [];

interface Props {
  id: string;
  lines: OfficeChatMessage[];
  /** The user's person id: their own lines are marked. */
  me: string | null;
  /** The name the room shows for a person id. */
  nameOf: (id: string) => string;
  locale: string;
  /** Everyone in the office, whose names after an `@` are marked. */
  people?: readonly Taggable[];
  /** The id of the office's visitor's lines, shown apart from what people said. */
  guest?: string | null;
}

/** The hour and minute a line was said, in the app's language; null when its time cannot be read. */
export function chatTime(at: unknown, locale: string): { label: string; iso: string } | null {
  if (typeof at !== 'number') return null;
  const when = new Date(at);
  if (Number.isNaN(when.getTime())) return null;
  return { label: when.toLocaleTimeString(locale, { hour: '2-digit', minute: '2-digit' }), iso: when.toISOString() };
}

/**
 * The office chat's recent lines over the chat bar, oldest first: who said it, when, and what. It
 * follows the newest line while it is scrolled to its end, and stays where the user scrolled to
 * otherwise. A name after an `@` is marked, and a line that tags the user stands out.
 */
export function OfficeChatHistory({ id, lines, me, nameOf, locale, people = NOBODY, guest = null }: Props) {
  const { t } = useTranslation('office');
  const list = useRef<HTMLOListElement>(null);
  const atEnd = useRef(true);

  useLayoutEffect(() => {
    const element = list.current;
    if (element && atEnd.current) element.scrollTop = element.scrollHeight;
  }, [lines]);

  return (
    <section
      id={id}
      aria-label={t('chat.history.title')}
      className="pointer-events-auto flex max-h-[min(40vh,280px)] w-full max-w-md flex-col overflow-hidden rounded-[12px] border border-border-subtle bg-surface-overlay/95 shadow-token-sm backdrop-blur-sm"
    >
      {lines.length === 0 ? (
        <p className="m-0 px-3.5 py-2.5 text-caption text-text-tertiary">{t('chat.history.empty')}</p>
      ) : (
        <ol
          ref={list}
          role="log"
          onScroll={event => {
            const element = event.currentTarget;
            atEnd.current = element.scrollTop + element.clientHeight >= element.scrollHeight - AT_END_PX;
          }}
          className="m-0 flex min-h-0 flex-1 list-none flex-col gap-1.5 overflow-y-auto px-3.5 py-2.5"
        >
          {lines.map(line => {
            const mine = me !== null && line.user === me;
            const visitor = guest !== null && line.user === guest;
            const time = chatTime(line.at, locale);
            const parts = lineParts(line.text, people, me);
            const tagsMe = !mine && parts.some(part => part.tag === 'me');
            return (
              <li
                key={line.id}
                data-office-chat-line={line.id}
                data-office-chat-visitor={visitor || undefined}
                data-office-chat-tags-me={tagsMe || undefined}
                className={`min-w-0 text-label leading-snug ${tagsMe ? '-mx-1.5 rounded-[8px] bg-accent-primary-subtle px-1.5 py-1' : ''}`}
              >
                <span className={`font-medium ${mine ? 'text-accent-primary-hover' : 'text-text-primary'}`}>
                  {mine ? t('you') : nameOf(line.user)}
                </span>
                {visitor && <span className="ms-1.5 text-caption text-text-tertiary">{t('chat.history.visitor')}</span>}
                {time && (
                  <time dateTime={time.iso} className="ms-1.5 text-caption tabular-nums text-text-tertiary">
                    {time.label}
                  </time>
                )}
                <p className={`m-0 whitespace-pre-wrap break-words text-text-secondary ${visitor ? 'italic' : ''} ${isEmojiOnly(line.text) ? 'text-xl leading-tight' : ''}`}>
                  {parts.map((part, index) => (part.tag
                    ? <span key={index} className="font-medium text-accent-primary-hover">{part.text}</span>
                    : part.text))}
                </p>
              </li>
            );
          })}
        </ol>
      )}
    </section>
  );
}
