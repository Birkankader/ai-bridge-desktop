import { useEffect, useMemo, useRef, useState, type FormEvent, type KeyboardEvent, type ReactNode } from 'react';
import toast from 'react-hot-toast';
import { ArrowPathIcon, FunnelIcon, MagnifyingGlassIcon, UserIcon, ViewColumnsIcon, XMarkIcon } from '@heroicons/react/24/outline';
import { Select, type SelectOption } from '@/components/Select';
import { useTranslation } from '@/i18n';
import type { JiraIssueSource, JiraSavedQuery } from '@/shared';
import { useSlashToFocus } from './boardFilter';
import { SavedQueries } from './SavedQueries';
import { useBoardActions, useBoards } from './useBoard';
import { Button, ICON_BUTTON_CLASS } from '@/components/Button';

const NO_BOARD = '';
const SOURCES: JiraIssueSource[] = ['query', 'board'];
const SOURCE_ICON = { query: MagnifyingGlassIcon, board: ViewColumnsIcon } as const;

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/**
 * The board's question and where its answer comes from: the JQL (with the saved queries in its
 * own frame), the choice between what the JQL finds and the chosen board's own issues, and the
 * Jira Software board, which gives the columns and, as the source, the issues too. With the board
 * as the source the JQL only narrows the board's issues and may be empty, and a switch narrows
 * them to the user's own. Beside them the quick filter narrows the cards already on screen, asks
 * Jira nothing and is saved nowhere; `/` goes to it and Escape empties it.
 */
