import { Fragment, type ReactNode } from 'react';

/**
 * Release notes as the feed wrote them, drawn with the little Markdown they use: paragraphs,
 * `-` or `*` lists, headings, **bold**, *italic* and `code`. Everything else stays the text it is.
 *
 * Deliberately not the chat's Markdown: the notes come from the update feed, and here nothing in
 * them can become a link to follow, an image to fetch or markup to run.
 */

export type NoteBlock =
  | { kind: 'paragraph'; text: string }
  | { kind: 'heading'; text: string }
  | { kind: 'list'; items: string[] };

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
    if (heading) {
      blocks.push({ kind: 'heading', text: heading[1] });
      open = null;
    } else if (item) {
      if (open?.kind === 'list') open.items.push(item[1]);
      else blocks.push(open = { kind: 'list', items: [item[1]] });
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
function inline(text: string): ReactNode {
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

export function ReleaseNotes({ notes }: { notes: string }) {
  return (
    // The notes are written in Turkish since 0.42.1; older ones are English. The page's own language
    // is left to say which, rather than claiming one here.
    <div className="space-y-3 text-label leading-relaxed text-text-secondary">
      {parseNotes(notes).map((block, index) => {
        if (block.kind === 'heading') return <h3 key={index} className="pt-1 text-sm font-semibold text-text-primary">{inline(block.text)}</h3>;
        if (block.kind === 'paragraph') return <p key={index}>{inline(block.text)}</p>;
        return (
          <ul key={index} className="list-disc space-y-2 ps-5 marker:text-text-tertiary">
            {block.items.map((item, at) => <li key={at}>{inline(item)}</li>)}
          </ul>
        );
      })}
    </div>
  );
}
