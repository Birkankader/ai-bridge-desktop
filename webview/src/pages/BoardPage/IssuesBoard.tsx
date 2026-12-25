import { useMemo, useRef, useState, type DragEvent } from 'react';
import toast from 'react-hot-toast';
import { ArrowPathIcon } from '@heroicons/react/16/solid';
import { ViewColumnsIcon } from '@heroicons/react/24/outline';
import { RailMenu, type RailMenuEntry } from '@/components/AppShell/RailMenu';
import { useTranslation } from '@/i18n';
import { Route } from '@/router/routes';
import type { JiraIssue, JiraIssueSource, JiraTransition, JiraWork } from '@/shared';
import { openSettingsAt } from '@/utils/openSettingsAt';
import { BoardSkeleton, LaneSkeleton, LanesSkeleton, LoadingStatus } from './BoardSkeletons';
import { BoardToolbar } from './BoardToolbar';
import { issueMatches, wordsOf } from './boardFilter';
import { moveCardFocus } from './cardKeys';
import { OTHER_COLUMN, columnOf, columnsOf, placeIssues, requiredFields, transitionsInto, type BoardColumn } from './columns';
import { ISSUE_DRAG_TYPE, IssueCard } from './IssueCard';
import { IssueDetail } from './IssueDetail';
import { PullRequestDialog } from './PullRequestDialog';
import { SprintStrip } from './SprintStrip';
import { StartWorkDialog } from './StartWorkDialog';
import { WorklogDrafts } from './WorklogDrafts';
import { ISSUES_QUERY_KEY, issuesOf, useAtlassianConnections, useBoardActions, useBoardConfiguration, useBoardIssues } from './useBoard';
import { useRefreshOnReturn } from './useRefreshOnReturn';
import { Button } from '@/components/Button';

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** The status category a board column's cards share, for the dot beside its name; none when they differ. */
function categoryOf(cards: JiraIssue[]): string | undefined {
  const categories = new Set(cards.map(card => card.fields?.status?.statusCategory?.key));
  return categories.size === 1 ? [...categories][0] : undefined;
}

/** What the board asks again when the user comes back to the window. */
const ASKED_ON_RETURN = [ISSUES_QUERY_KEY];

/** The widest a lane gets: the well is never wider than its lanes at that width. */
const LANE_MAX = 440;

/** The move menu: where it opens and which transitions it lists (or that they are loading). */
interface MoveMenu {
  issue: JiraIssue;
  x: number;
  y: number;
  transitions: JiraTransition[] | null;
}

/**
 * The board's Issues tab: the issues the board's JQL finds (the user's unresolved issues by
 * default) or, when the user chose the board as the source, the chosen board's own issues (its
 * active sprint's, named in a strip under the bar), in the columns of that Jira Software board or
 * by status category. Moving a card runs one of the issue's own Jira transitions; the board then
 * asks Jira again where the issue is. The quick filter narrows the cards on screen without asking
 * Jira, the arrow keys go from card to card, and the issues are asked for again when the user comes
 * back to the window after a while.
 */
