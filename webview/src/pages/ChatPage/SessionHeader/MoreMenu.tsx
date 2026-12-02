import { useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import {
  ArrowDownOnSquareStackIcon,
  ArrowDownTrayIcon,
  ArrowsPointingInIcon,
  ArrowUpOnSquareStackIcon,
  ChartBarIcon,
  ClockIcon,
  BookmarkSquareIcon,
  CodeBracketIcon,
  CommandLineIcon,
  CpuChipIcon,
  DocumentPlusIcon,
  EllipsisVerticalIcon,
  FolderIcon,
  GlobeAltIcon,
  MagnifyingGlassIcon,
  PencilSquareIcon,
} from '@heroicons/react/24/outline';
import { RailMenu, type RailMenuEntry } from '@/components/AppShell/RailMenu';
import {
  ConversationToolsHost,
  requestConversationTool,
  useConversationTools,
} from '@/components/ConversationTools/ConversationToolsHost';
import { OPEN_RUNTIME_RESOURCES_EVENT, RuntimeResourcesButton } from '@/components/RuntimeResources';
import { useRuntimeLabels } from '@/components/RuntimeResources/labels';
import { useSessionContextOrNull } from '@/contexts/SessionContext';
import { useTranslation } from '@/i18n';
import { shortcutLabel } from '@/shortcuts/registry';
import { togglePanel, usePanelOpen } from '../panels/panelState';
import { requestChatExport } from '../exportChat';
import { requestNativeChatExport, requestNativeChatImport } from './nativeChatTransfer';

const ICON = 'h-4 w-4';

/** The branch glyph: the icon set has none, and the review's project headers draw the same one. */
function GitBranchIcon() {
  return (
    <svg className={ICON} viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.25" aria-hidden="true">
      <circle cx="5" cy="4" r="1.6" />
      <circle cx="5" cy="12" r="1.6" />
      <circle cx="11" cy="6" r="1.6" />
      <path d="M5 5.6v4.8M11 7.6c0 2-2 2.4-6 3" />
    </svg>
  );
}

/**
 * The rows of the ⋮ menu, in three groups: the bottom panels (each a switch, checked while open),
 * what can be done with this chat, and the app's resources. What the rail's user menu already
 * holds (Settings, MCP servers, scheduled messages, background tasks) is not repeated here, and
 * the task board has its own button beside ⋮.
 */
export function useMoreMenuItems(): RailMenuEntry[] {
  const { t } = useTranslation('chat');
  const { t: ta } = useTranslation('aibridge');
  const currentSessionId = useSessionContextOrNull()?.currentSessionId ?? null;
  const tools = useConversationTools();
  const runtime = useRuntimeLabels();
  const open = {
    changes: usePanelOpen('changes'),
    canvas: usePanelOpen('canvas'),
    notes: usePanelOpen('notes'),
    terminal: usePanelOpen('terminal'),
    files: usePanelOpen('files'),
    git: usePanelOpen('git'),
    preview: usePanelOpen('preview'),
  };

  const panel = (id: keyof typeof open, label: string, icon: ReactNode, meta?: string): RailMenuEntry => ({
    id: `panel-${id}`,
    label,
    icon,
    meta,
    checked: open[id],
    onSelect: () => togglePanel(id),
  });

  const items: RailMenuEntry[] = [
    panel('changes', t('changes.title'), <DocumentPlusIcon className={ICON} />),
    panel('canvas', t('canvas.title'), <PencilSquareIcon className={ICON} />),
    panel('notes', t('notes.title'), <BookmarkSquareIcon className={ICON} />),
    panel('terminal', t('terminal.title'), <CommandLineIcon className={ICON} />, shortcutLabel('toggle-terminal')),
    panel('files', t('files.title'), <FolderIcon className={ICON} />),
    panel('git', t('git.title'), <GitBranchIcon />),
    panel('preview', t('preview.title'), <GlobeAltIcon className={ICON} />),
    { id: 'separator-chat', separator: true },
    {
      id: 'search',
      label: ta('conversationTools.title'),
      icon: <MagnifyingGlassIcon className={ICON} />,
      onSelect: () => requestConversationTool('search'),
    },
  ];
  if (tools.native) {
    items.push(
      {
        id: 'checkpoints',
        label: t('checkpoints.title'),
        icon: <ClockIcon className={ICON} />,
        disabled: !tools.rewind,
        onSelect: () => requestConversationTool('checkpoints'),
      },
      {
        id: 'compaction',
        label: t('compaction.title'),
        icon: <ArrowsPointingInIcon className={ICON} />,
        disabled: !tools.compaction,
        onSelect: () => requestConversationTool('compaction'),
      },
      {
        // One turn as an ordered list of requests, tool calls and tokens (doc 144).
        id: 'turns',
        label: t('turnInspector.title'),
        icon: <ChartBarIcon className={ICON} />,
        onSelect: () => requestConversationTool('turns'),
      },
      {
        // The original records: complete, out of the reading flow (readability brief).
        id: 'records',
        label: t('native.records'),
        icon: <CodeBracketIcon className={ICON} />,
        onSelect: () => requestConversationTool('records'),
      },
    );
  }
  items.push({
    id: 'export-markdown',
    label: t('exportChat.action'),
    icon: <ArrowDownTrayIcon className={ICON} />,
    // A chat with no id yet has nothing to save.
    disabled: !currentSessionId,
    onSelect: requestChatExport,
  });
  // Only a chat of the built-in agent has a journal to save, and it needs an id.
  if (tools.native && currentSessionId) {
    items.push({
      id: 'export-native',
      label: t('nativeTransfer.export'),
      icon: <ArrowDownOnSquareStackIcon className={ICON} />,
      onSelect: requestNativeChatExport,
    });
  }
  items.push(
    {
      id: 'import-native',
      label: t('nativeTransfer.import'),
      icon: <ArrowUpOnSquareStackIcon className={ICON} />,
      onSelect: requestNativeChatImport,
    },
    { id: 'separator-app', separator: true },
    {
      id: 'resources',
      label: runtime.title,
      icon: <CpuChipIcon className={ICON} />,
      onSelect: () => window.dispatchEvent(new CustomEvent(OPEN_RUNTIME_RESOURCES_EVENT)),
    },
  );
  return items;
}

/**
 * The ⋮ button at the end of the top bar and its menu. A plain menu: a row runs what it names and
 * closes the menu; nothing is dragged, pinned or hidden from here.
 *
 * It also mounts, once, what its rows open and what must outlive the menu: the conversation
 * dialogs and the resources drawer.
 */
export function MoreMenu() {
  const { t } = useTranslation('chat');
  const trigger = useRef<HTMLButtonElement>(null);
  const [at, setAt] = useState<{ x: number; y: number; align: 'start' | 'end' } | null>(null);
  const items = useMoreMenuItems();
  const title = t('sessionHeader.more');

  // Hung from the button's inline end, so it opens back over the bar (mirrored in right-to-left).
  const show = () => {
    const button = trigger.current;
    if (!button) return;
    const box = button.getBoundingClientRect();
    const rtl = getComputedStyle(button).direction === 'rtl';
    setAt({ x: rtl ? box.left : box.right, y: box.bottom + 4, align: rtl ? 'start' : 'end' });
  };
  // The arrows open it too, as on any menu button. Enter and Space are the click.
  const onKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') return;
    event.preventDefault();
    if (!at) show();
  };

  return (
    <>
      <button
        ref={trigger}
        type="button"
        data-no-window-drag
        onClick={() => (at ? setAt(null) : show())}
        onKeyDown={onKeyDown}
        aria-haspopup="menu"
        aria-expanded={at !== null}
        title={title}
        aria-label={title}
        className="p-1 rounded text-text-secondary hover:text-text-primary hover:bg-surface-hover"
      >
        <EllipsisVerticalIcon className="w-5 h-5" />
      </button>
      {at && (
        <RailMenu
          x={at.x}
          y={at.y}
          align={at.align}
          label={title}
          items={items}
          trigger={trigger}
          onClose={() => setAt(null)}
        />
      )}
      <ConversationToolsHost />
      <RuntimeResourcesButton hiddenTrigger />
    </>
  );
}
