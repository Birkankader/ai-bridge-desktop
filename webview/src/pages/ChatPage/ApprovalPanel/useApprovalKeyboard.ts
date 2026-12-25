import { useCallback, useEffect, type RefObject } from 'react';
import { isMobile } from '@/config/environment';
import { isEscapeLayerOpen, useCardEscape } from '@/components/escapeLayer';
// Shared with the caret-boundary keys, which need the same answer about the
// same events — see the helper for why the composed path is read.
import { isTypingTarget } from '@/utils/typingTarget';

interface UseApprovalKeyboardParams {
  panelRef: RefObject<HTMLDivElement>;
  optionCount: number;
  hasFeedback: boolean;
  /** Original shortcuts of the visible choices, in navigation order. */
  optionKeys?: readonly string[];
  focusedIndex: number;
  setFocusedIndex: (updater: (prev: number) => number) => void;
  handleOptionClick: (index: number) => void;
  handleTextSubmit: () => void;
  onCancel: () => void;
  /**
   * Collapsed panels keep Escape but drop option keys: the user is reading the
   * conversation behind the panel, and a stray digit must not approve anything.
   */
  selectionDisabled?: boolean;
}

// Controls outside the option list keep their own keyboard behavior, including
// custom controls and buttons inside a shadow-root preview.
const INTERACTIVE_SELECTOR = 'button, a[href], input, textarea, select, summary, [role], [tabindex]';

export function useApprovalKeyboard(params: UseApprovalKeyboardParams) {
  const { panelRef, optionCount, optionKeys, focusedIndex, setFocusedIndex, handleOptionClick, handleTextSubmit, onCancel, selectionDisabled = false } = params;
  const lastIndex = params.hasFeedback ? optionCount : optionCount - 1;

  const handleInputKeyDown = useCallback((e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    // Enter may finish an IME composition, and modified arrows belong to text
    // selection/navigation. Neither is an answer to the approval request.
    if (e.defaultPrevented || e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229
      || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
    if (e.key === 'Enter' && !isMobile()) {
      e.preventDefault();
      handleTextSubmit();
    } else if (e.key === 'Escape') {
      // Another layer open over the card owns the key (the window listener below
      // reads the same thing), not this box.
      if (isEscapeLayerOpen()) return;
      e.preventDefault();
      onCancel();
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      setFocusedIndex(prev => Math.max(0, prev - 1));
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      setFocusedIndex(prev => Math.min(optionCount, prev + 1));
    }
  }, [optionCount, handleTextSubmit, onCancel, setFocusedIndex]);

  // Escape: cancel, but only when nothing else that takes Escape is open and the
  // key is aimed at the card (focus inside it, or nowhere).
  useCardEscape(panelRef, onCancel);

  useEffect(() => {
    const handleKeyDown = (e: globalThis.KeyboardEvent) => {
      if (e.isComposing || e.keyCode === 229 || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
      // While a layer is open (a picker, the drawer, a dialog) every key is its
      // own: a digit must not approve a request the user cannot see answered.
      if (e.defaultPrevented || isEscapeLayerOpen()) return;
      if (e.key === 'Escape') return;
      // A key still held from before, such as the Enter that chose a row of a list which then closed, is no answer.
      if (e.repeat && !e.key.startsWith('Arrow')) return;
      const isInputFocused = isTypingTarget(e);

      if (selectionDisabled) return;

      if (isInputFocused) return;

      const path = e.composedPath().filter((node): node is HTMLElement => node instanceof HTMLElement);
      let target = path[0];
      // Window/body dispatches also occur after focus is released. Preserve
      // those shortcuts, but never let them borrow focus from another control.
      if (!target || target === document.body || target === document.documentElement) {
        target = document.activeElement instanceof HTMLElement ? document.activeElement : document.body;
      }
      if (isTypingTarget({ target })) return;
      const neutral = target === document.body || target === document.documentElement;
      if (!neutral && !panelRef.current?.contains(target)) return;

      const control = path.find(node => node.matches(INTERACTIVE_SELECTOR))
        ?? target.closest<HTMLElement>(INTERACTIVE_SELECTOR);
      const option = control?.matches('button[data-approval-option]') && panelRef.current?.contains(control);
      // Native Enter activates the focused button/link. Even an approval option
      // must be activated natively, rather than through a stale focusedIndex.
      if (control && (e.key === 'Enter' || !option)) return;

      // Select an option directly with a number key (1-based)
      const numKey = /^[1-9]$/.test(e.key) ? Number(e.key) : 0;
      const shortcutIndex = optionKeys ? optionKeys.indexOf(e.key) : numKey - 1;
      if (numKey && shortcutIndex >= 0 && shortcutIndex < optionCount) {
        e.preventDefault();
        handleOptionClick(shortcutIndex);
        return;
      }

      if (e.key === 'ArrowUp') { e.preventDefault(); setFocusedIndex(prev => Math.max(0, prev - 1)); }
      else if (e.key === 'ArrowDown') { e.preventDefault(); setFocusedIndex(prev => Math.min(lastIndex, prev + 1)); }
      else if (e.key === 'Enter' && focusedIndex >= 0 && focusedIndex < optionCount) {
        e.preventDefault();
        handleOptionClick(focusedIndex);
      }
    };

    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [panelRef, optionCount, optionKeys, lastIndex, focusedIndex, handleOptionClick, setFocusedIndex, selectionDisabled]);

  return { handleInputKeyDown };
}
