import { Button } from '@/components/Button';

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
  return (
    // Button is type="button": the panel's buttons sit inside a form, where the default would submit it.
    // The running one keeps its full strength while the others dim.
    <Button
      variant={variant === 'primary' ? 'primary' : 'line'}
      size="lg"
      className={isActive ? 'disabled:!opacity-100' : undefined}
      disabled={anyBusy || disabled}
      onClick={onClick}
    >
      {isActive ? (busyLabel ?? label) : label}
    </Button>
  );
}
