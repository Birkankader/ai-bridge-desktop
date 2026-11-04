import type { ComponentType } from 'react';
import {
  ArrowDownOnSquareStackIcon,
  ArrowUpOnSquareStackIcon,
  ClockIcon,
  CommandLineIcon,
  CpuChipIcon,
  FolderIcon,
  GlobeAltIcon,
  QueueListIcon,
  RectangleGroupIcon,
  ServerStackIcon,
} from '@heroicons/react/24/outline';
import { DockItemId } from '@/types/settings';
import { ScheduledMessagesButton } from '../ScheduledMessagesButton';
import { BackgroundTasksButton } from '../BackgroundTasksButton';
import { RuntimeResourcesDockButton } from '../RuntimeResourcesDockButton';
import { McpServersButton } from '../McpServersButton';
import { TerminalDockButton } from '../TerminalDockButton';
import { FilesDockButton } from '../FilesDockButton';
import { GitBranchIcon, GitDockButton } from '../GitDockButton';
import { PreviewDockButton } from '../PreviewDockButton';
import { ExportNativeChatButton, ImportNativeChatButton } from '../NativeChatTransferButtons';
import { TaskBoardDockButton } from '../TaskBoardDockButton';

/**
 * One entry per item that can live in the header dock or the ⋮ overflow menu.
 *
 * Deliberately shallow: it names the icon, the label, and the component that
 * renders the dock icon — it does NOT hold the click behaviour. Actions live in
 * {@link useDockItemActions} because a plain object cannot call hooks, and each
 * item needs live state (a badge count). Keeping state inside the item's own
 * component is also what lets an item hide itself (`return null`) without the
 * dock knowing why.
 */
export interface DockItemDef {
  id: DockItemId;
  /**
   * i18n key in the `chat` namespace, or `ns:key` for another preloaded one.
   * Reuses each feature's existing label.
   */
  labelKey: string;
  /** Shown in the ⋮ menu row and in the dock editor. */
  icon: ComponentType<{ className?: string }>;
  /**
   * Renders the dock icon. Owns its own hooks, its own live status, and the
   * decision to render nothing when the feature has nothing to show.
   */
  DockView: ComponentType;
}

/**
 * Declaration order doubles as the fallback order: an item missing from a saved
 * layout is appended to `hidden` in this sequence (see normalizeDockLayout), so a
 * newly shipped item lands in the ⋮ menu rather than nowhere.
 */
export const DOCK_ITEMS: readonly DockItemDef[] = [
  {
    id: DockItemId.BACKGROUND_TASKS,
    labelKey: 'sessionHeader.backgroundTasks.title',
    icon: QueueListIcon,
    DockView: BackgroundTasksButton,
  },
  {
    id: DockItemId.SCHEDULED_MESSAGES,
    labelKey: 'scheduledMessages.title',
    icon: ClockIcon,
    DockView: ScheduledMessagesButton,
  },
  {
    id: DockItemId.RUNTIME_RESOURCES,
    labelKey: 'aibridge:runtime.title',
    icon: CpuChipIcon,
    DockView: RuntimeResourcesDockButton,
  },
  {
    id: DockItemId.MCP_SERVERS,
    labelKey: 'commandPalette:customize.mcpServers',
    icon: ServerStackIcon,
    DockView: McpServersButton,
  },
  {
    id: DockItemId.TERMINAL,
    labelKey: 'terminal.title',
    icon: CommandLineIcon,
    DockView: TerminalDockButton,
  },
  {
    id: DockItemId.FILES,
    labelKey: 'files.title',
    icon: FolderIcon,
    DockView: FilesDockButton,
  },
  {
    id: DockItemId.GIT,
    labelKey: 'git.title',
    icon: GitBranchIcon,
    DockView: GitDockButton,
  },
  {
    id: DockItemId.PREVIEW,
    labelKey: 'preview.title',
    icon: GlobeAltIcon,
    DockView: PreviewDockButton,
  },
  {
    id: DockItemId.EXPORT_NATIVE_CHAT,
    labelKey: 'nativeTransfer.export',
    icon: ArrowDownOnSquareStackIcon,
    DockView: ExportNativeChatButton,
  },
  {
    id: DockItemId.IMPORT_NATIVE_CHAT,
    labelKey: 'nativeTransfer.import',
    icon: ArrowUpOnSquareStackIcon,
    DockView: ImportNativeChatButton,
  },
  {
    id: DockItemId.TASK_BOARD,
    labelKey: 'taskBoard.title',
    icon: RectangleGroupIcon,
    DockView: TaskBoardDockButton,
  },
];

const BY_ID = new Map(DOCK_ITEMS.map((item) => [item.id, item]));

/** Look up an item definition. Returns undefined for an id this build removed. */
export function getDockItem(id: DockItemId): DockItemDef | undefined {
  return BY_ID.get(id);
}
