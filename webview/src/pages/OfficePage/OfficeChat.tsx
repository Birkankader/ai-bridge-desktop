import { useCallback, useId, useLayoutEffect, useRef, useState, type FormEvent, type KeyboardEvent } from 'react';
import { ChatBubbleLeftRightIcon, FaceSmileIcon, PaperAirplaneIcon } from '@heroicons/react/24/outline';
import { ICON_BUTTON_CLASS } from '@/components/Button';
import { useTranslation } from '@/i18n';
import { EmojiPicker } from './EmojiPicker';
import { insertEmoji, rememberEmoji } from './emojis';
import { MentionList, mentionOptionId } from './MentionList';
import { insertMention, mentionQuery, suggestPeople } from './mentions';
import { OfficeChatHistory } from './OfficeChatHistory';
import { mentionLabel, unreadLabel, type OfficePerson, type OfficeView } from './officeTypes';
import { CHAT_MAX_CHARS, chatLength, type OfficeChatHistory as History, type SayOutcome } from './useOfficeChat';

/** Why nothing can be said now: the office is off, not connected, or its server has no chat. */
export type ChatBlock = 'off' | 'unreachable' | 'tooOld';

/** The counter shows from this many characters on. */
const COUNTER_FROM = CHAT_MAX_CHARS - 40;

export function chatBlock(view: OfficeView | null): ChatBlock | null {
  if (view && !view.enabled) return 'off';
  if (!view || view.status.phase !== 'connected') return 'unreachable';
  if (view.chat === 'unsupported') return 'tooOld';
  return null;
}

function refusedKey(code: string): string {
  if (code === 'noChat') return 'chat.blocked.tooOld';
  // `muted` and `banned` are an office admin's doing.
  if (code === 'tooFast' || code === 'unknownInstall' || code === 'muted' || code === 'banned') return `chat.refused.${code}`;
  return 'chat.refused.other';
}

interface Props {
  blocked: ChatBlock | null;
  say: (text: string) => Promise<SayOutcome>;
  /** The recent lines, and how many came while the list was closed. */
  history: History;
  historyOpen: boolean;
  onToggleHistory: () => void;
  /** The user's person id: their own lines are marked. */
  me: string | null;
  /** The name the room shows for a person id. */
  nameOf: (id: string) => string;
  locale: string;
  /** Everyone in the office, in the order an `@` offers them. */
  people: OfficePerson[];
  /** How many lines tagged the user and were not read. */
  mentions: number;
  /** The id of the office's visitor's lines while they visit, shown apart from what people said. */
  guest?: string | null;
}

/**
 * The line over the room where the user says something to everyone in it, with the recent lines
 * over it while they are open. Enter sends, Escape clears; what could not be sent stays in the box
 * with the reason under it. The button at its start opens and closes the recent lines, and counts
 * the ones that came while they were closed; lines that tagged the user count apart, with an `@`,
 * until they are read. An `@` in the box offers the people of the office: the arrows choose, Enter or
 * Tab puts the name in, Escape closes the list. The face beside Send opens the emoji.
 */
