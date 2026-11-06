import type { ChildSessionRow } from '@/shared';
import { useTranslation } from '@/i18n';
import { AgentMark } from '@/components/Identity';
import { RAIL_STATUS_DOT, type RailSessionStatus } from './RailSessionRow';

/** The ends worth a word beside the title. A child that finished as asked needs none. */
const STATUS_WORDS: ReadonlySet<string> = new Set(['failed', 'cancelled', 'interrupted', 'budget_exhausted', 'uncertain']);

interface Props {
  row: ChildSessionRow;
  current: boolean;
  status: RailSessionStatus;
  tabStop: boolean;
  onFocusRow: () => void;
  onOpen: () => void;
}

/** One child chat under its parent. It is the parent's work: no rename or delete of its own. */
export function RailChildRow({ row, current, status, tabStop, onFocusRow, onOpen }: Props) {
  const { t } = useTranslation('shell');
  const word = status === 'waiting'
    ? t('rail.waiting')
    : status === 'running'
      ? t('rail.running')
      : STATUS_WORDS.has(row.status) ? t(`rail.childStatus.${row.status}`) : null;
  return (
    <li>
      <button
        type="button"
        onClick={onOpen}
        aria-current={current ? 'page' : undefined}
        title={row.kind === 'native' && row.agent ? `${row.title} · ${row.agent}` : row.title}
        data-rail-session={row.id}
        data-rail-child
        tabIndex={tabStop ? 0 : -1}
        onFocus={onFocusRow}
        className={`flex h-[30px] w-full items-center gap-2 rounded-[8px] px-2.5 text-start text-[1rem] focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus ${current ? 'bg-surface-pressed font-medium text-text-primary' : 'text-text-secondary hover:bg-surface-hover hover:text-text-primary'}`}
      >
        {status && <span aria-hidden="true" className={`h-[8px] w-[8px] shrink-0 rounded-full ${RAIL_STATUS_DOT[status]}`} />}
        {/* The user's agent that runs it; a child of the general agent keeps the plain row. The
            mark is decoration: the agent's name is in the tooltip. */}
        {row.kind === 'native' && row.agent && <AgentMark name={row.agent} />}
        <span className="min-w-0 flex-1 truncate">{row.title}</span>
        {word && (
          <span className={`max-w-[45%] shrink-0 truncate text-[0.923rem] font-normal ${status === 'waiting' ? 'text-state-warning-fg' : 'text-text-tertiary'}`}>
            {word}
          </span>
        )}
      </button>
    </li>
  );
}
