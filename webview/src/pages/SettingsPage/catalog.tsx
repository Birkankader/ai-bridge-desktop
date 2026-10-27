import type { ComponentType } from 'react';
import type { TFunction } from 'i18next';
import { Route } from '@/router';
import { isBrowser, isJetBrains, isMac } from '@/config/environment';
import { APP_NAME } from '@/config/app';
import { PERMISSION_SPECS } from '@/permissions';
import { McpModal } from '@/components/McpModal';
import { HarnessRow } from './Model/HarnessRow';
import { DefaultModelRow } from './Model/DefaultModelRow';
import { SyncModelRow } from './Model/SyncModelRow';
import { TextOnlyModelsRow } from './Model/TextOnlyModelsRow';
import { HarnessStatusSection } from './Harnesses';
import { ResponseLanguageRow } from './Chat/ResponseLanguageRow';
import { SendKeyRow } from './Chat/SendKeyRow';
import { AutoResumeRow } from './Chat/AutoResumeRow';
import { FileCheckpointingRow } from './Chat/FileCheckpointingRow';
import { RespectGitignoreRow } from './Chat/RespectGitignoreRow';
import { FileSuggestionRow } from './Chat/FileSuggestionRow';
import { ComputerUseRow } from './Chat/ComputerUseRow';
import { WebToolsRow } from './Chat/WebToolsRow';
import { ChatPaginationRow } from './Chat/ChatPaginationRow';
import { DefaultModeRow } from './Permissions/DefaultModeRow';
import { DisableBypassRow } from './Permissions/DisableBypassRow';
import { HostModeRow } from './Editor/HostModeRow';
import { OpenFilesWithRow } from './Editor/OpenFilesWithRow';
import { TerminalAppRow } from './Editor/TerminalAppRow';
import { AttachEditorContextRow } from './Editor/AttachEditorContextRow';
import { FocusInputRow } from './Editor/FocusInputRow';
import { DiffAutoOpenRow } from './Editor/DiffAutoOpenRow';
import { DiffSurfaceRow } from './Editor/DiffSurfaceRow';
import { DiffPresentationRow } from './Editor/DiffPresentationRow';
import { UiLanguageRow } from './Appearance/UiLanguageRow';
import { ThemeRow } from './Appearance/ThemeRow';
import { DensityRow } from './Appearance/DensityRow';
import { FontSizeRow } from './Appearance/FontSizeRow';
import { LineSpacingRow } from './Appearance/LineSpacingRow';
import { SoftWrapRow } from './Appearance/SoftWrapRow';
import { UserMessageColorRow } from './Appearance/UserMessageColorRow';
import { MessageNavigatorRow } from './Appearance/MessageNavigatorRow';
import { NavigatorColorRow } from './Appearance/NavigatorColorRow';
import { AutoScrollRow } from './Appearance/AutoScrollRow';
import { UiDirectionRow } from './Appearance/UiDirectionRow';
import { OpenSettingsRow } from './Appearance/OpenSettingsRow';
import { BrowserPermissionRows } from './Notifications/BrowserPermissionRows';
import { NotificationSoundRow } from './Notifications/NotificationSoundRow';
import { ClaudeConfigDirRow } from './ClaudeCode/ClaudeConfigDirRow';
import { CliVersionRow } from './ClaudeCode/CliVersionRow';
import { CliPathRow } from './ClaudeCode/CliPathRow';
import { NodePathRow } from './ClaudeCode/NodePathRow';
import { UserEnvironment } from './UserEnvironment';
import { LowResourceRow } from './Advanced/LowResourceRow';
import { DebugModeRow } from './Advanced/DebugModeRow';
import { LogLevelRow } from './Advanced/LogLevelRow';
import { DevToolsRow } from './Advanced/DevToolsRow';
import { VersionInfoSection } from './About/VersionInfoSection';
import { AboutAppSection } from './About/AboutAppSection';
import { PrivacySection } from './About/PrivacySection';

/**
 * Every settings page and every setting on it, in the order they are shown.
 *
 * The pages render from this list and search reads the same list, so a setting
 * that is on screen can always be found: there is no second, hand-kept index
 * to forget. Adding a setting means a row component plus one entry here.
 */

