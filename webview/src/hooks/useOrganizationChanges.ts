import { useEffect } from 'react';
import { queryClient } from '@/lib/queryClient';
import { MessageType } from '@/shared';
import { useBridge } from './useBridge';

/**
 * The office's server gave this app other settings of the organization: the gateway of a new profile,
 * the Jira, Bitbucket and Confluence addresses, the agents. They show in many places, and this is
 * rare, so everything on screen is asked for again. Used once, in the app shell.
 */
export function useOrganizationChanges(): void {
  const { subscribe } = useBridge();
  useEffect(
    () => subscribe(MessageType.ORGANIZATION_CHANGED, () => { void queryClient.invalidateQueries(); }),
    [subscribe],
  );
}
