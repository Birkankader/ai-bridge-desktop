import { useState, useRef, useEffect, useCallback, useMemo, useId } from 'react';
import { ChevronDownIcon } from '@heroicons/react/20/solid';
import { SelectMenu, optionId } from './SelectMenu';
import { layerZIndex, useDismissableLayer } from '../Dialog';
import type { SelectOption } from './types';
import { useTranslation } from '@/i18n';
import { useKeepsFocus } from '@/hooks/useKeepsFocus';
import { foldText } from '@/utils/textSearch';

export * from './types';

interface Props {
  value: string;
  options: SelectOption[];
  onChange: (value: string) => void;
  disabled?: boolean;
  /**
   * Where the trigger sits (margins, width) — its look is `.app-select`. A class given here still
   * wins over that look (it has no weight), for a place with a look of its own such as the Board's
   * toolbar.
   */
  className?: string;
  ariaLabel?: string;
  /** The trigger's id, for a `<label htmlFor>`. */
  id?: string;
  /** The trigger's writing direction, e.g. `ltr` for a list of paths. */
  dir?: 'ltr' | 'rtl';
  title?: string;
  /** Whether the list has a filter box; by default only a list longer than twelve has one. */
  searchable?: boolean;
  /** Placeholder for the filter box, e.g. "Search languages". */
  searchPlaceholder?: string;
  /** Shown in place of the list when the filter matches nothing. */
  noMatchLabel?: string;
}

/**
 * Above this many options, the list gets a filter box.
 *
 * Short lists are faster to scan than to type into, so the box would only be in
 * the way. Long ones (the ~190 spoken languages) cannot be scrolled through
 * usefully at all.
 */
const SEARCHABLE_THRESHOLD = 12;

/**
 * The app's one dropdown; no screen uses a native `<select>`.
 *
 * Its list is drawn by the app in the theme, as Cursor and VS Code draw theirs, where a native
 * `<select>` opens the operating system's own popup; a long list gets a filter box. (It was first
 * written for the JetBrains plugin, whose JCEF drew native popups detached from the trigger, issue
 * #96.) The trigger is a combobox that reads out its label and the chosen value.
 *
 * Fully keyboard-operable, like a native select: the trigger opens on
 * Enter/Space/ArrowUp/ArrowDown; once open, Arrow keys move the active option,
 * Home/End jump to the ends, Enter/Space commit it, and Escape/Tab close and
 * return focus to the trigger.
 */
