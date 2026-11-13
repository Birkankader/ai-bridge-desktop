import { useMemo, useState, type DragEvent } from 'react';
import toast from 'react-hot-toast';
import { RailMenu, type RailMenuEntry } from '@/components/AppShell/RailMenu';
import { useTranslation } from '@/i18n';
import { Route } from '@/router/routes';
import type { JiraIssue, JiraTransition, JiraWork } from '@/shared';
import { openSettingsAt } from '@/utils/openSettingsAt';
import { BoardToolbar } from './BoardToolbar';
import { OTHER_COLUMN, columnOf, columnsOf, placeIssues, requiredFields, transitionsInto, type BoardColumn } from './columns';
import { ISSUE_DRAG_TYPE, IssueCard } from './IssueCard';
import { IssueDetail } from './IssueDetail';
import { PullRequestDialog } from './PullRequestDialog';
import { StartWorkDialog } from './StartWorkDialog';
import { WorklogDrafts } from './WorklogDrafts';
import { issuesOf, useAtlassianConnections, useBoardActions, useBoardConfiguration, useBoardIssues } from './useBoard';

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** The status category a board column's cards share, for the dot beside its name; none when they differ. */
function categoryOf(cards: JiraIssue[]): string | undefined {
  const categories = new Set(cards.map(card => card.fields?.status?.statusCategory?.key));
  return categories.size === 1 ? [...categories][0] : undefined;
}

/** The move menu: where it opens and which transitions it lists (or that they are loading). */
interface MoveMenu {
  issue: JiraIssue;
  x: number;
  y: number;
  transitions: JiraTransition[] | null;
}

/**
 * The board's Issues tab: the issues the board's JQL finds (the user's unresolved issues by default), in
 * the columns of a chosen Jira Software board or by status category. Moving a card runs one of
 * the issue's own Jira transitions; the board then asks Jira again where the issue is.
 */
