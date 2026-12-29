import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import toast from 'react-hot-toast';
import { ArrowTopRightOnSquareIcon, ArrowsPointingInIcon, BookOpenIcon, CheckIcon, DocumentArrowDownIcon, EllipsisHorizontalIcon, ExclamationTriangleIcon, WrenchScrewdriverIcon, XMarkIcon } from '@heroicons/react/24/outline';
import { ArrowUturnLeftIcon, ChevronLeftIcon } from '@heroicons/react/16/solid';
import { getAdapter } from '@/adapters';
import { DIALOG_REQUEST_TIMEOUT_MS } from '@/api/bridge/Bridge';
import { RailMenu, type RailMenuEntry } from '@/components/AppShell/RailMenu';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';
import { Dialog, useDismissableLayer } from '@/components/Dialog';
import { useLedgerView } from '@/hooks/useLedgerView';
import { isRemotePage } from '@/config/environment';
import { useBridge } from '@/hooks/useBridge';
import { displayNameOf, useProjectsList } from '@/hooks/useProjectsList';
import { useTranslation } from '@/i18n';
import { MessageType, type BitbucketAnchor, type BitbucketComment, type BitbucketParticipant, type BitbucketPullRequest, type BitbucketRepositoryAnswer, type BitbucketReviewView } from '@/shared';
import { isCloneOf } from './cloneOptions';
import { exportEntries } from './commentExport';
import { buildEntries, fixDefaults } from './commentFix';
import { commentActivities } from './commentThreads';
import { DiffView, anchorLabel, type DiffFocus } from './DiffView';
import { anchorSide, choosableDrafts, openDrafts } from './draftList';
import { ExportCommentsDialog } from './ExportCommentsDialog';
import { ExplanationPage } from './explanation/ExplanationPage';
import { useExplanation } from './explanation/useExplanations';
import { FixCommentsDialog } from './FixCommentsDialog';
import { GrowingTextarea } from '@/components/GrowingTextarea';
import { MergeReadiness, scoreOf, scoreTone } from './MergeReadiness';
import { pullRequestUrl } from './PullRequestDialog';
import { buildsOf, reviewKey } from './readiness';
import { Avatar, BranchPair, ScoreRing, ago, readDiffAlone, useReviewerName } from './ReviewMarks';
import { usualDurations } from './ReviewProgress';
import { APP_COPY, DraftsBar, ReviewDraftsTab } from './ReviewDraftsTab';
import { currentReview, moveDraft, seedReview, setReview, takeDiscarded, takeMarks, takeUnposted, updateDraft, useReview, type GoneDrafts } from './reviewDrafts';
import { rememberedFolders, rememberFolder } from './reviewFolders';
import { useRefreshOnReturn } from './useRefreshOnReturn';
import { useReviews } from './useReviews';
import { useReviewTeams } from './useReviewTeams';
import { DIFF_ONLY, messageOf, usePullRequest, useWorkActions, type PullRequestRef } from './useWork';
import { Button } from '@/components/Button';
import { Tabs } from '@/components/Tabs';

type Tab = 'changes' | 'activity' | 'review';
type Verdict = 'APPROVED' | 'NEEDS_WORK' | 'UNAPPROVED';
/** How many reviewers' tiles the header draws before it says how many more there are. */
const STACK = 4;
/** Asked again when the user comes back to the window: the author may have pushed, a build ended. */
const ASKED_ON_RETURN = [[MessageType.GET_BITBUCKET_PULL_REQUEST]];

function when(value: number | undefined, language: string): string {
  return value ? new Date(value).toLocaleString(language) : '';
}

function nameOf(user: { displayName?: string; name: string } | undefined): string {
  return user?.displayName ?? user?.name ?? '—';
}

/**
 * The user's own verdict on the pull request: the status of the reviewer (or participant) whose
 * name is the token's. Null when the page does not know who the user is; `UNAPPROVED` when the
 * user gave none.
 */
export function myVerdict(pullRequest: BitbucketPullRequest | undefined, me: string | null | undefined): Verdict | null {
  if (!pullRequest || !me) return null;
  const name = me.toLowerCase();
  const people = [...(pullRequest.reviewers ?? []), ...(pullRequest.participants ?? [])];
  return people.find(person => person.user.name.toLowerCase() === name)?.status ?? 'UNAPPROVED';
}

