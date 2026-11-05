import { useCallback, useEffect, useId, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { OptionButton, OptionItem } from './OptionButton';
import { useApprovalKeyboard } from './useApprovalKeyboard';
import {
  CollapseToggle,
  CollapsedSummaryBar,
  EscToCancelHint,
  useCollapsiblePanel,
} from '../PromptPanelChrome';
import { useTranslation } from '@/i18n';
import { agentName, useChatHarness } from '@/hooks/useChatHarness';

interface Props {
  /**
   * The heading. A node rather than a string because the permission prompt
   * makes its file name a link to the review diff; [collapsedTitle] carries the
   * plain wording for the collapsed bar, which is a single button.
   */
  title: ReactNode;
  /** The glyph in the amber tile at the card's start: what kind of thing is asked. */
  icon?: ReactNode;
  busy?: boolean;
  error?: string;
  /** Plain-text heading for the collapsed bar. Defaults to [title]. */
  collapsedTitle?: string;
  subtitle?: string;
  /** The subtitle is a file path (or part of one): drawn in the code font, left to right. */
  subtitleIsPath?: boolean;
  /** Hover text for the subtitle, e.g. the full path behind a shortened one. */
  subtitleTitle?: string;
  /** Optional highlighted note shown under the title (e.g. a usage warning). */
  notice?: string;
  /** A quiet one-line remark (why the card is asked), kept apart from the framed `notice`. */
  hint?: string;
  /**
   * Optional content between the heading and the options — what the question
   * is about, shown where it is read before answering. Used by the permission
   * prompt for the review diff on hosts that cannot open one in an IDE.
   */
  preview?: ReactNode;
  /**
   * Fixed content between the scrolling preview and the answers. The command card puts its
   * network switch, safety warning and rule editor here, so they never scroll out of view.
   * Other cards pass nothing and are unchanged.
   */
  beforeOptions?: ReactNode;
  /**
   * Hide the option list and the deny reason while the command card's rule editor is open. The
   * editor's Cancel brings them back; the card's own Escape still cancels the request.
   */
  hideAnswers?: boolean;
  options: OptionItem[];
  onOptionSelect: (index: number) => void;
  textareaPlaceholder?: string;
  onTextSubmit?: (text: string) => Promise<boolean | void> | boolean | void;
  onCancel: () => void;
  /** Embedded task dialogs own Escape themselves; closing them never denies a request. */
  showCancelHint?: boolean;
}

export function ApprovalPanel(props: Props) {
  const { t } = useTranslation('chat');
  const agent = agentName(useChatHarness());
  const titleId = useId();
  const { title, icon, busy = false, error, collapsedTitle, subtitle, subtitleIsPath = false, subtitleTitle, notice, hint, preview, beforeOptions, hideAnswers = false, options, onOptionSelect, textareaPlaceholder = t('approvalPanel.defaultTextareaPlaceholder', { agent }), onTextSubmit, onCancel, showCancelHint = true } = props;

  const [focusedIndex, setFocusedIndex] = useState(0);
  const [feedbackText, setFeedbackText] = useState('');
  const panelRef = useRef<HTMLDivElement>(null);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const { collapsed, toggle: toggleCollapsed, expand } = useCollapsiblePanel();

  const autoResize = useCallback(() => {
    const el = textareaRef.current;
    if (!el) return;
    el.style.height = 'auto';
    el.style.height = `${el.scrollHeight}px`;
  }, []);

  useLayoutEffect(() => {
    autoResize();
  }, [feedbackText, autoResize]);

  const handleOptionClick = useCallback((index: number) => {
    if (busy) return;
    setFocusedIndex(index);
    onOptionSelect(index);
  }, [onOptionSelect, busy]);

  const handleTextSubmit = useCallback(async () => {
    const text = feedbackText.trim();
    if (!busy && text && onTextSubmit) {
      const accepted = await onTextSubmit(text);
      if (accepted !== false) setFeedbackText(current => current.trim() === text ? '' : current);
    }
  }, [feedbackText, onTextSubmit, busy]);

  const { handleInputKeyDown } = useApprovalKeyboard({
    panelRef,
    optionCount: options.length,
    focusedIndex,
    setFocusedIndex,
    handleOptionClick,
    handleTextSubmit,
    onCancel: () => { if (!busy) onCancel(); },
    selectionDisabled: collapsed || busy || hideAnswers,
  });

  useEffect(() => {
    if (collapsed || hideAnswers) return;
    if (focusedIndex === options.length) textareaRef.current?.focus();
  }, [collapsed, hideAnswers, focusedIndex, options.length]);

  if (collapsed) {
    return (
      <div ref={panelRef} className="w-full">
        <CollapsedSummaryBar title={collapsedTitle ?? (typeof title === 'string' ? title : '')} onExpand={expand} />
      </div>
    );
  }

  return (
    <div ref={panelRef}>
      {/* The card of board 2A: amber edge (it is waiting on you), a serif heading,
          the thing being asked about, and large answers. */}
      <section
        aria-labelledby={titleId}
        className="flex max-h-[calc(70vh-2rem)] flex-col gap-3.5 overflow-hidden rounded-[14px] border border-state-pending-border bg-surface-raised p-[18px] pb-4 shadow-token-md"
      >
        {/* Header */}
        <div className="flex items-start gap-3">
          {icon && (
            <span aria-hidden="true" className="grid h-8 w-8 shrink-0 place-items-center rounded-lg bg-state-pending-bg text-state-pending-fg [&>svg]:h-4 [&>svg]:w-4">
              {icon}
            </span>
          )}
          <div className="min-w-0 flex-1">
            <h2 id={titleId} className="m-0 font-prose text-[1.2308rem] font-semibold leading-[1.3] text-text-primary">{title}</h2>
            {subtitle && (
              <p
                title={subtitleTitle}
                dir={subtitleIsPath ? 'ltr' : undefined}
                className={`m-0 mt-[2px] break-words text-[1.0385rem] text-text-secondary ${subtitleIsPath ? 'font-mono text-[0.9615rem]' : ''}`}
              >
                {subtitle}
              </p>
            )}
            {hint && <p className="m-0 mt-[2px] break-words text-[0.9230rem] text-text-tertiary">{hint}</p>}
            {notice && (
              <p className="mt-2 rounded-[4px] border border-border-subtle bg-surface-hover px-2.5 py-2 text-[0.9230rem] text-text-secondary">
                {notice}
              </p>
            )}
          </div>
          <CollapseToggle collapsed={false} onToggle={toggleCollapsed} />
        </div>

        {/* The middle scrolls inside the card; everything below it never leaves the screen
            (readability brief, "Permission card"). */}
        <div data-approval-body className="min-h-0 flex-1 overflow-y-auto overscroll-contain">
          {error && <p role="alert" className="m-0 text-sm text-state-error-fg">{error}</p>}
          {busy && <p role="status" className="m-0 text-sm text-text-secondary">{t('aibridge:conversationTools.saving')}</p>}
          {preview}
        </div>

        {/* Fixed content the command card must keep in view: its network switch, safety
            warning and rule editor. Other cards pass nothing here. */}
        {beforeOptions && <div data-approval-fixed className="shrink-0">{beforeOptions}</div>}

        {/* Option list; hidden while the command card's rule editor is open. */}
        {!hideAnswers && <div className="flex shrink-0 flex-col gap-1.5">
          {options.map((opt, idx) => (
            <OptionButton
              key={opt.key}
              option={opt}
              disabled={busy}
              primary={idx === 0}
              isFocused={focusedIndex === idx}
              onClick={() => handleOptionClick(idx)}
              onFocus={() => setFocusedIndex(idx)}
            />
          ))}

          {/* Free-text input */}
          {onTextSubmit && (
            <textarea
              ref={textareaRef}
              disabled={busy}
              value={feedbackText}
              rows={1}
              tabIndex={0}
              onFocus={() => setFocusedIndex(options.length)}
              onChange={e => setFeedbackText(e.target.value)}
              onKeyDown={handleInputKeyDown}
              placeholder={textareaPlaceholder}
              className="w-full resize-none overflow-hidden rounded-[9px] border border-border-default bg-transparent px-3.5 py-2 text-start text-[1.0769rem] font-normal text-text-primary placeholder-text-tertiary transition-colors duration-100 focus:border-border-focus focus:outline-none"
            />
          )}
        </div>}

        {/* Footer */}
        {showCancelHint && <div className="shrink-0">
          <EscToCancelHint
            label={t('approvalPanel.escToCancel')}
            onCancel={() => { if (!busy) onCancel(); }}
            className="text-[0.9230rem] text-text-secondary"
          />
        </div>}
      </section>
    </div>
  );
}
