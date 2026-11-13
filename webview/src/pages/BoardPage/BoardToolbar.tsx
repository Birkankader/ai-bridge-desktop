import { useEffect, useMemo, useState, type FormEvent } from 'react';
import toast from 'react-hot-toast';
import { ArrowPathIcon, MagnifyingGlassIcon } from '@heroicons/react/24/outline';
import { Select, type SelectOption } from '@/components/Select';
import { useTranslation } from '@/i18n';
import { useBoardActions, useBoards } from './useBoard';

const NO_BOARD = '';

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/**
 * The board's question and columns: the JQL the issues are searched with (the user's open issues
 * when none is saved) and the Jira Software board whose columns they are laid out in.
 */
export function BoardToolbar({ jql, boardId, ranJql, onRefresh, refreshing }: {
  jql: string | null; boardId: number | null; ranJql?: string; onRefresh: () => void; refreshing: boolean;
}) {
  const { t } = useTranslation('board');
  const actions = useBoardActions();
  const [draft, setDraft] = useState(jql ?? '');
  const [saving, setSaving] = useState(false);
  useEffect(() => { setDraft(jql ?? ''); }, [jql]);
  const boards = useBoards(true, '');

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

  const save = async (changes: { jql?: string | null; boardId?: number | null }) => {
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

  return (
    <div className="flex flex-wrap items-center gap-3 px-4 pb-1 pt-3">
      <form onSubmit={apply} className="board-query flex min-w-[240px] flex-1 items-center gap-2 px-2.5 py-1">
        <MagnifyingGlassIcon width={14} height={14} className="shrink-0 text-text-tertiary" aria-hidden="true" />
        <label htmlFor="board-jql" className="shrink-0 text-[11px] font-semibold text-text-secondary">{t('query.label')}</label>
        <input
          id="board-jql"
          value={draft}
          onChange={event => setDraft(event.target.value)}
          onBlur={() => apply()}
          placeholder={t('query.placeholder')}
          title={ranJql}
          spellCheck={false}
          disabled={saving}
          className="min-w-0 flex-1 border-0 bg-transparent px-1 py-1 font-mono text-xs text-text-primary outline-none placeholder:text-text-tertiary"
        />
        {jql !== null && (
          <button
            type="button"
            onClick={() => { setDraft(''); void save({ jql: null }); }}
            disabled={saving}
            className="shrink-0 rounded px-2 py-1 text-xs text-text-secondary hover:bg-surface-hover hover:text-text-primary"
          >
            {t('query.reset')}
          </button>
        )}
      </form>
      <div className="flex items-center gap-2">
        <span className="text-xs font-medium text-text-secondary">{t('boardPicker.label')}</span>
        <Select
          value={boardId === null ? NO_BOARD : String(boardId)}
          options={options}
          onChange={value => void save({ boardId: value === NO_BOARD ? null : Number(value) })}
          disabled={saving}
          ariaLabel={t('boardPicker.label')}
          searchPlaceholder={t('boardPicker.search')}
          noMatchLabel={t('boardPicker.noMatch')}
          className="min-w-[180px] rounded-[10px] border border-border-default bg-surface-raised px-2.5 py-1.5 text-xs text-text-primary"
        />
        <button
          type="button"
          onClick={onRefresh}
          disabled={refreshing}
          title={t('refresh')}
          aria-label={t('refresh')}
          className="rounded-md p-1.5 text-text-secondary hover:bg-surface-hover hover:text-text-primary disabled:opacity-50"
        >
          <ArrowPathIcon width={16} height={16} className={refreshing ? 'animate-spin' : undefined} />
        </button>
      </div>
    </div>
  );
}
