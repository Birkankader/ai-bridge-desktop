import type { ReactNode } from 'react';
import { CheckIcon } from '@heroicons/react/20/solid';

/** One of a few looks to choose from: a radio button drawn as the look's picture, with its name under it. */
export function RadioCard({ name, value, label, checked, onChoose, children }: {
  name: string;
  value: string;
  label: string;
  checked: boolean;
  onChoose: () => void;
  /** The picture. It says nothing the name does not, so it is hidden from a screen reader. */
  children: ReactNode;
}) {
  return (
    <label className="relative min-w-0 cursor-pointer">
      <input className="peer sr-only" type="radio" name={name} value={value} checked={checked} onChange={onChoose} />
      <span className="block h-full overflow-hidden rounded-lg border border-border-default bg-surface-raised hover:border-border-strong peer-checked:border-accent-primary peer-checked:ring-1 peer-checked:ring-accent-primary peer-focus-visible:outline peer-focus-visible:outline-2 peer-focus-visible:outline-offset-2 peer-focus-visible:outline-border-focus">
        {children}
        <span className="flex min-h-8 items-center justify-between gap-1 px-2 py-1.5 text-xs font-medium text-text-primary">
          {label}{checked && <CheckIcon aria-hidden="true" className="h-4 w-4 shrink-0 text-accent-primary" />}
        </span>
      </span>
    </label>
  );
}
