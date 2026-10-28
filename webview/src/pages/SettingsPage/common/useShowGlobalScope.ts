import { useMemo } from 'react';
import { useSettingsOrNull } from '@/contexts/SettingsContext';
import { useClaudeSettingsOrNull } from '@/contexts/ClaudeSettingsContext';

/**
 * Switches the settings page to "All projects", the way the scope tabs do: both
 * stores follow the one tab. Null where there are no settings stores (a row
 * rendered on its own), so a caller offers the switch only when it can be made.
 */
export function useShowGlobalScope(): (() => void) | null {
  const setScope = useSettingsOrNull()?.setScope;
  const setClaudeScope = useClaudeSettingsOrNull()?.setScope;
  return useMemo(() => {
    if (!setScope) return null;
    return () => {
      setScope('global');
      setClaudeScope?.('global');
    };
  }, [setScope, setClaudeScope]);
}
