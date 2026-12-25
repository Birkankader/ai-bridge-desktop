import type { ComponentType } from 'react';
import type { TFunction } from 'i18next';
import { Route } from '@/router';
import { isMac } from '@/config/environment';
import { APP_NAME } from '@/config/app';
import { HARNESS_LABELS, type HarnessId } from '@/shared';
import { SettingKey } from '@/types/settings';
import { McpServersPanel } from './McpServersPanel';
import { HarnessRow } from './Model/HarnessRow';
import { NativeEndpointRow } from './Model/NativeEndpointRow';
import { NativeConnectionTitle } from './Model/NativeConnectionTitle';
import { NativeModelRow } from './Model/NativeModelRow';
import { NativeProtocolRow } from './Model/NativeProtocolRow';
import { NativeProfilesPanel } from './Model/NativeProfilesPanel';
import { NativeCompactAtRow } from './Model/NativeCompactAtRow';
import { NativeContextWindowRow } from './Model/NativeContextWindowRow';
import { NativeImageInputRow } from './Model/NativeImageInputRow';
import { NativeCommandEnvRow } from './Model/NativeCommandEnvRow';
import { NativeReasoningEffortRow } from './Model/NativeReasoningEffortRow';
import { NativeHeadersRow } from './Model/NativeHeadersRow';
import { NativeExtraBodyRow } from './Model/NativeExtraBodyRow';
import { NativeEmbeddingModelRow } from './Model/NativeEmbeddingModelRow';
import { NativeTranscriptionModelRow } from './Model/NativeTranscriptionModelRow';
import { NativeSideModelRow } from './Model/NativeSideModelRow';
import { NativeSummaryModelRow } from './Model/NativeSummaryModelRow';
import { NativePromptCacheKeyRow } from './Model/NativePromptCacheKeyRow';
import { NativeSystemPromptRow } from './Model/NativeSystemPromptRow';
import { NativeChildConcurrencyRow } from './Model/NativeChildConcurrencyRow';
import { DeferToolsRow } from './Model/DeferToolsRow';
import { FormatterPanel } from './Model/FormatterPanel';
import { WebSearchPanel } from './Model/WebSearchPanel';
import { NativeApiKeyRow } from './Model/NativeApiKeyRow';
import { NativeSignInRow } from './Model/NativeSignInRow';
import { NativeProviderTestRow } from './Model/NativeProviderTestRow';
import { NativeProviderPresetRow } from './Model/NativeProviderPresetRow';
import { DefaultModelRow } from './Model/DefaultModelRow';
import { SyncModelRow } from './Model/SyncModelRow';
import { TextOnlyModelsRow } from './Model/TextOnlyModelsRow';
import { ChatCompletionsImageModelsRow } from './Model/ChatCompletionsImageModelsRow';
import { ClaudeStatusPanel, CodexStatusPanel, DeepSeekStatusPanel, OpenCodeStatusPanel } from './Harnesses';
import { ResponseLanguageRow } from './Chat/ResponseLanguageRow';
import { SendKeyRow } from './Chat/SendKeyRow';
import { EnterWhileRunningRow } from './Chat/EnterWhileRunningRow';
import { FileCheckpointingRow } from './Chat/FileCheckpointingRow';
import { RespectGitignoreRow } from './Chat/RespectGitignoreRow';
import { FileSuggestionRow } from './Chat/FileSuggestionRow';
import { ComputerUseRow } from './Chat/ComputerUseRow';
import { BrowserBridgeSetupRow } from './Chat/BrowserBridgeSetupRow';
import { CommandSandboxRow } from './Chat/CommandSandboxRow';
import { FullAccessNetworkRow } from './Permissions/FullAccessNetworkRow';
import { ReadDenyRow } from './Permissions/ReadDenyRow';
import { ComputerUseFullControlRow } from './Chat/ComputerUseFullControlRow';
import { ComputerUseLowEffortRow } from './Chat/ComputerUseLowEffortRow';
import { GenerateChatTitlesRow } from './Chat/GenerateChatTitlesRow';
import { PromptSuggestionsRow } from './Chat/PromptSuggestionsRow';
import { IdleCompactionRow } from './Chat/IdleCompactionRow';
import { WebToolsRow } from './Chat/WebToolsRow';
import { ChatPaginationRow } from './Chat/ChatPaginationRow';
import { DefaultModeRow } from './Permissions/DefaultModeRow';
import { PermissionRulesPanel } from './Permissions/PermissionRulesPanel';
import { ToolApprovalsPanel } from './Permissions/ToolApprovalsPanel';
import { CommandsPanel } from './Behaviour/CommandsPanel';
import { SkillsRow } from './Behaviour/SkillsRow';
import { AgentsRow } from './Behaviour/AgentsRow';
import { TeamsRow } from './Behaviour/TeamsRow';
import { MemoryPanel } from './Behaviour/MemoryPanel';
import { HooksPanel } from './Behaviour/HooksPanel';
import { PluginsPanel } from './Behaviour/PluginsPanel';
import { ShortcutsPanel } from './Behaviour/ShortcutsPanel';
import { NativeMonitorPanel } from './Model/NativeMonitorPanel';
import { NativeUsagePanel } from './Model/NativeUsagePanel';
import { BitbucketConnectionPanel, JiraConnectionPanel } from './Integrations/AtlassianConnectionPanel';
import { BitbucketRepositoriesPanel } from './Integrations/BitbucketRepositoriesPanel';
import { OpenFilesWithRow } from './Editor/OpenFilesWithRow';
import { TerminalAppRow } from './Editor/TerminalAppRow';
import { DiffAutoOpenRow } from './Editor/DiffAutoOpenRow';
import { UiLanguageRow } from './Appearance/UiLanguageRow';
import { ThemeRow } from './Appearance/ThemeRow';
import { DensityRow } from './Appearance/DensityRow';
import { LedgerViewRow } from './Appearance/LedgerViewRow';
import { FontSizeRow } from './Appearance/FontSizeRow';
import { LineSpacingRow } from './Appearance/LineSpacingRow';
import { SoftWrapRow } from './Appearance/SoftWrapRow';
import { UserMessageColorRow } from './Appearance/UserMessageColorRow';
import { MessageNavigatorRow } from './Appearance/MessageNavigatorRow';
import { NavigatorColorRow } from './Appearance/NavigatorColorRow';
import { AutoScrollRow } from './Appearance/AutoScrollRow';
import { NotificationSoundRow } from './Notifications/NotificationSoundRow';
import { ClaudeConfigDirRow } from './ClaudeCode/ClaudeConfigDirRow';
import { CliVersionRow } from './ClaudeCode/CliVersionRow';
import { CliPathRow } from './ClaudeCode/CliPathRow';
import { UserEnvironment } from './UserEnvironment';
import { LowResourceRow } from './Advanced/LowResourceRow';
import { DevToolsRow } from './Advanced/DevToolsRow';
import { RetainedTasksRow } from './Advanced/RetainedTasksRow';
import { RemoteAccessRow } from './Advanced/RemoteAccessRow';
import { VoiceControlPanel } from './Voice/VoiceControlPanel';
import { VoiceSpeechPanel } from './Voice/VoiceSpeechPanel';
import { VoiceModelPanel } from './Voice/VoiceModelPanel';
import { VoiceMemoryPanel } from './Voice/VoiceMemoryPanel';
import { OfficeRow } from './Advanced/OfficeRow';
import { OfficeServerRow } from './Advanced/OfficeServerRow';
import { OfficeStatusRow } from './Advanced/OfficeStatusRow';
import { AibCommandRow } from './Advanced/AibCommandRow';
import { StartWithSystemRow } from './Voice/StartWithSystemRow';
import { EnvironmentRow } from './About/EnvironmentRow';
import { UpdateVersionRow } from './About/UpdateVersionRow';
import { CheckForUpdatesOnStartRow } from './About/CheckForUpdatesOnStartRow';
import { AutoInstallUpdatesRow } from './About/AutoInstallUpdatesRow';
import { UpdateChannelRow } from './About/UpdateChannelRow';
import { KeepAwakeRow } from './About/KeepAwakeRow';
import { KeepScreenAwakeRow } from './About/KeepScreenAwakeRow';
import { CheckForUpdatesRow } from './About/CheckForUpdatesRow';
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
  | 'model' | 'tools' | 'chat' | 'permissions' | 'commands' | 'memory' | 'plugins' | 'mcp'
  | 'shortcuts' | 'appearance' | 'editor' | 'integrations' | 'usage' | 'voice' | 'system' | 'about';

