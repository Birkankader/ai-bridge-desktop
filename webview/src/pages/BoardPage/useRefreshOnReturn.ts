import { useEffect } from 'react';
import { useQueryClient, type QueryKey } from '@tanstack/react-query';

/**
 * Ask again for the board's lists when the user comes back to the window (it takes the focus, or
 * shows again after being minimized), but only those older than their own `staleTime`: a quick
 * look away asks nothing. The app's queries do not refetch on focus by themselves (the global
 * client turns that off), and a desktop window that only loses the focus never becomes hidden, so
 * the window's own `focus` is listened to as well as `visibilitychange`.
 *
 * A request already on its way is never cancelled for a new one: both events often fire together.
 * [keys] must keep its identity between renders (a constant of the module).
 */
export function useRefreshOnReturn(keys: readonly QueryKey[], enabled = true) {
  const client = useQueryClient();
  useEffect(() => {
    if (!enabled) return;
    const refresh = () => {
      if (document.visibilityState === 'hidden') return;
      for (const queryKey of keys) {
        void client.invalidateQueries({ queryKey, stale: true }, { cancelRefetch: false });
      }
    };
    window.addEventListener('focus', refresh);
    document.addEventListener('visibilitychange', refresh);
    return () => {
      window.removeEventListener('focus', refresh);
      document.removeEventListener('visibilitychange', refresh);
    };
  }, [client, keys, enabled]);
}
