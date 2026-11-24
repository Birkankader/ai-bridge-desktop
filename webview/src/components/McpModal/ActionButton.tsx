interface ActionButtonProps {
  label: string;
  busyLabel?: string;
  /** Some action of the surrounding view is running; every other button is dimmed and inert. */
  anyBusy?: boolean;
  /** Which action this button starts. */
  activeAction?: string;
  /** Which action is running right now, if any. */
  busyAction?: string | null;
  /** Disabled for a reason of its own (an empty field), without any action running. */
  disabled?: boolean;
  onClick: () => void;
  variant?: 'primary' | 'secondary';
}

/** Full-width action button shared by the server detail and its sign-in panel. */
export function ActionButton(props: ActionButtonProps) {
  const { label, busyLabel, anyBusy = false, activeAction, busyAction = null, disabled = false, onClick, variant = 'secondary' } = props;
  const isActive = activeAction !== undefined && busyAction === activeAction;
  const base = 'text-md py-2.5 rounded border border-border-default transition-colors';
  const disabledCls = (anyBusy && !isActive) || disabled ? 'opacity-50 pointer-events-none' : '';
  const cls =
    variant === 'primary'
      ? `${base} bg-accent-primary text-accent-primary-fg hover:opacity-90 ${disabledCls}`
      : `${base} bg-surface-hover text-text-primary hover:bg-surface-raised ${disabledCls}`;
  return (
    // type="button": the panel's buttons sit inside a form, where the default would submit it.
    <button type="button" className={cls} disabled={anyBusy || disabled} onClick={onClick}>
      {isActive ? (busyLabel ?? label) : label}
    </button>
  );
}
