import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react';
import { useTranslation } from '@/i18n';
import { EMOJI_COLUMNS, EMOJI_GROUPS, recentEmojis } from './emojis';

interface Props {
  id: string;
  onPick: (emoji: string) => void;
  /** Closes the picker; `back` puts the focus back into the box. */
  onClose: (back: boolean) => void;
}

/**
 * The emoji of the office's chat, over its bar: the ones the user picked last, then all of them by kind. It
 * stays open for more than one, and a click leaves the focus in the box. With the keyboard it is one stop of
 * the Tab key: the arrows go from one to the next, Enter or Space picks, Escape closes.
 */
export function EmojiPicker({ id, onPick, onClose }: Props) {
  const { t } = useTranslation('office');
  const box = useRef<HTMLDivElement>(null);
  // Read once, so the ones under the pointer do not move while the user picks.
  const [recent] = useState(recentEmojis);
  const groups = useMemo(
    () => [...(recent.length > 0 ? [{ id: 'recent' as const, emojis: recent }] : []), ...EMOJI_GROUPS],
    [recent],
  );
  const [active, setActive] = useState(0);

  useEffect(() => {
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target as Element | null;
      if (!target || box.current?.contains(target) || target.closest('[data-office-emoji-toggle]')) return;
      onClose(false);
    };
    document.addEventListener('pointerdown', onPointerDown, true);
    return () => document.removeEventListener('pointerdown', onPointerDown, true);
  }, [onClose]);

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      onClose(true);
      return;
    }
    const step = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: EMOJI_COLUMNS, ArrowUp: -EMOJI_COLUMNS }[event.key];
    if (step === undefined) return;
    event.preventDefault();
    const buttons = Array.from(box.current?.querySelectorAll<HTMLButtonElement>('[data-emoji]') ?? []);
    const next = Math.max(0, Math.min(buttons.length - 1, active + step));
    setActive(next);
    buttons[next]?.focus();
  };

  let index = -1;
  return (
    <div
      ref={box}
      id={id}
      role="dialog"
      aria-label={t('chat.emoji.label')}
      onKeyDown={onKeyDown}
      className="absolute bottom-full end-0 z-20 mb-1.5 max-h-[264px] w-[288px] overflow-y-auto rounded-[12px] border border-border-subtle bg-surface-overlay p-2 shadow-token-md"
    >
      {groups.map(group => (
        <div key={group.id} role="group" aria-label={t(`chat.emoji.${group.id}`)}>
          <div aria-hidden="true" className="px-1 pb-0.5 pt-1 text-2xs font-medium text-text-tertiary">{t(`chat.emoji.${group.id}`)}</div>
          <div className="grid grid-cols-8">
            {group.emojis.map(emoji => {
              index += 1;
              const at = index;
              return (
                <button
                  key={emoji}
                  type="button"
                  data-emoji={emoji}
                  tabIndex={at === active ? 0 : -1}
                  // The box keeps the focus.
                  onMouseDown={event => event.preventDefault()}
                  onFocus={() => setActive(at)}
                  onClick={() => onPick(emoji)}
                  className="flex h-8 items-center justify-center rounded-[8px] border-0 bg-transparent p-0 text-xl leading-none hover:bg-surface-hover"
                >
                  {emoji}
                </button>
              );
            })}
          </div>
        </div>
      ))}
    </div>
  );
}
