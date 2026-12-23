import { useEffect, useMemo, useRef, useState } from 'react';
import { flushSync } from 'react-dom';
import { useLocation } from 'react-router-dom';
import toast from 'react-hot-toast';
import { useCommandPaletteRegistry } from '@/commandPalette/CommandPaletteProvider';
import { Dialog, topLayerDepth } from '@/components/Dialog';
import { useBridgeContextOrNull } from '@/contexts/BridgeContext';
import { useSessionContext } from '@/contexts/SessionContext';
import { useStartTeamChat } from '@/hooks/useStartTeamChat';
import { useTranslation } from '@/i18n';
import { MessageType, type NativeTeamTemplate, type NativeTeamTemplateList } from '@/shared';
import { requestChatExport } from '@/pages/ChatPage/exportChat';
import { togglePanel } from '@/pages/ChatPage/panels/panelState';
import { toggleBoard } from '@/pages/ChatPage/taskBoard/boardState';
import { useNativeTasks } from '@/contexts/NativeTasksContext';
import { Route, pathToRoute } from '@/router';
import { shortcutLabel, type ShortcutId } from '@/shortcuts/registry';
import { PanelSectionId } from '@/types/commandPalette';
import { openSettingsAt } from '@/utils/openSettingsAt';
import { openTeams } from '@/utils/openTeams';
import { openBoard } from '@/utils/openBoard';
import { openGuide } from '@/utils/openGuide';
import { openOffice } from '@/utils/openOffice';
import { hasVoiceControl, openVoiceControl } from '@/pages/VoiceControlPage/openVoiceControl';
import { openBugReport } from '@/components/BugReport/bugReport';
import { isRemotePage } from '@/config/environment';
import { useAppUpdateOrNull } from '@/contexts/AppUpdateContext';
import { openWhatsNew, useWhatsNew } from '@/components/WhatsNew/whatsNewStore';
import { TOGGLE_COMMAND_PALETTE_EVENT } from '../railState';
import { filterPalette, type Searchable } from './fuzzy';

/** A long list says nothing a query would not say better, and every row costs a render per key. */
const MAX_ROWS = 50;
/** Chats listed before anything is typed; the rest are found by their title. */
const CHATS_WITHOUT_QUERY = 10;

interface PaletteItem extends Searchable {
  id: string;
  group: string;
  shortcut?: ShortcutId;
  run: () => void;
}

