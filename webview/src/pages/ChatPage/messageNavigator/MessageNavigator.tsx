import { useEffect, useMemo, useRef, useState, type RefObject } from 'react';
import type { LoadedMessageDto } from '@/types';
import { SettingKey } from '@/types/settings';
import { useSettings } from '@/contexts/SettingsContext';
import { useSessionContext } from '@/contexts/SessionContext';
import { useTranslation } from '@/i18n';
import { requestMessageNavigation } from '../performance/messageNavigation';
import { useChatHeaderHeight } from '../layout';
import { navigableSends } from './navigableSends';

interface Props {
  messages: LoadedMessageDto[];
  scrollContainerRef: RefObject<HTMLDivElement>;
}

/** Below this many sends there is nowhere to jump to. */
const MIN_SENDS = 2;
/** The send whose bubble has crossed this share of the viewport is the one being read. */
const READING_LINE = 0.4;

/**
 * A column of dots at the transcript's start edge, one per user send. A click
 * goes through the same navigation as search and bookmarks, so a send inside a
 * folded reply is unfolded and the bubble is briefly highlighted.
 */
export function MessageNavigator({ messages, scrollContainerRef }: Props) {
  const { t } = useTranslation('chat');
  const headerHeight = useChatHeaderHeight();
  const { settings } = useSettings();
  const { currentSessionId } = useSessionContext();
  const sends = useMemo(() => navigableSends(messages), [messages]);
  const [activeUuid, setActiveUuid] = useState<string | null>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const visible = settings[SettingKey.MESSAGE_NAVIGATOR] !== false && sends.length >= MIN_SENDS && !!currentSessionId;

  // Room for the column, so the dots never sit on the first letters of a reply.
  // A class rather than `:has()`: JCEF on older IDEs predates that selector.
  useEffect(() => {
    const container = scrollContainerRef.current;
    if (!visible || !container) return;
    container.classList.add('has-message-navigator');
    return () => container.classList.remove('has-message-navigator');
  }, [visible, scrollContainerRef]);

  useEffect(() => {
    const container = scrollContainerRef.current;
    if (!visible || !container) return;
    // Resolve the transcript once per message-list update. Looking up every
    // send separately on each scroll repeatedly scans the whole (retained) DOM.
    const byUuid = new Map(Array.from(container.querySelectorAll<HTMLElement>('[data-message-uuid]'),
      element => [element.dataset.messageUuid, element]));
    const anchors = sends.flatMap(send => {
      const element = byUuid.get(send.uuid);
      return element ? [{ uuid: send.uuid, element }] : [];
    });
    let frame = 0;
    const update = () => {
      frame = 0;
      const atBottom = container.scrollTop + container.clientHeight >= container.scrollHeight - 4;
      if (atBottom) {
        setActiveUuid(sends[sends.length - 1].uuid);
        return;
      }
      const line = container.getBoundingClientRect().top + container.clientHeight * READING_LINE;
      // User sends remain mounted in transcript order, including folded replies.
      // Read live positions so a resize or a growing reply cannot stale a height
      // cache; binary search bounds those reads to log2(number of sends).
      let lower = 0;
      let upper = anchors.length;
      while (lower < upper) {
        const middle = (lower + upper) >>> 1;
        if (anchors[middle].element.getBoundingClientRect().top <= line) lower = middle + 1;
        else upper = middle;
      }
      setActiveUuid(lower > 0 ? anchors[lower - 1].uuid : sends[0].uuid);
    };
    const schedule = () => { if (!frame) frame = requestAnimationFrame(update); };
    update();
    container.addEventListener('scroll', schedule, { passive: true });
    window.addEventListener('resize', schedule);
    return () => {
      if (frame) cancelAnimationFrame(frame);
      container.removeEventListener('scroll', schedule);
      window.removeEventListener('resize', schedule);
    };
  }, [visible, sends, scrollContainerRef]);

  // Keep the active dot inside a column that has outgrown its space. Scrolled by
  // hand: scrollIntoView would also move the transcript behind it.
  useEffect(() => {
    const list = listRef.current;
    const dot = activeUuid ? list?.querySelector<HTMLElement>(`[data-send-uuid="${CSS.escape(activeUuid)}"]`) : null;
    if (!list || !dot || list.scrollHeight <= list.clientHeight) return;
    if (dot.offsetTop < list.scrollTop) list.scrollTop = dot.offsetTop;
    else if (dot.offsetTop + dot.offsetHeight > list.scrollTop + list.clientHeight) {
      list.scrollTop = dot.offsetTop + dot.offsetHeight - list.clientHeight;
    }
  }, [activeUuid]);

  if (!visible) return null;

  return (
    // Starts below the fixed toolbar that overlays the top of the transcript.
    <nav className="message-navigator" style={{ top: headerHeight }} aria-label={t('messageNavigator.label')}>
      <div ref={listRef} className="message-navigator__list">
        {sends.map((send, index) => {
          const label = t('messageNavigator.item', {
            index: index + 1,
            preview: send.preview || t('messageNavigator.attachmentOnly'),
          });
          return (
            <button
              key={send.uuid}
              type="button"
              data-send-uuid={send.uuid}
              className="message-navigator__dot"
              aria-current={send.uuid === activeUuid ? 'true' : undefined}
              aria-label={label}
              title={label}
              onClick={() => {
                setActiveUuid(send.uuid);
                requestMessageNavigation({ sessionId: currentSessionId!, messageUuid: send.uuid });
              }}
            />
          );
        })}
      </div>
    </nav>
  );
}