/** The heading a page sits under in the settings navigation: what the agent does, or the app. */
export type CategorySection = 'agent' | 'app';

export interface SettingsCategory {
  id: CategoryId;
  route: Route;
  /** Its name, `nav.<id>` in the settings namespace. */
  label: string;
  /** The navigation's heading it is listed under, `navSection.<id>`. */
  section: CategorySection;
  /**
   * The page holds at least one row that saves per project, so it shows the
   * All projects / This project tabs. catalog.test.ts keeps this equal to
   * "some entry on the page is marked `scoped`".
   */
  scoped: boolean;
  /** Left out where it means nothing. */
  available?: () => boolean;
}

/** The keys of Claude's `settings.json` that a settings row writes on its own. */
export type ClaudeSettingName = 'model' | 'language' | 'fileCheckpointingEnabled' | 'respectGitignore' | 'fileSuggestion' | 'permissions.defaultMode';

export interface SettingEntry {
  /** Stable id; the row's frame carries it as `data-setting-id`. */
  id: string;
  category: CategoryId;
  /**
   * The one agent this setting belongs to: it is on the page while that agent is chosen
   * in the page's agent switch, and search reaches it whichever one is on screen.
   */
  agent?: HarnessId;
  /** i18n key of the box the row sits in. Rows without one share the page's first box. */
  group?: string;
  /**
   * Heading for that box when it has to name what it edits (the active provider profile); the
   * first row of the box that carries one draws it instead of the translated `group`.
   */
  groupTitle?: ComponentType;
  /** i18n key of the box's one-line description, given on the box's first row. */
  groupDescription?: string;
  /** i18n key of its label, as the row shows it (`ns:key` outside the settings namespace). */
  label?: string;
  /** A label shown as is: an identifier the user types, such as `CLAUDE_CONFIG_DIR`. */
  literalLabel?: string;
  /** i18n key of its description, so search also matches what it does. */
  description?: string;
  /** Other words people use for it, English and Turkish, and the key it is stored under. */
  keywords: string;
  /**
   * A row for an expert: it sits on its page in the box `groups.advanced`, folded under the
   * page's (or the agent's) other boxes until opened, and search still finds it. Never a panel,
   * never on Permissions. Such a row is folded, never removed.
   */
  advanced?: true;
  /** The row saves per project, so its page shows the scope tabs. */
  scoped?: boolean;
  /**
   * The one key the row writes: an app setting, or a key of Claude's `settings.json`. The Ledger
   * view prints it in the row's margin, so give it only when the row writes exactly that key.
   */
  settingKey?: SettingKey | ClaudeSettingName;
  /**
   * A row is one `SettingRow` and shows up in search results as itself, ready to
   * change. A panel brings its own boxes and is opened on its page instead.
   */
  kind: 'row' | 'panel';
  component: ComponentType;
  available?: () => boolean;
}

export const SETTINGS_CATEGORIES: SettingsCategory[] = [
  { id: 'model', route: Route.SETTINGS_MODEL, label: 'nav.model', section: 'agent', scoped: true },
  { id: 'tools', route: Route.SETTINGS_TOOLS, label: 'nav.tools', section: 'agent', scoped: false },
  { id: 'chat', route: Route.SETTINGS_CHAT, label: 'nav.chat', section: 'agent', scoped: true },
  { id: 'permissions', route: Route.SETTINGS_PERMISSIONS, label: 'nav.permissions', section: 'agent', scoped: true },
  { id: 'commands', route: Route.SETTINGS_COMMANDS, label: 'nav.commands', section: 'agent', scoped: false },
  { id: 'memory', route: Route.SETTINGS_MEMORY, label: 'nav.memory', section: 'agent', scoped: false },
  { id: 'plugins', route: Route.SETTINGS_PLUGINS, label: 'nav.plugins', section: 'agent', scoped: false },
  { id: 'mcp', route: Route.SETTINGS_MCP, label: 'nav.mcp', section: 'agent', scoped: false },
  { id: 'shortcuts', route: Route.SETTINGS_SHORTCUTS, label: 'nav.shortcuts', section: 'app', scoped: false },
  { id: 'appearance', route: Route.SETTINGS_APPEARANCE, label: 'nav.appearance', section: 'app', scoped: true },
  { id: 'editor', route: Route.SETTINGS_EDITOR, label: 'nav.editor', section: 'app', scoped: true },
  { id: 'integrations', route: Route.SETTINGS_INTEGRATIONS, label: 'nav.integrations', section: 'app', scoped: false },
  { id: 'usage', route: Route.SETTINGS_USAGE, label: 'nav.usage', section: 'app', scoped: false },
  { id: 'voice', route: Route.SETTINGS_VOICE, label: 'nav.voice', section: 'app', scoped: false },
  { id: 'system', route: Route.SETTINGS_SYSTEM, label: 'nav.system', section: 'app', scoped: false },
  { id: 'about', route: Route.SETTINGS_ABOUT, label: 'nav.about', section: 'app', scoped: false },
];

