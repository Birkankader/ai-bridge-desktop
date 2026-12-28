import { useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react';
import {
  ArrowPathIcon, ArrowTopRightOnSquareIcon, ChatBubbleLeftRightIcon, CheckIcon, ChevronDownIcon, CodeBracketIcon,
  EllipsisHorizontalIcon, InformationCircleIcon, LockClosedIcon, PaperAirplaneIcon, PencilIcon, TrashIcon,
  WrenchScrewdriverIcon,
} from '@heroicons/react/16/solid';
import { RailMenu, type RailMenuEntry } from '@/components/AppShell/RailMenu';
import { Button } from '@/components/Button';
import { useDismissableLayer } from '@/components/Dialog';
import { TeamMark } from '@/components/Identity';
import { isRemotePage } from '@/config/environment';
import { isIdentityColor, isIdentityIcon } from '@/shared';
import { openTeams } from '@/utils/openTeams';
import { useTranslation } from '@/i18n';
import type { BitbucketAnchor, BitbucketDiff, BitbucketReviewView } from '@/shared';
import { useCloneOptions } from './cloneOptions';
import { splitPath } from './DiffView';
import { anchorSide, choosableDrafts, codeAround, diffHasFile, draftLine, draftPath, groupByFile, KINDS, kindCounts, kindOf, openDrafts, outsideTitle, shownText, type Kind } from './draftList';
import { openRisks, reviewCaveats } from './readiness';
import { AgentPresence, ScoreRing, readDiffAlone, useSourceWords } from './ReviewMarks';
import { ReviewProgress, useReviewedWords, type UsualDurations } from './ReviewProgress';
import { chooseDrafts, discardDraft, editDraft, keepTyped, restoreDraft, typedText, updateDraft, type Draft, type Review } from './reviewDrafts';
import type { Project } from '@/hooks/useProjectsList';
import type { ReviewTeamChoice } from './useReviewTeams';
import type { PullRequestRef } from './useWork';

/** The place picker's entries that are not folders: the app's own copy, the diff alone, the folder dialog. */
export const APP_COPY = '';
export const CHOOSE_FOLDER = '\u0000choose';
/** A summary longer than this is drawn in two lines first, with a way to read the rest. */
const LONG_SUMMARY = 220;

type Filter = 'all' | Kind;

export interface ReviewPlace {
  value: string;
  /** The folders chosen by hand before, for this repository. */
  picked: string[];
  projects: Project[];
  names: (project: Project) => string;
  diffOnly: string;
  onChange: (value: string) => void;
  onChoose: () => void;
  /** The user's teams the review can be asked of; the default review is always offered first. */
  teams: ReviewTeamChoice[];
  /** The team picked for the next review, or null for the default review. */
  team: string | null;
  onTeam: (team: string | null) => void;
}

/** The verdict of a saved review, in words: what the reviewer concluded. */
function verdictKey(review: Review): string {
  // A risk or two do not ask for changes, but they are something to look at: said, not left out.
  // Nor is a review that did not look at everything a yes.
  if (review.verdict === 'ready') return openRisks(review) > 0 ? 'risks' : reviewCaveats(review).length > 0 ? 'incomplete' : 'ready';
  if (review.verdict === 'changes' || review.verdict === 'blocked') return review.verdict;
  return 'none';
}

/** How a review's auditor went, in the short mark: checked, not checked, or stopped before it was done. */
function auditMark(review: Review): '' | 'Unaudited' | 'Cut' {
  if (review.audited === false) return 'Unaudited';
  return review.auditCutShort ? 'Cut' : '';
}

/**
 * What the reviewer read, as a short mark beside the review's other facts; its whole story is the
 * mark's tooltip. The diff alone is drawn as a caution: the rest of the code was not read.
 */
function SourceMark({ review }: { review: Review }) {
  const { t } = useTranslation('board');
  const sourceWords = useSourceWords();
  const diff = review.source === 'model';
  const words = diff
    ? t('findings.source.diff')
    : review.team
      ? t(`findings.source.teamOf${auditMark(review)}`, { count: review.team.agents.length })
      : typeof review.reviewers === 'number' && review.reviewers > 0
        ? t(`findings.source.team${auditMark(review)}`, { reviewers: review.reviewers })
        : t('findings.source.agent');
  return (
    <span className="board-findings-source" data-source={review.source} data-fallback={review.fallback ? '' : undefined} title={sourceWords(review)}>
      <InformationCircleIcon aria-hidden="true" />
      {words}
      <span className="sr-only">: {sourceWords(review)}</span>
    </span>
  );
}

/**
 * What the review may not have read, and the findings of the one before it that it did not check
 * again. That it read the diff alone, or that nobody checked its findings, is in its source mark.
 */
function Caveats({ review }: { review: Review }) {
  const { t } = useTranslation('board');
  const shown = reviewCaveats(review).filter(caveat => ['unread', 'unreadPart', 'carried'].includes(caveat.id));
  return shown.map(caveat => (
    <p key={caveat.id} className="board-findings-head__place" data-review-caveat={caveat.id} title={caveat.files?.join('\n') || undefined}>
      {t(`ready.caveat.${caveat.id}`, { count: caveat.count })}
    </p>
  ));
}

/**
 * What became of the review this one replaced: how many of its findings are still found, how many
 * are gone and how many are new, and how many new small findings in unchanged code were left out.
 * A review after a fix reads as what the fix did, not as a list to go through again. The numbers
 * are the core's, of the review as it was saved; nothing is drawn for a first review.
 */
function SincePrevious({ review }: { review: Review }) {
  const { t } = useTranslation('board');
  const previous = review.previous;
  const heldBack = review.heldBack ?? 0;
  if (!previous && heldBack === 0) return null;
  return (
    <p className="board-findings-head__place" data-review-previous="">
      {previous && (
        <span title={t('findings.previousTitle')}>
          {typeof previous.score === 'number'
            ? t('findings.previous', { score: previous.score, kept: previous.kept, gone: previous.gone, new: previous.new })
            : t('findings.previousNoScore', { kept: previous.kept, gone: previous.gone, new: previous.new })}
        </span>
      )}
      {previous && heldBack > 0 && ' '}
      {heldBack > 0 && <span title={t('findings.heldBackTitle')} data-review-held-back="">{t('findings.heldBack', { count: heldBack })}</span>}
    </p>
  );
}

/**
 * The review, said once: the score, the verdict, who reviewed, when and how long it took, what it
 * read, and the summary (two lines first when it is long). Its actions: review again, with where to
 * review in the arrow's menu, and the rest in a menu of its own.
 */
function ReviewHead({ pullRequest, head, review, live, reviewing, place, onStart, onDiscardAll }: {
  pullRequest: PullRequestRef;
  /** The commit the branch is at now. */
  head?: string;
  review: Review | null;
  live: BitbucketReviewView | null;
  reviewing: boolean;
  place: ReviewPlace;
  onStart: () => void;
  onDiscardAll: () => void;
}) {
  const { t, i18n } = useTranslation('board');
  const reviewedWords = useReviewedWords();
  const reviewer = review?.team?.name
    ? t('ready.reviewer.team', { team: review.team.name })
    : review?.agent || live?.agent || t('ready.reviewer.model');
  const clones = useCloneOptions(pullRequest, place.projects, place.names);
  const [whole, setWhole] = useState(false);
  const [menu, setMenu] = useState<null | { which: 'place' | 'more'; x: number; y: number }>(null);
  const placeButton = useRef<HTMLButtonElement>(null);
  const moreButton = useRef<HTMLButtonElement>(null);
  const summary = review?.summary?.trim() ?? '';
  const long = summary.length > LONG_SUMMARY || summary.split('\n').length > 2;
  const chosenByHand = place.picked.filter(path => !clones.some(option => option.value === path));
  const placeLabel = (value: string) => (value === APP_COPY
    ? t('review.appCopy')
    : value === place.diffOnly
      ? t('review.diffOnly')
      : clones.find(option => option.value === value)?.label ?? value);
  const current = [APP_COPY, place.diffOnly, ...clones.map(option => option.value), ...chosenByHand].includes(place.value) ? place.value : APP_COPY;
  // A team reads the branch: never beside the diff alone, and only while it is still one of the user's.
  const team = current === place.diffOnly ? undefined : place.teams.find(choice => choice.template.id === place.team && choice.agents.length > 0);
  const chosenWords = [
    t('findings.place.chosen', { place: placeLabel(current) }),
    ...(team ? [t('findings.team.chosen', { team: team.template.name })] : []),
  ].join('\n');
  const open = (which: 'place' | 'more', button: HTMLButtonElement | null) => {
    if (menu?.which === which) { setMenu(null); return; }
    const box = button?.getBoundingClientRect();
    setMenu({ which, x: box?.right ?? 0, y: box?.bottom ?? 0 });
  };
  const placeItems: RailMenuEntry[] = [
    { id: 'caption', caption: t('review.folder') },
    { id: 'app', label: t('review.appCopy'), meta: t('findings.place.app'), checked: current === APP_COPY, onSelect: () => place.onChange(APP_COPY) },
    ...clones.map(option => ({ id: `clone:${option.value}`, label: option.label, meta: t('findings.place.clone'), checked: current === option.value, onSelect: () => place.onChange(option.value) })),
    ...chosenByHand.map(path => ({ id: `picked:${path}`, label: path, meta: t('findings.place.clone'), checked: current === path, onSelect: () => place.onChange(path) })),
    // The diff alone is the model's reading: it takes no team.
    { id: 'diff', label: t('review.diffOnly'), meta: t('findings.place.diff'), checked: current === place.diffOnly, onSelect: () => { place.onChange(place.diffOnly); place.onTeam(null); } },
    // The folder dialog opens on the computer, so a paired device is not offered it.
    ...(isRemotePage() ? [] : [
      { id: 'line', separator: true as const },
      { id: 'choose', label: t('review.chooseFolder'), onSelect: place.onChoose },
    ]),
    { id: 'teamLine', separator: true },
    { id: 'teamCaption', caption: t('review.reviewedBy') },
    { id: 'team:default', label: t('review.defaultReviewers'), meta: t('findings.team.default'), checked: !team, onSelect: () => place.onTeam(null) },
    ...place.teams.map(choice => ({
      id: `team:${choice.template.id}`,
      label: choice.template.name,
      meta: choice.agents.length > 0 ? t('findings.team.agents', { count: choice.agents.length }) : t('findings.team.noAgents'),
      icon: (
        <TeamMark
          id={choice.template.id}
          color={isIdentityColor(choice.template.color) ? choice.template.color : null}
          icon={isIdentityIcon(choice.template.icon) ? choice.template.icon : null}
          size="sm"
        />
      ),
      title: choice.agents.length > 0 ? choice.agents.join(', ') : t('findings.team.noAgentsHint'),
      disabled: choice.agents.length === 0,
      checked: team?.template.id === choice.template.id,
      // A team reads the branch: choosing one leaves the diff alone for the app's own copy.
      onSelect: () => {
        place.onTeam(choice.template.id);
        if (current === place.diffOnly) place.onChange(APP_COPY);
      },
    })),
    ...(place.teams.length === 0 ? [{ id: 'team:none', label: t('findings.team.none'), disabled: true, onSelect: () => undefined }] : []),
    { id: 'manageTeams', label: t('review.manageTeams'), onSelect: () => openTeams() },
  ];
  const verdict = review ? verdictKey(review) : null;
  const looked = !review || reviewCaveats(review).length === 0;
  // What a review of an older commit says is not known of the branch as it is now.
  const old = Boolean(review?.commit && head && review.commit !== head);
  const tone = old ? 'pending' : verdict === 'blocked' ? 'blocked' : looked && (verdict === 'ready' || verdict === 'risks') ? 'ready' : 'caution';
  return (
    <section className="board-findings-head" aria-label={t('findings.headLabel')} data-review-summary={review ? '' : undefined}>
      {review && typeof review.score === 'number' && (
        <ScoreRing score={review.score} tone={tone} partial={readDiffAlone(review)} label={t('ready.score.label', { score: review.score, reviewer }) + (readDiffAlone(review) ? ` ${t('ready.score.partialLabel')}` : '')} />
      )}
      <div className="min-w-0 flex-1">
        <h3 className="board-findings-head__verdict" data-verdict={verdict ?? undefined}>
          {review ? t(`findings.verdict.${verdict}`, { count: openRisks(review) }) : t('findings.verdict.notYet')}
        </h3>
        {review ? (
          <p className="board-findings-head__meta">
            <span>{reviewer}</span>
            {review.reviewedAt && <span data-reviewed="">{reviewedWords(review.reviewedAt, review.durationMs, i18n.language)}</span>}
            <SourceMark review={review} />
          </p>
        ) : (
          <p className="board-findings-head__meta"><span>{t('findings.notYet')}</span></p>
        )}
        {review && <Caveats review={review} />}
        {review && <SincePrevious review={review} />}
        {current !== APP_COPY && <p className="board-findings-head__place" data-review-place="">{t('findings.place.chosen', { place: placeLabel(current) })}</p>}
        {team && <p className="board-findings-head__place" data-review-chosen-team={team.template.id}>{t('findings.team.chosen', { team: team.template.name })}</p>}
      </div>
      <div className="board-findings-head__actions">
        <span className="board-split">
          <Button size="sm" onClick={onStart} disabled={reviewing} title={chosenWords}>
            <ArrowPathIcon width={14} height={14} aria-hidden="true" />
            {reviewing ? t('review.reviewing') : review ? t('review.again') : t('review.start')}
          </Button>
          <button
            ref={placeButton}
            type="button"
            className="board-split__arrow"
            aria-haspopup="menu"
            aria-expanded={menu?.which === 'place'}
            aria-label={t('review.options')}
            title={t('review.options')}
            disabled={reviewing}
            onClick={() => open('place', placeButton.current)}
          >
            <ChevronDownIcon aria-hidden="true" />
          </button>
        </span>
        {review && (
          <button
            ref={moreButton}
            type="button"
            className="board-icon-button"
            aria-haspopup="menu"
            aria-expanded={menu?.which === 'more'}
            aria-label={t('findings.more')}
            title={t('findings.more')}
            onClick={() => open('more', moreButton.current)}
          >
            <EllipsisHorizontalIcon aria-hidden="true" />
          </button>
        )}
      </div>
      {summary && (
        <div className="board-findings-head__summary">
          <p className="whitespace-pre-wrap break-words" data-clamped={long && !whole ? '' : undefined}>{summary}</p>
          {long && (
            <button type="button" className="board-findings-link" aria-expanded={whole} onClick={() => setWhole(value => !value)}>
              {whole ? t('findings.less') : t('findings.moreSummary')}
            </button>
          )}
        </div>
      )}
      {menu && (
        <RailMenu
          x={menu.x}
          y={menu.y}
          align="end"
          minWidth={menu.which === 'place' ? 280 : undefined}
          label={menu.which === 'place' ? t('review.options') : t('findings.more')}
          trigger={menu.which === 'place' ? placeButton : moreButton}
          onClose={() => setMenu(null)}
          items={menu.which === 'place' ? placeItems : [
            { id: 'discardAll', label: t('review.clear'), danger: true, icon: <TrashIcon width={16} height={16} />, onSelect: onDiscardAll },
          ]}
        />
      )}
    </section>
  );
}

/**
 * The editor a draft turns into: Ctrl+Enter keeps the text, Escape and Cancel leave it as it was.
 * What is typed is kept until then, so a review that ends meanwhile does not take it away.
 */
function DraftEditor({ draft, onDone, onCancel }: { draft: Draft; onDone: (text: string) => void; onCancel: () => void }) {
  const { t } = useTranslation('board');
  const root = useRef<HTMLDivElement>(null);
  const area = useRef<HTMLTextAreaElement>(null);
  const [text, setText] = useState(() => typedText(draft.id) ?? draft.text);
  const cancel = () => { keepTyped(draft.id, null); onCancel(); };
  const done = () => { keepTyped(draft.id, null); onDone(text); };
  // A layer of its own, above the dialog: Escape leaves the editor, not the pull request.
  useDismissableLayer({ root, onClose: cancel });
  useLayoutEffect(() => {
    const element = area.current;
    if (!element) return;
    element.focus();
    element.setSelectionRange(element.value.length, element.value.length);
  }, []);
  useLayoutEffect(() => {
    const element = area.current;
    if (!element) return;
    element.style.height = 'auto';
    element.style.height = `${element.scrollHeight + 2}px`;
  }, [text]);
  return (
    <div ref={root} className="board-finding__editor">
      <textarea
        ref={area}
        value={text}
        spellCheck={false}
        aria-label={t('review.draftText')}
        onChange={event => {
          setText(event.target.value);
          keepTyped(draft.id, event.target.value);
        }}
        onKeyDown={event => {
          if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) {
            event.preventDefault();
            done();
          }
        }}
      />
      <div className="board-finding__editor-bar">
        <span className="text-caption text-text-tertiary">{t('findings.editKeys')}</span>
        <span className="flex-1" />
        <Button size="sm" variant="quiet" onClick={cancel}>{t('cancel')}</Button>
        <Button size="sm" onClick={done}>{t('findings.done')}</Button>
      </div>
    </div>
  );
}

