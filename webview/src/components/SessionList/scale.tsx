import { createContext, useContext, ReactNode } from 'react';

/**
 * Session list scale.
 *
 * The same SessionList/SessionItem/SearchInput are shared in two places; only fonts
 * and spacing differ:
 * - Compact: the session dropdown (the small menu that pops up from the top bar)
 * - Regular: the left tool window (the normal scale, same as the chat area, based on text-sm)
 */
export enum SessionListScale {
  Compact = 'compact',
  Regular = 'regular',
}

interface ScaleTokens {
  listPad: string;
  groupHeader: string;
  itemPad: string;
  itemText: string;
  itemTime: string;
  searchPad: string;
  searchInput: string;
}

const SCALE_TOKENS: Record<SessionListScale, ScaleTokens> = {
  [SessionListScale.Compact]: {
    listPad: 'p-1.5 pt-0',
    groupHeader: 'px-2 py-1.5 text-[0.8461rem]',
    itemPad: 'px-2 py-1.5',
    itemText: 'text-xs',
    itemTime: 'text-[0.8461rem]',
    searchPad: 'p-1.5',
    searchInput: 'text-xs px-2.5 py-1.5 pe-7',
  },
  [SessionListScale.Regular]: {
    listPad: 'p-2 pt-0',
    groupHeader: 'px-2.5 py-1.5 text-sm',
    itemPad: 'px-2.5 py-2',
    itemText: 'text-sm',
    itemTime: 'text-xs',
    searchPad: 'p-2',
    searchInput: 'text-sm px-3 py-2 pe-9',
  },
};

const SessionListScaleContext = createContext<SessionListScale>(SessionListScale.Compact);

interface ProviderProps {
  scale: SessionListScale;
  children: ReactNode;
}

export function SessionListScaleProvider(props: ProviderProps) {
  const { scale, children } = props;

  return (
    <SessionListScaleContext.Provider value={scale}>
      {children}
    </SessionListScaleContext.Provider>
  );
}

/** Returns the Tailwind class tokens for the current scale. */
export function useSessionListScale(): ScaleTokens {
  return SCALE_TOKENS[useContext(SessionListScaleContext)];
}
