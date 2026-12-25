import { useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react';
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
  /** Commands show the current grant and denial first. Broader grants require disclosure. */
  command?: boolean;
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
  const [more, setMore] = useState(false);
  const command = props.command === true;
  const visible = useMemo(() => command
    ? [options[0], options[options.length - 1], ...(more ? options.slice(1, -1) : [])]
    : options, [command, more, options]);
  const hasFeedback = !!onTextSubmit && (!command || more);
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
    if (busy || !visible[index]) return;
    setFocusedIndex(index);
    onOptionSelect(options.indexOf(visible[index]));
  }, [onOptionSelect, busy, options, visible]);

  const handleTextSubmit = useCallback(async () => {
    const text = feedbackText.trim();
    if (!busy && text && onTextSubmit) {
      const accepted = await onTextSubmit(text);
      if (accepted !== false) setFeedbackText(current => current.trim() === text ? '' : current);
    }
  }, [feedbackText, onTextSubmit, busy]);

  const { handleInputKeyDown } = useApprovalKeyboard({
    panelRef,
    optionCount: visible.length,
    hasFeedback,
    optionKeys: command ? visible.map(option => option.key) : undefined,
    focusedIndex,
    setFocusedIndex,
    handleOptionClick,
    handleTextSubmit,
    onCancel: () => { if (!busy) onCancel(); },
    selectionDisabled: collapsed || busy || hideAnswers,
  });

  useEffect(() => {
    if (collapsed || hideAnswers) return;
    if (hasFeedback && focusedIndex === visible.length) textareaRef.current?.focus();
  }, [collapsed, hideAnswers, focusedIndex, visible.length, hasFeedback]);

  if (collapsed) {
    return (
      <div ref={panelRef} className="w-full">
        <CollapsedSummaryBar title={collapsedTitle ?? (typeof title === 'string' ? title : '')} onExpand={expand} />
      </div>
    );
  }

  const renderOption = (option: OptionItem, index: number) => (
    <OptionButton key={option.key} option={option} disabled={busy} primary={index === 0}
      isFocused={focusedIndex === index} onClick={() => handleOptionClick(index)}
      onFocus={() => setFocusedIndex(index)} />
  );

  return (
    <div ref={panelRef}>
      {/* The card of board 2A: amber edge (it is waiting on you), a serif heading,
          the thing being asked about, and large answers. */}
      <section
        data-command-approval={command || undefined}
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
            {command && <p className="command-waiting">{t('approvalPanel.waiting')}</p>}
            <h2 id={titleId} className="m-0 font-prose text-heading-lg font-semibold leading-[1.3] text-text-primary">{title}</h2>
            {subtitle && (
              <p
                title={subtitleTitle}
                dir={subtitleIsPath ? 'ltr' : undefined}
                className={`m-0 mt-[2px] break-words text-title text-text-secondary ${subtitleIsPath ? 'font-mono text-body-sm' : ''}`}
              >
                {subtitle}
              </p>
            )}
            {hint && <p className="m-0 mt-[2px] break-words text-label text-text-tertiary">{hint}</p>}
            {notice && (
              <p className="mt-2 rounded-[4px] border border-border-subtle bg-surface-hover px-2.5 py-2 text-label text-text-secondary">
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
        {!hideAnswers && <div className={command ? 'command-answers' : 'flex shrink-0 flex-col gap-1.5'}>
          {(command ? visible.slice(0, 2) : visible).map(renderOption)}

          {command && <button type="button" className="command-more" aria-expanded={more} disabled={busy}
            onClick={() => setMore(value => !value)}>{t('approvalPanel.otherOptions')}</button>}
          {command && more && visible.slice(2).map((option, i) => renderOption(option, i + 2))}
          {hasFeedback && (
            <textarea
              ref={textareaRef}
              data-card-focus={focusedIndex === visible.length || undefined}
              disabled={busy}
              value={feedbackText}
              rows={1}
              tabIndex={0}
              onFocus={() => setFocusedIndex(visible.length)}
              onChange={e => setFeedbackText(e.target.value)}
              onKeyDown={handleInputKeyDown}
              placeholder={textareaPlaceholder}
              className="w-full resize-none overflow-hidden rounded-[9px] border border-border-control bg-transparent px-3.5 py-2 text-start text-title font-normal text-text-primary placeholder-text-tertiary transition-colors duration-100 focus:border-border-focus focus:outline-none"
            />
          )}
          {command && hasFeedback && feedbackText.trim() && <button type="button" className="command-more" disabled={busy}
            onClick={() => void handleTextSubmit()}>{t('approvalPanel.denyWithReason')}</button>}
        </div>}

        {/* Footer */}
        {showCancelHint && <div className="shrink-0">
          <EscToCancelHint
            label={t('approvalPanel.escToCancel')}
            onCancel={() => { if (!busy) onCancel(); }}
            className="text-label text-text-secondary"
          />
        </div>}
      </section>
    </div>
  );
}
