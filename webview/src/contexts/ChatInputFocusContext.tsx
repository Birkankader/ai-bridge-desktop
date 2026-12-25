import { createContext, useContext, useRef, useCallback, useState, ReactNode, RefObject } from 'react';
import { waitingCardFocus } from '@/components/escapeLayer';
import { typedTextOf } from '@/utils/typingTarget';

interface ChatInputFocusContextType {
  textareaRef: RefObject<HTMLDivElement>;
  /** Focus the ChatInput composer from anywhere */
  focus: () => void;
  /**
   * Gives the keyboard to a card that waits for an answer and says whether it did. Not while something is
   * written in the composer: the next keys belong to that text.
   */
  toWaitingCard: () => boolean;
  /**
   * Hands the keyboard on when what had it is gone: to a card that waits for an answer, since the composer
   * would keep its keys from it, else to the composer.
   */
  takeKeyboard: () => void;
  isCollapsed: boolean;
  setCollapsed: (collapsed: boolean) => void;
}

const ChatInputFocusContext = createContext<ChatInputFocusContextType>({
  textareaRef: { current: null },
  focus: () => {},
  toWaitingCard: () => false,
  takeKeyboard: () => {},
  isCollapsed: false,
  setCollapsed: () => {},
});

export function ChatInputFocusProvider({ children }: { children: ReactNode }) {
  const textareaRef = useRef<HTMLDivElement>(null);
  const [isCollapsed, setCollapsed] = useState(false);

  const focus = useCallback(() => {
    setCollapsed(false);
    requestAnimationFrame(() => textareaRef.current?.focus());
  }, []);

  const toWaitingCard = useCallback(() => {
    const composer = textareaRef.current;
    const card = composer && typedTextOf(composer).trim() ? null : waitingCardFocus();
    card?.focus();
    return card !== null;
  }, []);

  const takeKeyboard = useCallback(() => {
    if (!toWaitingCard()) textareaRef.current?.focus();
  }, [toWaitingCard]);

  return (
    <ChatInputFocusContext.Provider value={{ textareaRef, focus, toWaitingCard, takeKeyboard, isCollapsed, setCollapsed }}>
      {children}
    </ChatInputFocusContext.Provider>
  );
}

export function useChatInputFocus() {
  return useContext(ChatInputFocusContext);
}