export function IssuesBoard() {
  const { t } = useTranslation('board');
  const connections = useAtlassianConnections();
  const jira = connections.data?.jira;
  const bitbucket = connections.data?.bitbucket;
  const bitbucketReady = Boolean(bitbucket?.url && bitbucket.hasToken);
  const ready = Boolean(jira?.url && jira.hasToken);
  const issues = useBoardIssues(ready, jira);
  const configuration = useBoardConfiguration(ready ? jira?.boardId ?? null : null);
  const actions = useBoardActions();
  const [busy, setBusy] = useState<Set<string>>(() => new Set());
  const [menu, setMenu] = useState<MoveMenu | null>(null);
  /** The Move button the menu was opened with; none for a menu that a dropped card opened. */
  const menuButton = useRef<HTMLElement | null>(null);
  const [detail, setDetail] = useState<JiraIssue | null>(null);
  const [dropTarget, setDropTarget] = useState<string | null>(null);
  // The key of the card in the hand, from the moment it is picked up until it is let go of.
  const [dragging, setDragging] = useState<string | null>(null);
  const [starting, setStarting] = useState<string | null>(null);
  const [pullRequest, setPullRequest] = useState<{ key: string; workingDir: string } | null>(null);
  const [picking, setPicking] = useState(false);
  const [filter, setFilter] = useState('');
  useRefreshOnReturn(ASKED_ON_RETURN, ready);
  // The board is the source only while one is chosen, as the core has it.
  const source: JiraIssueSource = jira?.issueSource === 'board' && typeof jira.boardId === 'number' ? 'board' : 'query';

  const columns = useMemo(() => columnsOf(jira?.boardId ? configuration.data?.configuration : null), [jira?.boardId, configuration.data]);
  const all = useMemo(() => issuesOf(issues.data?.pages), [issues.data]);
  const words = useMemo(() => wordsOf(filter), [filter]);
  const visible = useMemo(() => (words.length > 0 ? all.filter(issue => issueMatches(issue, words)) : all), [all, words]);
  // The lanes are those of every issue, so a filter never makes one come or go.
  const placedAll = useMemo(() => placeIssues(columns, all), [columns, all]);
  const placed = useMemo(() => (visible === all ? placedAll : placeIssues(columns, visible)), [columns, all, visible, placedAll]);
  const shown: BoardColumn[] = useMemo(() => (
    (placedAll.get(OTHER_COLUMN)?.length ?? 0) > 0 ? [...columns, { id: OTHER_COLUMN, name: null }] : columns
  ), [columns, placedAll]);
  const pages = issues.data?.pages ?? [];
  const total = pages.length > 0 ? pages[pages.length - 1].search.total : 0;
  const ranJql = pages[0]?.jql ?? undefined;
  // Where the answer says its issues came from; a core that only searches does not say.
  const answered = pages[0]?.source ?? 'query';
  // What the user started from issues rides with every page; the newest page is the freshest.
  const work: Record<string, JiraWork> = (pages.length > 0 ? pages[pages.length - 1].work?.issues : undefined) ?? {};
  const workNotice = pages.length > 0 ? pages[pages.length - 1].work?.notice : null;

  const columnName = (column: BoardColumn) => column.name ?? (column.category ? t(`columns.${column.category}`) : t('columns.other'));

  const run = async (issue: JiraIssue, transition: JiraTransition) => {
    setMenu(null);
    setBusy(previous => new Set(previous).add(issue.key));
    try {
      await actions.transition(issue.key, transition.id);
      toast.success(t('move.done', { key: issue.key, status: transition.to?.name ?? transition.name }));
    } catch (error) {
      toast.error(messageOf(error));
    } finally {
      setBusy(previous => { const next = new Set(previous); next.delete(issue.key); return next; });
    }
  };

  const toggleMenu = (issue: JiraIssue, anchor: HTMLElement) => {
    if (menu && menuButton.current === anchor) {
      setMenu(null);
      return;
    }
    menuButton.current = anchor;
    const box = anchor.getBoundingClientRect();
    setMenu({ issue, x: box.right, y: box.bottom, transitions: null });
    actions.transitions(issue.key).then(
      list => setMenu(current => (current?.issue.key === issue.key ? { ...current, transitions: list } : current)),
      error => { setMenu(null); toast.error(messageOf(error)); },
    );
  };

  const drop = async (event: DragEvent<HTMLElement>, column: BoardColumn) => {
    event.preventDefault();
    setDropTarget(null);
    const key = event.dataTransfer.getData(ISSUE_DRAG_TYPE);
    const issue = all.find(each => each.key === key);
    if (!issue || column.id === OTHER_COLUMN || columnOf(columns, issue) === column.id || busy.has(key)) return;
    const point = { x: event.clientX, y: event.clientY };
    let list: JiraTransition[];
    try {
      list = await actions.transitions(key);
    } catch (error) {
      toast.error(messageOf(error));
      return;
    }
    const matches = transitionsInto(column, list, issue.fields?.status?.id);
    if (matches.length === 0) {
      toast.error(t('move.none', { key, column: columnName(column) }));
    } else if (matches.length === 1) {
      await run(issue, matches[0]);
    } else {
      // Several workflows lead into one column: the user picks which.
      menuButton.current = null;
      setMenu({ issue, ...point, transitions: matches });
    }
  };

  const allowDrop = (event: DragEvent<HTMLElement>, column: BoardColumn) => {
    if (column.id === OTHER_COLUMN || !event.dataTransfer.types.includes(ISSUE_DRAG_TYPE)) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = 'move';
    if (dropTarget !== column.id) setDropTarget(column.id);
  };

  const menuItems: RailMenuEntry[] = menu === null
    ? []
    : menu.transitions === null
      ? [{ id: 'loading', caption: t('move.loading') }]
      : menu.transitions.length === 0
        ? [{ id: 'none', caption: t('move.noTransitions', { key: menu.issue.key }) }]
        : menu.transitions.map(transition => {
          const needs = requiredFields(transition);
          return {
            id: transition.id,
            label: transition.to?.name && transition.to.name !== transition.name ? `${transition.name} → ${transition.to.name}` : transition.name,
            meta: needs.length > 0 ? t('move.needsFields', { fields: needs.join(', ') }) : undefined,
            onSelect: () => { void run(menu.issue, transition); },
          };
        });

  if (connections.isLoading) {
    return <BoardSkeleton label={t('loading')} />;
  }
  if (!ready) {
    return (
      <div className="mx-auto mt-[12vh] flex max-w-sm flex-col items-center px-4 text-center">
        <span className="board-slot grid !h-12 w-12 place-items-center text-text-tertiary" aria-hidden="true">
          <ViewColumnsIcon width={22} height={22} />
        </span>
        <h2 className="board-dialog__title mt-4">{t('setup.title')}</h2>
        <p className="mt-1.5 text-base leading-relaxed text-text-secondary">{jira?.url ? t('setup.noToken', { url: jira.url }) : t('setup.noAddress')}</p>
        <Button variant="primary" size="lg" className="mt-4" onClick={() => void openSettingsAt(Route.SETTINGS_INTEGRATIONS, { settingId: 'jira-connection' })}>
          {t('setup.open')}
        </Button>
      </div>
    );
  }

  // The chosen board's columns are not known yet: its lanes are drawn without names until they are.
  const lanesLoading = typeof jira?.boardId === 'number' && configuration.isLoading;
  const loading = issues.isLoading || lanesLoading;
  // The lane the card in the hand came from takes no drop, so it is not lit as one that would.
  const held = dragging ? all.find(each => each.key === dragging) : undefined;
  const origin = held ? columnOf(columns, held) : null;
  const found = loading ? <span className="board-skel h-[9px] w-20" aria-hidden="true" /> : t('count', { shown: all.length, total });
  // What is true of a well with no card in it: the question found nothing, or the sprint or the board is empty.
  const narrowed = Boolean(ranJql);
  // Only the user's own, with no saved filter beside it: the empty well says it is about them.
  const mineOnly = pages[0]?.onlyMine === true && !jira?.jql;
  const nothing = answered === 'sprint'
    ? t(mineOnly ? 'emptySprintMine' : narrowed ? 'emptySprintFiltered' : 'emptySprint')
    : answered === 'board' ? t(mineOnly ? 'emptyBoardMine' : narrowed ? 'emptyBoardFiltered' : 'emptyBoard') : t('empty');

  const pickSprint = async (sprintId: number) => {
    setPicking(true);
    try {
      await actions.updateView({ sprintId });
    } catch (error) {
      toast.error(messageOf(error));
    } finally {
      setPicking(false);
    }
  };

  return (
    <>
      <BoardToolbar
        jql={jira?.jql ?? null}
        boardId={jira?.boardId ?? null}
        source={source}
        onlyMine={jira?.onlyMine === true}
        queries={jira?.queries ?? []}
        ranJql={ranJql}
        onRefresh={() => void actions.refresh()}
        refreshing={issues.isFetching}
        // The board's own issues are counted in the strip that names where they come from.
        found={source === 'board' ? undefined : found}
        filter={filter}
        onFilter={setFilter}
        matched={words.length > 0 ? t('filter.count', { matched: visible.length, shown: all.length }) : undefined}
      />
      {source === 'board' && (
        <SprintStrip
          answer={pages[0]}
          loading={issues.isLoading}
          found={found}
          sprintId={jira?.sprintId ?? null}
          picking={picking}
          onPick={sprintId => void pickSprint(sprintId)}
        />
      )}
      {loading && <LoadingStatus text={t('loading')} />}
      {workNotice && <p className="mx-4 mb-2.5 text-label text-state-warning-fg">{workNotice}</p>}
      <WorklogDrafts />
      {(issues.error || configuration.error) && (
        <p role="alert" className="board-note mx-4 mb-2.5 px-3 py-2 text-base" data-tone="blocked">
          {messageOf(issues.error ?? configuration.error)}
        </p>
      )}
      <div
        className="board-well mx-4 mb-4 flex min-h-0 flex-1 overflow-x-auto"
        style={{ maxInlineSize: (lanesLoading ? 4 : shown.length) * LANE_MAX }}
        onDragEnd={() => { setDragging(null); setDropTarget(null); }}
        onKeyDown={moveCardFocus}
      >
        {all.length === 0 && !loading && !issues.error && <p className="board-well__note px-6 text-base">{nothing}</p>}
        {all.length > 0 && visible.length === 0 && !loading && (
          <p className="board-well__note px-6 text-base" data-filter-empty="">{t('filter.none', { text: filter.trim() })}</p>
        )}
        {lanesLoading && <LanesSkeleton lanes={4} />}
        {!lanesLoading && shown.map((column, lane) => {
          const cards = placed.get(column.id) ?? [];
          const takes = column.id !== OTHER_COLUMN && column.id !== origin;
          const target = dropTarget === column.id && takes;
          return (
            <section
              key={column.id}
              aria-label={columnName(column)}
              data-board-column={column.id}
              onDragOver={event => allowDrop(event, column)}
              onDragLeave={event => {
                // Leaving for one of the lane's own cards is not leaving the lane.
                if (event.relatedTarget instanceof Node && event.currentTarget.contains(event.relatedTarget)) return;
                setDropTarget(current => (current === column.id ? null : current));
              }}
              onDrop={event => { setDragging(null); void drop(event, column); }}
              data-drop={target ? 'over' : dragging && takes ? 'open' : undefined}
              className="board-column flex min-w-[264px] flex-1 basis-0 flex-col"
            >
              <header className="board-column__head flex h-[38px] shrink-0 items-center gap-2 px-3.5" title={column.id === OTHER_COLUMN ? t('columns.otherHint') : undefined}>
                <span className="board-column__dot shrink-0" data-category={column.category ?? categoryOf(cards)} aria-hidden="true" />
                <h2 className="min-w-0 truncate text-body font-semibold text-text-primary">{columnName(column)}</h2>
                {!loading && <span className="board-column__count shrink-0 text-label">{cards.length}</span>}
              </header>
              <div className="board-column__body min-h-0 flex-1 space-y-2 overflow-y-auto p-2">
                {loading && <LaneSkeleton lane={lane} />}
                {/* Why these issues are in a lane the board does not have, said where they are. */}
                {column.id === OTHER_COLUMN && !loading && <p className="board-lane-note" data-lane-note="">{t('columns.otherHint')}</p>}
                {target && cards.length > 0 && <div className="board-slot" data-slot="drop" aria-hidden="true" />}
                {cards.length === 0 && !loading && (
                  <div className="board-slot" data-slot="empty">
                    {/* An empty lane beside full ones invites a card; in an empty well there is none to bring. */}
                    {all.length > 0
                      ? <p className="board-slot__words">{t('columns.drop')}</p>
                      : <p className="sr-only">{t('columns.empty')}</p>}
                  </div>
                )}
                {cards.map(issue => (
                  <IssueCard
                    key={issue.key}
                    issue={issue}
                    busy={busy.has(issue.key)}
                    work={work[issue.key]}
                    showPullRequest={bitbucketReady}
                    dragging={dragging === issue.key}
                    onDragging={held => setDragging(held ? issue.key : null)}
                    onOpen={() => setDetail(issue)}
                    onMove={anchor => toggleMenu(issue, anchor)}
                  />
                ))}
              </div>
            </section>
          );
        })}
      </div>
      {issues.hasNextPage && (
        <div className="-mt-1.5 px-4 pb-3">
          <Button variant="line" onClick={() => void issues.fetchNextPage()} disabled={issues.isFetchingNextPage}>
            {issues.isFetchingNextPage && <ArrowPathIcon width={12} height={12} className="animate-spin" aria-hidden="true" />}
            {t('loadMore')}
          </Button>
        </div>
      )}
      {menu && (
        <RailMenu
          x={menu.x}
          y={menu.y}
          align="end"
          label={t('move.menu', { key: menu.issue.key })}
          trigger={menuButton}
          items={menuItems}
          onClose={() => setMenu(null)}
        />
      )}
      {detail && jira?.url && (
        <IssueDetail
          issueKey={detail.key}
          summary={detail.fields?.summary}
          jiraUrl={jira.url}
          busy={busy.has(detail.key)}
          onClose={() => setDetail(null)}
          onTransition={transition => void run(detail, transition)}
          bitbucketReady={bitbucketReady}
          onStart={() => { setStarting(detail.key); setDetail(null); }}
          onPullRequest={workingDir => { setPullRequest({ key: detail.key, workingDir }); setDetail(null); }}
        />
      )}
      {starting && <StartWorkDialog issueKey={starting} onClose={() => setStarting(null)} />}
      {pullRequest && <PullRequestDialog workingDir={pullRequest.workingDir} issueKey={pullRequest.key} onClose={() => setPullRequest(null)} />}
    </>
  );
}
