import { useRef, type ReactNode } from 'react';
import { Button } from '@/components/Button';
import { useKeepsFocus } from '@/hooks/useKeepsFocus';

/**
 * "Test connection", the same control wherever a connection can be tried: the
 * built-in agent's provider and the Claude Code API connection. A secondary
 * action, so it is an outline button and never a filled accent one.
 */
export function TestConnectionButton({ label, busyLabel, title, busy = false, disabled = false, icon, onClick }: {
  label: string;
  busyLabel: string;
  /** What the test asks, where no row beside the button says it. */
  title?: string;
  busy?: boolean;
  disabled?: boolean;
  icon?: ReactNode;
  onClick: () => void;
}) {
  const button = useRef<HTMLButtonElement>(null);
  useKeepsFocus(button, disabled || busy);
  return (
    <Button ref={button} variant="line"
      title={title}
      disabled={disabled || busy}
      onClick={onClick}
    >
      {icon}
      {busy ? busyLabel : label}
    </Button>
  );
}
