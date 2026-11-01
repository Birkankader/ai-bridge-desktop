import type { ReactNode } from 'react';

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
    <button
      type="button"
      disabled={disabled || busy}
      onClick={onClick}
      className="inline-flex items-center justify-center gap-2 rounded border border-border-default px-3 py-1.5 text-sm text-text-primary transition-colors hover:bg-surface-hover disabled:cursor-not-allowed disabled:opacity-45 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
    >
      {icon}
      {busy ? busyLabel : label}
    </button>
  );
}
