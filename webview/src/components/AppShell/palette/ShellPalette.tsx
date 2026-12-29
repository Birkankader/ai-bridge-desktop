import { useEffect, useMemo, useRef, useState } from 'react';
import { flushSync } from 'react-dom';
import { useLocation, useNavigate } from 'react-router-dom';
import toast from 'react-hot-toast';
import { useCommandPaletteRegistry } from '@/commandPalette/CommandPaletteProvider';
import { Dialog, topLayerDepth } from '@/components/Dialog';
import { useBridgeContextOrNull } from '@/contexts/BridgeContext';
import { useSessionContext } from '@/contexts/SessionContext';
import { useNativeTasks } from '@/contexts/NativeTasksContext';
import { useScheduledMessagesOrNull } from '@/contexts/ScheduledMessagesContext';
import { useWorkflowStateOrNull } from '@/contexts/WorkflowStateContext';
import { useStartTeamChat } from '@/hooks/useStartTeamChat';
import { useTranslation } from '@/i18n';
import { SUPPORTED_LOCALES } from '@/i18n/languageMap';
import { useEveryLanguage } from '@/i18n/useEveryLanguage';
import { HARNESS_LABELS, MessageType, type NativeTeamTemplate, type NativeTeamTemplateList } from '@/shared';
import { chatMenuItems } from '@/pages/ChatPage/SessionHeader/MoreMenu';
import { toggleBoard } from '@/pages/ChatPage/taskBoard/boardState';
import { availableCategories, categoryById } from '@/pages/SettingsPage/categories';
import { Route, pathToRoute, routeToPath, withWorkingDir } from '@/router';
import { shortcutLabel } from '@/shortcuts/registry';
import { PanelSectionId } from '@/types/commandPalette';
import { openSettingsAt } from '@/utils/openSettingsAt';
import { openTeams } from '@/utils/openTeams';
import { openBoard } from '@/utils/openBoard';
import { openGuide } from '@/utils/openGuide';
import { openOffice } from '@/utils/openOffice';
import { hasVoiceControl, openVoiceControl } from '@/pages/VoiceControlPage/openVoiceControl';
import { useMail } from '@/pages/MailPage/useMail';
import { openBugReport } from '@/components/BugReport/bugReport';
import { askWhereWeLeftOff } from '@/pages/ChatPage/assist/WhereWeLeftOff';
import { isRemotePage } from '@/config/environment';
import { useAppUpdateOrNull } from '@/contexts/AppUpdateContext';
import { openWhatsNew, useWhatsNew } from '@/components/WhatsNew/whatsNewStore';
import { OPEN_FOLDER_EVENT, TOGGLE_COMMAND_PALETTE_EVENT } from '../railState';
import { filterPalette, type Searchable } from './fuzzy';

/** A long answer says nothing a longer query would not say better, and every row costs a render per key. */
const MAX_ROWS = 50;
/** Chats listed before anything is typed; the rest are found by their title. */
const CHATS_WITHOUT_QUERY = 10;

interface PaletteItem extends Searchable {
  id: string;
  /** What kind of thing it is, or where it is: said at the end of its row. */
  group: string;
  /** Its key, as it is bound now. */
  shortcut?: string;
  run: () => void;
}

type SettingsCatalog = typeof import('@/pages/SettingsPage/catalog');

/**
 * Every single setting, found by the words the settings search finds it by. Settings loads on
 * demand, so its rows join the palette a moment after it opens.
 */
