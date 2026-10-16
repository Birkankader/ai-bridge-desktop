import { createContext, useContext } from 'react';

export const MessageActivityContext = createContext(true);
export const useMessageActivity = () => useContext(MessageActivityContext);
