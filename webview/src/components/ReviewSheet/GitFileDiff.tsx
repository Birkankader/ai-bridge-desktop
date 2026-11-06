import { useEffect, useMemo, useState } from 'react';
import { getBridgeClient } from '@/api/bridge/BridgeClient';
import { useTranslation } from '@/i18n';
import { gitDiffSides, MessageType, type GitDiffAnswer, type GitDiffSide, type GitFileStatus } from '@/shared';
import { CommentableDiffCards } from './DiffCards';
import { closeReviewSheet } from './reviewSheetStore';
import { cardsFromStructuredPatch, parseUnifiedDiff } from './diffRows';
import './reviewSheet.css';

interface Part {
  side: GitDiffSide;
  diff: string;
  truncated: boolean;
  error: string;
}

/**
 * One file as `git diff` has it now, staged and not staged apart, in the same cards as every other
 * diff, its lines open to comments. A file git draws no lines for (a binary, a mode change) shows
 * git's own text. `version` asks again: the working tree has no event that says it moved.
 */
export function GitFileDiff({ root, file, version = 0 }: { root: string; file: GitFileStatus; version?: number }) {
  const { t } = useTranslation('review');
  const [parts, setParts] = useState<readonly Part[] | null>(null);

  useEffect(() => {
    let live = true;
    setParts(null);
    const read = async (side: GitDiffSide): Promise<Part> => {
      try {
        const answer = await getBridgeClient().request<GitDiffAnswer>(MessageType.GET_GIT_DIFF, { workingDir: root, path: file.path, side });
        return { side, diff: answer.diff ?? '', truncated: answer.truncated === true, error: answer.status === 'error' ? answer.error ?? '' : '' };
      } catch (reason) {
        return { side, diff: '', truncated: false, error: reason instanceof Error ? reason.message : String(reason) };
      }
    };
    void Promise.all(gitDiffSides(file).map(read)).then((read) => {
      if (live) setParts(read);
    });
    return () => {
      live = false;
    };
  }, [root, file, version]);

  if (!parts) return <p role="status" className="m-0 p-3 text-[0.9615rem] text-text-secondary">{t('tree.loading')}</p>;

  return (
    <div className="flex flex-col gap-[14px]" data-testid="git-file-diff">
      {parts.map((part) => (
        <GitDiffPart key={part.side} part={part} titled={parts.length > 1} filePath={`${root.replace(/[\\/]+$/, '')}/${file.path}`} />
      ))}
    </div>
  );
}

function GitDiffPart({ part, titled, filePath }: { part: Part; titled: boolean; filePath: string }) {
  const { t } = useTranslation('review');
  const cards = useMemo(() => cardsFromStructuredPatch(parseUnifiedDiff(part.diff)), [part.diff]);
  return (
    <section className="flex flex-col gap-[8px]">
      {titled && <h4 className="m-0 text-[0.9615rem] font-semibold text-text-secondary">{t(`tree.${part.side}`)}</h4>}
      {part.error && <pre role="alert" dir="ltr" className="m-0 whitespace-pre-wrap text-[0.9615rem] text-state-error-fg">{part.error}</pre>}
      {part.truncated && <p className="m-0 text-[0.9615rem] text-text-secondary">{t('tree.truncated')}</p>}
      {cards.length > 0 && <CommentableDiffCards cards={cards} filePath={filePath} onCommentAdded={closeReviewSheet} />}
      {cards.length === 0 && !part.error && (
        part.diff.trim()
          ? <pre dir="ltr" className="m-0 overflow-auto rounded-[10px] border border-border-default bg-surface-raised p-[12px] font-mono text-[0.9615rem] leading-5 text-text-primary">{part.diff}</pre>
          : <p className="m-0 text-[0.9615rem] text-text-secondary">{t('tree.noText')}</p>
      )}
    </section>
  );
}
