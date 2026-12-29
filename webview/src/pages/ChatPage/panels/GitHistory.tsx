import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { ChevronRightIcon } from '@heroicons/react/20/solid';
import { getBridgeClient } from '@/api/bridge/BridgeClient';
import { Button } from '@/components/Button';
import { DiffCards } from '@/components/ReviewSheet/DiffCards';
import { cardsFromStructuredPatch, parseUnifiedDiff } from '@/components/ReviewSheet/diffRows';
import '@/components/ReviewSheet/reviewSheet.css';
import { getRelativeTime } from '@/components/SessionList/utils';
import { useTranslation } from '@/i18n';
import { MessageType, type GitCommit, type GitCommitAnswer, type GitHistoryAnswer } from '@/shared';
import { commitGraph, filePatches, type FilePatch, type GraphRow } from './commitGraph';

const ROW = 40;
const LANE = 12;
/** Lanes past this one are drawn on it, so a busy history leaves room for its words. */
const MAX_LANES = 7;
const LANE_COLORS = ['text-text-link', 'text-state-warning-fg', 'text-state-error-fg', 'text-text-secondary'];

const words = (reason: unknown) => (reason instanceof Error ? reason.message : String(reason));

/**
 * The commits of the branch that is checked out, newest first, with the lines of the branches that
 * were merged into it. A page at a time; `version` reads it again (after a commit, a push, a refresh).
 */
