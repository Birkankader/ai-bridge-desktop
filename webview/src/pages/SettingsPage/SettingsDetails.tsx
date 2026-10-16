import { useState, type ReactNode } from 'react';

export function SettingsDetails({ title, children, initiallyOpen = false }: {
  title: string; children: ReactNode; initiallyOpen?: boolean;
}) {
  const [open, setOpen] = useState(initiallyOpen);
  return (
    <details className="workbench-settings-details" open={open}
      onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary>{title}</summary>
      {open && <div className="workbench-settings-group">{children}</div>}
    </details>
  );
}
