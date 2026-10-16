import { createContext, useContext, useRef, useCallback, useState, ReactNode, RefObject } from 'react';

interface ChatInputFocusContextType {
  textareaRef: RefObject<HTMLDivElement>;
  /** Focus the ChatInput composer from anywhere */
  focus: () => void;
  isCollapsed: boolean;
  setCollapsed: (collapsed: boolean) => void;
}

const ChatInputFocusContext = createContext<ChatInputFocusContextType>({
  textareaRef: { current: null },
  focus: () => {},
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

  return (
    <ChatInputFocusContext.Provider value={{ textareaRef, focus, isCollapsed, setCollapsed }}>
      {children}
    </ChatInputFocusContext.Provider>
  );
}

export function useChatInputFocus() {
  return useContext(ChatInputFocusContext);
}
