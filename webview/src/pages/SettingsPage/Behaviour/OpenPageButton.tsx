import { ChevronRightIcon } from '@heroicons/react/16/solid';
import { Button } from '@/components/Button';

interface OpenPageButtonProps {
  label: string;
  onClick: () => void;
}

/** The control of a row whose setting lives on a page of its own: it only goes there. */
export function OpenPageButton({ label, onClick }: OpenPageButtonProps) {
  return (
    <Button variant="line"
      onClick={onClick}
    >
      {label}
      <ChevronRightIcon aria-hidden className="h-4 w-4 text-text-tertiary rtl:rotate-180" />
    </Button>
  );
}
