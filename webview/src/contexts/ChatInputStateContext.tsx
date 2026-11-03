import React, { createContext, useContext, useState, useCallback, useEffect, useRef, ReactNode } from 'react';
import { useSessionContext } from './SessionContext';
import { draftKeyOf, writeDraft } from '@/utils/chatDraft';

interface ChatInputStateContextType {
  input: string;
  setInput: (input: string) => void;
}

const ChatInputStateContext = createContext<ChatInputStateContextType>({
  input: '',
  setInput: () => {},
});

export function useChatInputState() {
  return useContext(ChatInputStateContext);
}

interface Props {
  children: ReactNode;
  inputRef?: React.MutableRefObject<string>;
  setInputCallbackRef?: React.MutableRefObject<(value: string) => void>;
}

export function ChatInputStateProvider(props: Props) {
  const { children, inputRef, setInputCallbackRef } = props;
  const [input, setInputRaw] = useState('');
  const session = useSessionContext();

  // Keep shared ref in sync so sibling providers (ChatStreamProvider) can read
  // the latest input without subscribing to this context.
  // Updating refs in an effect avoids mutating refs during render (React anti-pattern).
  useEffect(() => {
    if (inputRef) inputRef.current = input;
  }, [input, inputRef]);

  const setInput = useCallback((value: string) => {
    setInputRaw(value);
  }, []);

  // Wire the external callback ref so ChatStreamProvider can call setInput
  // without being a consumer of this context.
  useEffect(() => {
    if (setInputCallbackRef) setInputCallbackRef.current = setInput;
  }, [setInput, setInputCallbackRef]);

  // Save the draft to localStorage so a chat keeps its text when the user leaves it, and
  // a new chat keeps its text before it has an id. Only a change of the text writes: when
  // the session changes, `input` still holds the previous chat's text for one render, and
  // writing that would put it in the next chat's draft. The initial empty input is not a
  // change either, so a page reload does not clear a saved draft.
  const { currentSessionId, workingDirectory, isNewlyCreatedSession } = session;
  const draftKey = draftKeyOf(currentSessionId, workingDirectory);
  const saved = useRef({ input, sessionId: currentSessionId, key: draftKey });
  useEffect(() => {
    const last = saved.current;
    saved.current = { input, sessionId: currentSessionId, key: draftKey };
    if (last.sessionId === null && currentSessionId && isNewlyCreatedSession?.(currentSessionId)) {
      // The new chat's first send made it a chat: its draft is that chat's from here on.
      writeDraft(last.key, '');
      writeDraft(draftKey, input);
      return;
    }
    if (input !== last.input) writeDraft(draftKey, input);
  }, [input, currentSessionId, draftKey, isNewlyCreatedSession]);

  return (
    <ChatInputStateContext.Provider value={{ input, setInput }}>
      {children}
    </ChatInputStateContext.Provider>
  );
}
