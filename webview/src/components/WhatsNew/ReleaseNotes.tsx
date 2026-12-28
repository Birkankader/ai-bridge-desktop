import { Fragment, type ReactNode } from 'react';

/**
 * Release notes as the feed wrote them, drawn with the little Markdown they use: paragraphs,
 * `-`, `*` or numbered lists, headings, **bold**, *italic* and `code`. Everything else stays the
 * text it is. Voice control's card and a pull request's explanation are drawn with it too.
 *
 * Deliberately not the chat's Markdown: the notes come from the update feed, and here nothing in
 * them can become a link to follow, an image to fetch or markup to run.
 */

export type NoteBlock =
  | { kind: 'paragraph'; text: string }
  | { kind: 'heading'; text: string }
  /** `from` is the first number of a numbered list. */
  | { kind: 'list'; items: string[]; from?: number };

/** The notes cut into blocks. A line that continues a list item or a paragraph joins it. */
export function parseNotes(notes: string): NoteBlock[] {
  const blocks: NoteBlock[] = [];
  let open: NoteBlock | null = null;
  for (const raw of notes.replace(/\r\n?/g, '\n').split('\n')) {
    const line = raw.trim();
    if (!line) {
      open = null;
      continue;
    }
    const heading = /^#{1,6}\s+(.*)$/.exec(line);
    const item = /^[-*]\s+(.*)$/.exec(line);
    const numbered = /^(\d{1,2})[.)]\s+(.*)$/.exec(line);
    const from = numbered ? Number(numbered[1]) : 0;
    if (heading) {
      blocks.push({ kind: 'heading', text: heading[1] });
      open = null;
    } else if (item) {
      if (open?.kind === 'list' && open.from === undefined) open.items.push(item[1]);
      else blocks.push(open = { kind: 'list', items: [item[1]] });
    // Inside a paragraph only a 1 begins a list: a line may start with "12. sürüm" by chance.
    } else if (numbered && (open?.kind !== 'paragraph' || from === 1)) {
      if (open?.kind === 'list' && open.from !== undefined) open.items.push(numbered[2]);
      else blocks.push(open = { kind: 'list', items: [numbered[2]], from });
    } else if (open?.kind === 'list') {
      open.items[open.items.length - 1] += ` ${line}`;
    } else if (open?.kind === 'paragraph') {
      open.text += ` ${line}`;
    } else {
      blocks.push(open = { kind: 'paragraph', text: line });
    }
  }
  return blocks;
}

const INLINE = /(`[^`]+`|\*\*[^*]+\*\*|\*[^*\s][^*]*\*)/g;

/** Bold, italic and code inside one line of text. */
export function inline(text: string): ReactNode {
  return text.split(INLINE).map((part, index) => {
    if (part.length > 2 && part.startsWith('`') && part.endsWith('`')) {
      return <code key={index} dir="ltr" className="rounded bg-surface-sunken px-1 py-0.5 font-mono text-[0.9em]">{part.slice(1, -1)}</code>;
    }
    if (part.length > 4 && part.startsWith('**') && part.endsWith('**')) {
      return <strong key={index} className="font-semibold text-text-primary">{part.slice(2, -2)}</strong>;
    }
    if (part.length > 2 && part.startsWith('*') && part.endsWith('*')) {
      return <em key={index}>{part.slice(1, -1)}</em>;
    }
    return <Fragment key={index}>{part}</Fragment>;
  });
}

export function ReleaseNotes({ notes, className = 'text-label' }: { notes: string; className?: string }) {
  return (
    // The notes are written in Turkish since 0.42.1; older ones are English. The page's own language
    // is left to say which, rather than claiming one here.
    <div className={`space-y-3 leading-relaxed text-text-secondary ${className}`}>
      {parseNotes(notes).map((block, index) => {
        if (block.kind === 'heading') return <h3 key={index} className="pt-1 text-sm font-semibold text-text-primary">{inline(block.text)}</h3>;
        if (block.kind === 'paragraph') return <p key={index}>{inline(block.text)}</p>;
        const items = block.items.map((item, at) => <li key={at}>{inline(item)}</li>);
        return block.from === undefined
          ? <ul key={index} className="list-disc space-y-2 ps-5 marker:text-text-tertiary">{items}</ul>
          : <ol key={index} start={block.from} className="list-decimal space-y-2 ps-6 marker:text-text-tertiary">{items}</ol>;
      })}
    </div>
  );
}
