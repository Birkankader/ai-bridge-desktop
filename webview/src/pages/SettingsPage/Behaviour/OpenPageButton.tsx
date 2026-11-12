import { ChevronRightIcon } from '@heroicons/react/16/solid';

interface OpenPageButtonProps {
  label: string;
  onClick: () => void;
}

/** The control of a row whose setting lives on a page of its own: it only goes there. */
export function OpenPageButton({ label, onClick }: OpenPageButtonProps) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="inline-flex items-center gap-1 rounded-lg border border-border-default bg-surface-overlay py-1.5 pe-2 ps-3 text-sm text-text-primary transition-colors hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
    >
      {label}
      <ChevronRightIcon aria-hidden className="h-4 w-4 text-text-tertiary rtl:rotate-180" />
    </button>
  );
}