export function Select(props: Props) {
  const {
    value,
    options,
    onChange,
    disabled = false,
    className = '',
    ariaLabel,
    id,
    dir,
    title,
    searchable: searchableProp,
    searchPlaceholder,
    noMatchLabel,
  } = props;
  const listId = `${useId().replace(/:/g, '')}-list`;
  const { t } = useTranslation('common');
  const [isOpen, setIsOpen] = useState(false);
  // The option the keyboard is currently on (highlighted); -1 when none.
  const [activeIndex, setActiveIndex] = useState(-1);
  const [query, setQuery] = useState('');
  const triggerRef = useRef<HTMLButtonElement>(null);
  useKeepsFocus(triggerRef, disabled);
  const menuRef = useRef<HTMLDivElement>(null);

  const searchable = searchableProp ?? options.length > SEARCHABLE_THRESHOLD;

  // Everything below navigates the FILTERED list: with a query applied, the
  // indices the keyboard moves through have to be the ones on screen, or the
  // highlight lands on a row the user cannot see.
  const visibleOptions = useMemo(() => {
    if (!searchable) return options;
    const q = foldText(query.trim());
    if (!q) return options;
    return options.filter((o) => foldText(o.label).includes(q) || foldText(o.value).includes(q));
  }, [options, query, searchable]);

  // The label on the trigger comes from the full list — a filter that hides the
  // current selection must not blank out what is selected.
  const selected = options.find((option) => option.value === value);
  const selectedIndex = visibleOptions.findIndex((option) => option.value === value);

  const close = useCallback((returnFocus = false) => {
    setIsOpen(false);
    setActiveIndex(-1);
    // Clear the filter too: reopening to a list still narrowed by a forgotten
    // query looks like most of the options have gone missing.
    setQuery('');
    if (returnFocus) triggerRef.current?.focus();
  }, []);

  // The list is portalled to <body>, so inside a dialog (Settings) it has to
  // stack above that dialog explicitly, or it opens hidden behind it.
  const depth = useDismissableLayer({ enabled: isOpen, root: menuRef, trigger: triggerRef, onClose: () => close(true) });

  // Open with the active option seeded to the current selection (or the first),
  // so the first ArrowUp/Down moves relative to a sensible starting point.
  const open = useCallback(() => {
    setActiveIndex(selectedIndex >= 0 ? selectedIndex : 0);
    setIsOpen(true);
  }, [selectedIndex]);

  const commit = useCallback(
    (index: number) => {
      const option = visibleOptions[index];
      if (!option) return;
      onChange(option.value);
      close(true);
    },
    [visibleOptions, onChange, close],
  );

  useEffect(() => {
    if (!isOpen) return;

    const handlePointerDown = (e: MouseEvent) => {
      const target = e.target as Node;
      if (triggerRef.current?.contains(target)) return;
      if (menuRef.current?.contains(target)) return;
      close();
    };
    // Escape closes from anywhere (not just when the trigger holds focus), so a
    // stray focus state can't wedge the list open. Arrow/Enter navigation lives
    // on the trigger's own handler (below), which keeps focus while open.
    document.addEventListener('mousedown', handlePointerDown);
    return () => {
      document.removeEventListener('mousedown', handlePointerDown);
    };
  }, [isOpen, close]);

  /**
   * List navigation, shared by the trigger and the filter box.
   *
   * Which element holds focus depends on whether the list is searchable, so the
   * keys are handled in one place and both callers route into it.
   *
   * @param typing True when the event came from the filter box, where Space is
   *   a character rather than "commit the highlighted option".
   */
  const navigate = (e: React.KeyboardEvent, typing: boolean) => {
    switch (e.key) {
      case 'ArrowDown':
        e.preventDefault();
        setActiveIndex((i) => Math.min(visibleOptions.length - 1, i + 1));
        break;
      case 'ArrowUp':
        e.preventDefault();
        setActiveIndex((i) => Math.max(0, i - 1));
        break;
      case 'Home':
        e.preventDefault();
        setActiveIndex(0);
        break;
      case 'End':
        e.preventDefault();
        setActiveIndex(visibleOptions.length - 1);
        break;
      case ' ':
        // In the filter box a space is part of the query ("bosnian sign…"),
        // so only the trigger treats it as commit.
        if (typing) return;
        e.preventDefault();
        commit(activeIndex);
        break;
      case 'Enter':
        e.preventDefault();
        commit(activeIndex);
        break;
      case 'Escape':
        e.preventDefault();
        close(true);
        break;
      case 'Tab':
        // Let focus move on, but close the list so it doesn't linger detached. From the filter box
        // (which is about to be removed) focus first goes back to the trigger, so Tab leaves from
        // there and not from a detached input, which would drop focus outside a surrounding dialog.
        close(typing);
        break;
    }
  };

  // Keyboard handling on the trigger, which keeps focus whenever the list has
  // no filter box to take it.
  const handleKeyDown = (e: React.KeyboardEvent<HTMLButtonElement>) => {
    if (disabled) return;

    if (!isOpen) {
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp' || e.key === 'Enter' || e.key === ' ') {
        e.preventDefault();
        open();
      }
      return;
    }

    navigate(e, false);
  };

  return (
    <>
      <button
        ref={triggerRef}
        id={id}
        dir={dir}
        title={title}
        type="button"
        role="combobox"
        // The chosen value, as a native select has one: what a test or an
        // automation reads, never submitted (the button is type="button").
        value={value}
        disabled={disabled}
        aria-haspopup="listbox"
        aria-expanded={isOpen}
        aria-controls={isOpen ? listId : undefined}
        aria-activedescendant={isOpen && !searchable && activeIndex >= 0 ? optionId(listId, activeIndex) : undefined}
        aria-label={ariaLabel}
        onClick={() => {
          if (disabled) return;
          if (isOpen) close();
          else open();
        }}
        onKeyDown={handleKeyDown}
        className={`app-select${selected?.italic ? ' italic' : ''}${className ? ` ${className}` : ''}`}
      >
        {/* A slanted last letter leans out of its box, which truncate cuts. */}
        <span className={`truncate${selected?.italic ? ' pe-1' : ''}`}>{selected?.label ?? ''}</span>
        <ChevronDownIcon
          aria-hidden
          className={`h-4 w-4 flex-shrink-0 text-text-tertiary transition-transform ${isOpen ? 'rotate-180' : ''}`}
        />
      </button>

      {isOpen && (
        <SelectMenu
          listId={listId}
          options={visibleOptions}
          value={value}
          activeIndex={activeIndex}
          anchorRef={triggerRef}
          menuRef={menuRef}
          zIndex={layerZIndex(depth)}
          onSelect={(next) => {
            onChange(next);
            close(true);
          }}
          onActivate={setActiveIndex}
          {...(searchable && {
            query,
            searchPlaceholder: searchPlaceholder ?? t('select.filter'),
            emptyLabel: noMatchLabel ?? t('select.noMatch'),
            onQueryChange: (next: string) => {
              setQuery(next);
              // The old highlight pointed into the previous result set; leaving
              // it would highlight an unrelated row, or none at all.
              setActiveIndex(0);
            },
            onSearchKeyDown: (e: React.KeyboardEvent<HTMLInputElement>) => navigate(e, true),
          })}
        />
      )}
    </>
  );
}