/** The items, built from what the app can already do. Nothing here is an action of its own. */
function usePaletteItems(): PaletteItem[] {
  const { t } = useTranslation(['shell', 'settings', 'chat', 'aibridge', 'teams', 'office', 'voice']);
  const { keyboardRegistry, sections } = useCommandPaletteRegistry();
  const { sessions, switchSession, currentSessionId, availableModes, inputMode, setInputMode } = useSessionContext();
  // Only a chat on the built-in agent has a task board.
  const hasBoard = useNativeTasks()?.isNative ?? false;
  const hasWhatsNew = useWhatsNew(useAppUpdateOrNull()?.currentVersion ?? null) !== null;
  const route = pathToRoute(useLocation().pathname);
  const onChat = route === Route.NEW_SESSION || route === Route.SESSION;
  // The teams are read when the palette opens (its body exists only while open); a team is one entry each.
  const send = useBridgeContextOrNull()?.send;
  const [teams, setTeams] = useState<NativeTeamTemplate[]>([]);
  const { block: startBlock, start: startTeamChat } = useStartTeamChat();
  useEffect(() => {
    if (!send) return;
    let current = true;
    send<NativeTeamTemplateList>(MessageType.GET_NATIVE_TEAM_TEMPLATES, {})
      .then(answer => { if (current) setTeams(answer.templates); })
      .catch(() => { /* The entries are a shortcut to the Teams page, which shows the error. */ });
    return () => { current = false; };
  }, [send]);

  return useMemo(() => {
    const actions = t('shell:palette.groupActions');
    const list: PaletteItem[] = [
      { id: 'new-chat', group: actions, label: t('shell:palette.newChat'), shortcut: 'new-chat', run: () => keyboardRegistry.run('new-chat') },
      { id: 'new-window', group: actions, label: t('shell:palette.newWindow'), shortcut: 'new-window', run: () => keyboardRegistry.run('new-tab') },
      { id: 'search-chats', group: actions, label: t('shell:palette.searchChats'), shortcut: 'search-chats', run: () => keyboardRegistry.run('search-sessions') },
      { id: 'toggle-rail', group: actions, label: t('shell:palette.toggleRail'), shortcut: 'toggle-rail', run: () => keyboardRegistry.run('toggle-sidebar') },
      // Teams are global: the page opens with no project, so the entry is always there.
      { id: 'teams', group: actions, label: t('shell:palette.teams'), keywords: 'team teams ekip takım', run: () => openTeams() },
      { id: 'agents', group: actions, label: t('shell:palette.agents'), keywords: 'agent agents ajan ajanlar subagent alt ajan', run: () => openTeams({ tab: 'agents' }) },
      { id: 'new-agent', group: actions, label: t('shell:palette.newAgent'), keywords: 'agent new create make ajan yeni oluştur yap', run: () => openTeams({ tab: 'agents', newAgent: true }) },
      { id: 'skills', group: actions, label: t('shell:palette.skills'), keywords: 'skill skills beceri beceriler yetenek SKILL.md', run: () => openTeams({ tab: 'skills' }) },
      { id: 'new-skill', group: actions, label: t('shell:palette.newSkill'), keywords: 'skill new create make beceri yetenek yeni oluştur yap SKILL.md', run: () => openTeams({ tab: 'skills', newSkill: true }) },
      { id: 'board', group: actions, label: t('shell:palette.board'), keywords: 'jira board issues kanban pano iş işlerim', run: () => openBoard() },
      { id: 'guide', group: actions, label: t('shell:palette.guide'), keywords: 'guide help tutorial how to getting started rehber yardım kılavuz nasıl başlangıç', run: () => openGuide() },
      { id: 'office', group: actions, label: t('office:palette'), keywords: 'room desk leaderboard token ofis oda masa sıralama', run: () => openOffice() },
    ];
    // Outlook on the computer sends a report, so a paired device has no form to open.
    if (!isRemotePage()) {
      list.push({ id: 'report-bug', group: actions, label: t('shell:palette.reportBug'), keywords: 'bug report issue problem error mail outlook hata bildir böcek sorun posta', run: () => openBugReport() });
    }
    // It uses the computer the app runs on, in front of whoever sits there.
    if (hasVoiceControl()) {
      list.push({ id: 'voice-control', group: actions, label: t('voice:palette'), keywords: 'voice control talk speak microphone computer use ses sesli kontrol konuş mikrofon bilgisayar', run: () => openVoiceControl() });
    }
    // Only while the running version has notes to show: an entry that opens nothing is worse than none.
    if (hasWhatsNew) {
      list.push({ id: 'whats-new', group: actions, label: t('shell:palette.whatsNew'), keywords: 'whats new release notes changes changelog yenilikler sürüm notları değişiklikler', run: () => openWhatsNew() });
    }
    for (const team of teams) {
      list.push({
        id: `team-${team.id}`,
        group: actions,
        label: t('shell:palette.startWithTeam', { name: team.name }),
        keywords: 'team teams ekip takım',
        // A refusal says why instead of leaving a silent entry; the card on the Teams page says the same.
        run: () => (startBlock
          ? toast.error(t(startBlock === 'noProject' ? 'teams:card.startNoProject' : 'teams:card.startNotBuiltIn'))
          : startTeamChat(team)),
      });
    }

    const settings = t('shell:palette.groupSettings');
    for (const [id, page, key] of [
      // The settings pages in the order of the settings catalog. Listed here rather than read
      // from it: the catalog brings every settings row with it, and Settings loads on demand.
      ['model', Route.SETTINGS_MODEL, 'nav.model'],
      ['tools', Route.SETTINGS_TOOLS, 'nav.tools'],
      ['chat', Route.SETTINGS_CHAT, 'nav.chat'],
      ['permissions', Route.SETTINGS_PERMISSIONS, 'nav.permissions'],
      ['commands', Route.SETTINGS_COMMANDS, 'nav.commands'],
      ['memory', Route.SETTINGS_MEMORY, 'nav.memory'],
      ['plugins', Route.SETTINGS_PLUGINS, 'nav.plugins'],
      ['mcp', Route.SETTINGS_MCP, 'nav.mcp'],
      ['shortcuts', Route.SETTINGS_SHORTCUTS, 'nav.shortcuts'],
      ['appearance', Route.SETTINGS_APPEARANCE, 'nav.appearance'],
      ['editor', Route.SETTINGS_EDITOR, 'nav.editor'],
      ['integrations', Route.SETTINGS_INTEGRATIONS, 'nav.integrations'],
      ['usage', Route.SETTINGS_USAGE, 'nav.usage'],
      ['voice', Route.SETTINGS_VOICE, 'nav.voice'],
      ['system', Route.SETTINGS_SYSTEM, 'nav.system'],
      ['about', Route.SETTINGS_ABOUT, 'nav.about'],
    ] as const) {
      list.push({ id: `settings-${id}`, group: settings, label: t(`settings:${key}`), run: () => openSettingsAt(page) });
    }

    // These answer to the chat page, which is not mounted on a settings page.
    if (onChat) {
      const panels = t('shell:palette.groupPanels');
      list.push(
        { id: 'panel-changes', group: panels, label: t('chat:changes.title'), run: () => togglePanel('changes') },
        { id: 'panel-terminal', group: panels, label: t('chat:terminal.title'), shortcut: 'toggle-terminal', run: () => togglePanel('terminal') },
        { id: 'panel-files', group: panels, label: t('chat:files.title'), run: () => togglePanel('files') },
        { id: 'panel-git', group: panels, label: t('chat:git.title'), run: () => togglePanel('git') },
        { id: 'panel-preview', group: panels, label: t('chat:preview.title'), run: () => togglePanel('preview') },
      );
      if (hasBoard) {
        list.push({ id: 'panel-task-board', group: panels, label: t('chat:taskBoard.title'), shortcut: 'toggle-task-board', run: () => toggleBoard(currentSessionId) });
      }
      if (currentSessionId) {
        list.push({ id: 'export-chat', group: actions, label: t('chat:exportChat.action'), run: requestChatExport });
      }
      const modes = t('shell:palette.groupModes');
      for (const mode of availableModes) {
        if (mode === inputMode) continue;
        list.push({ id: `mode-${mode}`, group: modes, label: t(`aibridge:modes.${mode}.label`), run: () => setInputMode(mode) });
      }
      const commands = t('shell:palette.groupCommands');
      for (const item of sections.find(section => section.id === PanelSectionId.CustomCommands)?.items ?? []) {
        if (item.disabled || !('action' in item)) continue;
        list.push({
          id: `command-${item.id}`,
          group: commands,
          label: item.label,
          keywords: 'description' in item ? item.description : undefined,
          run: () => void item.action(),
        });
      }
    }

    const chats = t('shell:palette.groupChats');
    sessions.filter(session => session.id !== currentSessionId).forEach((session, index) => {
      list.push({
        id: `chat-${session.id}`,
        group: chats,
        label: session.title,
        searchOnly: index >= CHATS_WITHOUT_QUERY,
        run: () => switchSession(session.id),
      });
    });
    return list;
  }, [t, keyboardRegistry, sections, sessions, switchSession, currentSessionId, availableModes, inputMode, setInputMode, onChat, hasBoard, hasWhatsNew, teams, startBlock, startTeamChat]);
}

