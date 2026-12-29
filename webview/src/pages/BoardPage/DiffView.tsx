import { useEffect, useRef, useState } from 'react';
import { ChevronDownIcon } from '@heroicons/react/24/outline';
import { ChatBubbleLeftIcon } from '@heroicons/react/16/solid';
import { useTranslation } from '@/i18n';
import type { BitbucketAnchor, BitbucketDiff, BitbucketDiffFile, BitbucketDiffLine, BitbucketDiffSegment } from '@/shared';
import { FIELD } from './boardLook';
import { GrowingTextarea } from '@/components/GrowingTextarea';
import { Button } from '@/components/Button';

/** The path a diff entry is about: the file after the change, or before it when it was deleted. */
export function diffPath(file: BitbucketDiffFile): string {
  return file.destination?.toString ?? file.source?.toString ?? '';
}

/** Where a comment on this line is anchored: a removed line on the old side, any other on the new. */
export function lineAnchor(path: string, type: BitbucketDiffSegment['type'], line: BitbucketDiffLine): BitbucketAnchor {
  return type === 'REMOVED'
    ? { path, line: line.source, lineType: 'REMOVED', fileType: 'FROM' }
    : { path, line: line.destination, lineType: type, fileType: 'TO' };
}

export function anchorLabel(anchor: BitbucketAnchor | undefined): string | null {
  if (!anchor) return null;
  return anchor.line ? `${anchor.path}:${anchor.line}` : anchor.path;
}

const MARK: Record<BitbucketDiffSegment['type'], string> = { ADDED: '+', REMOVED: '−', CONTEXT: ' ' };

/** A path as its folders and its file name, so the name stays whole when the path is cut. */
export function splitPath(path: string): [string, string] {
  const cut = path.lastIndexOf('/') + 1;
  return [path.slice(0, cut), path.slice(cut)];
}

/** How many lines a file's diff adds and removes, as far as Bitbucket sent it. */
export function lineCounts(file: BitbucketDiffFile): { added: number; removed: number } {
  let added = 0;
  let removed = 0;
  for (const hunk of file.hunks ?? []) {
    for (const segment of hunk.segments) {
      if (segment.type === 'ADDED') added += segment.lines.length;
      else if (segment.type === 'REMOVED') removed += segment.lines.length;
    }
  }
  return { added, removed };
}

/** The box a comment on one line is typed in. Posting is the caller's; the text stays on failure. */
function LineComment({ onPost, onCancel }: { onPost: (text: string) => Promise<void>; onCancel: () => void }) {
  const { t } = useTranslation('board');
  const [text, setText] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const post = async () => {
    if (!text.trim() || busy) return;
    setBusy(true);
    setError('');
    try { await onPost(text.trim()); } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
      setBusy(false);
    }
  };
  return (
    <div className="board-line-comment space-y-2">
      <GrowingTextarea autoFocus value={text} onChange={event => setText(event.target.value)} minRows={3} aria-label={t('review.commentBox')} className={`${FIELD} !bg-surface-raised`} />
      {error && <p role="alert" className="text-label text-state-error-fg">{error}</p>}
      <div className="flex justify-end gap-2">
        <Button variant="quiet" onClick={onCancel}>{t('cancel')}</Button>
        <Button variant="primary" onClick={() => void post()} disabled={!text.trim() || busy}>{t('review.post')}</Button>
      </div>
    </div>
  );
}

/**
 * A place in the diff to bring into view: a file, or one line of it on the side it is numbered
 * on (a removed line on the old side). `seq` changes when the same place is asked for again.
 */
export interface DiffFocus {
  path: string;
  line?: number;
  side?: 'old' | 'new';
  seq: number;
}

/** Where a line is numbered, as `focus` names it: `old:12`, `new:14`. */
function placeOf(type: BitbucketDiffSegment['type'], line: BitbucketDiffLine): string {
  return type === 'REMOVED' ? `old:${line.source}` : `new:${line.destination}`;
}

/**
 * A pull request's diff as Bitbucket structures it: a block per file, each line with its number
 * before and after the change in a gutter, and a bar and a sign at the start of a line that was
 * added or removed. The button at the gutter's edge (shown for the line under the pointer, and
 * always reachable with Tab) opens a box for a comment anchored at that line. Lines are drawn as
 * text, never as HTML, and always left to right. `focus` opens a file that was folded and brings
 * it, or one of its lines, into view, marked for a moment.
 */