/** A draft's line and the ones around it, from the diff; the draft's own line is marked. */
function CodeExcerpt({ lines, label, onOpen }: { lines: NonNullable<ReturnType<typeof codeAround>>; label: string; onOpen: () => void }) {
  const { t } = useTranslation('board');
  return (
    <div className="board-finding__code" role="group" aria-label={label}>
      <div className="board-finding__code-bar">
        <span className="min-w-0 truncate">{label}</span>
        <span className="flex-1" />
        <button type="button" className="board-findings-link" onClick={onOpen}>
          <ArrowTopRightOnSquareIcon aria-hidden="true" />
          {t('findings.openInChanges')}
        </button>
      </div>
      <div className="board-finding__lines" dir="ltr">
        {lines.map((line, index) => (
          <div key={index} className="board-finding__line" data-line={line.type} data-hit={line.hit ? '' : undefined}>
            <span className="board-finding__num">{line.type === 'REMOVED' ? line.source : line.destination}</span>
            <span className="board-finding__mark" aria-hidden="true">{line.type === 'ADDED' ? '+' : line.type === 'REMOVED' ? '−' : ' '}</span>
            <span className="board-finding__text">{line.text}</span>
          </div>
        ))}
      </div>
    </div>
  );
}

/** Who already said a draft, in words: the user themself, a name, or somebody. */
function useSaidWords() {
  const { t } = useTranslation('board');
  return (draft: Draft, me: string | null | undefined) => {
    const author = draft.said?.author;
    const name = author?.displayName || author?.name || t('findings.saidSomebody');
    const mine = Boolean(me && author?.name && author.name.toLowerCase() === me.toLowerCase());
    return {
      mark: mine ? t('findings.saidByYou') : t('findings.said', { author: name }),
      title: t('findings.saidTitle', { author: mine ? t('findings.you') : name, text: draft.said?.text ?? '' }),
    };
  };
}

