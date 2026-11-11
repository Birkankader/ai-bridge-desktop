import { useQuery } from '@tanstack/react-query';
import { useBridge } from '@/hooks/useBridge';
import { MessageType, type AtlassianConnections } from '@/shared';

export const ATLASSIAN_QUERY_KEY = [MessageType.GET_ATLASSIAN_CONNECTIONS];

/** The Jira and Bitbucket connections: the settings panels, the repositories list and the board. */
export function useAtlassianConnections() {
  const { send, isConnected } = useBridge();
  return useQuery({
    queryKey: ATLASSIAN_QUERY_KEY,
    enabled: isConnected,
    queryFn: () => send<AtlassianConnections>(MessageType.GET_ATLASSIAN_CONNECTIONS),
  });
}
