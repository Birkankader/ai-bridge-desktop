import { useEffect, useState } from 'react';
import { useHarnessStatuses } from '@/hooks/useHarnessStatuses';
import { useSettingsSearch } from '../SettingsSearch';
import { HarnessStatusSection } from './index';

/**
 * Claude Code's card, drawn while it says more than Claude Code's own version and path rows: it was
 * not found, or something is wrong. Someone who comes for the card from a search sees it either way.
 */
export function ClaudeStatusPanel() {
  const { statuses, checking, error } = useHarnessStatuses();
  const { target } = useSettingsSearch();
  const status = statuses?.find((candidate) => candidate.harness === 'claude');
  const wrong = status ? !status.installed || Boolean(status.error) : error;
  // Only an answer brings the card or takes it away. A card that is drawn after a failed check asks
  // again by itself; if that took it off the page, it would come back and ask for ever.
  const [needed, setNeeded] = useState(!checking && wrong);
  useEffect(() => { if (!checking) setNeeded(wrong); }, [checking, wrong]);
  return needed || target?.id === 'claude-status' ? <HarnessStatusSection harness="claude" /> : null;
}