function FindingRow({ draft, pullRequest, diff, me, withFile, codeOpen, editing, onToggleCode, onEdit, onEditDone, onShowLine }: {
  draft: Draft;
  pullRequest: PullRequestRef;
  diff: BitbucketDiff | undefined;
  /** The user the token belongs to, so a draft they already said is said to be theirs. */
  me?: string | null;
  /** Name the file too: the row is not under its file's heading (the posted ones). */
  withFile: boolean;
  codeOpen: boolean;
  editing: boolean;
  onToggleCode: () => void;
  onEdit: (editing: boolean) => void;
  onEditDone: () => void;
  onShowLine: (anchor: BitbucketAnchor) => void;
}) {
  const { t } = useTranslation('board');
  const saidWords = useSaidWords();
  const kind = kindOf(draft.severity);
  const anchor = draft.anchor;
  const code = useMemo(() => codeAround(diff, anchor, undefined, draft.code), [diff, anchor, draft.code]);
  const said = draft.said && !draft.posted ? saidWords(draft, me) : null;
  if (draft.discarded) {
    return (
      <li className="board-finding" data-finding={draft.id} data-gone="" tabIndex={-1}>
        <span className="board-finding__gone">{t('findings.discarded')}</span>
        <button type="button" className="board-findings-link" onClick={() => restoreDraft(pullRequest, draft.id)}>{t('findings.undo')}</button>
      </li>
    );
  }
  // A file the reviewer named that the diff does not have, or that Bitbucket left out of it: said,
  // but with nothing to open. Of a line the diff does not show, its file opens.
  const opens = anchor && diffHasFile(diff, anchor.path) ? anchor : null;
  const path = draftPath(draft);
  const line = draftLine(draft);
  const old = anchor ? anchorSide(anchor) === 'old' : false;
  const where = path && line
    ? withFile
      ? `${splitPath(path)[1]}:${line}`
      : t(old ? 'findings.lineOld' : 'findings.line', { line })
    : withFile && path ? splitPath(path)[1] : null;
  // A word of the reviewer's own is said as it wrote it.
  const severityWord = draft.severity && draft.severity !== kind ? draft.severity : t(`findings.kind.${kind}`);
  return (
    <li
      className="board-finding"
      data-finding={draft.id}
      data-draft={draft.id}
      data-severity={kind}
      data-selected={draft.selected ? '' : undefined}
      data-posted={draft.posted ? '' : undefined}
      data-said={said ? '' : undefined}
      tabIndex={0}
      aria-label={`${severityWord}${where ? `, ${where}` : ''}${said ? `, ${said.mark}` : ''}`}
    >
      {draft.posted
        ? <span aria-hidden="true" />
        : said
          ? <span className="board-finding__said-mark" title={said.title}><ChatBubbleLeftRightIcon aria-hidden="true" /></span>
          : (
          <input
            type="checkbox"
            className="board-finding__check"
            checked={draft.selected}
            onChange={event => updateDraft(pullRequest, draft.id, { selected: event.target.checked })}
            aria-label={t('findings.select')}
          />
        )}
      <div className="min-w-0">
        <div className="board-finding__head">
          <span className="board-finding__severity" title={kind === 'unused' ? t('findings.kindHint.unused') : undefined}>
            <i aria-hidden="true" />{severityWord}
          </span>
          {where && opens && (
            <button
              type="button"
              className="board-finding__where"
              title={opens.line ? t('findings.lineTitle', { path: opens.path, line }) : opens.path}
              onClick={() => onShowLine(opens)}
            >
              {where}
            </button>
          )}
          {where && !opens && (
            <span className="board-finding__where" data-outside="" title={t(outsideTitle(diff, Boolean(anchor)), { path: line ? `${path}:${line}` : path })}>
              {where}
            </span>
          )}
          {draft.edited && <span className="board-finding__tag">{t('findings.edited')}</span>}
          {draft.carriedOver && <span className="board-finding__tag" title={t('findings.carriedTitle')} data-carried="">{t('findings.carried')}</span>}
          {draft.leftover && <span className="board-finding__tag" title={t('findings.leftoverTitle')} data-leftover="">{t('findings.leftover')}</span>}
          {said && (
            <span className="board-finding__said" title={said.title} data-said-by={draft.said?.commentId}>
              <CheckIcon aria-hidden="true" />{said.mark}
            </span>
          )}
          <span className="board-finding__actions">
            {draft.posted ? (
              <span className="board-finding__posted"><CheckIcon aria-hidden="true" />{t('review.posted')}</span>
            ) : said ? (
              <>
                {code && (
                  <button type="button" aria-expanded={codeOpen} onClick={onToggleCode}>
                    <CodeBracketIcon aria-hidden="true" />{codeOpen ? t('findings.hideCode') : t('findings.showCode')}
                  </button>
                )}
                <button type="button" onClick={() => discardDraft(pullRequest, draft.id)}>
                  <TrashIcon aria-hidden="true" />{t('review.discard')}
                </button>
              </>
            ) : (
              <>
                {code && (
                  <button type="button" aria-expanded={codeOpen} onClick={onToggleCode}>
                    <CodeBracketIcon aria-hidden="true" />{codeOpen ? t('findings.hideCode') : t('findings.showCode')}
                  </button>
                )}
                {!editing && (
                  <button type="button" onClick={() => onEdit(true)}>
                    <PencilIcon aria-hidden="true" />{t('findings.edit')}
                  </button>
                )}
                <button type="button" onClick={() => discardDraft(pullRequest, draft.id)}>
                  <TrashIcon aria-hidden="true" />{t('review.discard')}
                </button>
              </>
            )}
          </span>
        </div>
        {editing ? (
          <DraftEditor
            draft={draft}
            onCancel={() => onEdit(false)}
            onDone={text => {
              const next = text.trim();
              if (next && next !== draft.text) editDraft(pullRequest, draft, next);
              onEditDone();
            }}
          />
        ) : (
          <p className="board-finding__text-block" onDoubleClick={() => { if (!draft.posted && !said) onEdit(true); }}>{shownText(draft)}</p>
        )}
        {code && codeOpen && !editing && line && anchor && (
          <CodeExcerpt lines={code} label={t('findings.codeLabel', { file: splitPath(anchor.path)[1], line })} onOpen={() => onShowLine(anchor)} />
        )}
        {draft.moved && !draft.posted && (
          <p role="status" className="mt-1 text-xs text-state-warning-fg" data-moved={draft.moved}>{t(`findings.moved.${draft.moved}`)}</p>
        )}
        {draft.error && <p role="alert" className="mt-1 text-xs text-state-error-fg">{draft.error}</p>}
      </div>
    </li>
  );
}

