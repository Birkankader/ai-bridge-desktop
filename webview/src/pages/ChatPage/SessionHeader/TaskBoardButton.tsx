import { RectangleGroupIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import { useNativeTasks } from '@/contexts/NativeTasksContext';
import { useSessionContextOrNull } from '@/contexts/SessionContext';
import { toggleBoard, useBoardOpen } from '@/pages/ChatPage/taskBoard/boardState';

/**
 * Shows and hides the task board on the inline end of the chat, the one control of the top bar
 * besides ⋮. Only a chat on the built-in agent has one; a running count says how many of its tasks
 * are still at work, and the icon is coloured while the board is open.
 */
export function TaskBoardButton() {
  const { t } = useTranslation('chat');
  const native = useNativeTasks();
  const currentSessionId = useSessionContextOrNull()?.currentSessionId ?? null;
  const open = useBoardOpen();
  if (!native?.isNative) return null;
  const label = t('taskBoard.title');
  const running = native.runningCount;
  return (
    <button
      type="button"
      onClick={() => toggleBoard(currentSessionId)}
      aria-pressed={open}
      className={`relative p-1 rounded transition-colors hover:bg-surface-hover ${
        open || running > 0 ? 'text-text-link' : 'text-text-secondary hover:text-text-primary'
      }`}
      title={label}
      aria-label={label}
    >
      <RectangleGroupIcon className="w-5 h-5" />
      {running > 0 && (
        <span className="absolute -top-0.5 -end-0.5 min-w-[14px] h-[14px] px-[3px] rounded-full bg-text-link text-text-inverse text-[0.6153rem] font-semibold leading-[14px] text-center">
          {running}
        </span>
      )}
    </button>
  );
}