export const SETTINGS_ENTRIES: SettingEntry[] = [
  // Agents & models: the agent for new chats, then one agent's settings at a time.
  { id: 'harness', category: 'model', kind: 'row', component: HarnessRow, settingKey: SettingKey.HARNESS, scoped: true,
    label: 'cli.harness.defaultAgent', description: 'cli.harness.description',
    keywords: 'agent ajan default varsayılan native ai bridge opencode deepseek codex acp harness connection bağlantı' },
  { id: 'native-profiles', category: 'model', agent: 'native', kind: 'panel', component: NativeProfilesPanel,
    group: 'native.connectionTitle', label: 'native.profilesTitle', description: 'native.profilesDescription',
    keywords: 'native profil profile provider sağlayıcı hesap connection bağlantı add ekle rename yeniden adlandır duplicate çoğalt delete sil active etkin' },
  { id: 'native-preset', category: 'model', agent: 'native', kind: 'row', component: NativeProviderPresetRow,
    group: 'native.connectionTitle', label: 'native.preset', description: 'native.presetDescription',
    keywords: 'native sağlayıcı provider preset hazır openai anthropic openrouter deepseek custom özel' },
  { id: 'native-protocol', category: 'model', agent: 'native', kind: 'row', component: NativeProtocolRow,
    group: 'native.connectionTitle', label: 'native.protocol', description: 'native.protocolDescription',
    keywords: 'native protokol protocol anthropic messages openai chat completions api' },
  { id: 'native-endpoint', category: 'model', agent: 'native', kind: 'row', component: NativeEndpointRow,
    group: 'native.connectionTitle', groupTitle: NativeConnectionTitle,
    label: 'native.endpoint', description: 'native.endpointDescription',
    keywords: 'native ai bridge gateway ağ geçidi endpoint url openai_chat_completions anthropic_messages global' },
  { id: 'native-api-key', category: 'model', agent: 'native', kind: 'row', component: NativeApiKeyRow,
    group: 'native.connectionTitle', label: 'native.apiKey', description: 'native.apiKeyDescription',
    keywords: 'native api key anahtar token credential secret kimlik global' },
  { id: 'native-sign-in', category: 'model', agent: 'native', kind: 'row', component: NativeSignInRow,
    group: 'native.connectionTitle', label: 'native.signIn.label', description: 'native.signIn.description',
    keywords: 'native oauth sign in login oturum aç giriş abonelik subscription pkce device code cihaz kodu token issuer client id istemci' },
  { id: 'native-model', category: 'model', agent: 'native', kind: 'row', component: NativeModelRow,
    group: 'native.connectionTitle', label: 'native.model', description: 'native.modelDescription',
    keywords: 'native model gateway model kimliği global' },
  { id: 'native-test', category: 'model', agent: 'native', kind: 'row', component: NativeProviderTestRow,
    group: 'native.connectionTitle', label: 'native.test', description: 'native.testDescription',
    keywords: 'native test bağlantı connection doğrula verify global' },
  { id: 'native-side-model', category: 'model', agent: 'native', kind: 'row', component: NativeSideModelRow,
    group: 'native.helperModelsTitle', groupDescription: 'native.helperModelsDescription', label: 'native.sideModel', description: 'native.sideModelDescription',
    keywords: 'native side model yan model ucuz cheap title başlık commit message mesaj sideModel' },
  { id: 'native-summary-model', category: 'model', agent: 'native', kind: 'row', component: NativeSummaryModelRow,
    advanced: true, group: 'groups.advanced', label: 'native.summariesUseSideModel', description: 'native.summariesUseSideModelDescription',
    keywords: 'native side model yan model summary özet compaction sıkıştırma cheap ucuz summariesUseSideModel' },
  { id: 'native-embedding-model', category: 'model', agent: 'native', kind: 'row', component: NativeEmbeddingModelRow,
    advanced: true, group: 'groups.advanced', label: 'native.embeddingModel', description: 'native.embeddingModelDescription',
    keywords: 'native embedding vektör vector semantic anlamsal search_code code index dizin embeddingModel' },
  { id: 'native-transcription-model', category: 'model', agent: 'native', kind: 'row', component: NativeTranscriptionModelRow,
    group: 'native.helperModelsTitle', label: 'native.transcriptionModel', description: 'native.transcriptionModelDescription',
    keywords: 'native speech to text konuşma ses sesle yazma dikte dictation voice microphone mikrofon whisper transcription transkripsiyon transcriptionModel' },
  { id: 'native-context-window', category: 'model', agent: 'native', kind: 'row', component: NativeContextWindowRow,
    group: 'native.capabilitiesTitle', label: 'native.contextWindow', description: 'native.contextWindowDescription',
    keywords: 'native context bağlam window pencere token kapasite capacity limit' },
  { id: 'native-compact-at', category: 'model', agent: 'native', kind: 'row', component: NativeCompactAtRow,
    advanced: true, group: 'groups.advanced', label: 'native.compactAt', description: 'native.compactAtDescription',
    keywords: 'native working budget çalışma bütçesi compaction özet summary sıkıştırma token compactAt context bağlam' },
  { id: 'native-image-input', category: 'model', agent: 'native', kind: 'row', component: NativeImageInputRow,
    group: 'native.capabilitiesTitle', label: 'native.imageInput', description: 'native.imageInputDescription',
    keywords: 'native image görsel vision multimodal input girdi yetenek capability' },
  { id: 'native-reasoning-effort', category: 'model', agent: 'native', kind: 'row', component: NativeReasoningEffortRow,
    group: 'native.capabilitiesTitle', label: 'native.reasoningEffort', description: 'native.reasoningEffortDescription',
    keywords: 'native reasoning effort reasoningEffort reasoning_effort düşünme düzeyi thinking low high max maliyet cost' },
  { id: 'native-command-env', category: 'model', agent: 'native', kind: 'row', component: NativeCommandEnvRow,
    advanced: true, group: 'groups.advanced', label: 'native.commandEnv', description: 'native.commandEnvDescription',
    keywords: 'native command komut env environment ortam CARGO_HOME JAVA_HOME build toolchain global' },
  { id: 'native-system-prompt', category: 'model', agent: 'native', kind: 'row', component: NativeSystemPromptRow,
    label: 'native.systemPrompt', description: 'native.systemPromptDescription',
    keywords: 'system prompt sistem promptu istem talimat instructions identity kimlik ~/.ai-bridge/native-system-prompt.md' },
  { id: 'native-child-concurrency', category: 'model', agent: 'native', kind: 'row', component: NativeChildConcurrencyRow, settingKey: SettingKey.NATIVE_CHILD_CONCURRENCY,
    advanced: true, group: 'groups.advanced', label: 'native.childConcurrency', description: 'native.childConcurrencyDescription',
    keywords: 'alt ajan child agent subagent paralel parallel eşzamanlı concurrent concurrency aynı anda kuyruk queue delegate_task görev panosu task board 429 nativeChildConcurrency' },
  { id: 'native-headers', category: 'model', agent: 'native', kind: 'row', component: NativeHeadersRow,
    advanced: true, group: 'groups.advanced', label: 'native.headers', description: 'native.headersDescription',
    keywords: 'native headers başlık başlıklar http request istek gateway ağ geçidi gelişmiş advanced json' },
  { id: 'native-extra-body', category: 'model', agent: 'native', kind: 'row', component: NativeExtraBodyRow,
    advanced: true, group: 'groups.advanced', label: 'native.extraBody', description: 'native.extraBodyDescription',
    keywords: 'native extraBody extra body gövde istek request tool_stream clear_thinking thinking gelişmiş advanced json' },
  { id: 'native-prompt-cache-key', category: 'model', agent: 'native', kind: 'row', component: NativePromptCacheKeyRow,
    advanced: true, group: 'groups.advanced', label: 'native.promptCacheKey', description: 'native.promptCacheKeyDescription',
    keywords: 'native prompt_cache_key promptCacheKey önbellek cache anahtar key session oturum x-session-affinity başlık gelişmiş advanced' },
  // Tools: what the built-in agent's own tools reach and run, beside the model it talks to.
  { id: 'defer-tools', category: 'tools', kind: 'row', component: DeferToolsRow, settingKey: SettingKey.DEFER_TOOLS,
    label: 'general.deferTools.label', description: 'general.deferTools.description',
    keywords: 'deferTools load_tools araç tool yükle load gerektiğinde when needed token kredi credit maliyet cost istek request küçük small mcp ekran screen' },
  { id: 'web-search', category: 'tools', kind: 'panel', component: WebSearchPanel,
    label: 'webSearch.title', description: 'webSearch.description',
    keywords: 'web search arama internet automatic otomatik free ücretsiz keyless anahtarsız serper google exa parallel tinyfish tavily searxng firecrawl jina cohere provider sağlayıcı fallback yedek scrape sayfa okuma page reading rerank ranking sıralama citation alıntı kaynak key anahtar api ~/.ai-bridge/native-web-search.json web_search' },
  { id: 'native-formatter', category: 'tools', kind: 'panel', component: FormatterPanel,
    label: 'formatter.title', description: 'formatter.description',
    keywords: 'formatter biçimlendirici format biçimlendir prettier rustfmt gofmt black edit_file write_file düzenleme ~/.ai-bridge/native-formatter.json' },
  { id: 'claude-status', category: 'model', agent: 'claude', kind: 'panel', component: ClaudeStatusPanel,
    label: 'harnesses.title', description: 'harnesses.description',
    keywords: 'agent ajan harness claude code kurulu installed durum status' },
  { id: 'default-model', category: 'model', agent: 'claude', kind: 'row', component: DefaultModelRow, settingKey: 'model', scoped: true,
    label: 'cli.model.label', description: 'cli.model.description',
    keywords: 'model varsayılan opus sonnet haiku fable /model claude cli' },
  { id: 'sync-model', category: 'model', agent: 'claude', kind: 'row', component: SyncModelRow, settingKey: SettingKey.SYNC_MODEL_TO_DEFAULT, scoped: true,
    label: 'cli.model.syncToDefault.label', description: 'cli.model.syncToDefault.description',
    keywords: 'model eşitle senkron /model syncModelToDefault claude cli' },
  { id: 'text-only-models', category: 'model', agent: 'claude', kind: 'row', component: TextOnlyModelsRow, settingKey: SettingKey.TEXT_ONLY_MODELS, scoped: true,
    advanced: true, group: 'groups.advanced', label: 'general.textOnlyModels.label', description: 'general.textOnlyModels.description',
    keywords: 'görsel resim image vision metin textOnlyModels claude cli' },
  { id: 'chat-completions-image-models', category: 'model', agent: 'claude', kind: 'row', component: ChatCompletionsImageModelsRow, settingKey: SettingKey.CHAT_COMPLETIONS_IMAGE_MODELS, scoped: true,
    advanced: true, group: 'groups.advanced', label: 'general.chatCompletionsImageModels.label', description: 'general.chatCompletionsImageModels.description',
    keywords: 'görsel resim image vision openai gateway ağ geçidi chat completions chatCompletionsImageModels claude cli' },
  { id: 'cli-version', category: 'model', agent: 'claude', kind: 'row', component: CliVersionRow,
    label: 'about.versionInfo.cliVersion',
    keywords: 'sürüm version güncelle update claude update cli' },
  { id: 'cli-path', category: 'model', agent: 'claude', kind: 'row', component: CliPathRow, settingKey: SettingKey.CLI_PATH,
    label: 'cli.path.label', description: 'cli.path.description',
    keywords: 'claude yol path çalıştırılabilir executable cli cliPath' },
  { id: 'claude-config-dir', category: 'model', agent: 'claude', kind: 'row', component: ClaudeConfigDirRow, scoped: true,
    advanced: true, group: 'groups.advanced', literalLabel: 'CLAUDE_CONFIG_DIR', description: 'general.configDir.description',
    keywords: 'config yapılandırma klasör dizin directory .claude hesap account' },
  { id: 'api-connection', category: 'model', agent: 'claude', kind: 'panel', component: UserEnvironment,
    label: 'connection.title', description: 'connection.description',
    keywords: 'api anahtar key token bağlantı connection ANTHROPIC_BASE_URL ANTHROPIC_AUTH_TOKEN ANTHROPIC_MODEL ortam değişkeni environment' },
  { id: 'opencode-status', category: 'model', agent: 'opencode', kind: 'panel', component: OpenCodeStatusPanel,
    label: 'harnesses.title', description: 'harnesses.description',
    keywords: 'agent ajan harness opencode acp kur install güncelle update sürüm version konum path executable' },
  { id: 'deepseek-status', category: 'model', agent: 'deepseek', kind: 'panel', component: DeepSeekStatusPanel,
    label: 'harnesses.title', description: 'harnesses.description',
    keywords: 'agent ajan harness deepseek dsh acp kur install güncelle update sürüm version konum path executable' },
  { id: 'codex-status', category: 'model', agent: 'codex', kind: 'panel', component: CodexStatusPanel,
    label: 'harnesses.title', description: 'harnesses.description',
    keywords: 'agent ajan harness codex codex-acp openai chatgpt gpt acp kur install güncelle update sürüm version konum path executable' },

  // Chat: how a conversation behaves, and how it tells you it is done.
  { id: 'response-language', category: 'chat', kind: 'row', component: ResponseLanguageRow, settingKey: 'language', scoped: true,
    group: 'groups.chat', label: 'general.language.label', description: 'general.language.description',
    keywords: 'dil yanıt cevap response language' },
  { id: 'send-key', category: 'chat', kind: 'row', component: SendKeyRow, settingKey: SettingKey.USE_CTRL_ENTER_TO_SEND, scoped: true,
    group: 'groups.chat', label: 'general.useCtrlEnterToSend.label', description: 'general.useCtrlEnterToSend.description',
    keywords: 'enter gönder send ctrl cmd klavye keyboard kısayol shortcut useCtrlEnterToSend' },
  { id: 'enter-while-running', category: 'chat', kind: 'row', component: EnterWhileRunningRow, settingKey: SettingKey.ENTER_WHILE_RUNNING, scoped: true,
    group: 'groups.chat', label: 'general.enterWhileRunning.label', description: 'general.enterWhileRunning.description',
    keywords: 'enter kuyruk queue sıra steer şimdi gönder send now interrupt kes durdur stop alt+enter çalışırken while running yanıt reply enterWhileRunning' },
  { id: 'file-checkpointing', category: 'chat', kind: 'row', component: FileCheckpointingRow, settingKey: 'fileCheckpointingEnabled', scoped: true,
    group: 'groups.chat', label: 'general.fileCheckpointing.label', description: 'general.fileCheckpointing.description',
    keywords: 'checkpoint rewind geri al kontrol noktası fileCheckpointingEnabled' },
  { id: 'respect-gitignore', category: 'chat', kind: 'row', component: RespectGitignoreRow, settingKey: 'respectGitignore', scoped: true,
    group: 'groups.chat', label: 'general.respectGitignore.label', description: 'general.respectGitignore.description',
    keywords: 'gitignore git yoksay ignore dosya file respectGitignore' },
  { id: 'file-suggestion', category: 'chat', kind: 'row', component: FileSuggestionRow, settingKey: 'fileSuggestion', scoped: true,
    advanced: true, group: 'groups.advanced', literalLabel: 'fileSuggestion', description: 'general.fileSuggestion.description',
    keywords: '@ dosya önerisi file suggestion picker seçici komut command' },
  { id: 'chat-pagination', category: 'chat', kind: 'row', component: ChatPaginationRow, settingKey: SettingKey.CHAT_PAGINATION, scoped: true,
    advanced: true, group: 'groups.advanced', label: 'general.chatPagination.label', description: 'general.chatPagination.description',
    keywords: 'sayfalama pagination eski mesajlar older messages geçmiş history' },
  { id: 'generate-chat-titles', category: 'chat', kind: 'row', component: GenerateChatTitlesRow, settingKey: SettingKey.GENERATE_CHAT_TITLES,
    group: 'groups.chat', label: 'general.generateChatTitles.label', description: 'general.generateChatTitles.description',
    keywords: 'başlık sohbet adı title name chat otomatik automatic generateChatTitles' },
  { id: 'prompt-suggestions', category: 'chat', kind: 'row', component: PromptSuggestionsRow, settingKey: SettingKey.PROMPT_SUGGESTION_ENABLED,
    group: 'groups.chat', label: 'general.promptSuggestions.label', description: 'general.promptSuggestions.description',
    keywords: 'öneri önerilen mesaj sonraki istem prompt suggestion next message tab promptSuggestionEnabled' },
  { id: 'idle-compaction', category: 'chat', kind: 'row', component: IdleCompactionRow, settingKey: SettingKey.IDLE_COMPACTION,
    group: 'groups.chat', label: 'general.idleCompaction.label', description: 'general.idleCompaction.description',
    keywords: 'boşta özet sıkıştırma bağlam önbellek yokken idle compaction compact summary cache away idleCompaction' },
  { id: 'notification-sound', category: 'chat', kind: 'row', component: NotificationSoundRow,
    group: 'groups.notifications', label: 'browser.notifications.sound.label', description: 'browser.notifications.sound.description',
    keywords: 'ses bildirim sound notification alarm' },

  // Permissions: what any agent may do without asking, and the tools it may use.
  { id: 'default-mode', category: 'permissions', kind: 'row', component: DefaultModeRow, settingKey: 'permissions.defaultMode', scoped: true,
    group: 'groups.permissions', label: 'permissions.defaultMode.label', description: 'permissions.defaultMode.description',
    keywords: 'izin onay mod mode plan auto accept edits bypass atla defaultMode' },
  { id: 'command-sandbox', category: 'permissions', kind: 'row', component: CommandSandboxRow, settingKey: SettingKey.COMMAND_SANDBOX,
    group: 'groups.permissions', label: 'general.commandSandbox.label', description: 'general.commandSandbox.description',
    keywords: 'sandbox kum havuzu appcontainer izole isolation ağ network erişim access denied windows komut command commandSandbox' },
  { id: 'full-access-network', category: 'permissions', kind: 'row', component: FullAccessNetworkRow, settingKey: SettingKey.FULL_ACCESS_NETWORK,
    group: 'groups.permissions', label: 'permissions.fullAccessNetwork.label', description: 'permissions.fullAccessNetwork.description',
    keywords: 'tam erişim full access bypass ağ network internet indirme download sandbox windows komut command fullAccessNetwork' },
  { id: 'read-deny', category: 'permissions', kind: 'row', component: ReadDenyRow, settingKey: SettingKey.NATIVE_READ_DENY,
    group: 'groups.permissions', label: 'permissions.readDeny.label', description: 'permissions.readDeny.description',
    keywords: 'deny read yasak okuma gizli secret env pem anahtar key dosya file pattern desen gitignore nativeReadDeny' },
  { id: 'computer-use', category: 'permissions', kind: 'row', component: ComputerUseRow, settingKey: SettingKey.COMPUTER_USE, scoped: true,
    group: 'groups.agentTools', label: 'general.computerUse.label', description: 'general.computerUse.description',
    keywords: 'computer use bilgisayar ekran screen' },
  { id: 'browser-bridge', category: 'permissions', kind: 'row', component: BrowserBridgeSetupRow,
    group: 'groups.agentTools', label: 'browserBridge.label', description: 'browserBridge.description',
    keywords: 'chrome edge extension browser bridge sekme tarayıcı uzantı kurulum' },
  { id: 'computer-use-full-control', category: 'permissions', kind: 'row', component: ComputerUseFullControlRow, settingKey: SettingKey.COMPUTER_USE_FULL_CONTROL,
    group: 'groups.agentTools', label: 'general.computerUseFullControl.label', description: 'general.computerUseFullControl.description',
    keywords: 'computer use bilgisayar onay approve approval izin permission tam kontrol full control computerUseFullControl' },
  { id: 'computer-use-low-effort', category: 'permissions', kind: 'row', component: ComputerUseLowEffortRow, settingKey: SettingKey.COMPUTER_USE_LOW_EFFORT,
    group: 'groups.agentTools', label: 'general.computerUseLowEffort.label', description: 'general.computerUseLowEffort.description',
    keywords: 'computer use bilgisayar ekran screen hız hızlı fast speed düşünme effort reasoning thinking computerUseLowEffort' },
  { id: 'web-tools', category: 'permissions', kind: 'row', component: WebToolsRow, settingKey: SettingKey.WEB_TOOLS, scoped: true,
    group: 'groups.agentTools', label: 'general.webTools.label', description: 'general.webTools.description',
    keywords: 'web search fetch arama internet' },
  { id: 'tool-approvals', category: 'permissions', kind: 'panel', component: ToolApprovalsPanel,
    label: 'toolApprovals.title', description: 'toolApprovals.description',
    keywords: 'araç onay onaylar tool approval approvals ask every time her seferinde sor once per chat sohbette bir kez always her zaman bir kez sor sonra hep izin grant grants saved kayıtlı mcp web fetch search düzenleme edits komut commands git native-permission-rules' },
  { id: 'permission-rules', category: 'permissions', kind: 'panel', component: PermissionRulesPanel,
    label: 'permissionRules.title', description: 'permissionRules.description',
    keywords: 'komut kuralı komut kuralları command rule rules prefix önek her zaman izin ver always allow approvals onaylar deny block never engelle yasak yasakla reddet native-permission-rules' },

  // Commands & skills: what you add to every agent from your own data folder.
  { id: 'commands', category: 'commands', kind: 'panel', component: CommandsPanel,
    label: 'commands.title', description: 'commands.description',
    keywords: 'komut komutlar slash command commands $ARGUMENTS açık komutlar your commands ~/.ai-bridge/commands' },
  // Skills, agents and teams are made and edited on pages of their own; one box holds the three ways there.
  { id: 'skills', category: 'commands', kind: 'row', component: SkillsRow,
    group: 'groups.library', label: 'skills.title', description: 'skills.description',
    keywords: 'beceri beceriler yetenek skill skills SKILL.md ~/.ai-bridge/skills read_skill allowed-tools disable-model-invocation user-invocable argument-hint references scripts frontmatter ön bilgi argüman ipucu başvuru betik' },
  { id: 'agents', category: 'commands', kind: 'row', component: AgentsRow,
    group: 'groups.library', label: 'agents.title', description: 'agents.description',
    keywords: 'ajan ajanlar alt görev subagent subagents agent agents delegate_task ~/.ai-bridge/agents native-agents' },
  { id: 'teams', category: 'commands', kind: 'row', component: TeamsRow,
    group: 'groups.library', label: 'teams.title', description: 'teams.description',
    keywords: 'ekip ekipler takım şablon şablonlar ekip şablonu team teams template templates plan iskelet skeleton propose_task_plan native-team-templates' },

  // Memory: what the built-in agent keeps for every chat and for each project folder.
  { id: 'memory', category: 'memory', kind: 'panel', component: MemoryPanel,
    label: 'memory.title', description: 'memory.description',
    keywords: 'hafıza bellek hatırla hatırlat anı memory remember remembered preference tercih set_memory delete_memory native-memory ~/.ai-bridge/native-memory.json proje project kural rule not note ders lesson arşiv archive otomatik automatic promptBytes capture refine curate düzeltme correction ~/.ai-bridge/memory' },

  // Plugins & hooks: bundles you install, and your own commands at moments of the work.
  { id: 'plugins', category: 'plugins', kind: 'panel', component: PluginsPanel,
    label: 'plugins.title', description: 'plugins.description',
    keywords: 'eklenti eklentiler plugin plugins plugin.json native-plugins.json kur install command komut skill agent ajan hook kanca mcp ~/.ai-bridge/plugins ponytail ponytailMode context-mode context7 serena ast-grep playwright superpowers frontend-design hazır ready node anahtar key' },
  { id: 'hooks', category: 'plugins', kind: 'panel', component: HooksPanel,
    label: 'hooks.title', description: 'hooks.description',
    keywords: 'kanca kancalar hook hooks native-hooks.json PreToolUse PostToolUse SessionStart UserPromptSubmit Stop SubagentStop alt ajan subagent matcher komut command zaman aşımı timeout ~/.ai-bridge/native-hooks.json' },

  // MCP servers
  { id: 'mcp-servers', category: 'mcp', kind: 'panel', component: McpServersPanel,
    label: 'common:mcpModal.title',
    keywords: 'mcp server sunucu araç tool ekle add claude mcp list code mode kod modu mcpCodeMode' },

  // Keyboard shortcuts
  { id: 'shortcuts', category: 'shortcuts', kind: 'panel', component: ShortcutsPanel,
    label: 'shortcuts.title', description: 'shortcuts.description',
    keywords: 'klavye kısayol kısayollar tuş tuşlar keyboard shortcut shortcuts keybinding keybindings hotkey rebind shortcuts' },

  // Appearance
  { id: 'ui-language', category: 'appearance', kind: 'row', component: UiLanguageRow, settingKey: SettingKey.UI_LANGUAGE, scoped: true,
    group: 'groups.language', label: 'general.uiLanguage.label', description: 'general.uiLanguage.description',
    keywords: 'dil arayüz language interface türkçe english uiLanguage' },
  { id: 'ledger-view', category: 'appearance', kind: 'row', component: LedgerViewRow, settingKey: SettingKey.LEDGER_VIEW,
    group: 'groups.theme', label: 'appearance.ledgerView.label', description: 'appearance.ledgerView.description',
    keywords: 'defter görünüm yeni arayüz tasarım klasik eski kayıt ledger view new interface design classic old record redesign ledgerView' },
  { id: 'theme', category: 'appearance', kind: 'row', component: ThemeRow, settingKey: SettingKey.THEME, scoped: true,
    group: 'groups.theme', label: 'appearance.theme.colorTheme.label', description: 'appearance.theme.colorTheme.description',
    keywords: 'tema renk koyu açık önizleme özel custom preview accent palette dark light color theme' },
  { id: 'density', category: 'appearance', kind: 'row', component: DensityRow, settingKey: SettingKey.UI_DENSITY, scoped: true,
    group: 'groups.theme', label: 'density.label', description: 'density.description',
    keywords: 'yoğunluk kompakt rahat compact comfortable boşluk spacing' },
  { id: 'font-size', category: 'appearance', kind: 'row', component: FontSizeRow, settingKey: SettingKey.FONT_SIZE, scoped: true,
    group: 'groups.theme', label: 'appearance.theme.fontSize.label', description: 'appearance.theme.fontSize.description',
    keywords: 'yazı boyutu font size küçük orta büyük small medium large büyüt küçült zoom fontSize' },
  { id: 'line-spacing', category: 'appearance', kind: 'row', component: LineSpacingRow, settingKey: SettingKey.LINE_HEIGHT, scoped: true,
    advanced: true, group: 'groups.advanced', label: 'appearance.theme.lineSpacing.label', description: 'appearance.theme.lineSpacing.description',
    keywords: 'satır aralığı line height spacing lineHeight' },
  { id: 'soft-wrap', category: 'appearance', kind: 'row', component: SoftWrapRow, settingKey: SettingKey.SOFT_WRAP, scoped: true,
    group: 'groups.theme', label: 'appearance.softWrap.label', description: 'appearance.softWrap.description',
    keywords: 'kaydır sar wrap kod code satır line' },
  { id: 'low-resource', category: 'appearance', kind: 'row', component: LowResourceRow, settingKey: SettingKey.LOW_RESOURCE_MODE, scoped: true,
    group: 'groups.theme', label: 'aibridge:performance.title', description: 'aibridge:performance.description',
    keywords: 'ram cpu bellek memory performans performance düşük kaynak low resource lowResourceMode gizli hidden görünüm view' },
  { id: 'user-message-color', category: 'appearance', kind: 'row', component: UserMessageColorRow, settingKey: SettingKey.USER_MESSAGE_COLOR, scoped: true,
    advanced: true, group: 'groups.advanced', label: 'appearance.messageColors.userMessage.label', description: 'appearance.messageColors.userMessage.description',
    keywords: 'renk mesaj color message balon bubble userMessageColor' },
  { id: 'message-navigator', category: 'appearance', kind: 'row', component: MessageNavigatorRow, settingKey: SettingKey.MESSAGE_NAVIGATOR, scoped: true,
    group: 'groups.conversation', label: 'appearance.messageNavigator.label', description: 'appearance.messageNavigator.description',
    keywords: 'gezgin navigator mesaj message atla jump' },
  { id: 'navigator-color', category: 'appearance', kind: 'row', component: NavigatorColorRow, settingKey: SettingKey.MESSAGE_NAVIGATOR_COLOR, scoped: true,
    advanced: true, group: 'groups.advanced', label: 'appearance.messageColors.navigator.label', description: 'appearance.messageColors.navigator.description',
    keywords: 'renk gezgin navigator color messageNavigatorColor' },
  { id: 'auto-scroll', category: 'appearance', kind: 'row', component: AutoScrollRow, settingKey: SettingKey.AUTO_SCROLL_THRESHOLD, scoped: true,
    group: 'groups.conversation', label: 'appearance.scrolling.autoScrollThreshold.label', description: 'appearance.scrolling.autoScrollThreshold.description',
    keywords: 'kaydırma otomatik scroll aşağı bottom autoScrollThreshold' },

  // Editor & diff
  { id: 'open-files-with', category: 'editor', kind: 'row', component: OpenFilesWithRow, settingKey: SettingKey.OPEN_FILES_WITH,
    label: 'cli.openFilesWith.label', description: 'cli.openFilesWith.description',
    keywords: 'dosya aç open file editor editör vscode' },
  { id: 'terminal-app', category: 'editor', kind: 'row', component: TerminalAppRow, settingKey: SettingKey.TERMINAL_APP,
    label: 'cli.terminal.app.label', description: 'cli.terminal.app.description',
    keywords: 'terminal uçbirim iterm kitty terminalApp' },
  { id: 'diff-auto-open', category: 'editor', group: 'diffView.sectionTitle', kind: 'row', component: DiffAutoOpenRow, settingKey: SettingKey.AUTO_OPEN_DIFF_ON_PERMISSION, scoped: true,
    label: 'diffView.autoOpen.label', description: 'diffView.autoOpen.description',
    keywords: 'diff fark otomatik aç review inceleme autoOpenDiffOnPermission' },

  // Integrations: the Jira and Bitbucket Data Center servers the board talks to.
  { id: 'jira-connection', category: 'integrations', kind: 'panel', component: JiraConnectionPanel,
    literalLabel: 'Jira', description: 'integrations.jiraDescription',
    keywords: 'jira atlassian data center server sunucu issue iş board pano personal access token pat anahtar adres address url bağlantı connection atlassian.json' },
  { id: 'bitbucket-connection', category: 'integrations', kind: 'panel', component: BitbucketConnectionPanel,
    literalLabel: 'Bitbucket', description: 'integrations.bitbucketDescription',
    keywords: 'bitbucket atlassian data center server sunucu pull request pr çekme isteği review inceleme http access token pat anahtar adres address url bağlantı connection' },
  { id: 'bitbucket-repositories', category: 'integrations', kind: 'panel', component: BitbucketRepositoriesPanel,
    label: 'integrations.repositories', description: 'integrations.repositoriesDescription',
    keywords: 'bitbucket repository depo repo klasör folder project proje remote origin clone klon git' },

  // Usage: what the built-in agent spent and is doing now, read from this computer's journals.
  { id: 'native-usage', category: 'usage', kind: 'panel', component: NativeUsagePanel,
    label: 'usage.title', description: 'usage.description',
    keywords: 'kullanım jeton token tokens usage önbellek cache maliyet cost tüketim günlük daily' },
  { id: 'native-monitor', category: 'usage', kind: 'panel', component: NativeMonitorPanel,
    label: 'monitor.title', description: 'monitor.description',
    keywords: 'izleme monitör monitor durum status canlı live çalışan running tekrar retry bekleme wait önbellek cache mcp işlem process günlük journal hata error' },

  // Devices & system: this computer while the app runs, other devices, and the console command.
  // Voice control: the bar over every program that listens and uses the computer.
  { id: 'voice-control', category: 'voice', kind: 'panel', component: VoiceControlPanel,
    label: 'voice:title', description: 'voice:settings.about',
    keywords: 'voice control ses sesli kontrol alkış clap çubuk bar görünüm skin köşe place renk colour çizim marks fare mouse bilgisayar computer use mikrofon microphone konuş talk speak hands free skydive kısayol shortcut hotkey uyandırma wake word onay confirm ekran screen display monitör monitor' },
  { id: 'voice-speech', category: 'voice', kind: 'panel', component: VoiceSpeechPanel,
    label: 'voice:settings.speechTitle', description: 'voice:settings.speechAbout',
    keywords: 'whisper speech to text konuşma tanıma dikte dictation offline çevrimdışı yerel local model indir download dil language' },
  { id: 'voice-model', category: 'voice', kind: 'panel', component: VoiceModelPanel,
    label: 'voice:settings.modelTitle', description: 'voice:settings.modelAbout',
    keywords: 'model profil profile provider sağlayıcı talimat instructions hız speed token sınır limit harcama cost money para fiyat price costLimit live canlı realtime gerçek zamanlı gemini omni sesli cevap liveModel' },
  { id: 'voice-memory', category: 'voice', kind: 'panel', component: VoiceMemoryPanel,
    label: 'voice:settings.routines', description: 'voice:settings.routinesHint',
    keywords: 'routine rutin memory hafıza geçmiş history unut forget öğren learn' },
  { id: 'start-with-system', category: 'system', kind: 'row', component: StartWithSystemRow,
    label: 'voice:settings.startWithSystem', description: 'voice:settings.startWithSystemHint',
    keywords: 'startup autostart sign in login boot windows ile başlat açılış başlangıç oturum otomatik' },
  { id: 'keep-awake', category: 'system', kind: 'row', component: KeepAwakeRow, settingKey: SettingKey.KEEP_AWAKE,
    label: 'general.keepAwake.label', description: 'general.keepAwake.description',
    keywords: 'uyku uyut uyanık sleep awake bekleme standby güç power enerji energy keepAwake' },
  { id: 'keep-screen-awake', category: 'system', kind: 'row', component: KeepScreenAwakeRow, settingKey: SettingKey.KEEP_SCREEN_AWAKE,
    label: 'general.keepScreenAwake.label', description: 'general.keepScreenAwake.description',
    keywords: 'ekran kilit kilitlenme kilitsiz lock screen display monitör monitor ekran koruyucu screensaver uyanık awake idle boşta keepScreenAwake' },
  { id: 'remote-access', category: 'system', kind: 'row', component: RemoteAccessRow,
    label: 'remote.title', description: 'remote.description',
    keywords: 'remote access uzaktan erişim telefon phone device cihaz pairing eşleştirme tailscale network ağ port server sunucu' },
  { id: 'aib-command', category: 'system', kind: 'row', component: AibCommandRow,
    label: 'aibCommand.label', description: 'aibCommand.description',
    keywords: 'aib cli komut satırı command line terminal konsol console headless claude -p print path yol kur install shell kabuk betik script' },
  // The office: the shared room of everyone on the office server, and the server's address.
  { id: 'office', category: 'system', kind: 'row', component: OfficeRow,
    label: 'officeRoom.label', description: 'officeRoom.description',
    keywords: 'office room desk colleagues presence leaderboard tokens ofis oda masa arkadaşlar çevrimiçi sıralama token' },
  { id: 'office-status', category: 'system', kind: 'row', component: OfficeStatusRow,
    label: 'officeRoom.statusLabel', description: 'officeRoom.statusDescription',
    keywords: 'office active computer away idle lock meeting calendar outlook busy out of office status ofis bilgisayar başında uzakta boşta kilit toplantı takvim izin durum' },
  { id: 'office-server', category: 'system', kind: 'row', component: OfficeServerRow,
    label: 'officeRoom.serverLabel', description: 'officeRoom.serverDescription',
    keywords: 'office server address url host port ofis sunucu adres' },

  // About & diagnostics
  { id: 'update-version', category: 'about', group: 'aibridge:updates.title', kind: 'row', component: UpdateVersionRow,
    label: 'aibridge:updates.version',
    keywords: 'sürüm version güncelleme update kurulu installed' },
  { id: 'check-updates-on-start', category: 'about', group: 'aibridge:updates.title', kind: 'row', component: CheckForUpdatesOnStartRow, settingKey: SettingKey.CHECK_FOR_UPDATES_ON_START,
    label: 'aibridge:updates.checkOnStartLabel', description: 'aibridge:updates.checkOnStartDescription',
    keywords: 'güncelleme update otomatik açılış başlangıç start startup denetle kontrol checkForUpdatesOnStart' },
  { id: 'auto-install-updates', category: 'about', group: 'aibridge:updates.title', kind: 'row', component: AutoInstallUpdatesRow, settingKey: SettingKey.AUTO_INSTALL_UPDATES,
    label: 'aibridge:updates.autoInstallLabel', description: 'aibridge:updates.autoInstallDescription',
    keywords: 'güncelleme update otomatik automatic yükle install boşta idle kendiliğinden yeniden başlat restart arka plan background autoInstallUpdates' },
  { id: 'update-channel', category: 'about', group: 'aibridge:updates.title', kind: 'row', component: UpdateChannelRow, settingKey: SettingKey.UPDATE_CHANNEL,
    label: 'aibridge:updates.channelLabel', description: 'aibridge:updates.channelDescription',
    keywords: 'kanal channel beta kararlı stable erken early sürüm release güncelleme update updateChannel' },
  { id: 'check-for-updates', category: 'about', group: 'aibridge:updates.title', kind: 'row', component: CheckForUpdatesRow,
    label: 'aibridge:updates.checkNow',
    keywords: 'güncelle güncelleme update yeni sürüm new version yükle install yeniden başlat restart denetle kontrol' },
  { id: 'dev-tools', category: 'about', group: 'groups.diagnostics', kind: 'row', component: DevToolsRow,
    label: 'ide.devTools.label', description: 'ide.devTools.description',
    keywords: 'devtools geliştirici araçları developer tools console konsol f12 inspect hata ayıklama debug debugging' },
  { id: 'retained-tasks', category: 'about', group: 'groups.diagnostics', kind: 'row', component: RetainedTasksRow,
    label: 'retention.title', description: 'retention.description',
    keywords: 'retention saklama worktree retained disk temizlik cleanup sil delete görev task dosya files blobs depolama storage' },
  { id: 'environment', category: 'about', group: 'groups.diagnostics', kind: 'row', component: EnvironmentRow,
    label: 'about.versionInfo.environment',
    keywords: 'webview web view sürüm version işletim sistemi os platform environment ortam' },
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
  if (label.split(/[^\p{L}\p{N}]+/u).includes(word)) return 7;
  if (startsWord(label, word)) return 6;
  if (word.length >= 4 && label.includes(word)) return 5;
  if (startsWord(keywords, word)) return 4;
  if (startsWord(rest, word)) return 2;
  if (word.length >= 4 && (keywords.includes(word) || rest.includes(word))) return 1;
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
        entry.agent ? HARNESS_LABELS[entry.agent] : '',
      ].join(' '));
      const scores = words.map((word) => wordScore(word, label, keywords, rest));
      if (scores.includes(0)) return null;
      return { entry, order, score: scores.reduce((sum, score) => sum + score, 0) };
    })
    .filter((match): match is { entry: SettingEntry; order: number; score: number } => match !== null)
    .sort((a, b) => b.score - a.score || a.order - b.order)
    .map((match) => match.entry);
}
