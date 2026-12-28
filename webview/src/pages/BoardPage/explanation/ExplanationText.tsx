import { useState, type ReactNode } from 'react';
import { ChevronRightIcon } from '@heroicons/react/16/solid';
import { ReleaseNotes, inline } from '@/components/WhatsNew/ReleaseNotes';

/** The model's prose: paragraphs, lists, bold and `code`, and never a link, a picture or markup. */
export function Prose({ text, className = '' }: { text: string; className?: string }) {
  return <ReleaseNotes notes={text} className={`explain-prose ${className}`} />;
}

/** One line of it, in a title or a table's cell. */
export function Line({ text }: { text: string }) {
  return <>{inline(text)}</>;
}

/** Something to open when it is wanted. What is in it is drawn only once it was opened. */
export function Fold({ summary, children, className = '', onOpen, data }: {
  summary: ReactNode; children: ReactNode; className?: string; onOpen?: () => void; data?: string;
}) {
  const [opened, setOpened] = useState(false);
  return (
    <details
      className={`explain-fold ${className}`}
      data-explain-fold={data}
      onToggle={event => {
        if (!event.currentTarget.open) return;
        if (!opened) onOpen?.();
        setOpened(true);
      }}
    >
      <summary>
        <ChevronRightIcon width={14} height={14} aria-hidden="true" />
        <span className="min-w-0">{summary}</span>
      </summary>
      <div className="explain-fold__body">{opened && children}</div>
    </details>
  );
}