function PaletteBody({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation('shell');
  const { reloadCommands } = useCommandPaletteRegistry();
  const { hasMoreSessions, loadAllSessions } = useSessionContext();
  const items = usePaletteItems();
  const [query, setQuery] = useState('');
  const [active, setActive] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const askedForAll = useRef(false);

  const rows = useMemo(() => filterPalette(items, query).slice(0, MAX_ROWS), [items, query]);
  const current = Math.min(active, Math.max(rows.length - 1, 0));

  // The user may have added a command since the composer last read the list.
  useEffect(() => {
    void reloadCommands?.();
  }, [reloadCommands]);

  // A chat further down than the rail has paged is still a chat to find.
  useEffect(() => {
    if (!query.trim() || !hasMoreSessions || askedForAll.current) return;
    askedForAll.current = true;
    void loadAllSessions();
  }, [query, hasMoreSessions, loadAllSessions]);

  useEffect(() => {
    list.current?.querySelector('[aria-selected="true"]')?.scrollIntoView?.({ block: 'nearest' });
  }, [current, rows]);

  // Closed before it runs, so whatever the action focuses keeps the focus the dialog would hand back.
  const choose = (item: PaletteItem) => {
    flushSync(onClose);
    item.run();
  };

  const onKeyDown = (event: React.KeyboardEvent) => {
    if (event.nativeEvent.isComposing) return;
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      if (rows.length) setActive((current + (event.key === 'ArrowDown' ? 1 : -1) + rows.length) % rows.length);
    } else if (event.key === 'Enter') {
      event.preventDefault();
      if (rows[current]) choose(rows[current]);
    }
  };

  return (
    <Dialog label={t('palette.title')} onClose={onClose} initialFocus={input} className="flex w-full max-w-xl flex-col self-start overflow-hidden rounded-lg border border-border-default bg-surface-raised shadow-lg">
      <input
        ref={input}
        role="combobox"
        aria-expanded="true"
        aria-controls="shell-palette-list"
        aria-activedescendant={rows[current] ? `shell-palette-${rows[current].id}` : undefined}
        aria-label={t('palette.placeholder')}
        placeholder={t('palette.placeholder')}
        value={query}
        onChange={(event) => {
          setQuery(event.target.value);
          setActive(0);
        }}
        onKeyDown={onKeyDown}
        className="shrink-0 border-b border-border-subtle bg-transparent px-3 py-2 text-body text-text-primary outline-none placeholder:text-text-secondary"
      />
      <div ref={list} id="shell-palette-list" role="listbox" aria-label={t('palette.title')} className="max-h-96 overflow-auto py-1">
        {rows.length === 0 && <p role="status" className="px-3 py-2 text-label text-text-secondary">{t('palette.empty')}</p>}
        {rows.map((item, index) => (
          <div
            key={item.id}
            id={`shell-palette-${item.id}`}
            role="option"
            aria-selected={index === current}
            onMouseMove={() => setActive(index)}
            // The list never takes the keyboard from the input.
            onMouseDown={event => event.preventDefault()}
            onClick={() => choose(item)}
            className={`flex cursor-pointer items-center gap-2 px-3 py-1 text-label ${index === current ? 'bg-surface-hover' : ''}`}
          >
            <span className="min-w-0 flex-1 truncate text-text-primary">{item.label}</span>
            {item.shortcut && <kbd className="shrink-0 font-mono text-caption text-text-tertiary">{shortcutLabel(item.shortcut)}</kbd>}
            <span className="shrink-0 text-caption text-text-tertiary">{item.group}</span>
          </div>
        ))}
      </div>
    </Dialog>
  );
}

/**
 * The app shell's command palette: Ctrl+K, type, Enter. Distinct from the composer's `/` panel, which
 * `commandPalette/` is named for. The body exists only while open, so a closed palette costs nothing.
 */
export function ShellPalette() {
  const [open, setOpen] = useState(false);

  useEffect(() => {
    const onToggle = () => {
      // Its own key closes it; another dialog keeps the keyboard it already has.
      setOpen(current => !current && topLayerDepth() === 0);
    };
    window.addEventListener(TOGGLE_COMMAND_PALETTE_EVENT, onToggle);
    return () => window.removeEventListener(TOGGLE_COMMAND_PALETTE_EVENT, onToggle);
  }, []);

  return open ? <PaletteBody onClose={() => setOpen(false)} /> : null;
}
