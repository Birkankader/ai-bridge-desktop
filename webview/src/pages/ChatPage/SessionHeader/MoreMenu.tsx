import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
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
import { togglePanel, usePanelDock, usePanelOpen } from '../panels/panelState';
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
 * The rows of the ⋮ menu. `chat`: what can be done with this chat, how it is saved and read back,
 * and what shows how it runs, each group under a caption. `panels`: the chat's panels, each a
 * switch, checked while open. They are apart because the menu draws the panels only while they are
 * docked at the foot, where nothing else in sight lists them; the command palette offers them
 * always. What the rail's user menu holds is not repeated here, and the subtasks have a button of
 * their own beside ⋮.
 */
export function useMoreMenuItems(): { chat: RailMenuEntry[]; panels: RailMenuEntry[] } {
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

  const panel = (id: keyof typeof open, label: string, icon: ReactNode, keywords: string, meta?: string): RailMenuEntry => ({
    id: `panel-${id}`,
    label,
    icon,
    keywords,
    meta,
    checked: open[id],
    onSelect: () => togglePanel(id),
  });

  const chat: RailMenuEntry[] = [
    { id: 'caption-chat', caption: t('sessionHeader.thisChat') },
    {
      id: 'search',
      label: ta('conversationTools.title'),
      icon: <MagnifyingGlassIcon className={ICON} />,
      keywords: 'search find bookmark history ara bul yer imi geçmiş',
      onSelect: () => requestConversationTool('search'),
    },
  ];
  if (tools.native) {
    chat.push(
      {
        id: 'checkpoints',
        label: t('checkpoints.menu'),
        icon: <ClockIcon className={ICON} />,
        keywords: 'undo rewind restore checkpoint files geri al geri dön eski hâl dosya kontrol noktası',
        disabled: !tools.rewind,
        onSelect: () => requestConversationTool('checkpoints'),
      },
      {
        id: 'compaction',
        label: t('compaction.title'),
        icon: <ArrowsPointingInIcon className={ICON} />,
        keywords: 'compact summary context full özet sıkıştır bağlam doldu',
        disabled: !tools.compaction,
        onSelect: () => requestConversationTool('compaction'),
      },
    );
  }
  chat.push(
    { id: 'separator-transfer', separator: true },
    { id: 'caption-transfer', caption: t('sessionHeader.transfer') },
    {
      id: 'export-markdown',
      label: t('exportChat.action'),
      icon: <ArrowDownTrayIcon className={ICON} />,
      keywords: 'export save download markdown md share kaydet indir dışa aktar paylaş',
      // A chat with no id yet has nothing to save.
      disabled: !currentSessionId,
      onSelect: requestChatExport,
    },
  );
  // Only a chat of the built-in agent has a journal to save, and it needs an id.
  if (tools.native && currentSessionId) {
    chat.push({
      id: 'export-native',
      label: t('nativeTransfer.export'),
      icon: <ArrowDownOnSquareStackIcon className={ICON} />,
      keywords: 'export move backup another computer dışa aktar taşı yedek başka bilgisayar',
      onSelect: requestNativeChatExport,
    });
  }
  chat.push(
    {
      id: 'import-native',
      label: t('nativeTransfer.import'),
      icon: <ArrowUpOnSquareStackIcon className={ICON} />,
      keywords: 'import open file içe aktar yükle dosyadan aç',
      onSelect: requestNativeChatImport,
    },
    { id: 'separator-diagnostics', separator: true },
    { id: 'caption-diagnostics', caption: t('sessionHeader.diagnostics') },
    {
      id: 'resources',
      label: runtime.title,
      icon: <CpuChipIcon className={ICON} />,
      keywords: 'memory cpu processes resources tasks queue waiting bellek işlem süreç kaynak görev sırada bekleyen',
      onSelect: () => window.dispatchEvent(new CustomEvent(OPEN_RUNTIME_RESOURCES_EVENT)),
    },
  );
  if (tools.native) {
    chat.push(
      {
        // One turn as an ordered list of requests, tool calls and tokens (doc 144).
        id: 'turns',
        label: t('turnInspector.title'),
        icon: <ChartBarIcon className={ICON} />,
        keywords: 'turn inspector tokens requests tool calls cost tur denetçisi adım istek araç çağrısı maliyet',
        onSelect: () => requestConversationTool('turns'),
      },
      {
        // The original records: complete, out of the reading flow (readability brief).
        id: 'records',
        label: t('native.records'),
        icon: <CodeBracketIcon className={ICON} />,
        keywords: 'events records journal json raw log olay kayıt ham',
        onSelect: () => requestConversationTool('records'),
      },
    );
  }
  const panels: RailMenuEntry[] = [
    { id: 'separator-panels', separator: true },
    { id: 'caption-panels', caption: t('panels.tabs') },
    panel('changes', t('changes.title'), <DocumentPlusIcon className={ICON} />, 'changes diff review files değişiklik fark inceleme dosyalar'),
    panel('canvas', t('canvas.title'), <PencilSquareIcon className={ICON} />, 'canvas document draft belge doküman taslak tuval'),
    panel('notes', t('notes.title'), <BookmarkSquareIcon className={ICON} />, 'notes note not notlar'),
    panel('terminal', t('terminal.title'), <CommandLineIcon className={ICON} />, 'terminal console shell command line uçbirim konsol komut satırı', shortcutLabel('toggle-terminal')),
    panel('files', t('files.title'), <FolderIcon className={ICON} />, 'files folder tree explorer dosya klasör ağaç proje'),
    panel('git', t('git.title'), <GitBranchIcon />, 'git commit push branch stage pull request dal'),
    panel('preview', t('preview.title'), <GlobeAltIcon className={ICON} />, 'browser preview web page site localhost tarayıcı önizleme sayfa'),
  ];
  return { chat, panels };
}

let offered: readonly RailMenuEntry[] = [];
/**
 * What the ⋮ menu of the chat on screen offers now and its panels, wherever they are docked, for
 * the command palette: the shell draws it, outside the chat page whose agent decides these rows.
 * Empty while no chat is on screen.
 */
export const chatMenuItems = (): readonly RailMenuEntry[] => offered;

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
  const { chat, panels } = useMoreMenuItems();
  const atFoot = usePanelDock() === 'bottom';
  const title = t('sessionHeader.more');
  useEffect(() => {
    offered = [...chat, ...panels];
    return () => { offered = []; };
  });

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
          items={atFoot ? [...chat, ...panels] : chat}
          trigger={trigger}
          onClose={() => setAt(null)}
        />
      )}
      <ConversationToolsHost />
      <RuntimeResourcesButton hiddenTrigger />
    </>
  );
}
