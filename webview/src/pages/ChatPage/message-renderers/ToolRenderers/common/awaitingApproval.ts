import { createContext, useContext } from 'react';

/**
 * The tool call a permission card is waiting on, if any. A tool call that has
 * not started yet carries the runtime's "running" status (the request is on its
 * way), so the row reads its sentence and its trailing word from this instead:
 * the base form and "Waiting for approval", not "Running …".
 */
export const AwaitingApprovalToolContext = createContext<string | null>(null);

export function useAwaitingApprovalToolId(): string | null {
  return useContext(AwaitingApprovalToolContext);
}
