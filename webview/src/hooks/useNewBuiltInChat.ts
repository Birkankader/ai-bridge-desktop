import { useCallback } from 'react';
import { useNavigate } from 'react-router-dom';
import { useBridgeContextOrNull } from '@/contexts/BridgeContext';
import { useSessionContextOrNull } from '@/contexts/SessionContext';
import { useSettingsOrNull } from '@/contexts/SettingsContext';
import { Route, routeToPath, withWorkingDir } from '@/router/routes';
import { openChatWithoutFolder } from '@/utils/openChatWithoutFolder';

export type NewChatBlock = 'noProject' | 'notBuiltIn' | null;

/**
 * Hand the composer its team or skill only after the new chat has somewhere to open.
 * [anyAgent]: what is handed over is plain words, so a chat on another agent takes it too.
 */
export function useNewBuiltInChat(anyAgent = false) {
  const session = useSessionContextOrNull();
  const settings = useSettingsOrNull();
  const bridge = useBridgeContextOrNull();
  const navigate = useNavigate();
  let block: NewChatBlock = null;
  if (!session || (!session.workingDirectory && !bridge?.isConnected)) block = 'noProject';
  else if (!anyAgent && settings && settings.settings.harness !== 'native') block = 'notBuiltIn';

  const startWith = useCallback((prepare: () => void) => {
    if (block || !session) return;
    if (session.workingDirectory) {
      prepare();
      session.resetToNewSession();
    } else if (bridge) {
      void openChatWithoutFolder(bridge.send, path => {
        prepare();
        navigate(withWorkingDir(routeToPath(Route.NEW_SESSION), path));
      });
    }
  }, [block, session, bridge, navigate]);
  return { block, startWith };
}