/** One comment and its replies, as plain text. */
function CommentBlock({ comment, place, language }: { comment: BitbucketComment; place?: string | null; language: string }) {
  return (
    <div className="rounded-xl border border-border-subtle p-2.5">
      <div className="flex flex-wrap items-center gap-2 text-caption text-text-tertiary">
        <Avatar name={nameOf(comment.author)} size={18} />
        <span className="font-medium text-text-secondary">{nameOf(comment.author)}</span>
        <span>{when(comment.createdDate, language)}</span>
        {place && <span className="font-mono">{place}</span>}
      </div>
      <p className="mt-1.5 whitespace-pre-wrap break-words text-sm text-text-primary">{comment.text}</p>
      {(comment.comments ?? []).length > 0 && (
        <div className="ms-3 mt-2 space-y-2 border-s border-border-subtle ps-2">
          {comment.comments!.map(reply => <CommentBlock key={reply.id} comment={reply} language={language} />)}
        </div>
      )}
    </div>
  );
}

/** The reviewers as a row of tiles: their names and verdicts are the row's tooltip. */
function ReviewerStack({ reviewers }: { reviewers: BitbucketParticipant[] }) {
  const { t } = useTranslation('board');
  const approved = reviewers.filter(reviewer => reviewer.status === 'APPROVED').length;
  const names = reviewers.map(reviewer => `${nameOf(reviewer.user)}: ${t(`review.status.${reviewer.status ?? 'UNAPPROVED'}`)}`).join('\n');
  return (
    <span className="board-reviewer-stack" title={names} data-reviewers={reviewers.length}>
      <span className="board-reviewer-stack__tiles" aria-hidden="true">
        {reviewers.slice(0, STACK).map(reviewer => (
          <Avatar key={reviewer.user.name} name={nameOf(reviewer.user)} status={reviewer.status} size={20} />
        ))}
        {reviewers.length > STACK && <span className="board-reviewer-stack__more">+{reviewers.length - STACK}</span>}
      </span>
      <span>{t('findings.reviewers', { approved, total: reviewers.length })}</span>
      <span className="sr-only">{names}</span>
    </span>
  );
}

/**
 * One pull request: whether it can be merged (Bitbucket's own answer and the agent's score, side
 * by side), its changes with a comment box on any line, its activity, the user's verdict (approve,
 * needs work, pressed while it is theirs), and a review whose comments are drafts in the app until
 * the user posts the ones they choose.
 */
/**
 * Where a pull request opens: a dialog, or in the Ledger view a page over the board's tab, as the
 * mockup draws it, with a way back to the list above it. Escape goes back from either.
 */
function PullRequestFrame({ label, onClose, tools, children }: { label: string; onClose: () => void; tools?: ReactNode; children: ReactNode }) {
  const { t } = useTranslation('board');
  const ledger = useLedgerView();
  const page = useRef<HTMLDivElement>(null);
  useDismissableLayer({ enabled: ledger, root: page, onClose });
  useEffect(() => { if (ledger) page.current?.focus(); }, [ledger]);
  if (!ledger) {
    return <Dialog label={label} onClose={onClose} className="flex h-[calc(100dvh-2rem)] w-[min(1040px,100%)] flex-col">{children}</Dialog>;
  }
  return (
    <div ref={page} role="region" aria-label={label} tabIndex={-1} data-pr-page=""
      className="absolute inset-0 z-20 flex flex-col overflow-hidden bg-surface-base focus:outline-none">
      <div className="board-back-row">
        <button type="button" className="board-back" onClick={onClose}>
          <ChevronLeftIcon width={14} height={14} aria-hidden="true" className="rtl:-scale-x-100" />
          {t('tabs.pullRequests')}
        </button>
        <span className="flex-1" />
        {tools}
      </div>
      {children}
    </div>
  );
}

