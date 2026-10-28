import { useCallback } from 'react';
import { useNavigate, useParams } from 'react-router-dom';
import { getBridge } from '@/api/bridge/Bridge';
import { MessageType } from '@/shared';

/**
 * Dismiss the window this diff page is filling.
 *
 * The host owns the window, so the page asks it to close it (CLOSE_DIFF_TAB,
 * naming the tool call under review). Nothing is awaited: the window is the
 * sender and is gone once the host acts. Only a host that cannot be reached
 * falls through to going home — never `window.close()`, which a Tauri webview
 * cannot do.
 */
export function useCloseDiffWindow(): () => void {
  const navigate = useNavigate();
  // The route's own parameter, already decoded.
  const { tool_use_id: toolUseId } = useParams<{ tool_use_id?: string }>();

  return useCallback(() => {
    const asked = getBridge().sendRaw({
      type: MessageType.CLOSE_DIFF_TAB,
      payload: toolUseId ? { toolUseId } : {},
      timestamp: Date.now(),
    });
    if (asked) return;
    // The window cannot be closed from here.
    navigate('/sessions/new', { replace: true });
  }, [navigate, toolUseId]);
}