function useSettingItems(): PaletteItem[] {
  const { t } = useTranslation('settings');
  const everyLanguage = useEveryLanguage();
  const [catalog, setCatalog] = useState<SettingsCatalog | null>(null);
  useEffect(() => {
    let current = true;
    import('@/pages/SettingsPage/catalog')
      .then(module => { if (current) setCatalog(module); })
      .catch(() => { /* The settings pages are listed without it. */ });
    return () => { current = false; };
  }, []);
  return useMemo(() => (catalog?.availableEntries() ?? []).map(entry => {
    const page = categoryById(entry.category);
    const found = catalog!.searchTextOf(entry, t);
    return {
      id: `setting-${entry.id}`,
      // Two agents have a "Default model": the heading says whose it is.
      group: [t('layout.title'), t(page.label), entry.agent && HARNESS_LABELS[entry.agent]].filter(Boolean).join(' › '),
      label: found.label[0],
      otherNames: found.label.slice(1),
      keywords: found.keywords,
      description: found.rest,
      searchOnly: true,
      run: () => openSettingsAt(page.route, { agent: entry.agent, settingId: entry.id }),
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `t` reads the texts of the languages that have just loaded
  }), [catalog, t, everyLanguage]);
}

/** The items, built from what the app can already do. Nothing here is an action of its own. */
function usePaletteItems(): PaletteItem[] {
  const { t } = useTranslation(['shell', 'settings', 'chat', 'aibridge', 'teams', 'office', 'voice', 'mail']);
  const { keyboardRegistry, sections } = useCommandPaletteRegistry();
  const { sessions, switchSession, currentSessionId, availableModes, inputMode, setInputMode } = useSessionContext();
  // Only a chat on the built-in agent has a task board.
  const hasBoard = useNativeTasks()?.isNative ?? false;
  const openScheduled = useScheduledMessagesOrNull()?.openPanel;
  const openTasks = useWorkflowStateOrNull()?.openPanel;
  const hasWhatsNew = useWhatsNew(useAppUpdateOrNull()?.currentVersion ?? null) !== null;
  const navigate = useNavigate();
  const route = pathToRoute(useLocation().pathname);
  const onChat = route === Route.NEW_SESSION || route === Route.SESSION;
  // Read once: nothing in the chat changes its menu while the palette has the keyboard.
  const [chatMenu] = useState(chatMenuItems);
  const settingItems = useSettingItems();
  const hasMail = useMail().view?.supported ?? false;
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
    // In the language on screen, and found by its name in the others too.
    const named = (key: string, values: Record<string, string> = {}) => ({ label: t(key, values), otherNames: SUPPORTED_LOCALES.map(lng => t(key, { ...values, lng })) });
    const actions = t('shell:palette.groupActions');
    const pages = t('shell:palette.groupPages');
    const list: PaletteItem[] = [
      { id: 'new-chat', group: actions, ...named('shell:palette.newChat'), keywords: 'conversation start sohbet başlat', shortcut: shortcutLabel('new-chat'), run: () => keyboardRegistry.run('new-chat') },
      { id: 'new-window', group: actions, ...named('shell:palette.newWindow'), keywords: 'tab sekme', shortcut: shortcutLabel('new-window'), run: () => keyboardRegistry.run('new-tab') },
      { id: 'open-folder', group: actions, ...named('shell:rail.openFolder'), keywords: 'project folder directory proje klasör dizin ekle add', run: () => window.dispatchEvent(new CustomEvent(OPEN_FOLDER_EVENT)) },
      { id: 'search-chats', group: actions, ...named('shell:palette.searchChats'), keywords: 'history old geçmiş eski', shortcut: shortcutLabel('search-chats'), run: () => keyboardRegistry.run('search-sessions') },
      { id: 'toggle-rail', group: actions, ...named('shell:palette.toggleRail'), keywords: 'sidebar rail menu menü', shortcut: shortcutLabel('toggle-rail'), run: () => keyboardRegistry.run('toggle-sidebar') },
      { id: 'settings', group: pages, ...named('shell:rail.settings'), keywords: 'preferences options tercihler seçenekler', shortcut: shortcutLabel('open-settings'), run: () => openSettingsAt(Route.SETTINGS_MODEL) },
      // These open with no project, so the entries are always there.
      { id: 'teams', group: pages, ...named('shell:palette.teams'), keywords: 'team teams ekip takım', run: () => openTeams() },
      { id: 'agents', group: pages, ...named('shell:palette.agents'), keywords: 'agent agents ajan ajanlar subagent alt ajan', run: () => openTeams({ tab: 'agents' }) },
      { id: 'new-agent', group: actions, ...named('shell:palette.newAgent'), keywords: 'agent new create make ajan yeni oluştur yap', run: () => openTeams({ tab: 'agents', newAgent: true }) },
      { id: 'skills', group: pages, ...named('shell:palette.skills'), keywords: 'skill skills beceri beceriler yetenek SKILL.md', run: () => openTeams({ tab: 'skills' }) },
      { id: 'new-skill', group: actions, ...named('shell:palette.newSkill'), keywords: 'skill new create make beceri yetenek yeni oluştur yap SKILL.md', run: () => openTeams({ tab: 'skills', newSkill: true }) },
      { id: 'board', group: pages, ...named('shell:rail.board'), keywords: 'jira board issues kanban sprint worklog bitbucket pull request pr review inceleme pano iş işlerim', run: () => openBoard() },
      { id: 'changelog', group: pages, ...named('shell:palette.changelog'), keywords: 'changelog release notes confluence version what changed değişiklik günlüğü sürüm notları yayın geliştirme', run: () => openBoard('changelog') },
      { id: 'scheduled-tasks', group: pages, ...named('shell:rail.scheduledTasks'), keywords: 'schedule repeat timer cron daily zamanla tekrar otomatik her gün', run: () => navigate(withWorkingDir(routeToPath(Route.SCHEDULED_TASKS))) },
      { id: 'guide', group: pages, ...named('shell:palette.guide'), keywords: 'guide help tutorial how to getting started rehber yardım kılavuz nasıl başlangıç', run: () => openGuide() },
      { id: 'office', group: pages, ...named('office:palette'), keywords: 'room desk leaderboard token ofis oda masa sıralama', run: () => openOffice() },
    ];
    // Outlook on the computer sends a report, so a paired device has no form to open.
    if (!isRemotePage()) {
      list.push({ id: 'report-bug', group: actions, ...named('shell:palette.reportBug'), keywords: 'bug report issue problem error mail outlook hata bildir böcek sorun posta', run: () => openBugReport() });
    }
    // Mail is read from classic Outlook, which only Windows has.
    if (hasMail) {
      list.push({ id: 'mail', group: pages, ...named('mail:palette'), keywords: 'mail email inbox outlook answer reply summary posta eposta e-posta gelen kutusu özet cevap yanıt', run: () => navigate(withWorkingDir(routeToPath(Route.MAIL))) });
    }
    // It uses the computer the app runs on, in front of whoever sits there.
    if (hasVoiceControl()) {
      list.push({ id: 'voice-control', group: actions, ...named('voice:palette'), keywords: 'voice control talk speak microphone computer use ses sesli kontrol konuş mikrofon bilgisayar', run: () => openVoiceControl() });
    }
    // Only while the running version has notes to show: an entry that opens nothing is worse than none.
    if (hasWhatsNew) {
      list.push({ id: 'whats-new', group: actions, ...named('shell:palette.whatsNew'), keywords: 'whats new release notes changes changelog yenilikler sürüm notları değişiklikler', run: () => openWhatsNew() });
    }
    for (const team of teams) {
      list.push({
        id: `team-${team.id}`,
        group: actions,
        ...named('shell:palette.startWithTeam', { name: team.name }),
        keywords: 'team teams ekip takım',
        // A refusal says why instead of leaving a silent entry; the card on the Teams page says the same.
        run: () => (startBlock
          ? toast.error(t(startBlock === 'noProject' ? 'teams:card.startNoProject' : 'teams:card.startNotBuiltIn'))
          : startTeamChat(team)),
      });
    }

    const settings = t('shell:palette.groupSettings');
    for (const page of availableCategories()) {
      list.push({ id: `settings-${page.id}`, group: settings, ...named(`settings:${page.label}`), keywords: page.formerNames, run: () => openSettingsAt(page.route) });
    }

    // These answer to the chat page, which is not mounted on a settings page.
    if (onChat) {
      const chat = t('shell:palette.groupChat');
      for (const entry of chatMenu) {
        if (!('onSelect' in entry) || entry.disabled) continue;
        list.push({ id: `menu-${entry.id}`, group: entry.checked === undefined ? chat : t('shell:palette.groupPanels'), label: entry.label, keywords: entry.keywords, shortcut: entry.meta, run: entry.onSelect });
      }
      if (hasBoard && currentSessionId) {
        list.push({ id: 'where-we-left-off', group: chat, ...named('chat:leftOff.title'), keywords: 'summary summarize recap özet özetle sohbeti özetle', run: askWhereWeLeftOff });
      }
      if (hasBoard) {
        list.push({ id: 'panel-task-board', group: chat, ...named('chat:taskBoard.title'), keywords: 'task board görev panosu background tasks arka plan görevleri', shortcut: shortcutLabel('toggle-task-board'), run: () => toggleBoard(currentSessionId) });
      }
      if (openScheduled) list.push({ id: 'scheduled-messages', group: chat, ...named('shell:rail.scheduled'), run: openScheduled });
      // A built-in chat has them on its board.
      if (!hasBoard && openTasks) list.push({ id: 'background-tasks', group: chat, ...named('shell:rail.backgroundTasks'), run: () => openTasks() });
      const modes = t('shell:palette.groupModes');
      for (const mode of availableModes) {
        if (mode === inputMode) continue;
        list.push({ id: `mode-${mode}`, group: modes, ...named(`aibridge:modes.${mode}.label`), run: () => setInputMode(mode) });
      }
      const commands = t('shell:palette.groupCommands');
      for (const item of sections.find(section => section.id === PanelSectionId.CustomCommands)?.items ?? []) {
        if (item.disabled || !('action' in item)) continue;
        list.push({
          id: `command-${item.id}`,
          group: commands,
          label: item.label,
          description: 'description' in item ? item.description : undefined,
          run: () => void item.action(),
        });
      }
    }
    // A page of one box has the box's name: one row of the two is enough, found by the words of both.
    const listed = new Map(list.map(item => [item.label, item]));
    for (const setting of settingItems) {
      const twin = listed.get(setting.label);
      if (!twin) {
        list.push(setting);
        continue;
      }
      twin.keywords = `${twin.keywords ?? ''} ${setting.keywords ?? ''}`;
      twin.description = `${twin.description ?? ''} ${setting.description ?? ''}`;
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
  }, [t, keyboardRegistry, sections, sessions, switchSession, currentSessionId, availableModes, inputMode, setInputMode, onChat, chatMenu, hasBoard, openScheduled, openTasks, hasWhatsNew, hasMail, navigate, settingItems, teams, startBlock, startTeamChat]);
}

