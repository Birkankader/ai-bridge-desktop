import { useEffect, useState, type ReactNode } from 'react';
import { useSearchDetails } from './SettingsSearch';

export function SettingsDetails({ title, children, initiallyOpen = false, id }: {
  title: string; children: ReactNode; initiallyOpen?: boolean; id?: string;
}) {
  const [open, setOpen] = useState(initiallyOpen);
  const searched = useSearchDetails(id);
  useEffect(() => { if (searched) setOpen(true); }, [searched]);
  return (
    <details className="workbench-settings-details" open={open}
      onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary>{title}</summary>
      {open && <div className="workbench-settings-group">{children}</div>}
    </details>
  );
}