export type CategoryId =
  | 'model' | 'chat' | 'permissions' | 'editor' | 'appearance'
  | 'mcp' | 'notifications' | 'claudeCode' | 'advanced' | 'about';

export interface SettingsCategory {
  id: CategoryId;
  route: Route;
  /** Its name, `nav.<id>` in the settings namespace. */
  label: string;
  /** The page edits values per scope, so it shows the All projects / This project tabs. */
  scoped: boolean;
  /** Left out where it means nothing (browser notifications inside an IDE). */
  available?: () => boolean;
}

export interface SettingEntry {
  /** Stable id; the row's frame carries it as `data-setting-id`. */
  id: string;
  category: CategoryId;
  /** i18n key of the box the row sits in. Rows without one share the page's first box. */
  group?: string;
  /** i18n key of its label, as the row shows it (`ns:key` outside the settings namespace). */
  label?: string;
  /** A label shown as is: an identifier the user types, such as `CLAUDE_CONFIG_DIR`. */
  literalLabel?: string;
  /** i18n key of its description, so search also matches what it does. */
  description?: string;
  /** Other words people use for it, English and Turkish, and the key it is stored under. */
  keywords: string;
  /**
   * A row is one `SettingRow` and shows up in search results as itself, ready to
   * change. A panel brings its own boxes and is opened on its page instead.
   */
  kind: 'row' | 'panel';
  component: ComponentType;
  available?: () => boolean;
}

export const SETTINGS_CATEGORIES: SettingsCategory[] = [
  { id: 'model', route: Route.SETTINGS_MODEL, label: 'nav.model', scoped: true },
  { id: 'chat', route: Route.SETTINGS_CHAT, label: 'nav.chat', scoped: true },
  { id: 'permissions', route: Route.SETTINGS_PERMISSIONS, label: 'nav.permissions', scoped: true },
  { id: 'editor', route: Route.SETTINGS_EDITOR, label: 'nav.editor', scoped: true },
  { id: 'appearance', route: Route.SETTINGS_APPEARANCE, label: 'nav.appearance', scoped: true },
  { id: 'mcp', route: Route.SETTINGS_MCP, label: 'nav.mcp', scoped: false },
  { id: 'notifications', route: Route.SETTINGS_NOTIFICATIONS, label: 'nav.notifications', scoped: false, available: isBrowser },
  { id: 'claudeCode', route: Route.SETTINGS_CLAUDE_CODE, label: 'nav.claudeCode', scoped: true },
  { id: 'advanced', route: Route.SETTINGS_ADVANCED, label: 'nav.advanced', scoped: true },
  { id: 'about', route: Route.SETTINGS_ABOUT, label: 'nav.about', scoped: false },
];

function McpServersPanel() {
  return <McpModal embedded onClose={() => {}} />;
}