export function OfficeChat({ blocked, say, history, historyOpen, onToggleHistory, me, nameOf, locale, people, mentions, guest = null }: Props) {
  const { t } = useTranslation('office');
  const [text, setText] = useState('');
  const [sending, setSending] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const problemId = useId();
  const historyId = useId();
  const listId = useId();
  const pickerId = useId();
  const [picking, setPicking] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const [caret, setCaret] = useState(0);
  // Where the caret goes once a name is in the box.
  const [caretAfter, setCaretAfter] = useState<{ at: number } | null>(null);
  // The `@` whose list the user closed.
  const [closedAt, setClosedAt] = useState<number | null>(null);
  const [active, setActive] = useState(0);
  const [focused, setFocused] = useState(false);
  const typed = focused && blocked === null ? mentionQuery(text, caret) : null;
  const offered = typed && typed.at !== closedAt ? suggestPeople(people.filter(person => person.id !== me), typed.query) : [];
  const chosen = Math.min(active, offered.length - 1);
  const unread = historyOpen ? 0 : history.unread;
  const toggleLabel = [
    historyOpen ? t('chat.history.hide') : t('chat.history.show'),
    mentions > 0 ? t('chat.mention.count', { count: mentions }) : null,
    unread > 0 ? t('chat.history.unread', { count: unread }) : null,
  ].filter(Boolean).join(', ');
  const count = chatLength(text);
  const left = CHAT_MAX_CHARS - count;
  const reason = blocked ? t(`chat.blocked.${blocked}`) : null;
  const canSend = blocked === null && !sending && count > 0 && left >= 0;

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (!canSend) return;
    setSending(true);
    setProblem(null);
    try {
      const outcome = await say(text.trim());
      if (outcome.refused) setProblem(t(refusedKey(outcome.refused)));
      else {
        setText('');
        setPicking(false);
      }
    } catch {
      setProblem(t('chat.failed'));
    } finally {
      setSending(false);
    }
  };

  useLayoutEffect(() => {
    if (caretAfter) input.current?.setSelectionRange(caretAfter.at, caretAfter.at);
  }, [caretAfter]);

  const write = (next: string, at: number) => {
    setText(next);
    setCaret(at);
    setActive(0);
    if (mentionQuery(next, at)?.at !== closedAt) setClosedAt(null);
    if (problem) setProblem(null);
  };
  const pick = (person: OfficePerson) => {
    if (!typed) return;
    const next = insertMention(text, typed, person.name);
    write(next.text, next.caret);
    setCaretAfter({ at: next.caret });
  };
  const pickEmoji = (emoji: string) => {
    const box = input.current;
    const next = insertEmoji(text, box?.selectionStart ?? text.length, box?.selectionEnd ?? text.length, emoji);
    rememberEmoji(emoji);
    write(next.text, next.caret);
    setCaretAfter({ at: next.caret });
  };
  const closePicker = useCallback((back: boolean) => {
    setPicking(false);
    if (back) input.current?.focus();
  }, []);
  /** The keys of the open list; false for a key that is not one of them. */
  const listKey = (event: KeyboardEvent<HTMLInputElement>): boolean => {
    if (offered.length === 0 || picking || event.nativeEvent.isComposing) return false;
    if (event.key === 'ArrowDown') setActive((chosen + 1) % offered.length);
    else if (event.key === 'ArrowUp') setActive((chosen + offered.length - 1) % offered.length);
    else if (event.key === 'Enter' || (event.key === 'Tab' && !event.shiftKey)) pick(offered[chosen]);
    else if (event.key === 'Escape') setClosedAt(typed?.at ?? null);
    else return false;
    return true;
  };

  // Above the room's hint, which may take two lines in a narrow window: its text, padding and place come to
  // 4rem from the foot (OfficeRoom).
  return (
    <div className="pointer-events-none absolute inset-x-3 bottom-[4.5rem] flex flex-col items-center gap-1">
      {historyOpen && (
        <OfficeChatHistory id={historyId} lines={history.lines} me={me} nameOf={nameOf} locale={locale} people={people} guest={guest} />
      )}
      {problem && (
        <p
          id={problemId}
          role="alert"
          className="pointer-events-auto m-0 max-w-md rounded-full bg-surface-overlay/90 px-3 py-1 text-caption text-text-secondary shadow-token-sm backdrop-blur-sm"
        >
          {problem}
        </p>
      )}
      <form
        onSubmit={event => void submit(event)}
        className="pointer-events-auto relative flex h-9 w-full max-w-md items-center gap-1 rounded-full border border-border-subtle bg-surface-overlay/90 pe-1 ps-1 shadow-token-sm backdrop-blur-sm"
      >
        {picking && blocked === null && <EmojiPicker id={pickerId} onPick={pickEmoji} onClose={closePicker} />}
        {offered.length > 0 && !picking && (
          <MentionList id={listId} people={offered} active={chosen} onActive={setActive} onPick={pick} />
        )}
        <button
          type="button"
          onClick={onToggleHistory}
          aria-expanded={historyOpen}
          aria-controls={historyOpen ? historyId : undefined}
          aria-label={toggleLabel}
          title={toggleLabel}
          data-office-chat-history-toggle
          className={`relative ${ICON_BUTTON_CLASS} rounded-full ${historyOpen ? 'bg-surface-pressed text-text-primary' : ''}`}
        >
          <ChatBubbleLeftRightIcon className="h-4 w-4" aria-hidden="true" />
          {mentions > 0 ? (
            <span
              aria-hidden="true"
              data-office-chat-mentions
              className="absolute -end-1 -top-1.5 rounded-full bg-state-error-fg px-1 text-center text-caption font-semibold leading-4 tabular-nums text-text-inverse"
            >
              {mentionLabel(mentions)}
            </span>
          ) : unread > 0 && (
            <span
              aria-hidden="true"
              data-office-chat-unread
              className="absolute -end-1 -top-1 min-w-[16px] rounded-full bg-accent-primary px-1 text-center text-caption font-semibold leading-4 tabular-nums text-accent-primary-fg"
            >
              {unreadLabel(unread)}
            </span>
          )}
        </button>
        <input
          ref={input}
          role="combobox"
          aria-autocomplete="list"
          aria-expanded={offered.length > 0}
          aria-controls={offered.length > 0 ? listId : undefined}
          aria-activedescendant={offered.length > 0 ? mentionOptionId(listId, chosen) : undefined}
          value={text}
          onChange={event => write(event.target.value, event.target.selectionStart ?? event.target.value.length)}
          onSelect={event => setCaret(event.currentTarget.selectionStart ?? text.length)}
          onFocus={() => setFocused(true)}
          onBlur={() => setFocused(false)}
          onKeyDown={event => {
            if (listKey(event)) {
              event.preventDefault();
              return;
            }
            if (event.key === 'Escape' && picking) {
              event.preventDefault();
              setPicking(false);
              return;
            }
            if (event.key === 'Escape' && (text || problem)) {
              event.preventDefault();
              setText('');
              setProblem(null);
            }
          }}
          disabled={blocked !== null}
          aria-label={t('chat.label')}
          aria-describedby={problem ? problemId : undefined}
          placeholder={reason ?? t('chat.placeholder')}
          title={reason ?? t('chat.hint')}
          enterKeyHint="send"
          autoComplete="off"
          className="h-full min-w-0 flex-1 border-0 bg-transparent px-0.5 text-label text-text-primary outline-none placeholder:text-text-tertiary disabled:cursor-not-allowed"
        />
        {count >= COUNTER_FROM && (
          <span
            className={`shrink-0 text-caption tabular-nums ${left < 0 ? 'text-state-error-fg' : 'text-text-tertiary'}`}
            title={left < 0 ? t('chat.over', { count: -left }) : t('chat.remaining', { count: left })}
            aria-label={left < 0 ? t('chat.over', { count: -left }) : t('chat.remaining', { count: left })}
          >
            {left}
          </span>
        )}
        <button
          type="button"
          onClick={() => setPicking(!picking)}
          // The box keeps the focus, and with it the place the emoji goes to.
          onMouseDown={event => event.preventDefault()}
          disabled={blocked !== null}
          aria-expanded={picking}
          aria-controls={picking ? pickerId : undefined}
          title={t('chat.emoji.label')}
          aria-label={t('chat.emoji.label')}
          data-office-emoji-toggle
          className={`${ICON_BUTTON_CLASS} rounded-full ${picking ? 'bg-surface-pressed text-text-primary' : ''}`}
        >
          <FaceSmileIcon className="h-4 w-4" aria-hidden="true" />
        </button>
        <button
          type="submit"
          className={ICON_BUTTON_CLASS}
          disabled={!canSend}
          title={t('chat.send')}
          aria-label={t('chat.send')}
        >
          <PaperAirplaneIcon className="h-4 w-4" aria-hidden="true" />
        </button>
      </form>
    </div>
  );
}