/**
 * The Review drafts tab: the review said once, the findings filtered by kind and grouped by file
 * (the file with the worst one first), each a text to read that turns into an editor, with its code
 * from the diff a click away (open for bugs), and the posted ones closed at the end. A discarded
 * draft can be taken back until the tab closes; then it leaves the saved review too. Choosing,
 * posting and fixing in a chat are the foot bar's ([`DraftsBar`]).
 *
 * Keys on a finding: j and k (or the arrows) move, x chooses, e edits, c shows the code, Delete
 * discards.
 */
export function ReviewDraftsTab({ pullRequest, head, diff, me, review, live, running, usual, reviewing, failedHere, place, onStart, onDiscardAll, onShowLine, onDiscarded }: {
  pullRequest: PullRequestRef;
  /** The commit the branch is at now. */
  head?: string;
  diff: BitbucketDiff | undefined;
  /** The user the token belongs to, when Bitbucket said. */
  me?: string | null;
  review: Review | null;
  live: BitbucketReviewView | null;
  running: BitbucketReviewView | null;
  usual: UsualDurations;
  reviewing: boolean;
  /** The failure to say on the tab, unless it is already the alert above it. */
  failedHere: boolean;
  place: ReviewPlace;
  onStart: () => void;
  onDiscardAll: () => void;
  onShowLine: (anchor: BitbucketAnchor) => void;
  /** The tab closes: what was discarded on it is final. */
  onDiscarded: () => void;
}) {
  const { t, i18n } = useTranslation('board');
  const [filter, setFilter] = useState<Filter>('all');
  // Which drafts show their code against the default (open for bugs, closed for the rest).
  const [flipped, setFlipped] = useState<Set<number>>(() => new Set());
  const [editing, setEditing] = useState<number | null>(null);
  const [folded, setFolded] = useState<Set<string>>(() => new Set(['posted']));
  const list = useRef<HTMLDivElement>(null);
  const latest = useRef(onDiscarded);
  latest.current = onDiscarded;
  // Leaving the tab makes the discards final, closing the window on it too: caught before the page's
  // own `pagehide` listener lets go of the bridge.
  useEffect(() => {
    const leave = () => latest.current();
    window.addEventListener('pagehide', leave, { capture: true });
    return () => {
      window.removeEventListener('pagehide', leave, { capture: true });
      leave();
    };
  }, []);

  const drafts = review?.drafts ?? [];
  // A discarded draft keeps its row (to be taken back) and leaves the counts.
  const listed = drafts.filter(draft => !draft.posted);
  const counted = openDrafts(drafts);
  const counts = kindCounts(counted);
  const shown = listed.filter(draft => filter === 'all' || kindOf(draft.severity) === filter);
  const groups = groupByFile(shown);
  // The files the findings are on, outside the diff too; one on the pull request as a whole is on none.
  const files = new Set(counted.flatMap(draft => draftPath(draft) ?? [])).size;
  const posted = drafts.filter(draft => draft.posted);
  const codeOpen = (draft: Draft) => (kindOf(draft.severity) === 'bug') !== flipped.has(draft.id);
  const flip = (id: number) => setFlipped(previous => {
    const next = new Set(previous);
    if (next.has(id)) next.delete(id); else next.add(id);
    return next;
  });
  const fold = (key: string) => setFolded(previous => {
    const next = new Set(previous);
    if (next.has(key)) next.delete(key); else next.add(key);
    return next;
  });
  const focusRow = (id: number) => {
    requestAnimationFrame(() => list.current?.querySelector<HTMLElement>(`[data-finding="${id}"]`)?.focus());
  };
  const onKeys = (event: KeyboardEvent<HTMLDivElement>) => {
    const row = (event.target as HTMLElement).closest<HTMLElement>('[data-finding]');
    if (!row || event.target !== row || event.ctrlKey || event.metaKey || event.altKey) return;
    const rows = Array.from(list.current?.querySelectorAll<HTMLElement>('[data-finding]') ?? []);
    const at = rows.indexOf(row);
    const id = Number(row.dataset.finding);
    const draft = drafts.find(each => each.id === id);
    const move = (by: number) => {
      const next = rows[at + by];
      if (!next) return;
      event.preventDefault();
      next.focus();
    };
    if (event.key === 'j' || event.key === 'ArrowDown') move(1);
    else if (event.key === 'k' || event.key === 'ArrowUp') move(-1);
    if (!draft || draft.posted || draft.discarded) return;
    if (draft.said && (event.key === 'x' || event.key === 'e')) return;
    if (event.key === 'x') {
      event.preventDefault();
      updateDraft(pullRequest, id, { selected: !draft.selected });
    } else if (event.key === 'e') {
      event.preventDefault();
      setEditing(id);
    } else if (event.key === 'c' && codeAround(diff, draft.anchor, undefined, draft.code)) {
      event.preventDefault();
      flip(id);
    } else if (event.key === 'Delete') {
      event.preventDefault();
      discardDraft(pullRequest, id);
    }
  };
  const row = (draft: Draft, withFile: boolean) => (
    <FindingRow
      key={draft.id}
      draft={draft}
      pullRequest={pullRequest}
      diff={diff}
      me={me}
      withFile={withFile}
      codeOpen={codeOpen(draft)}
      editing={editing === draft.id}
      onToggleCode={() => flip(draft.id)}
      onEdit={on => {
        setEditing(on ? draft.id : null);
        if (!on) focusRow(draft.id);
      }}
      onEditDone={() => { setEditing(null); focusRow(draft.id); }}
      onShowLine={onShowLine}
    />
  );

  return (
    <>
      <div className="space-y-3 px-5 pt-3">
        <ReviewHead
          pullRequest={pullRequest}
          head={head}
          review={review}
          live={live}
          reviewing={reviewing}
          place={place}
          onStart={onStart}
          onDiscardAll={onDiscardAll}
        />
        {running && (
          <div className="board-progress-card flex flex-wrap items-start gap-x-5 gap-y-3 rounded-xl border border-border-subtle bg-surface-sunken/50 px-3 py-3" data-review-running={running.state}>
            <AgentPresence view={running} language={i18n.language} />
            <div className="min-w-[240px] flex-1">
              <ReviewProgress view={running} variant="full" language={i18n.language} usual={usual} />
              {/* A checkout review with no usual time known: say that it is the slow kind. */}
              {running.state === 'reviewing' && running.source === 'agent' && usual.agent === null && (
                <p className="mt-1 text-caption text-text-tertiary">{t('review.agentWorking')}</p>
              )}
            </div>
          </div>
        )}
        {failedHere && live && (
          <div className="rounded-xl border border-border-subtle px-3 py-2.5" data-review-failed="">
            <ReviewProgress view={live} variant="full" language={i18n.language} />
            <p className="mt-1 text-caption text-text-tertiary">{t('progress.failed.againHere')}</p>
          </div>
        )}
      </div>
      {review && (
        <>
          {listed.length > 0 && (
            <div className="board-findings-filters" role="toolbar" aria-label={t('findings.filters')}>
              {(['all', ...KINDS] as const).filter(kind => kind === 'all' || counts[kind] > 0 || filter === kind).map(kind => (
                <button
                  key={kind}
                  type="button"
                  className="board-findings-filter"
                  data-kind={kind}
                  aria-pressed={filter === kind}
                  onClick={() => setFilter(filter === kind && kind !== 'all' ? 'all' : kind)}
                >
                  {kind !== 'all' && <i aria-hidden="true" />}
                  {kind === 'all' ? t('findings.all') : t(`findings.kind.${kind}`)}
                  <span className="board-findings-filter__count">{kind === 'all' ? counted.length : counts[kind]}</span>
                </button>
              ))}
              <span className="flex-1" />
              <span className="text-caption text-text-tertiary" data-findings-count="">
                {t('findings.count', { count: counted.length })}
                {files > 0 && <> {t('findings.inFiles', { count: files })}</>}
              </span>
            </div>
          )}
          <div ref={list} className="space-y-3 px-5 pb-5 pt-3" onKeyDown={onKeys}>
            {drafts.length === 0 && <p className="text-sm text-text-tertiary">{t('review.noDrafts')}</p>}
            {listed.length > 0 && shown.length === 0 && <p className="text-sm text-text-tertiary">{t('findings.noneHere')}</p>}
            {groups.map(group => {
              const key = `file:${group.path ?? ''}`;
              const closed = folded.has(key);
              const [folders, name] = group.path ? splitPath(group.path) : ['', t('review.general')];
              const groupCounts = kindCounts(group.drafts.filter(draft => !draft.discarded));
              const opens = group.path !== null && group.inDiff && diffHasFile(diff, group.path);
              return (
                <section key={key} className="board-findings-group" data-file={group.path ?? ''} data-folded={closed ? '' : undefined} aria-label={group.path ?? t('review.general')}>
                  <header className="board-findings-group__head">
                    <button type="button" className="board-findings-group__fold" aria-expanded={!closed} aria-label={name} onClick={() => fold(key)}>
                      <ChevronDownIcon aria-hidden="true" />
                    </button>
                    <span className="board-findings-group__name">{name}</span>
                    {folders && (
                      <span className="board-findings-group__dir" title={group.path ?? undefined} dir="rtl">
                        <bdi dir="ltr">{folders.replace(/\/$/, '')}</bdi>
                      </span>
                    )}
                    <span className="board-findings-group__counts">
                      {KINDS.filter(kind => groupCounts[kind] > 0).map(kind => (
                        <span key={kind} data-kind={kind} title={`${t(`findings.kind.${kind}`)}: ${groupCounts[kind]}`}><i aria-hidden="true" />{groupCounts[kind]}</span>
                      ))}
                    </span>
                    <span className="flex-1" />
                    {group.path && opens && (
                      <button type="button" className="board-findings-link" onClick={() => onShowLine({ path: group.path! })}>
                        <ArrowTopRightOnSquareIcon aria-hidden="true" />
                        {t('findings.openInChanges')}
                      </button>
                    )}
                    {group.path && !opens && (
                      <span className="board-findings-group__outside" title={t(outsideTitle(diff, group.inDiff), { path: group.path })}>
                        {t('findings.notInDiff')}
                      </span>
                    )}
                  </header>
                  {!closed && <ul className="board-findings-group__rows">{group.drafts.map(draft => row(draft, false))}</ul>}
                </section>
              );
            })}
            {posted.length > 0 && (
              <section className="board-findings-group" data-posted-group="" data-folded={folded.has('posted') ? '' : undefined} aria-label={t('findings.postedGroup')}>
                <header className="board-findings-group__head">
                  <button type="button" className="board-findings-group__fold" aria-expanded={!folded.has('posted')} aria-label={t('findings.postedGroup')} onClick={() => fold('posted')}>
                    <ChevronDownIcon aria-hidden="true" />
                  </button>
                  <span className="board-findings-group__name">{t('findings.postedGroup')}</span>
                  <span className="board-findings-group__counts"><span data-kind="posted">{posted.length}</span></span>
                </header>
                {!folded.has('posted') && <ul className="board-findings-group__rows">{posted.map(draft => row(draft, true))}</ul>}
              </section>
            )}
          </div>
        </>
      )}
    </>
  );
}