export function GitHistory({ root, version, selected, onSelect }: {
  root: string;
  version: number;
  selected: string | null;
  onSelect: (commit: GitCommit) => void;
}) {
  const { t, i18n } = useTranslation('chat');
  const [commits, setCommits] = useState<GitCommit[] | null>(null);
  const [more, setMore] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const asked = useRef(0);

  const read = useCallback(async (skip: number) => {
    const mine = ++asked.current;
    setBusy(true);
    setError('');
    try {
      const answer = await getBridgeClient().request<GitHistoryAnswer>(MessageType.GET_GIT_HISTORY, { workingDir: root, skip });
      if (mine !== asked.current) return;
      if (answer.status === 'error') {
        setError(answer.reason === 'git_missing' ? t('git.gitMissing') : answer.error || t('git.failed'));
        return;
      }
      const page = answer.commits ?? [];
      // A commit made since the last page moves the next one down by a row.
      setCommits((held) => (skip === 0 ? page : [...held ?? [], ...page.filter(({ sha }) => !held?.some((commit) => commit.sha === sha))]));
      setMore(answer.more === true);
    } catch (reason) {
      if (mine === asked.current) setError(words(reason));
    } finally {
      if (mine === asked.current) setBusy(false);
    }
  }, [root, t]);

  useEffect(() => {
    void read(0);
    return () => { asked.current += 1; };
  }, [read, version]);

  const rows = useMemo(() => commitGraph(commits ?? []), [commits]);
  const lanes = Math.min(MAX_LANES, rows.reduce((most, row) => Math.max(most, row.lane + 1, ...[...row.from, ...row.to, ...row.past].map((lane) => lane + 1)), 1));

  return (
    <div className="flex flex-col gap-1.5" aria-busy={busy}>
      {error && <pre role="alert" dir="auto" className="m-0 whitespace-pre-wrap text-label text-state-error-fg">{error}</pre>}
      {!commits && !error && <p role="status" className="m-0 text-label text-text-secondary">{t('git.history.loading')}</p>}
      {commits?.length === 0 && <p className="m-0 text-label text-text-secondary">{t('git.history.empty')}</p>}
      {commits && commits.length > 0 && (
        <ul className="m-0 list-none p-0" aria-label={t('git.history.title')}>
          {commits.map((commit, index) => (
            <li key={commit.sha}>
              <button type="button" aria-current={selected === commit.sha ? 'true' : undefined} onClick={() => onSelect(commit)}
                title={`${commit.subject}\n${commit.author} · ${new Date(commit.date).toLocaleString(i18n.language)}\n${commit.sha.slice(0, 10)}`}
                style={{ height: ROW }}
                className="flex w-full items-center gap-2 rounded-sm pe-1.5 text-start hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus aria-[current]:bg-surface-hover">
                <GraphLines row={rows[index]} lanes={lanes} />
                <span className="flex min-w-0 flex-1 flex-col">
                  <span className="flex min-w-0 items-center gap-1.5">
                    <span dir="auto" className="truncate text-label text-text-primary">{commit.subject}</span>
                    {commit.refs.map((name) => <RefChip key={name} name={name} />)}
                  </span>
                  <span className="truncate text-caption text-text-tertiary">
                    {commit.author} · {getRelativeTime(new Date(commit.date))}
                  </span>
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
      {more && !error && (
        <Button size="sm" variant="quiet" className="self-start" disabled={busy} onClick={() => void read(commits?.length ?? 0)}>
          {t('git.history.more')}
        </Button>
      )}
    </div>
  );
}

function RefChip({ name }: { name: string }) {
  const head = name.startsWith('HEAD -> ');
  const label = name.replace(/^(HEAD -> |tag: )/, '');
  return (
    <span dir="ltr" className={`max-w-[110px] shrink-0 truncate rounded-full border px-1.5 text-caption leading-4 ${head
      ? 'border-text-link text-text-link' : name.startsWith('tag: ') ? 'border-state-warning-fg text-state-warning-fg' : 'border-border-default text-text-secondary'}`}>
      {label}
    </span>
  );
}

const x = (lane: number) => Math.min(lane, MAX_LANES - 1) * LANE + LANE / 2 + 2;
const color = (lane: number) => LANE_COLORS[lane % LANE_COLORS.length];

/** A line between two lanes, straight where it can be and in a soft bend where it changes lane. */
const line = (fromLane: number, fromY: number, toLane: number, toY: number) => {
  const [a, b, middle] = [x(fromLane), x(toLane), (fromY + toY) / 2];
  return a === b ? `M${a} ${fromY}V${toY}` : `M${a} ${fromY}C${a} ${middle} ${b} ${middle} ${b} ${toY}`;
};

function GraphLines({ row, lanes }: { row: GraphRow; lanes: number }) {
  const middle = ROW / 2;
  return (
    <svg width={lanes * LANE + 4} height={ROW} className="shrink-0" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth={1.75}>
      {row.past.map((lane) => <path key={`p${lane}`} className={color(lane)} d={line(lane, 0, lane, ROW)} />)}
      {row.from.map((lane) => <path key={`f${lane}`} className={color(lane)} d={line(lane, 0, row.lane, middle)} />)}
      {row.to.map((lane, i) => <path key={`t${i}`} className={color(lane)} d={line(row.lane, middle, lane, ROW)} />)}
      <circle className={color(row.lane)} cx={x(row.lane)} cy={middle} r={3.75} fill="currentColor" stroke="none" />
    </svg>
  );
}

/** One commit: its whole message, who made it and when, and each file it changed. */
export function GitCommitView({ root, commit }: { root: string; commit: GitCommit }) {
  const { t, i18n } = useTranslation('chat');
  const [answer, setAnswer] = useState<GitCommitAnswer | null>(null);

  useEffect(() => {
    let live = true;
    setAnswer(null);
    getBridgeClient().request<GitCommitAnswer>(MessageType.GET_GIT_COMMIT, { workingDir: root, sha: commit.sha })
      .then((read) => { if (live) setAnswer(read); })
      .catch((reason) => { if (live) setAnswer({ status: 'error', error: words(reason) }); });
    return () => { live = false; };
  }, [root, commit.sha]);

  const files = useMemo(() => filePatches(answer?.diff ?? ''), [answer]);
  const body = (answer?.message ?? '').split('\n').slice(1).join('\n').trim();
  return (
    <article className="flex flex-col gap-2 p-1" aria-label={commit.subject}>
      <h4 dir="auto" className="m-0 text-body-sm font-semibold text-text-primary">{commit.subject}</h4>
      <p className="m-0 text-caption text-text-secondary">
        {commit.author} · {new Date(commit.date).toLocaleString(i18n.language)} · <span dir="ltr" className="select-text font-mono">{commit.sha.slice(0, 10)}</span>
      </p>
      {body && <pre dir="auto" className="m-0 whitespace-pre-wrap font-sans text-label text-text-secondary">{body}</pre>}
      {!answer && <p role="status" className="m-0 text-label text-text-secondary">{t('git.history.reading')}</p>}
      {answer?.status === 'error' && <pre role="alert" dir="auto" className="m-0 whitespace-pre-wrap text-label text-state-error-fg">{answer.error || t('git.failed')}</pre>}
      {answer?.status === 'ok' && files.length === 0 && <p className="m-0 text-label text-text-secondary">{t('git.history.noFiles')}</p>}
      {answer?.truncated && <p className="m-0 text-label text-text-secondary">{t('git.history.truncated')}</p>}
      {files.map((file) => <CommitFile key={`${commit.sha}:${file.path}`} file={file} root={root} startOpen={files.length <= 3} />)}
    </article>
  );
}

const LETTER: Record<FilePatch['kind'], string> = { added: 'A', deleted: 'D', renamed: 'R', changed: 'M' };

function CommitFile({ file, root, startOpen }: { file: FilePatch; root: string; startOpen: boolean }) {
  const { t } = useTranslation('chat');
  const [open, setOpen] = useState(startOpen);
  const cards = useMemo(() => (open ? cardsFromStructuredPatch(parseUnifiedDiff(file.diff)) : []), [open, file.diff]);
  return (
    <section className="overflow-hidden rounded-[10px] border border-border-subtle">
      <button type="button" aria-expanded={open} onClick={() => setOpen((shown) => !shown)}
        className="flex w-full items-center gap-1.5 bg-surface-raised px-2 py-1.5 text-start text-caption hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus">
        <ChevronRightIcon className={`h-3.5 w-3.5 shrink-0 text-text-tertiary transition-transform ${open ? 'rotate-90' : 'rtl:rotate-180'}`} aria-hidden="true" />
        <span className="w-3 shrink-0 text-center font-mono text-text-tertiary" title={t(`git.history.${file.kind}`)}>{LETTER[file.kind]}</span>
        <span dir="ltr" className="truncate font-mono text-text-primary" title={file.before ? `${file.before} → ${file.path}` : file.path}>{file.path}</span>
      </button>
      {open && (
        <div className="p-2">
          {cards.length > 0
            ? <DiffCards cards={cards} filePath={`${root.replace(/[\\/]+$/, '')}/${file.path}`} />
            : <p className="m-0 text-label text-text-secondary">{t('git.history.noLines')}</p>}
        </div>
      )}
    </section>
  );
}