export const SETTINGS_ENTRIES: SettingEntry[] = [
  // Model
  { id: 'harness', category: 'model', kind: 'row', component: HarnessRow,
    label: 'cli.harness.label', description: 'cli.harness.description',
    keywords: 'agent ajan opencode deepseek acp harness' },
  { id: 'default-model', category: 'model', kind: 'row', component: DefaultModelRow,
    label: 'cli.model.label', description: 'cli.model.description',
    keywords: 'model varsayılan opus sonnet haiku fable /model' },
  { id: 'sync-model', category: 'model', kind: 'row', component: SyncModelRow,
    label: 'cli.model.syncToDefault.label', description: 'cli.model.syncToDefault.description',
    keywords: 'model eşitle senkron /model syncModelToDefault' },
  { id: 'text-only-models', category: 'model', kind: 'row', component: TextOnlyModelsRow,
    label: 'general.textOnlyModels.label', description: 'general.textOnlyModels.description',
    keywords: 'görsel resim image vision metin textOnlyModels' },
  { id: 'harness-status', category: 'model', kind: 'panel', component: HarnessStatusSection,
    label: 'harnesses.title', description: 'harnesses.description',
    keywords: 'agent ajan opencode deepseek kur install güncelle update sürüm version' },

  // Chat
  { id: 'response-language', category: 'chat', kind: 'row', component: ResponseLanguageRow,
    label: 'general.language.label', description: 'general.language.description',
    keywords: 'dil yanıt cevap response language' },
  { id: 'send-key', category: 'chat', kind: 'row', component: SendKeyRow,
    label: 'general.useCtrlEnterToSend.label', description: 'general.useCtrlEnterToSend.description',
    keywords: 'enter gönder send ctrl cmd klavye keyboard kısayol shortcut useCtrlEnterToSend' },
  { id: 'auto-resume', category: 'chat', kind: 'row', component: AutoResumeRow,
    label: 'general.autoResumeOnLimit.label', description: 'general.autoResumeOnLimit.description',
    keywords: 'limit otomatik devam auto resume kota retry autoResumeOnLimit' },
  { id: 'file-checkpointing', category: 'chat', kind: 'row', component: FileCheckpointingRow,
    label: 'general.fileCheckpointing.label', description: 'general.fileCheckpointing.description',
    keywords: 'checkpoint rewind geri al kontrol noktası fileCheckpointingEnabled' },
  { id: 'respect-gitignore', category: 'chat', kind: 'row', component: RespectGitignoreRow,
    label: 'general.respectGitignore.label', description: 'general.respectGitignore.description',
    keywords: 'gitignore git yoksay ignore dosya file respectGitignore' },
  { id: 'file-suggestion', category: 'chat', kind: 'row', component: FileSuggestionRow,
    literalLabel: 'fileSuggestion', description: 'general.fileSuggestion.description',
    keywords: '@ dosya önerisi file suggestion picker seçici komut command' },
  { id: 'computer-use', category: 'chat', kind: 'row', component: ComputerUseRow,
    label: 'general.computerUse.label', description: 'general.computerUse.description',
    keywords: 'computer use bilgisayar ekran screen' },
  { id: 'web-tools', category: 'chat', kind: 'row', component: WebToolsRow,
    label: 'general.webTools.label', description: 'general.webTools.description',
    keywords: 'web search fetch arama internet' },
  { id: 'chat-pagination', category: 'chat', kind: 'row', component: ChatPaginationRow,
    label: 'general.chatPagination.label', description: 'general.chatPagination.description',
    keywords: 'sayfalama pagination eski mesajlar older messages geçmiş history' },

  // Permissions
  { id: 'default-mode', category: 'permissions', kind: 'row', component: DefaultModeRow,
    label: 'permissions.defaultMode.label', description: 'permissions.defaultMode.description',
    keywords: 'izin onay mod mode plan auto accept edits defaultMode' },
  { id: 'disable-bypass', category: 'permissions', kind: 'row', component: DisableBypassRow,
    label: 'permissions.bypassMode.label', description: 'permissions.bypassMode.description',
    keywords: 'bypass atla izin güvenlik security disableBypassPermissionsMode' },

  // Editor
  { id: 'host-mode', category: 'editor', kind: 'row', component: HostModeRow, available: isJetBrains,
    label: 'general.hostMode.label', description: 'general.hostMode.description',
    keywords: 'sekme tab tool window araç penceresi hostMode' },
  { id: 'open-files-with', category: 'editor', kind: 'row', component: OpenFilesWithRow,
    label: 'cli.openFilesWith.label', description: 'cli.openFilesWith.description',
    keywords: 'dosya aç open file editor editör vscode' },
  { id: 'terminal-app', category: 'editor', kind: 'row', component: TerminalAppRow,
    label: 'cli.terminal.app.label', description: 'cli.terminal.app.description',
    keywords: 'terminal uçbirim iterm kitty terminalApp' },
  { id: 'attach-editor-context', category: 'editor', kind: 'row', component: AttachEditorContextRow,
    label: 'ide.attachEditorContext.label', description: 'ide.attachEditorContext.description',
    keywords: 'bağlam context seçim selection dosya ekle attach attachEditorContext' },
  { id: 'focus-input', category: 'editor', kind: 'row', component: FocusInputRow,
    label: 'ide.focusInputOnEditorContext.label', description: 'ide.focusInputOnEditorContext.description',
    keywords: 'alt+k odak focus giriş input focusInputOnEditorContext' },
  { id: 'diff-auto-open', category: 'editor', group: 'diffView.sectionTitle', kind: 'row', component: DiffAutoOpenRow,
    label: 'diffView.autoOpen.label', description: 'diffView.autoOpen.description',
    keywords: 'diff fark otomatik aç review inceleme autoOpenDiffOnPermission' },
  { id: 'diff-surface', category: 'editor', group: 'diffView.sectionTitle', kind: 'row', component: DiffSurfaceRow,
    label: 'diffView.surface.label', description: 'diffView.surface.description',
    keywords: 'diff fark ide yerleşik built-in review inceleme diffSurface' },
  { id: 'diff-presentation', category: 'editor', group: 'diffView.sectionTitle', kind: 'row', component: DiffPresentationRow,
    label: 'diffView.presentation.label', description: 'diffView.presentation.description',
    keywords: 'diff fark overlay sekme tab review inceleme browserDiffPresentation' },

  // Appearance
  { id: 'ui-language', category: 'appearance', kind: 'row', component: UiLanguageRow,
    label: 'general.uiLanguage.label', description: 'general.uiLanguage.description',
    keywords: 'dil arayüz language interface türkçe english uiLanguage' },
  { id: 'theme', category: 'appearance', kind: 'row', component: ThemeRow,
    label: 'appearance.theme.colorTheme.label', description: 'appearance.theme.colorTheme.description',
    keywords: 'tema renk koyu açık dark light color theme' },
  { id: 'density', category: 'appearance', kind: 'row', component: DensityRow,
    label: 'density.label', description: 'density.description',
    keywords: 'yoğunluk kompakt rahat compact comfortable boşluk spacing' },
  { id: 'font-size', category: 'appearance', kind: 'row', component: FontSizeRow,
    label: 'appearance.theme.fontSize.label', description: 'appearance.theme.fontSize.description',
    keywords: 'yazı boyutu font size büyüt küçült zoom fontSize' },
  { id: 'line-spacing', category: 'appearance', kind: 'row', component: LineSpacingRow,
    label: 'appearance.theme.lineSpacing.label', description: 'appearance.theme.lineSpacing.description',
    keywords: 'satır aralığı line height spacing lineHeight' },
  { id: 'soft-wrap', category: 'appearance', kind: 'row', component: SoftWrapRow,
    label: 'appearance.softWrap.label', description: 'appearance.softWrap.description',
    keywords: 'kaydır sar wrap kod code satır line' },
  { id: 'user-message-color', category: 'appearance', kind: 'row', component: UserMessageColorRow,
    label: 'appearance.messageColors.userMessage.label', description: 'appearance.messageColors.userMessage.description',
    keywords: 'renk mesaj color message balon bubble userMessageColor' },
  { id: 'message-navigator', category: 'appearance', kind: 'row', component: MessageNavigatorRow,
    label: 'appearance.messageNavigator.label', description: 'appearance.messageNavigator.description',
    keywords: 'gezgin navigator mesaj message atla jump' },
  { id: 'navigator-color', category: 'appearance', kind: 'row', component: NavigatorColorRow,
    label: 'appearance.messageColors.navigator.label', description: 'appearance.messageColors.navigator.description',
    keywords: 'renk gezgin navigator color messageNavigatorColor' },
  { id: 'auto-scroll', category: 'appearance', kind: 'row', component: AutoScrollRow,
    label: 'appearance.scrolling.autoScrollThreshold.label', description: 'appearance.scrolling.autoScrollThreshold.description',
    keywords: 'kaydırma otomatik scroll aşağı bottom autoScrollThreshold' },
  { id: 'ui-direction', category: 'appearance', kind: 'row', component: UiDirectionRow,
    label: 'general.uiDirection.label',
    keywords: 'yön sağdan sola rtl ltr direction arapça farsça uiDirection' },
  { id: 'open-settings', category: 'appearance', kind: 'row', component: OpenSettingsRow,
    label: 'general.openSettings.label', description: 'general.openSettings.description',
    keywords: 'ayarlar settings overlay sekme tab aç open openSettingsAs' },

  // MCP servers
  { id: 'mcp-servers', category: 'mcp', kind: 'panel', component: McpServersPanel,
    label: 'common:mcpModal.title',
    keywords: 'mcp server sunucu araç tool ekle add claude mcp list' },

  // Notifications
  { id: 'desktop-notifications', category: 'notifications', kind: 'row', component: BrowserPermissionRows,
    available: () => PERMISSION_SPECS.some((spec) => spec.available()),
    label: 'permissions:notifications.label', description: 'permissions:notifications.description',
    keywords: 'bildirim masaüstü notification desktop izin permission' },
  { id: 'notification-sound', category: 'notifications', kind: 'row', component: NotificationSoundRow,
    label: 'browser.notifications.sound.label', description: 'browser.notifications.sound.description',
    keywords: 'ses bildirim sound notification alarm' },

  // Claude Code
  { id: 'claude-config-dir', category: 'claudeCode', kind: 'row', component: ClaudeConfigDirRow,
    literalLabel: 'CLAUDE_CONFIG_DIR', description: 'general.configDir.description',
    keywords: 'config yapılandırma klasör dizin directory .claude hesap account' },
  { id: 'cli-version', category: 'claudeCode', kind: 'row', component: CliVersionRow,
    label: 'about.versionInfo.cliVersion',
    keywords: 'sürüm version güncelle update claude update cli' },
  { id: 'cli-path', category: 'claudeCode', kind: 'row', component: CliPathRow,
    label: 'cli.path.label', description: 'cli.path.description',
    keywords: 'claude yol path çalıştırılabilir executable cli cliPath' },
  { id: 'node-path', category: 'claudeCode', kind: 'row', component: NodePathRow,
    label: 'cli.nodePath.label', description: 'cli.nodePath.description',
    keywords: 'node nodejs yol path nodePath' },
  { id: 'api-connection', category: 'claudeCode', kind: 'panel', component: UserEnvironment,
    label: 'connection.title', description: 'connection.description',
    keywords: 'api anahtar key token bağlantı connection ANTHROPIC_BASE_URL ANTHROPIC_AUTH_TOKEN ANTHROPIC_MODEL ortam değişkeni environment' },

  // Advanced
  { id: 'low-resource', category: 'advanced', kind: 'row', component: LowResourceRow,
    label: 'aibridge:performance.title', description: 'aibridge:performance.description',
    keywords: 'ram cpu bellek memory performans performance düşük kaynak low resource lowResourceMode' },
  { id: 'debug-mode', category: 'advanced', group: 'advanced.debugging.sectionTitle', kind: 'row', component: DebugModeRow,
    label: 'advanced.debugging.debugMode.label', description: 'advanced.debugging.debugMode.description',
    keywords: 'hata ayıklama debug tanılama diagnostics debugMode' },
  { id: 'log-level', category: 'advanced', group: 'advanced.debugging.sectionTitle', kind: 'row', component: LogLevelRow,
    label: 'advanced.debugging.logLevel.label', description: 'advanced.debugging.logLevel.description',
    keywords: 'günlük log seviye level debug logLevel' },
  { id: 'dev-tools', category: 'advanced', group: 'advanced.debugging.sectionTitle', kind: 'row', component: DevToolsRow,
    label: 'ide.devTools.label', description: 'ide.devTools.description',
    keywords: 'devtools geliştirici araçları developer tools console konsol f12 inspect' },

  // About
  { id: 'version-info', category: 'about', kind: 'panel', component: VersionInfoSection,
    label: 'about.versionInfo.title',
    keywords: 'sürüm version eklenti plugin ide işletim sistemi os hata bildirimi bug report' },
  { id: 'about-app', category: 'about', kind: 'panel', component: AboutAppSection,
    literalLabel: APP_NAME,
    keywords: 'hakkında about lisans license sahip owner yardım help kurulum install agpl' },
  { id: 'privacy', category: 'about', kind: 'panel', component: PrivacySection,
    label: 'aibridge:independence.privacyTitle',
    keywords: 'gizlilik privacy veri data telemetri telemetry ağ network' },
];