export function PullRequestView({ pullRequest, onClose, initialTab = 'changes' }: {
  pullRequest: PullRequestRef;
  onClose: () => void;
  /** The tab it opens on: a comment in the list opens its activity. */
  initialTab?: Tab;
}) {
  const { t, i18n } = useTranslation('board');
  const actions = useWorkActions();
  const query = usePullRequest(pullRequest);
  useRefreshOnReturn(ASKED_ON_RETURN);
  const review = useReview(pullRequest);
  const { projects, projectMeta } = useProjectsList();
  const [tab, setTab] = useState<Tab>(initialTab);
  const ledger = useLedgerView();
  const { send } = useBridge();
  const [folder, setFolder] = useState(APP_COPY);
  // The team the next review is asked of: the user's choice, else the team of the saved review.
  const teams = useReviewTeams();
  const [teamChoice, setTeamChoice] = useState<string | null | undefined>(undefined);
  const [picked, setPicked] = useState(() => rememberedFolders(pullRequest));
  const [asked, setAsked] = useState(false);
  const [posting, setPosting] = useState(false);
  const [busy, setBusy] = useState(false);
  const [general, setGeneral] = useState('');
  const [error, setError] = useState('');
  const [merging, setMerging] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [explaining, setExplaining] = useState(false);
  const explained = useExplanation(pullRequest).data;
  const [focus, setFocus] = useState<DiffFocus | null>(null);
  const [more, setMore] = useState<{ x: number; y: number } | null>(null);
  const moreButton = useRef<HTMLButtonElement>(null);
  // Fixing in a chat: the comments and builds, the failed builds only (from the builds gate), or
  // the drafts the Review drafts tab chose.
  const [fixing, setFixing] = useState<false | 'all' | 'builds' | ReadonlySet<string>>(false);
  const { confirm, confirmDialog } = useConfirmDialog();
  const data = query.data;
  const url = data ? pullRequestUrl(data.pullRequest) : null;
  // Where the review stands now: the list every window keeps current, or what this answer carried.
  const reviews = useReviews(true);
  const live = reviews.data?.reviews?.[reviewKey(pullRequest)] ?? data?.review ?? null;
  // What a review usually takes, from the saved ones the list knows.
  const usual = useMemo(() => usualDurations(reviews.data?.reviews), [reviews.data?.reviews]);
  const reviewing = asked || live?.state === 'reviewing';
  // A team reads the branch, so never with the diff alone; and only one of the user's that still has an agent on.
  const savedTeam = live?.review?.team?.id ?? null;
  const wantedTeam = teamChoice === undefined ? savedTeam : teamChoice;
  const team = folder === DIFF_ONLY ? undefined : teams.find(choice => choice.template.id === wantedTeam && choice.agents.length > 0);
  // The review as it runs or waits; between the click and the core's first word, one made up from the choice.
  const running: BitbucketReviewView | null = live?.state === 'reviewing' || live?.state === 'queued'
    ? live
    : asked
      ? {
        key: reviewKey(pullRequest),
        state: 'reviewing',
        review: null,
        source: folder === DIFF_ONLY ? 'model' : 'agent',
        agent: live?.agent ?? live?.review?.agent ?? null,
        ...(team ? { team: { id: team.template.id, name: team.template.name, agents: team.agents, color: team.template.color, icon: team.template.icon } } : {}),
      }
      : null;
  // Drafts that left the window leave the saved review too; the window takes its number from the answer.
  const discard = async (gone: GoneDrafts, remember: boolean) => {
    const record = await actions.discardDrafts(pullRequest, gone, remember);
    if (record) takeMarks(pullRequest, record);
  };
  // What the user discarded one by one, made final.
  const sendDiscarded = () => discard(takeDiscarded(pullRequest), true);
  const latest = useRef({ discard, sendDiscarded });
  latest.current = { discard, sendDiscarded };
  // The saved review's drafts come into the window once; a newer review brings its own, and what was
  // discarded on the one it replaces still goes out.
  const saved = live?.review ?? null;
  useEffect(() => { void latest.current.discard(seedReview(pullRequest, saved), true); }, [pullRequest, saved]);
  // A review that starts by itself is told the findings that stand: a discarded one is not among them.
  const underway = live?.state === 'reviewing';
  useEffect(() => { if (underway) void latest.current.sendDiscarded(); }, [underway]);

  // Each thread once: Bitbucket gives a reply under its comment and as an activity of its own.
  const comments = useMemo(() => commentActivities(data?.activities?.values ?? []), [data]);
  // A discarded draft is gone from every list but its own row, which can still take it back.
  const kept = useMemo(() => (review ? { ...review, drafts: review.drafts.filter(draft => !draft.discarded) } : null), [review]);
  // What the PDF export offers: every comment and reply, then the drafts as this window holds them.
  const reviewer = review?.team?.name
    ? t('export.reviewerTeam', { team: review.team.name })
    : review?.agent ? t('export.reviewerAgent', { agent: review.agent }) : t('export.reviewer');
  const entries = useMemo(
    () => exportEntries(data?.activities?.values ?? [], kept, reviewer),
    [data, kept, reviewer],
  );
  // The fix in a chat also offers each failed build of the branch's latest commit, first.
  const builds = useMemo(() => (data ? buildsOf(data.builds?.values, data.pullRequest, live) : null), [data, live]);
  const fixEntries = useMemo(() => [...buildEntries(builds), ...entries], [builds, entries]);
  // What the fix dialog ticks at first, so the button and its Start chat say the same number.
  const fixCount = useMemo(() => fixDefaults(fixEntries).size, [fixEntries]);
  const mine = myVerdict(data?.pullRequest, data?.me);

  const act = async (work: () => Promise<void>) => {
    setBusy(true);
    setError('');
    try { await work(); } catch (caught) { setError(messageOf(caught)); } finally { setBusy(false); }
  };
  // A pressed verdict is the user's own: pressing it again takes it back.
  const verdict = (status: Exclude<Verdict, 'UNAPPROVED'>) => {
    void act(() => actions.setStatus(pullRequest, mine === status ? 'UNAPPROVED' : status));
  };
  // A folder outside the project list: it is taken only when it is a clone of this repository, so
  // the review does not fail on it later.
  const chooseFolder = async () => {
    setError('');
    try {
      const answer = await send<{ path?: string | null }>(MessageType.OPEN_FOLDER_DIALOG, {}, { timeout: DIALOG_REQUEST_TIMEOUT_MS });
      const path = answer?.path;
      if (!path) return;
      const found = await send<BitbucketRepositoryAnswer>(MessageType.GET_BITBUCKET_REPOSITORY, { workingDir: path });
      if (!isCloneOf(found?.repository, pullRequest)) {
        setError(t('review.notAClone', { path, repository: `${pullRequest.projectKey}/${pullRequest.slug}` }));
        return;
      }
      setPicked(rememberFolder(pullRequest, path));
      setFolder(path);
    } catch (caught) {
      setError(messageOf(caught));
    }
  };
  const startReview = async (place: string | null = folder || null) => {
    setAsked(true);
    setError('');
    try {
      // First what the user discarded, so the new review is not told to keep it.
      await sendDiscarded();
      void discard(setReview(pullRequest, await actions.review(pullRequest, place, team?.template.id ?? null)), true);
    } catch (caught) {
      setError(messageOf(caught));
    } finally {
      setAsked(false);
    }
  };
  // First the core looks at what people said since and marks the drafts already said, which are
  // then not posted; a look that fails posts what was chosen. Then one at a time, in order: a draft
  // Bitbucket refuses keeps its error and stays a draft, and so does one whose line is not there any
  // more since the branch moved on: its row says where posting it again puts it.
  const postChosen = async () => {
    setPosting(true);
    let skipped = 0;
    try {
      const answer = await actions.checkDrafts(pullRequest);
      skipped = takeMarks(pullRequest, answer.review?.review);
    } catch {
      // Not compared: what the user chose goes out as before.
    }
    const chosen = currentReview(pullRequest);
    const now = choosableDrafts(chosen?.drafts ?? []).filter(draft => draft.selected && draft.text.trim());
    if (skipped > 0) toast(t('review.saidSkipped', { count: skipped }));
    let posted = 0;
    let moved = 0;
    for (const draft of now) {
      try {
        const answer = await actions.comment(pullRequest, draft.text.trim(), draft.anchor as BitbucketAnchor | undefined, {
          draftId: draft.draftId,
          reviewedAt: chosen?.reviewedAt,
          commit: draft.commit ?? chosen?.commit ?? undefined,
          code: draft.code,
          codeRepeated: draft.codeRepeated,
        });
        if (answer?.status === 'moved') {
          moved += 1;
          moveDraft(pullRequest, draft, chosen?.reviewedAt, answer);
          continue;
        }
        updateDraft(pullRequest, draft.id, { posted: true, selected: false, moved: undefined, error: undefined });
        posted += 1;
      } catch (caught) {
        updateDraft(pullRequest, draft.id, { error: messageOf(caught) });
      }
    }
    setPosting(false);
    if (posted > 0) toast.success(t('review.postedCount', { posted }));
    if (moved > 0) toast(t('review.movedCount', { count: moved }));
  };
  // Bitbucket's merge check decides; the button only says up front what it already answered.
  const open = data?.pullRequest.state === 'OPEN';
  const version = data?.pullRequest.version;
  const vetoed = data?.merge?.conflicted === true || data?.merge?.canMerge === false;
  const mergeHint = data?.merge?.conflicted
    ? t('merge.conflicted')
    : (data?.merge?.vetoes ?? []).map(veto => veto.summaryMessage).filter(Boolean).join('\n') || (vetoed ? t('merge.vetoed') : '');
  const mergeNow = async () => {
    if (!data || typeof version !== 'number') return;
    const confirmed = await confirm({
      title: t('merge.confirmTitle', { id: pullRequest.id }),
      message: t('merge.confirmMessage', { from: data.pullRequest.fromRef.displayId, to: data.pullRequest.toRef.displayId }),
      confirmLabel: t('merge.merge'),
    });
    if (!confirmed) return;
    setMerging(true);
    setError('');
    try {
      await actions.merge(pullRequest, version);
      toast.success(t('merge.merged', { id: pullRequest.id, to: data.pullRequest.toRef.displayId }));
    } catch (caught) {
      setError(messageOf(caught));
    } finally {
      setMerging(false);
    }
  };
  // The ones discarded one by one before go out as such; the rest are cleared and not remembered.
  // The review stays, with its posted drafts and the number the core works out from them.
  const discardAll = () => {
    const dismissed = takeDiscarded(pullRequest);
    const cleared = takeUnposted(pullRequest);
    void discard(dismissed, true).then(() => discard(cleared, false));
  };
  // A draft's line, or its file, in the Changes tab.
  const showLine = (anchor: BitbucketAnchor) => {
    setFocus(previous => ({ path: anchor.path, line: anchor.line, side: anchorSide(anchor), seq: (previous?.seq ?? 0) + 1 }));
    setTab('changes');
  };
  const toggleMore = () => {
    if (more) { setMore(null); return; }
    const box = moreButton.current?.getBoundingClientRect();
    setMore({ x: box?.right ?? 0, y: box?.bottom ?? 0 });
  };
  const moreItems: RailMenuEntry[] = [
    // The save dialog opens on the computer, so a paired device is not offered the export.
    ...(!isRemotePage() ? [{
      id: 'export', label: t('export.open'), icon: <DocumentArrowDownIcon width={16} height={16} />,
      disabled: entries.length === 0, title: entries.length === 0 ? t('export.none') : undefined, onSelect: () => setExporting(true),
    }] : []),
    ...(url ? [{
      id: 'bitbucket', label: t('pr.openInBitbucket'), icon: <ArrowTopRightOnSquareIcon width={16} height={16} />,
      onSelect: () => { void getAdapter().openUrl(url).catch(() => undefined); },
    }] : []),
    // Without the user's name the verdict buttons cannot show which is pressed, so taking a
    // verdict back has its own item.
    ...(mine === null ? [{
      id: 'clearVerdict', label: t('review.clearVerdict'), icon: <ArrowUturnLeftIcon width={16} height={16} />,
      disabled: busy || !data, onSelect: () => { void act(() => actions.setStatus(pullRequest, 'UNAPPROVED')); },
    }] : []),
  ];

  const draftCount = review ? openDrafts(review.drafts).length : null;
  const tabs: Array<{ id: Tab; label: ReactNode }> = ledger
    ? [
      // The Ledger page reads as the mockup does: the drafts first, each count a figure of its own.
      { id: 'review', label: <>{t('review.drafts')}{draftCount !== null && <span className="board-tab-n">{draftCount}</span>}</> },
      { id: 'changes', label: t('review.changes') },
      { id: 'activity', label: <>{t('review.activity')}{comments.length > 0 && <span className="board-tab-n">{comments.length}</span>}</> },
    ]
    : [
      { id: 'changes', label: t('review.changes') },
      { id: 'activity', label: `${t('review.activity')}${comments.length ? ` (${comments.length})` : ''}` },
      { id: 'review', label: `${t('review.drafts')}${draftCount !== null ? ` (${draftCount})` : ''}` },
    ];
  const reviewers = data?.pullRequest.reviewers ?? [];
  const score = scoreOf(live);
  const reviewerName = useReviewerName(live);
  const verdicts = (
    /* The verdict is the user's own: a pressed button is theirs, and pressing it again takes it back. */
    <div className="board-verdicts" role="group" aria-label={t('findings.yourVerdict')}>
      <button
        type="button"
        className="board-verdict"
        data-verdict="APPROVED"
        aria-pressed={mine === null ? undefined : mine === 'APPROVED'}
        title={mine === 'APPROVED' ? t('findings.verdictTakeBack') : undefined}
        disabled={busy || !data}
        onClick={() => verdict('APPROVED')}
      >
        <CheckIcon width={14} height={14} aria-hidden="true" />{t('review.approve')}
      </button>
      <button
        type="button"
        className="board-verdict"
        data-verdict="NEEDS_WORK"
        aria-pressed={mine === null ? undefined : mine === 'NEEDS_WORK'}
        title={mine === 'NEEDS_WORK' ? t('findings.verdictTakeBack') : undefined}
        disabled={busy || !data}
        onClick={() => verdict('NEEDS_WORK')}
      >
        <ExclamationTriangleIcon width={14} height={14} aria-hidden="true" />{t('review.needsWork')}
      </button>
    </div>
  );
  const mergeButton = open && (
    <Button variant="primary" onClick={() => void mergeNow()} disabled={merging || busy || vetoed || typeof version !== 'number'} title={mergeHint || undefined}>
      <ArrowsPointingInIcon width={14} height={14} aria-hidden="true" />
      {merging ? t('merge.merging') : t('merge.merge')}
    </Button>
  );
  const moreToggle = data && moreItems.length > 0 && (
    <button
      ref={moreButton}
      type="button"
      onClick={toggleMore}
      aria-haspopup="menu"
      aria-expanded={more !== null}
      aria-label={t('findings.prMore')}
      title={t('findings.prMore')}
      className="shrink-0 rounded-md p-1 text-text-secondary hover:bg-surface-hover hover:text-text-primary"
    >
      <EllipsisHorizontalIcon width={18} height={18} aria-hidden="true" />
    </button>
  );
  const commit = data?.pullRequest.fromRef.latestCommit?.slice(0, 7);
  const partialReview = readDiffAlone(live?.review);
  const ledgerHead = (
    <div className="board-pr-head" data-pr-head="">
      <p className="board-pr-head__mg">
        <span data-live="">#{pullRequest.id}</span>
        {data?.pullRequest.updatedDate !== undefined && <span>{ago(data.pullRequest.updatedDate, i18n.language)}</span>}
        {commit && <span>{commit}</span>}
      </p>
      <div className="min-w-0">
        <h2 className="board-pr-title">{data?.pullRequest.title ?? t('review.loading')}</h2>
        <p className="board-pr-head__meta">
          {data?.pullRequest.author && (
            <span className="board-pr-head__who">
              <Avatar name={nameOf(data.pullRequest.author.user)} size={20} />
              {nameOf(data.pullRequest.author.user)}
            </span>
          )}
          <span>{pullRequest.projectKey}/{pullRequest.slug}</span>
          {data && <span>{data.pullRequest.fromRef.displayId} <span aria-hidden="true">→</span> {data.pullRequest.toRef.displayId}</span>}
          {data && data.pullRequest.state !== 'OPEN' && <span className="board-chip text-caption" data-tone={data.pullRequest.state === 'MERGED' ? 'ready' : 'blocked'}>{t(`pr.state.${data.pullRequest.state}`, { defaultValue: data.pullRequest.state })}</span>}
          {reviewers.length > 0 && <ReviewerStack reviewers={reviewers} />}
        </p>
      </div>
      {data && (
        <span className="board-pr-head__score">
          <ScoreRing
            score={score}
            tone={scoreTone(data.pullRequest, live)}
            size="xl"
            working={live?.state === 'reviewing'}
            waiting={live?.state === 'queued'}
            partial={partialReview}
            label={(score === null ? t('ready.score.none') : t('ready.score.label', { score, reviewer: reviewerName })) + (partialReview ? ` ${t('ready.score.partialLabel')}` : '')}
          />
          <small aria-hidden="true">{t(partialReview ? 'ready.score.captionDiff' : 'ready.score.caption')}</small>
        </span>
      )}
    </div>
  );

  return (
    <PullRequestFrame label={t('review.label', { id: pullRequest.id })} onClose={onClose} tools={<>{verdicts}{mergeButton}{moreToggle}</>}>
      <div className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-2xl border border-border-default bg-surface-raised shadow-xl" data-pr-card="">
        {!ledger && <div className="flex items-start gap-2 px-5 pb-3 pt-4" data-pr-head="">
          <div className="min-w-0 flex-1">
            <div className="flex flex-wrap items-center gap-2 text-xs text-text-tertiary">
              <span className="font-mono">{pullRequest.projectKey}/{pullRequest.slug} #{pullRequest.id}</span>
              {data && <span className="board-chip text-caption" data-tone={data.pullRequest.state === 'MERGED' ? 'ready' : data.pullRequest.state === 'DECLINED' ? 'blocked' : 'pending'}>{t(`pr.state.${data.pullRequest.state}`, { defaultValue: data.pullRequest.state })}</span>}
            </div>
            <h2 className="board-pr-title mt-1 break-words text-display font-semibold leading-snug tracking-[-0.012em] text-text-primary [text-wrap:balance]">{data?.pullRequest.title ?? t('review.loading')}</h2>
            {data && (
              <div className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-1.5 text-xs text-text-secondary">
                <BranchPair from={data.pullRequest.fromRef.displayId} to={data.pullRequest.toRef.displayId} />
                {data.pullRequest.author && (
                  <span className="inline-flex items-center gap-1.5">
                    <Avatar name={nameOf(data.pullRequest.author.user)} size={18} />
                    {nameOf(data.pullRequest.author.user)}
                  </span>
                )}
                {reviewers.length > 0 && <ReviewerStack reviewers={reviewers} />}
              </div>
            )}
          </div>
          {verdicts}
          {mergeButton}
          {moreToggle}
          <button type="button" onClick={onClose} aria-label={t('detail.close')} className="shrink-0 rounded-md p-1 text-text-secondary hover:bg-surface-hover hover:text-text-primary">
            <XMarkIcon width={16} height={16} />
          </button>
        </div>}
        <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain" style={{ ['--board-tabs-height' as string]: '45px', scrollPaddingTop: 80 }} data-pr-body="">
          {ledger && ledgerHead}
          {data && (
            <div className="px-5 pb-3">
              <MergeReadiness
                pullRequest={data.pullRequest}
                merge={data.merge}
                mergeError={data.mergeError}
                builds={builds}
                buildsError={data.buildsError}
                review={live}
                language={i18n.language}
                usual={usual}
                compact={!ledger && tab === 'review'}
                showSummary={tab !== 'review'}
                // On the Review drafts tab the drafts and their own fix button are already on the screen.
                onOpenReview={tab !== 'review' ? () => setTab('review') : undefined}
                onFixBuilds={open ? () => setFixing('builds') : undefined}
                onFixReview={open && tab !== 'review' && fixEntries.length > 0 ? () => setFixing('all') : undefined}
                onReviewBranch={live?.review?.source === 'model' && !reviewing && live?.state !== 'queued' && open
                  ? () => void startReview(folder && folder !== DIFF_ONLY ? folder : null)
                  : undefined}
              />
            </div>
          )}
          <div className="board-pr-tabs flex flex-wrap items-center gap-2 px-5 py-2">
            <Tabs look={ledger ? 'underline' : 'segmented'} size="sm" label={t('review.tabs')} value={tab} onSelect={setTab} items={tabs} />
            <span className="flex-1" />
            {/* Reading comes before judging: a change nobody understands is explained from here. */}
            <Button size="sm" onClick={() => setExplaining(true)} title={t('explain.openHint')} data-explain-open={explained?.state ?? 'none'}>
              <BookOpenIcon width={14} height={14} aria-hidden="true" />
              {t(explained?.state === 'explaining' ? 'explain.running' : explained?.explanation ? 'explain.read' : 'explain.open')}
            </Button>
            {/* The chosen comments, drafts and failed builds go to a new chat in a clone, on the
                pull request's branch: beside the tabs that hold them, in the row that stays in view.
                On the Review drafts tab the foot bar has it. */}
            {open && tab !== 'review' && (
              <Button
                size="sm"
                onClick={() => setFixing('all')}
                disabled={fixEntries.length === 0}
                title={fixEntries.length === 0 ? t('fix.none') : t('fix.openHint')}
                data-fix-open=""
              >
                <WrenchScrewdriverIcon width={14} height={14} aria-hidden="true" />
                {fixCount > 0 ? t('fix.openCount', { count: fixCount }) : t('fix.open')}
              </Button>
            )}
          </div>
          {(query.isLoading || query.error || error) && (
            <div className="space-y-3 px-5 pt-3">
              {query.isLoading && <p className="text-sm text-text-secondary">{t('review.loading')}</p>}
              {(query.error || error) && <p role="alert" className="whitespace-pre-wrap text-sm text-state-error-fg">{error || messageOf(query.error)}</p>}
            </div>
          )}
          {data && tab === 'review' && (
            <ReviewDraftsTab
              pullRequest={pullRequest}
              head={data.pullRequest.fromRef?.latestCommit}
              diff={data.diff}
              me={data.me}
              review={review}
              live={live}
              running={running}
              usual={usual}
              reviewing={reviewing}
              failedHere={!running && live?.state === 'failed' && (live.error ?? '') !== error}
              place={{
                value: folder,
                picked,
                projects,
                names: project => displayNameOf(project, projectMeta),
                diffOnly: DIFF_ONLY,
                onChange: setFolder,
                onChoose: () => void chooseFolder(),
                teams,
                team: team?.template.id ?? null,
                onTeam: setTeamChoice,
              }}
              onStart={() => void startReview()}
              onDiscardAll={discardAll}
              onShowLine={showLine}
              onDiscarded={() => void sendDiscarded()}
            />
          )}
          {data && tab !== 'review' && (
            <div className="space-y-3 px-5 py-3">
              {tab === 'changes' && (
                <DiffView diff={data.diff} focus={focus} onComment={async (anchor, text) => { await actions.comment(pullRequest, text, anchor); }} />
              )}
              {tab === 'activity' && (
                <>
                  {data.pullRequest.description && (
                    <p className="whitespace-pre-wrap break-words rounded-xl border border-border-subtle bg-surface-sunken/50 p-3 text-sm text-text-primary">{data.pullRequest.description}</p>
                  )}
                  {comments.length === 0 && <p className="text-sm text-text-tertiary">{t('detail.noComments')}</p>}
                  {comments.map(activity => (
                    <CommentBlock
                      key={activity.id}
                      comment={activity.comment}
                      language={i18n.language}
                      place={activity.commentAnchor?.path ? anchorLabel({ path: activity.commentAnchor.path, line: activity.commentAnchor.line }) : null}
                    />
                  ))}
                  <div className="space-y-1">
                    <GrowingTextarea value={general} onChange={event => setGeneral(event.target.value)} minRows={3} aria-label={t('review.commentBox')} placeholder={t('review.generalPlaceholder')} className="w-full rounded-lg border border-border-control bg-surface-overlay px-2 py-1.5 text-sm text-text-primary" />
                    <div className="flex justify-end">
                      <Button variant="primary" size="sm" disabled={busy || !general.trim()} onClick={() => void act(async () => { await actions.comment(pullRequest, general.trim()); setGeneral(''); })}>{t('review.post')}</Button>
                    </div>
                  </div>
                </>
              )}
            </div>
          )}
        </div>
        {data && tab === 'review' && review && review.drafts.some(draft => !draft.posted) && (
          <DraftsBar
            pullRequest={pullRequest}
            review={review}
            open={open}
            posting={posting}
            onPost={() => void postChosen()}
            onFix={ids => setFixing(new Set(ids.map(id => `draft:${id}`)))}
          />
        )}
      </div>
      {confirmDialog}
      {more && (
        <RailMenu
          x={more.x}
          y={more.y}
          align="end"
          label={t('findings.prMore')}
          trigger={moreButton}
          onClose={() => setMore(null)}
          items={moreItems}
        />
      )}
      {fixing && data && (
        <FixCommentsDialog
          pullRequestRef={pullRequest}
          pullRequest={data.pullRequest}
          url={url}
          entries={fixEntries}
          focus={fixing === 'builds' ? 'builds' : undefined}
          initial={typeof fixing === 'object' ? fixing : undefined}
          onClose={() => setFixing(false)}
        />
      )}
      {exporting && data && (
        <ExportCommentsDialog
          pullRequestRef={pullRequest}
          pullRequest={data.pullRequest}
          url={url}
          review={kept}
          entries={entries}
          onClose={() => setExporting(false)}
        />
      )}
      {explaining && (
        <ExplanationPage
          pullRequest={pullRequest}
          onClose={() => setExplaining(false)}
          onShowInDiff={place => {
            setExplaining(false);
            setFocus(previous => ({ ...place, seq: (previous?.seq ?? 0) + 1 }));
            setTab('changes');
          }}
        />
      )}
    </PullRequestFrame>
  );
}
