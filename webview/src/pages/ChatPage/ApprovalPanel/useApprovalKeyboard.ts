import { useCallback, useEffect, type RefObject } from 'react';
import { isMobile } from '@/config/environment';
// Shared with the caret-boundary keys, which need the same answer about the
// same events — see the helper for why the composed path is read.
import { isTypingTarget } from '@/utils/typingTarget';

interface UseApprovalKeyboardParams {
  panelRef: RefObject<HTMLDivElement>;
  optionCount: number;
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
  const { panelRef, optionCount, focusedIndex, setFocusedIndex, handleOptionClick, handleTextSubmit, onCancel, selectionDisabled = false } = params;

  const handleInputKeyDown = useCallback((e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    // Enter may finish an IME composition, and modified arrows belong to text
    // selection/navigation. Neither is an answer to the approval request.
    if (e.defaultPrevented || e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229
      || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
    if (e.key === 'Enter' && !isMobile()) {
      e.preventDefault();
      handleTextSubmit();
    } else if (e.key === 'Escape') {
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

  useEffect(() => {
    const handleKeyDown = (e: globalThis.KeyboardEvent) => {
      if (e.isComposing || e.keyCode === 229 || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
      if (e.defaultPrevented || document.querySelector('[data-escape-layer], [role="dialog"], [aria-modal="true"]')) return;
      const isInputFocused = isTypingTarget(e);

      if (e.key === 'Escape') {
        e.preventDefault();
        onCancel();
        return;
      }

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
      if (numKey >= 1 && numKey <= optionCount) {
        e.preventDefault();
        handleOptionClick(numKey - 1);
        return;
      }

      if (e.key === 'ArrowUp') { e.preventDefault(); setFocusedIndex(prev => Math.max(0, prev - 1)); }
      else if (e.key === 'ArrowDown') { e.preventDefault(); setFocusedIndex(prev => Math.min(optionCount, prev + 1)); }
      else if (e.key === 'Enter' && focusedIndex >= 0 && focusedIndex < optionCount) {
        e.preventDefault();
        handleOptionClick(focusedIndex);
      }
    };

    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [panelRef, optionCount, focusedIndex, handleOptionClick, onCancel, setFocusedIndex, selectionDisabled]);

  return { handleInputKeyDown };
}