export function BoardToolbar({ jql, boardId, source, onlyMine, queries, ranJql, onRefresh, refreshing, found, filter, onFilter, matched }: {
  jql: string | null; boardId: number | null;
  /** Where the issues come from now. */
  source: JiraIssueSource;
  /** Whether the board's issues are only the user's own (saved; used in the `board` source). */
  onlyMine: boolean;
  queries: JiraSavedQuery[];
  ranJql?: string; onRefresh: () => void; refreshing: boolean;
  /** What the question found ("8 of 20 issues"), shown at the end of the field it was asked in. */
  found?: ReactNode;
  /** The quick filter's text, and what to do when the user changes it. */
  filter: string;
  onFilter: (text: string) => void;
  /** How many cards the quick filter keeps ("3 of 8"), while it has text. */
  matched?: ReactNode;
}) {
  const { t } = useTranslation('board');
  const actions = useBoardActions();
  const [draft, setDraft] = useState(jql ?? '');
  const [saving, setSaving] = useState(false);
  useEffect(() => { setDraft(jql ?? ''); }, [jql]);
  const boards = useBoards(true, '');
  const filterField = useRef<HTMLInputElement>(null);
  useSlashToFocus(filterField);
  const ofBoard = source === 'board';

  const options = useMemo<SelectOption[]>(() => {
    const list: SelectOption[] = [{ value: NO_BOARD, label: t('boardPicker.none'), italic: true }];
    for (const board of boards.data?.boards?.values ?? []) {
      const project = board.location?.projectKey;
      list.push({ value: String(board.id), label: project ? `${board.name} · ${project}` : board.name });
    }
    // A saved board the list does not hold (another page, or no longer visible) is still named.
    if (boardId !== null && !list.some(option => option.value === String(boardId))) {
      list.push({ value: String(boardId), label: `#${boardId}` });
    }
    return list;
  }, [boards.data, boardId, t]);

  const save = async (changes: Parameters<typeof actions.updateView>[0]) => {
    setSaving(true);
    try {
      await actions.updateView(changes);
    } catch (error) {
      toast.error(messageOf(error));
    } finally {
      setSaving(false);
    }
  };
  const apply = (event?: FormEvent) => {
    event?.preventDefault();
    const next = draft.trim();
    if (next === (jql ?? '')) return;
    void save({ jql: next || null });
  };

  const pickSource = (next: JiraIssueSource) => {
    if (saving || next === source || (next === 'board' && boardId === null)) return;
    void save({ issueSource: next });
  };
  // A radio group: the arrows go to the other side and choose it when it can be chosen.
  const onSourceKey = (event: KeyboardEvent<HTMLDivElement>) => {
    if (!['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown'].includes(event.key)) return;
    event.preventDefault();
    const other: JiraIssueSource = (event.target as HTMLElement).dataset.boardSource === 'query' ? 'board' : 'query';
    event.currentTarget.querySelector<HTMLElement>(`[data-board-source="${other}"]`)?.focus();
    pickSource(other);
  };

  const Glyph = ofBoard ? FunnelIcon : MagnifyingGlassIcon;
  const pickerLabel = t(ofBoard ? 'boardPicker.board' : 'boardPicker.label');

  return (
    <div className="flex flex-wrap items-center gap-2 px-4 pb-2.5 pt-3" data-board-toolbar="">
      <form onSubmit={apply} className="board-query board-query--field flex h-[34px] min-w-[min(100%,300px)] flex-1 basis-[520px] items-center gap-2 pe-1 ps-2.5" data-board-source={source}>
        <Glyph width={14} height={14} className="shrink-0 text-text-tertiary" aria-hidden="true" />
        <label htmlFor="board-jql" className="board-query__label">{t('query.label')}</label>
        <input
          id="board-jql"
          value={draft}
          onChange={event => setDraft(event.target.value)}
          onBlur={() => apply()}
          placeholder={t(ofBoard ? 'query.filterPlaceholder' : 'query.placeholder')}
          title={ranJql}
          spellCheck={false}
          disabled={saving}
          className="h-full min-w-0 flex-1 border-0 bg-transparent px-0.5 font-mono text-label text-text-primary outline-none placeholder:font-sans placeholder:text-text-tertiary"
        />
        {jql !== null && (
          <Button variant="quiet" size="sm" className="board-query__reset"
            onClick={() => { setDraft(''); void save({ jql: null }); }}
            disabled={saving}
          >
            {t(ofBoard ? 'query.clearFilter' : 'query.reset')}
          </Button>
        )}
        <SavedQueries queries={queries} jql={jql} draft={draft} onChoose={query => void save({ jql: query.jql })} />
        {found && <span className="board-query__count" data-board-found="">{found}</span>}
      </form>
      <div className="flex flex-wrap items-center gap-x-2 gap-y-2">
        <div className="board-query flex h-[34px] w-[220px] min-w-[150px] items-center gap-1.5 pe-1 ps-2.5" data-board-filter="" title={t('filter.hint')}>
          <input
            ref={filterField}
            value={filter}
            onChange={event => onFilter(event.target.value)}
            onKeyDown={event => {
              if (event.key === 'Escape' && filter) { event.preventDefault(); onFilter(''); }
            }}
            aria-label={t('filter.label')}
            placeholder={t('filter.placeholder')}
            spellCheck={false}
            className="h-full min-w-0 flex-1 border-0 bg-transparent px-0.5 text-label text-text-primary outline-none placeholder:text-text-tertiary"
          />
          {filter
            ? (
              <>
                {matched && <span className="board-query__count" data-board-matched="">{matched}</span>}
                <button type="button" onClick={() => { onFilter(''); filterField.current?.focus(); }} aria-label={t('filter.clear')} title={t('filter.clear')} className={`${ICON_BUTTON_CLASS} !h-6 !w-6 !rounded-md`}>
                  <XMarkIcon width={14} height={14} aria-hidden="true" />
                </button>
              </>
            )
            : <kbd className="board-query__label" aria-hidden="true">/</kbd>}
        </div>
        <div role="radiogroup" aria-label={t('source.label')} className="board-seg" onKeyDown={onSourceKey}>
          {SOURCES.map(each => {
            const Mark = SOURCE_ICON[each];
            const off = each === 'board' && boardId === null;
            return (
              <button
                key={each}
                type="button"
                role="radio"
                aria-checked={source === each}
                // Not `disabled`: the side can still be reached and says why it cannot be chosen.
                aria-disabled={off || undefined}
                tabIndex={source === each ? 0 : -1}
                data-board-source={each}
                title={off ? t('source.needsBoard') : t(`source.${each}Hint`)}
                onClick={() => pickSource(each)}
              >
                <Mark width={14} height={14} aria-hidden="true" />
                {t(`source.${each}`)}
              </button>
            );
          })}
        </div>
        {ofBoard && (
          <button
            type="button"
            aria-pressed={onlyMine}
            onClick={() => void save({ onlyMine: !onlyMine })}
            disabled={saving}
            title={t(onlyMine ? 'mine.onHint' : 'mine.offHint')}
            className="board-mine"
            data-board-mine=""
          >
            <UserIcon width={14} height={14} aria-hidden="true" />
            {t('mine.label')}
          </button>
        )}
        <div className="flex items-center gap-1.5">
          <span className="ps-1 text-label text-text-secondary">{pickerLabel}</span>
          <Select
            value={boardId === null ? NO_BOARD : String(boardId)}
            options={options}
            onChange={value => void save({ boardId: value === NO_BOARD ? null : Number(value) })}
            disabled={saving}
            ariaLabel={pickerLabel}
            searchPlaceholder={t('boardPicker.search')}
            noMatchLabel={t('boardPicker.noMatch')}
            className="board-query h-[34px] min-w-[160px] px-2.5 text-label text-text-primary"
          />
          <button
            type="button"
            onClick={onRefresh}
            disabled={refreshing}
            title={t('refresh')}
            aria-label={t('refresh')}
            className={`${ICON_BUTTON_CLASS} !h-[34px] !w-[34px] !rounded-[10px]`}
          >
            <ArrowPathIcon width={16} height={16} className={refreshing ? 'animate-spin' : undefined} />
          </button>
        </div>
      </div>
    </div>
  );
}