/**
 * The list before anything is typed: whole, since it bounds itself, with the chats used last under the
 * actions and pages. A query keeps the order of the items, where a chat comes after everything of its name.
 */
function untyped(items: readonly PaletteItem[]): PaletteItem[] {
  const isChat = (item: PaletteItem) => item.id.startsWith('chat-');
  const others = items.filter(item => !isChat(item));
  const settings = others.findIndex(item => item.id.startsWith('settings-'));
  const at = settings === -1 ? others.length : settings;
  return [...others.slice(0, at), ...items.filter(isChat), ...others.slice(at)];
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

  const { rows, close } = useMemo(() => {
    const found = filterPalette(items, query);
    return { rows: query.trim() ? found.items.slice(0, MAX_ROWS) : untyped(found.items), close: found.close };
  }, [items, query]);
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
      {/* Always there, so a screen reader hears it when it comes; not in the list, which holds only its options. */}
      <p role="status" className={close || rows.length === 0 ? 'm-0 shrink-0 px-3 pt-2 text-label text-text-secondary' : 'sr-only'}>
        {rows.length === 0 ? t('palette.empty') : close && t('palette.close')}
      </p>
      <div ref={list} id="shell-palette-list" role="listbox" aria-label={t('palette.title')} className="max-h-96 overflow-auto py-1">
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
            {item.shortcut && <kbd className="shrink-0 font-mono text-caption text-text-tertiary">{item.shortcut}</kbd>}
            <span className="max-w-[50%] shrink-0 truncate text-caption text-text-tertiary">{item.group}</span>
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