export function DiffView({ diff, onComment, focus }: {
  diff: BitbucketDiff;
  onComment: (anchor: BitbucketAnchor, text: string) => Promise<void>;
  focus?: DiffFocus | null;
}) {
  const { t } = useTranslation('board');
  const [open, setOpen] = useState<string | null>(null);
  const [closed, setClosed] = useState<Set<string>>(() => new Set());
  const root = useRef<HTMLDivElement>(null);
  const wanted = focus?.line ? `${focus.side ?? 'new'}:${focus.line}` : null;
  useEffect(() => {
    if (!focus) return;
    setClosed(previous => {
      if (!previous.has(focus.path)) return previous;
      const next = new Set(previous);
      next.delete(focus.path);
      return next;
    });
  }, [focus]);
  useEffect(() => {
    if (!focus) return;
    const target = root.current?.querySelector<HTMLElement>('[data-diff-focus]');
    target?.scrollIntoView?.({ block: 'center' });
  }, [focus, closed]);
  if ((diff.diffs ?? []).length === 0) return <p className="text-base text-text-tertiary">{t('review.noDiff')}</p>;

  return (
    <div ref={root} className="space-y-3 [container-type:inline-size]">
      {diff.truncated && <p className="board-note px-3 py-2 text-label" data-tone="caution">{t('review.truncated')}</p>}
      {diff.diffs.map((file, fileIndex) => {
        const path = diffPath(file);
        const [folders, name] = splitPath(path);
        const folded = closed.has(path);
        const counts = lineCounts(file);
        return (
          <section
            key={`${path}:${fileIndex}`}
            className="board-diff-file board-diff"
            data-diff-file={path}
            data-diff-focus={focus?.path === path && !wanted ? '' : undefined}
          >
            <button
              type="button"
              aria-expanded={!folded}
              onClick={() => setClosed(previous => { const next = new Set(previous); if (folded) next.delete(path); else next.add(path); return next; })}
              className="flex w-full items-center gap-2 px-3 py-2 text-start text-text-primary"
            >
              <ChevronDownIcon width={12} height={12} aria-hidden="true" className={`shrink-0 text-text-tertiary transition-transform duration-150 ${folded ? '-rotate-90 rtl:rotate-90' : ''}`} />
              <span className="flex min-w-0 flex-1" dir="ltr" title={path}>
                <span className="board-diff-file__dir min-w-0 truncate">{folders}</span>
                <span className="max-w-full shrink-0 truncate font-medium">{name}</span>
              </span>
              <span className="board-diff-count flex shrink-0 gap-2" dir="ltr" aria-hidden="true">
                {counts.added > 0 && <span className="board-diff-add">+{counts.added}</span>}
                {counts.removed > 0 && <span className="board-diff-remove">−{counts.removed}</span>}
              </span>
            </button>
            {!folded && file.binary && <p className="px-3 py-2 font-sans text-label text-text-tertiary">{t('review.binary')}</p>}
            {!folded && (file.hunks ?? []).map((hunk, hunkIndex) => (
              <div key={hunkIndex} className="board-hunk">
                <div className="board-hunk__head" dir="ltr">@@ -{hunk.sourceLine},{hunk.sourceSpan} +{hunk.destinationLine},{hunk.destinationSpan} @@</div>
                {hunk.segments.flatMap((segment, segmentIndex) => segment.lines.map((line, lineIndex) => {
                  const id = `${path}:${hunkIndex}:${segmentIndex}:${lineIndex}`;
                  const anchor = lineAnchor(path, segment.type, line);
                  const place = placeOf(segment.type, line);
                  // An unchanged line is numbered on both sides, so a draft may name it by either.
                  const focused = wanted !== null && focus?.path === path
                    && (place === wanted || (segment.type === 'CONTEXT' && `old:${line.source}` === wanted));
                  return (
                    <div key={id}>
                      <div
                        className="board-line"
                        data-line={segment.type}
                        data-at={place}
                        data-diff-focus={focused ? '' : undefined}
                        key={focused ? `focus-${focus?.seq}` : undefined}
                        dir="ltr"
                      >
                        <span className="board-line__num">{segment.type === 'ADDED' ? '' : line.source}</span>
                        <span className="board-line__num">{segment.type === 'REMOVED' ? '' : line.destination}</span>
                        <button
                          type="button"
                          onClick={() => setOpen(open === id ? null : id)}
                          aria-label={t('review.commentOn', { place: anchorLabel(anchor) })}
                          title={t('review.commentOn', { place: anchorLabel(anchor) })}
                          aria-expanded={open === id}
                          className="board-line__comment"
                        >
                          <span><ChatBubbleLeftIcon width={12} height={12} aria-hidden="true" /></span>
                        </button>
                        <span className="board-line__mark" aria-hidden="true">{MARK[segment.type]}</span>
                        <span className="board-line__text">{line.line}</span>
                      </div>
                      {open === id && (
                        <LineComment
                          onCancel={() => setOpen(null)}
                          onPost={async text => { await onComment(anchor, text); setOpen(null); }}
                        />
                      )}
                    </div>
                  );
                }))}
              </div>
            ))}
            {!folded && file.truncated && <p className="border-t border-border-subtle px-3 py-1.5 font-sans text-label text-state-warning-fg">{t('review.fileTruncated')}</p>}
          </section>
        );
      })}
    </div>
  );
}