/** The category a settings URL shows; the landing route and any unknown one show the first. */
export function categoryForRoute(route: Route): SettingsCategory {
  const categories = availableCategories();
  return categories.find((category) => category.route === route) ?? categories[0];
}

export function availableCategories(): SettingsCategory[] {
  return SETTINGS_CATEGORIES.filter((category) => category.available?.() ?? true);
}

export function categoryById(id: CategoryId): SettingsCategory {
  return SETTINGS_CATEGORIES.find((category) => category.id === id)!;
}

/** The entries shown here, in order; one category's when `category` is given. */
export function availableEntries(category?: CategoryId): SettingEntry[] {
  const shown = new Set(availableCategories().map((c) => c.id));
  return SETTINGS_ENTRIES.filter((entry) =>
    shown.has(entry.category)
    && (category === undefined || entry.category === category)
    && (entry.available?.() ?? true));
}

/** Values for the placeholders some labels carry, so search sees the text the row shows. */
const TEXT_PARAMS = { modifier: isMac() ? 'Cmd' : 'Ctrl', appName: 'Claude Code', harness: '', value: '' };

/** The label as the row shows it. */
export function labelOf(entry: SettingEntry, t: TFunction, lng?: string): string {
  if (entry.literalLabel) return entry.literalLabel;
  return entry.label ? t(entry.label, { ...TEXT_PARAMS, lng }) : '';
}