export function IssuesBoard() {
  const { t } = useTranslation('board');
  const connections = useAtlassianConnections();
  const jira = connections.data?.jira;
  const bitbucket = connections.data?.bitbucket;
  const bitbucketReady = Boolean(bitbucket?.url && bitbucket.hasToken);
  const ready = Boolean(jira?.url && jira.hasToken);
  const issues = useBoardIssues(ready);
  const configuration = useBoardConfiguration(ready ? jira?.boardId ?? null : null);
  const actions = useBoardActions();
  const [busy, setBusy] = useState<Set<string>>(() => new Set());
  const [menu, setMenu] = useState<MoveMenu | null>(null);
  const [detail, setDetail] = useState<JiraIssue | null>(null);
  const [dropTarget, setDropTarget] = useState<string | null>(null);
  const [starting, setStarting] = useState<string | null>(null);
  const [pullRequest, setPullRequest] = useState<{ key: string; workingDir: string } | null>(null);

  const columns = useMemo(() => columnsOf(jira?.boardId ? configuration.data?.configuration : null), [jira?.boardId, configuration.data]);
  const all = useMemo(() => issuesOf(issues.data?.pages), [issues.data]);
  const placed = useMemo(() => placeIssues(columns, all), [columns, all]);
  const shown: BoardColumn[] = useMemo(() => (
    (placed.get(OTHER_COLUMN)?.length ?? 0) > 0 ? [...columns, { id: OTHER_COLUMN, name: null }] : columns
  ), [columns, placed]);
  const pages = issues.data?.pages ?? [];
  const total = pages.length > 0 ? pages[pages.length - 1].search.total : 0;
  const ranJql = pages[0]?.jql;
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

  const openMenu = (issue: JiraIssue, anchor: HTMLElement) => {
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
    return <p className="p-4 text-sm text-text-secondary">{t('loading')}</p>;
  }
  if (!ready) {
    return (
      <div className="mx-auto mt-16 max-w-md space-y-3 px-4 text-center">
          <h2 className="text-base font-semibold text-text-primary">{t('setup.title')}</h2>
          <p className="text-sm text-text-secondary">{jira?.url ? t('setup.noToken', { url: jira.url }) : t('setup.noAddress')}</p>
          <button
            type="button"
            onClick={() => void openSettingsAt(Route.SETTINGS_INTEGRATIONS)}
            className="rounded-md bg-accent-primary px-3 py-1.5 text-sm text-accent-primary-fg hover:bg-accent-primary-hover"
          >
            {t('setup.open')}
          </button>
      </div>
    );
  }

  return (
    <>
      <BoardToolbar jql={jira?.jql ?? null} boardId={jira?.boardId ?? null} ranJql={ranJql} onRefresh={() => void actions.refresh()} refreshing={issues.isFetching} />
      {workNotice && <p className="mx-4 mt-3 text-xs text-state-warning-fg">{workNotice}</p>}
      <WorklogDrafts />
      {(issues.error || configuration.error) && (
        <p role="alert" className="mx-4 mt-3 rounded-xl border border-state-error-border bg-state-error-bg px-3 py-2 text-sm text-state-error-fg">
          {messageOf(issues.error ?? configuration.error)}
        </p>
      )}
      <div className="flex items-center gap-3 px-4 pt-2 text-xs text-text-tertiary">
        {issues.isLoading ? t('loading') : t('count', { shown: all.length, total })}
        {all.length === 0 && !issues.isLoading && !issues.error && <span>{t('empty')}</span>}
      </div>
      <div className="flex min-h-0 flex-1 gap-3 overflow-x-auto px-4 pb-4 pt-2.5">
        {shown.map(column => {
          const cards = placed.get(column.id) ?? [];
          const target = dropTarget === column.id;
          return (
            <section
              key={column.id}
              aria-label={columnName(column)}
              data-board-column={column.id}
              onDragOver={event => allowDrop(event, column)}
              onDragLeave={() => setDropTarget(current => (current === column.id ? null : current))}
              onDrop={event => void drop(event, column)}
              data-drop={target ? '' : undefined}
              className="board-column flex min-w-[272px] max-w-[440px] flex-1 basis-0 flex-col"
            >
              <header className="flex items-center gap-2 px-3 pb-2 pt-2.5" title={column.id === OTHER_COLUMN ? t('columns.otherHint') : undefined}>
                <span className="board-column__dot shrink-0" data-category={column.category ?? categoryOf(cards)} aria-hidden="true" />
                <h2 className="min-w-0 flex-1 truncate text-[13px] font-semibold text-text-primary">{columnName(column)}</h2>
                <span className="board-column__count text-[11px] text-text-secondary">{cards.length}</span>
              </header>
              <div className="min-h-0 flex-1 space-y-2 overflow-y-auto px-2 pb-2">
                {cards.length === 0 && !issues.isLoading && (
                  <p className="board-column__empty px-3 py-5 text-center text-xs">{column.id === OTHER_COLUMN ? t('columns.otherHint') : t('columns.empty')}</p>
                )}
                {cards.map(issue => (
                  <IssueCard
                    key={issue.key}
                    issue={issue}
                    busy={busy.has(issue.key)}
                    work={work[issue.key]}
                    showPullRequest={bitbucketReady}
                    onOpen={() => setDetail(issue)}
                    onMove={anchor => openMenu(issue, anchor)}
                  />
                ))}
              </div>
            </section>
          );
        })}
      </div>
      {issues.hasNextPage && (
        <div className="px-4 pb-3">
          <button
            type="button"
            onClick={() => void issues.fetchNextPage()}
            disabled={issues.isFetchingNextPage}
            className="rounded-md border border-border-default px-3 py-1 text-xs text-text-primary hover:bg-surface-hover disabled:opacity-50"
          >
            {t('loadMore')}
          </button>
        </div>
      )}
      {menu && (
        <RailMenu
          x={menu.x}
          y={menu.y}
          align="end"
          label={t('move.menu', { key: menu.issue.key })}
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
