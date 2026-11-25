import type { ReactNode } from 'react';
import { Button } from '@/components/Button';

/**
 * "Test connection", the same control wherever a connection can be tried: the
 * built-in agent's provider and the Claude Code API connection. A secondary
 * action, so it is an outline button and never a filled accent one.
 */
export function TestConnectionButton({ label, busyLabel, busy = false, disabled = false, icon, onClick }: {
  label: string;
  busyLabel: string;
  busy?: boolean;
  disabled?: boolean;
  icon?: ReactNode;
  onClick: () => void;
}) {
  return (
    <Button variant="line"
      disabled={disabled || busy}
      onClick={onClick}
    >
      {icon}
      {busy ? busyLabel : label}
    </Button>
  );
}