const normalize = (value: string) =>
  value.toLocaleLowerCase('tr').normalize('NFD').replace(/[\u0300-\u036f]/g, '').replace(/ı/g, 'i');

/** Whether `word` starts a word of `text` (both normalized). */
const startsWord = (text: string, word: string) => ` ${text.replace(/[^\p{L}\p{N}@/+]+/gu, ' ')}`.includes(` ${word}`);

/**
 * How well one query word fits an entry: in the label beats in the keywords
 * beats anywhere else, and the start of a word beats the middle of one, so
 * "ram" finds the low-resource row before a description that says "program".
 */
function wordScore(word: string, label: string, keywords: string, rest: string): number {
  if (startsWord(label, word)) return 6;
  if (label.includes(word)) return 5;
  if (startsWord(keywords, word)) return 4;
  if (startsWord(rest, word)) return 2;
  if (keywords.includes(word) || rest.includes(word)) return 1;
  return 0;
}

/**
 * The entries matching every word of `query`, best first.
 *
 * Matches the label, the description, the page and box names, the keywords and
 * the id, in the language on screen and in English: a user following an English
 * guide finds the setting while the UI is in Turkish, and the other way round.
 * Ties keep the catalog's order, which is the order of the pages.
 */
export function findSettings(query: string, t: TFunction, entries = availableEntries()): SettingEntry[] {
  const words = normalize(query).trim().split(/\s+/).filter(Boolean);
  if (words.length === 0) return [];
  const both = (key: string | undefined) => (key ? `${t(key, TEXT_PARAMS)} ${t(key, { ...TEXT_PARAMS, lng: 'en' })}` : '');

  return entries
    .map((entry, order) => {
      const label = normalize(`${labelOf(entry, t)} ${labelOf(entry, t, 'en')}`);
      const keywords = normalize(`${entry.keywords} ${entry.id}`);
      const rest = normalize([
        both(entry.description),
        both(categoryById(entry.category).label),
        both(entry.group),
      ].join(' '));
      const scores = words.map((word) => wordScore(word, label, keywords, rest));
      if (scores.includes(0)) return null;
      return { entry, order, score: scores.reduce((sum, score) => sum + score, 0) };
    })
    .filter((match): match is { entry: SettingEntry; order: number; score: number } => match !== null)
    .sort((a, b) => b.score - a.score || a.order - b.order)
    .map((match) => match.entry);
}
