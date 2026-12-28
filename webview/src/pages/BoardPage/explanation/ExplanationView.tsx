import { useEffect, useRef, useState, type ReactNode } from 'react';
import toast from 'react-hot-toast';
import { ArrowDownTrayIcon, ArrowPathIcon, EllipsisHorizontalIcon, StopIcon, TrashIcon, XMarkIcon } from '@heroicons/react/24/outline';
import { CheckIcon, ChevronLeftIcon, ChevronRightIcon } from '@heroicons/react/16/solid';
import { RailMenu } from '@/components/AppShell/RailMenu';
import { Button, ICON_BUTTON_CLASS } from '@/components/Button';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';
import { Dialog, useDismissableLayer } from '@/components/Dialog';
import { isRemotePage } from '@/config/environment';
import { useLedgerView } from '@/hooks/useLedgerView';
import { useTranslation } from '@/i18n';
import { ago } from '../ReviewMarks';
import { reviewKey } from '../readiness';
import { pullRequestUrl } from '../PullRequestDialog';
import { messageOf, usePullRequest, type PullRequestRef } from '../useWork';
import {
  chaptersOf,
  forgetProgress,
  placeOf,
  questionsAt,
  readProgress,
  writeProgress,
  type Chapter,
  type Progress,
  type QuizAnswer,
} from './chapters';
import { AskSection } from './ExplanationAsk';
import { ConceptsChapter, DecisionsChapter, OverviewChapter } from './ExplanationChapters';
import type { ShowInDiff } from './ExplanationCode';
import { FlowChapter } from './ExplanationFlow';
import { explanationHtml } from './explanationHtml';
import { QuizChapter } from './ExplanationQuiz';
import { Line } from './ExplanationText';
import { Elapsed, StartPanel, WritingPanel } from './ExplanationWriting';
import { useExplanation, useExplanationActions } from './useExplanations';

/** Where it opens: a dialog as large as the window, or in the Ledger view a page over the board's tab. */
function ExplanationFrame({ label, onClose, children }: { label: string; onClose: () => void; children: ReactNode }) {
  const ledger = useLedgerView();
  const page = useRef<HTMLDivElement>(null);
  useDismissableLayer({ enabled: ledger, root: page, onClose });
  useEffect(() => { if (ledger) page.current?.focus(); }, [ledger]);
  if (!ledger) {
    return (
      <Dialog label={label} onClose={onClose} className="flex h-[calc(100dvh-2rem)] w-[min(1480px,100%)] flex-col">
        <div className="explain" data-explanation="">{children}</div>
      </Dialog>
    );
  }
  return (
    <div ref={page} role="region" aria-label={label} tabIndex={-1} className="explain explain--page absolute inset-0 z-30 focus:outline-none" data-explanation="">
      {children}
    </div>
  );
}