/**
 * The foot of the Review drafts tab, always in view: how many drafts are chosen, all at once, and
 * the two ways out, a chat that fixes them and posting them to Bitbucket. With none chosen, the
 * chat is offered every draft and nothing can be posted.
 */
export function DraftsBar({ pullRequest, review, open, posting, onPost, onFix }: {
  pullRequest: PullRequestRef;
  review: Review;
  /** The pull request is open: a chat can still fix it. */
  open: boolean;
  posting: boolean;
  onPost: () => void;
  /** Opens the fix dialog with these drafts ticked. */
  onFix: (draftIds: number[]) => void;
}) {
  const { t } = useTranslation('board');
  const all = useRef<HTMLInputElement>(null);
  const choosable = choosableDrafts(review.drafts);
  const chosen = choosable.filter(draft => draft.selected);
  const postable = chosen.filter(draft => draft.text.trim());
  const some = chosen.length > 0 && chosen.length < choosable.length;
  useEffect(() => { if (all.current) all.current.indeterminate = some; }, [some]);
  const fixing = (chosen.length ? chosen : choosable).map(draft => draft.id);
  return (
    <div className="board-drafts-bar" role="region" aria-label={t('findings.bar')} data-armed={chosen.length > 0 ? '' : undefined}>
      <label className="board-drafts-bar__all">
        <input
          ref={all}
          type="checkbox"
          checked={choosable.length > 0 && chosen.length === choosable.length}
          disabled={choosable.length === 0}
          aria-label={t('findings.selectAll')}
          onChange={event => chooseDrafts(pullRequest, choosable.map(draft => draft.id), event.target.checked)}
        />
        <span>{t('findings.chosen', { chosen: chosen.length, total: choosable.length })}</span>
      </label>
      {chosen.length > 0 ? (
        <button type="button" className="board-findings-link" onClick={() => chooseDrafts(pullRequest, choosable.map(draft => draft.id), false)}>{t('findings.clearChoice')}</button>
      ) : (
        <span className="board-drafts-bar__note"><LockClosedIcon aria-hidden="true" />{t('findings.private')}</span>
      )}
      <span className="flex-1" />
      {open && (
        <Button onClick={() => onFix(fixing)} disabled={fixing.length === 0} title={t('fix.openHint')} data-fix-drafts="">
          <WrenchScrewdriverIcon width={14} height={14} aria-hidden="true" />
          {fixing.length > 0 ? t('fix.openCount', { count: fixing.length }) : t('fix.open')}
        </Button>
      )}
      <Button
        variant="primary"
        onClick={onPost}
        disabled={posting || postable.length === 0}
        title={postable.length === 0 ? t('findings.postNeedsChoice') : undefined}
      >
        <PaperAirplaneIcon width={14} height={14} aria-hidden="true" />
        {posting ? t('review.posting') : postable.length > 0 ? t('findings.postCount', { count: postable.length }) : t('findings.post')}
      </Button>
    </div>
  );
}
