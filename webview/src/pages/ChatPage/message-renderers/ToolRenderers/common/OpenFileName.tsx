import type { ReactNode } from 'react';
import { getAdapter } from '@/adapters';
import { cn } from '@/utils/cn';

/**
 * A file's name in a tool card that opens the file. A real button, so Tab
 * reaches it and Enter or Space opens it like a click; without a path it is
 * plain text. `inline` keeps it in its line of text, otherwise it takes the
 * line as the div it replaced did. Paths read left to right in any language.
 */
export function OpenFileName({ path, className, inline = false, children }: {
  path: string | null | undefined;
  className?: string;
  inline?: boolean;
  children: ReactNode;
}) {
  if (!path) {
    const Tag = inline ? 'span' : 'div';
    return <Tag dir="ltr" className={className}>{children}</Tag>;
  }
  return (
    <button
      type="button"
      dir="ltr"
      title={path}
      onClick={() => getAdapter().openFile(path)}
      className={cn(
        inline ? 'inline' : 'block max-w-full',
        'cursor-pointer rounded-sm text-start hover:underline focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-border-focus',
        className,
      )}
    >
      {children}
    </button>
  );
}