/** The list of chapters: what each is, how long it takes, and what is still being written. */
function Contents({ chapters, current, read, onOpen, running }: {
  chapters: Chapter[]; current: Chapter; read: readonly string[]; onOpen: (id: string) => void; running: boolean;
}) {
  const { t } = useTranslation('explanation');
  const ready = chapters.filter(chapter => chapter.state === 'ready');
  const done = ready.filter(chapter => read.includes(chapter.id)).length;
  const firstFlow = chapters.find(chapter => chapter.part === 'flows');
  const list = useRef<HTMLOListElement>(null);
  // In a narrow window the chapters stand in a row that scrolls: the open one stays in it.
  useEffect(() => { list.current?.querySelector('[aria-current]')?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' }); }, [current.id]);
  return (
    <nav className="explain-contents" aria-label={t('contents.label')}>
      <p className="explain-contents__read">
        {t('contents.read', { done, total: chapters.length })}
        <progress max={chapters.length} value={done} aria-hidden="true" />
      </p>
      <ol ref={list}>
        {chapters.map(chapter => {
          const isRead = chapter.state === 'ready' && read.includes(chapter.id);
          return (
            <li key={chapter.id} data-flow={chapter.part === 'flows' ? '' : undefined}>
              {chapter === firstFlow && <span className="explain-contents__group" aria-hidden="true">{t('chapter.flows')}</span>}
              <button
                type="button"
                aria-current={chapter.id === current.id ? 'page' : undefined}
                data-state={chapter.state}
                data-explain-chapter={chapter.id}
                onClick={() => onOpen(chapter.id)}
              >
                <span className="explain-contents__mark" data-read={isRead ? '' : undefined} aria-hidden="true">{isRead && <CheckIcon width={12} height={12} />}</span>
                <span className="min-w-0 flex-1">
                  {chapter.part === 'flows' ? <Line text={chapter.name ?? ''} /> : t(`chapter.${chapter.part}`)}
                  {isRead && <span className="sr-only"> ({t('contents.isRead')})</span>}
                </span>
                <span className="explain-contents__meta">
                  {chapter.state === 'ready' ? t('contents.minutes', { count: chapter.minutes }) : t(`contents.${chapter.state}`)}
                </span>
              </button>
            </li>
          );
        })}
      </ol>
      {running && <p className="explain-writing">{t('contents.running')}</p>}
    </nav>
  );
}

/**
 * The explanation of one pull request: a page that is read in chapters, from what the change is and
 * why, over the words it needs and the way the code runs, to the decisions behind it and a few
 * questions to check oneself with. The model writes it; the code on it the app read itself. Nothing
 * here goes to Bitbucket.
 */
export function ExplanationView({ pullRequest, onClose, onShowInDiff }: {
  pullRequest: PullRequestRef;
  onClose: () => void;
  /** Shows a line in the pull request's diff, when it was opened from there. */
  onShowInDiff?: ShowInDiff;
}) {
  const { t, i18n } = useTranslation('explanation');
  const key = reviewKey(pullRequest);
  const query = useExplanation(pullRequest);
  const live = usePullRequest(pullRequest);
  const actions = useExplanationActions(pullRequest);
  const ledger = useLedgerView();
  const { confirm, confirmDialog } = useConfirmDialog();
  const [chapterId, setChapterId] = useState('overview');
  const [progress, setProgress] = useState<Progress>(() => readProgress(key));
  const [anew, setAnew] = useState(false);
  const [busy, setBusy] = useState(false);
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const menuButton = useRef<HTMLButtonElement>(null);
  const page = useRef<HTMLDivElement>(null);
  /** The step of a flow that is open, for a question asked while it is. */
  const step = useRef<number | null>(null);

  const view = query.data;
  const explanation = view?.explanation ?? null;
  const running = view?.state === 'explaining';
  const chapters = chaptersOf(view);
  const at = Math.max(0, chapters.findIndex(chapter => chapter.id === chapterId));
  const chapter = chapters[at] as Chapter | undefined;
  const minutes = chapters.reduce((sum, each) => sum + (each.minutes ?? 0), 0);
  const now = live.data?.pullRequest;
  const head = now?.fromRef?.latestCommit;
  const stale = Boolean(!running && explanation?.commit && head && explanation.commit !== head);
  const title = now?.title ?? explanation?.title ?? '';

  const keep = (change: (current: Progress) => Progress) => setProgress(current => {
    const next = change(current);
    if (next !== current) writeProgress(key, next);
    return next;
  });
  const open = (id: string) => {
    setChapterId(id);
    step.current = null;
    // The button that was pressed goes with its chapter: the page takes the focus it held.
    if (page.current?.contains(document.activeElement)) page.current.focus({ preventScroll: true });
    page.current?.scrollTo?.({ top: 0 });
  };
  const markRead = (id: string) => keep(current => (current.read.includes(id) ? current : { ...current, read: [...current.read, id] }));
  const stepSeen = (id: string, index: number) => keep(current => {
    const seen = current.steps[id] ?? [];
    return seen.includes(index) ? current : { ...current, steps: { ...current.steps, [id]: [...seen, index] } };
  });
  const answer = (question: string, said: QuizAnswer | null) => keep(current => {
    const answers = { ...current.answers };
    if (said) answers[question] = said; else delete answers[question];
    return { ...current, answers };
  });

  const act = async (work: () => Promise<void>) => {
    setBusy(true);
    try { await work(); } catch (error) { toast.error(messageOf(error)); } finally { setBusy(false); }
  };
  const start = (focus: string) => act(async () => {
    await actions.start(focus ? { focus } : {});
    setProgress(forgetProgress(key));
    setAnew(false);
    open('overview');
  });
  const writePart = (part: Chapter['part']) => act(() => actions.start({ parts: part === 'overview' ? undefined : [part] }));
  const remove = async () => {
    const sure = await confirm({ title: t('remove.title'), message: t('remove.message'), confirmLabel: t('remove.confirm') });
    if (!sure) return;
    await act(async () => {
      await actions.remove();
      setProgress(forgetProgress(key));
    });
  };
  const save = () => act(async () => {
    if (!explanation) return;
    const html = explanationHtml({ t, language: i18n.language, explanation, chapters, title, url: now ? pullRequestUrl(now) : null });
    const saved = await actions.save(`${pullRequest.slug}-${pullRequest.id}-${t('export.file')}`, html);
    if (saved.status === 'saved') toast.success(t('export.saved', { path: saved.path }));
    if (saved.status === 'error') toast.error(saved.error);
  });

  // Explained anew as a whole, the old text is not read on: it is about to be replaced.
  const replaced = running && explanation?.explainedAt !== undefined && (view.wanted ?? []).includes('overview');
  const reading = explanation && chapter && !anew && !replaced ? { explanation, chapter } : null;
  const next = chapters[at + 1] as Chapter | undefined;
  const previous = chapters[at - 1] as Chapter | undefined;
  const nameOf = (each: Chapter) => (each.part === 'flows' ? each.name ?? '' : t(`chapter.${each.part}`));

  const body = ({ chapter: shown, explanation: written }: NonNullable<typeof reading>) => {
    if (shown.state !== 'ready') {
      return (
        <div className="explain-absent">
          <h1><Line text={nameOf(shown)} /></h1>
          {shown.state === 'missing' ? (
            <>
              <p className="explain-intro">{shown.reason === 'stopped' ? t('missing.stopped') : t('missing.text')}</p>
              {shown.reason && shown.reason !== 'stopped' && <p className="explain-hint">{shown.reason}</p>}
              <Button variant="primary" disabled={busy || running || stale} onClick={() => void writePart(shown.part)} title={stale ? t('stale.text') : undefined}>
                {t('missing.write')}
              </Button>
            </>
          ) : <p className="explain-writing" role="status">{t(shown.state === 'writing' ? 'missing.writing' : 'missing.waiting')}</p>}
        </div>
      );
    }
    const parts = written.parts;
    if (shown.part === 'overview' && parts.overview) {
      return <OverviewChapter overview={parts.overview} leftOut={explanation?.leftOut} flows={chapters.filter(each => each.part === 'flows')} onOpen={open} onShow={onShowInDiff} />;
    }
    if (shown.part === 'concepts' && parts.concepts) return <ConceptsChapter concepts={parts.concepts.concepts} onShow={onShowInDiff} />;
    if (shown.flow) {
      return <FlowChapter flow={shown.flow} seen={progress.steps[shown.id] ?? []} onStep={index => { step.current = index; stepSeen(shown.id, index); }} onShow={onShowInDiff} />;
    }
    if (shown.part === 'decisions' && parts.decisions) return <DecisionsChapter part={parts.decisions} onShow={onShowInDiff} />;
    if (shown.part === 'quiz' && parts.quiz) {
      return <QuizChapter quiz={parts.quiz} answers={progress.answers} onAnswer={answer} judge={actions.judge} onShow={onShowInDiff} />;
    }
    return null;
  };

  return (
    <ExplanationFrame label={t('label', { id: pullRequest.id })} onClose={onClose}>
      <header className="explain-head">
        {ledger && (
          <button type="button" className="board-back" onClick={onClose}>
            <ChevronLeftIcon width={14} height={14} aria-hidden="true" className="rtl:-scale-x-100" />
            {t('back')}
          </button>
        )}
        <div className="min-w-0 flex-1">
          <p className="explain-head__title" title={title}>{title || t('chapter.overview')}</p>
          <p className="explain-head__meta">
            <span dir="ltr">{pullRequest.projectKey}/{pullRequest.slug} #{pullRequest.id}</span>
            {explanation?.commit && <span dir="ltr">{explanation.commit.slice(0, 7)}</span>}
            {explanation?.explainedAt && !running && <span>{t('head.made', { when: ago(explanation.explainedAt, i18n.language) })}</span>}
            {explanation?.source && <span>{t(`head.source.${explanation.source}`)}</span>}
            {!running && minutes > 0 && <span>{t('head.minutes', { count: minutes })}</span>}
          </p>
        </div>
        {running && (
          <>
            {reading && (
              <span className="explain-writing" role="status">
                {t(`step.${view.step ?? 'pullRequest'}`)}
                {view.step === 'flows' && view.flows && view.flows.total > 0 && ` ${view.flows.done}/${view.flows.total}`}
                {' '}<Elapsed since={view.since} />
              </span>
            )}
            <Button size="sm" disabled={busy} onClick={() => void act(actions.stop)} data-explain-stop="">
              <StopIcon width={14} height={14} aria-hidden="true" /><span className="explain-head__label">{t('stop')}</span>
            </Button>
          </>
        )}
        {!running && reading && (
          <>
            {/* The save dialog opens on the computer, so a paired device is not offered it. */}
            {!isRemotePage() && (
              <Button size="sm" disabled={busy} onClick={() => void save()} title={t('export.hint')} data-explain-save="">
                <ArrowDownTrayIcon width={14} height={14} aria-hidden="true" /><span className="explain-head__label">{t('export.save')}</span>
              </Button>
            )}
            <button
              ref={menuButton}
              type="button"
              className={ICON_BUTTON_CLASS}
              aria-haspopup="menu"
              aria-expanded={menu !== null}
              aria-label={t('more')}
              title={t('more')}
              onClick={() => {
                const box = menuButton.current?.getBoundingClientRect();
                setMenu(current => (current ? null : { x: box?.right ?? 0, y: box?.bottom ?? 0 }));
              }}
            >
              <EllipsisHorizontalIcon width={18} height={18} aria-hidden="true" />
            </button>
          </>
        )}
        {!ledger && (
          <button type="button" className={ICON_BUTTON_CLASS} onClick={onClose} aria-label={t('close')} title={t('close')}>
            <XMarkIcon width={16} height={16} aria-hidden="true" />
          </button>
        )}
      </header>

      <div className="explain-body" data-reading={reading ? '' : undefined}>
        {reading && <Contents chapters={chapters} current={reading.chapter} read={progress.read} onOpen={open} running={running} />}
        <div className="explain-page" ref={page} tabIndex={-1}>
          {query.isLoading && <p className="explain-start explain-writing" role="status">{t('loading')}</p>}
          {query.error && <p role="alert" className="explain-start explain-error">{messageOf(query.error)}</p>}
          {view && !reading && (running
            ? <WritingPanel view={view} />
            : (
              <StartPanel
                error={anew ? undefined : view.error}
                focus={explanation?.focus}
                again={explanation !== null}
                busy={busy}
                onStart={focus => void start(focus)}
                onCancel={anew ? () => setAnew(false) : undefined}
              />
            ))}
          {reading && (
            <>
              {(stale || view?.state === 'failed' || (reading.chapter.id === 'overview' && explanation?.fallback)) && (
                <div className="explain-notices">
                  {stale && (
                    <p data-tone="caution" data-explain-stale="">
                      <span>{t('stale.text')}</span>
                      <Button size="sm" disabled={busy} onClick={() => setAnew(true)}>{t('start.again')}</Button>
                    </p>
                  )}
                  {view?.state === 'failed' && view.error && <p data-tone="error" role="alert"><span>{t('start.failed')} {view.error}</span></p>}
                  {reading.chapter.id === 'overview' && explanation?.fallback && <p><span>{t('fallback')} {explanation.fallback}</span></p>}
                </div>
              )}
              <article key={reading.chapter.id} className="explain-chapter" data-chapter={reading.chapter.part}>
                {body(reading)}
                <footer className="explain-next">
                  {previous && (
                    <Button variant="quiet" onClick={() => open(previous.id)}>
                      <ChevronLeftIcon width={14} height={14} aria-hidden="true" className="rtl:-scale-x-100" />{nameOf(previous)}
                    </Button>
                  )}
                  <span className="flex-1" />
                  {next && (
                    <Button
                      variant={reading.chapter.state === 'ready' ? 'primary' : 'line'}
                      onClick={() => { if (reading.chapter.state === 'ready') markRead(reading.chapter.id); open(next.id); }}
                      data-explain-next=""
                    >
                      {t('next', { name: nameOf(next) })}<ChevronRightIcon width={14} height={14} aria-hidden="true" className="rtl:-scale-x-100" />
                    </Button>
                  )}
                  {!next && reading.chapter.state === 'ready' && (progress.read.includes(reading.chapter.id)
                    ? <p className="explain-hint" role="status">{t('finished')}</p>
                    : <Button variant="primary" onClick={() => markRead(reading.chapter.id)} data-explain-finish=""><CheckIcon width={14} height={14} aria-hidden="true" />{t('finish')}</Button>)}
                </footer>
                {reading.chapter.state === 'ready' && (
                  <AskSection
                    questions={questionsAt(reading.explanation, reading.chapter, chapters)}
                    onAsk={question => {
                      const open = step.current === null ? undefined : reading.chapter.flow?.steps[step.current];
                      return actions.ask(question, placeOf(reading.chapter, open && { number: (step.current ?? 0) + 1, title: open.title }));
                    }}
                  />
                )}
              </article>
            </>
          )}
        </div>
      </div>
      {confirmDialog}
      {menu && (
        <RailMenu
          x={menu.x}
          y={menu.y}
          align="end"
          label={t('more')}
          trigger={menuButton}
          onClose={() => setMenu(null)}
          items={[
            { id: 'again', label: t('start.againMenu'), icon: <ArrowPathIcon width={16} height={16} />, onSelect: () => setAnew(true) },
            { id: 'delete', label: t('remove.menu'), icon: <TrashIcon width={16} height={16} />, danger: true, onSelect: () => void remove() },
          ]}
        />
      )}
    </ExplanationFrame>
  );
}
