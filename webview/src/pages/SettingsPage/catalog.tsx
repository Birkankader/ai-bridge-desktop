import type { ComponentType } from 'react';
import type { TFunction } from 'i18next';
import { isMac, isRemotePage } from '@/config/environment';
import { SUPPORTED_LOCALES } from '@/i18n/languageMap';
import { HARNESS_LABELS, type HarnessId } from '@/shared';
import { SettingKey } from '@/types/settings';
import { searchItems, type SearchResult, type SearchText } from '@/utils/textSearch';
import { availableCategories, categoryById, type CategoryId } from './categories';
import { McpServersPanel } from './McpServersPanel';
import { HarnessRow } from './Model/HarnessRow';
import { NativeEndpointRow } from './Model/NativeEndpointRow';
import { NativeConnectionTitle } from './Model/NativeConnectionTitle';
import { CapabilitiesTitle, HelperModelsTitle } from './Model/ProfileBoxTitle';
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
import { CodexStatusPanel, DeepSeekStatusPanel, OpenCodeStatusPanel } from './Harnesses';
import { ClaudeStatusPanel } from './Harnesses/ClaudeStatusPanel';
import { ResponseLanguageRow } from './Chat/ResponseLanguageRow';
import { SendKeyRow } from './Chat/SendKeyRow';
import { EnterWhileRunningRow } from './Chat/EnterWhileRunningRow';
import { FileCheckpointingRow } from './Chat/FileCheckpointingRow';
import { RespectGitignoreRow } from './Chat/RespectGitignoreRow';
import { FileSuggestionRow } from './Chat/FileSuggestionRow';
import { ComputerUseRow } from './Chat/ComputerUseRow';
import { BrowserBridgeSetupRow } from './Chat/BrowserBridgeSetupRow';
import { CommandSandboxRow } from './Chat/CommandSandboxRow';
import { AppChecksPanel } from './Permissions/AppChecksPanel';
import { FullAccessNetworkRow } from './Permissions/FullAccessNetworkRow';
import { ReadDenyRow } from './Permissions/ReadDenyRow';
import { ComputerUseFullControlRow } from './Chat/ComputerUseFullControlRow';
import { ComputerUseLowEffortRow } from './Chat/ComputerUseLowEffortRow';
import { GenerateChatTitlesRow } from './Chat/GenerateChatTitlesRow';
import { PromptSuggestionsRow } from './Chat/PromptSuggestionsRow';
import { IdleCompactionRow } from './Chat/IdleCompactionRow';
import { WebToolsRow } from './Chat/WebToolsRow';
import { ChatPaginationRow } from './Chat/ChatPaginationRow';
import { ConcurrentChatsRow } from './Chat/ConcurrentChatsRow';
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
import { BitbucketConnectionPanel, ConfluenceConnectionPanel, JiraConnectionPanel } from './Integrations/AtlassianConnectionPanel';
import { OpenFilesWithRow } from './Editor/OpenFilesWithRow';
import { TerminalAppRow } from './Editor/TerminalAppRow';
import { DiffAutoOpenRow } from './Editor/DiffAutoOpenRow';
import { AutoTextLanguageRow } from './Appearance/AutoTextLanguageRow';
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
import { VoiceOpenRow } from './Voice/VoiceOpenRow';
import { VoiceShortcutRow } from './Voice/VoiceShortcutRow';
import {
  VoiceClapRow, VoiceConfirmRow, VoiceDisplayRow, VoiceModeRow, VoiceMouseRow, VoicePaceRow, VoiceResumeRow, VoiceSpeakRow, VoiceWakeWordRow,
} from './Voice/VoiceWorkRows';
import { VoiceMarkColourRow, VoiceMarkSizeRow, VoicePlaceRow, VoiceSkinRow } from './Voice/VoiceLookRows';
import { VoiceLanguageRow, VoiceMicrophoneRow, VoiceSpeechRow } from './Voice/VoiceHearingRows';
import {
  VoiceCostRow, VoiceInstructionsRow, VoiceLiveModelRow, VoiceModelRow, VoiceProfileRow, VoiceTokenLimitRow,
} from './Voice/VoiceModelRows';
import { VoiceMemoryPanel } from './Voice/VoiceMemoryPanel';
import { OfficeRow } from './Advanced/OfficeRow';
import { OfficeServerRow } from './Advanced/OfficeServerRow';
import { OfficeStatusRow } from './Advanced/OfficeStatusRow';
import { AibCommandRow } from './Advanced/AibCommandRow';
import { StartWithSystemRow } from './Voice/StartWithSystemRow';
import { EnvironmentRow } from './About/EnvironmentRow';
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
 * to forget. Adding a setting means a row component plus one entry here. The pages themselves are
 * in categories.ts.
 */

export * from './categories';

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
  /** A label shown as is: an identifier the user types, such as `CLAUDE_CONFIG_DIR`, or a product's own name. */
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
  /** The row saves per project, so its page shows the scope tabs, and "This project" shows only such rows. */
  scoped?: boolean;
  /**
   * With `scoped`: only the external agents read a project's own value (a repository must not switch
   * it for the built-in one), so "This project" leaves the row out while the project uses AI Bridge.
   */
  externalPerProject?: true;
  /**
   * The switch without which this row changes nothing: its page draws the row only while that is on
   * (or for someone who came for it), and search always finds it.
   */
  shownWhile?: SettingKey;
  /**
   * Other pages on which people look for this setting first: each has a link to it at its foot
   * (`RelatedSettings`). For a setting that readers were seen to miss, a few on a page at most.
   */
  soughtOn?: CategoryId[];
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

/** A setting of the computer the app runs on, which a paired device does not show. */
const onThisComputer = () => !isRemotePage();

export const SETTINGS_ENTRIES: SettingEntry[] = [
  // Agents & models: the agent for new chats, then one agent's settings at a time.
  { id: 'harness', category: 'model', kind: 'row', component: HarnessRow, settingKey: SettingKey.HARNESS, scoped: true,
    label: 'cli.harness.defaultAgent', description: 'cli.harness.description',
    keywords: 'agent ajan default varsayılan native ai bridge opencode deepseek codex acp harness claude code geç hep hangi başla asistan assistant cevapla yanıtla seç tercih başka yerine yerleşik builtin motor engine runtime switch' },
  { id: 'native-profiles', category: 'model', agent: 'native', kind: 'panel', component: NativeProfilesPanel,
    group: 'native.connectionTitle', label: 'native.profilesTitle', description: 'native.profilesDescription',
    keywords: 'native profil profile provider sağlayıcı hesap connection bağlantı add ekle rename yeniden adlandır duplicate çoğalt delete sil active etkin birden fazla yapay zeka iş ev ayrı api ikinci iki farklı başka çoklu multiple account switch geç kopyala kişisel şirket' },
  { id: 'native-preset', category: 'model', agent: 'native', kind: 'row', component: NativeProviderPresetRow,
    group: 'native.connectionTitle', label: 'native.preset', description: 'native.presetDescription',
    keywords: 'native sağlayıcı provider preset hazır openai anthropic openrouter deepseek custom özel yerine geç hangi firma yapay zeka bağlan chatgpt gpt gemini başka şirket marka vendor tedarikçi servis service switch' },
  { id: 'native-protocol', category: 'model', agent: 'native', kind: 'row', component: NativeProtocolRow,
    group: 'native.connectionTitle', label: 'native.protocol', description: 'native.protocolDescription',
    keywords: 'native protokol protocol anthropic messages openai chat completions api format responses bağlantı connection tür tip type sunucu server anlaşma şekil şekli yanlış uyumlu uyumsuz compatible standart wire schema' },
  { id: 'native-endpoint', category: 'model', agent: 'native', kind: 'row', component: NativeEndpointRow,
    group: 'native.connectionTitle', groupTitle: NativeConnectionTitle,
    label: 'native.endpoint', description: 'native.endpointDescription',
    keywords: 'native ai bridge gateway ağ geçidi endpoint url openai_chat_completions anthropic_messages global proxy vekil sunucu server adres address base link gir yazılıyor şirket yapay zeka custom özel kendi api bağlan host localhost local lokal yerel ollama lmstudio vllm litellm' },
  { id: 'native-api-key', category: 'model', agent: 'native', kind: 'row', component: NativeApiKeyRow,
    group: 'native.connectionTitle', label: 'native.apiKey', description: 'native.apiKeyDescription',
    keywords: 'native api key anahtar token credential secret kimlik global şifre parola password sk başlayan kod yapıştır yazılıyor gir verdikleri yapay zeka apikey byok bearer geçersiz invalid 401 unauthorized yetkisiz yenile hata openai' },
  { id: 'native-model', category: 'model', agent: 'native', kind: 'row', component: NativeModelRow,
    group: 'native.connectionTitle', label: 'native.model', description: 'native.modelDescription',
    keywords: 'native model gateway model kimliği global varsayılan default yeni tüm sohbetler bulunamadı found glm qwen gpt kimi llama gemini custom özel yerine seç başka hangi id isim liste hep başla' },
  { id: 'native-test', category: 'model', agent: 'native', kind: 'row', component: NativeProviderTestRow,
    group: 'native.connectionTitle', label: 'native.test', description: 'native.testDescription',
    keywords: 'native test bağlantı connection doğrula verify global key anahtar api çalışıyor anla ulaş dene bağlan bağlandı bağlanmıyor bak cevap yanıt geliyor gelmiyor veriyor hata ping kontrol check' },
  { id: 'native-sign-in', category: 'model', agent: 'native', kind: 'row', component: NativeSignInRow,
    group: 'native.connectionTitle', label: 'native.signIn.label', description: 'native.signIn.description',
    keywords: 'native oauth sign in login oturum aç giriş abonelik subscription pkce device code cihaz kodu token issuer client id istemci sso şirket hesap account anahtarsız gir kendi kurumsal auth authentication kimlik doğrulama openid oidc okta keycloak entra microsoft logout çıkış' },
  { id: 'native-side-model', category: 'model', agent: 'native', kind: 'row', component: NativeSideModelRow,
    group: 'native.helperModelsTitle', groupTitle: HelperModelsTitle, groupDescription: 'native.helperModelsDescription', label: 'native.sideModel', description: 'native.sideModelDescription',
    keywords: 'native side model yan model ucuz cheap title başlık commit message mesaj sideModel small fast ufak küçük hızlı iş basit bak tasarruf yardımcı ikincil secondary hafif mini haiku flash lite ekonomik para' },
  { id: 'native-summary-model', category: 'model', agent: 'native', kind: 'row', component: NativeSummaryModelRow,
    advanced: true, group: 'groups.advanced', label: 'native.summariesUseSideModel', description: 'native.summariesUseSideModelDescription',
    keywords: 'native side model yan model summary özet compaction sıkıştırma cheap ucuz summariesUseSideModel compact konuşma kısalt para yakıyor harcıyor haiku yap summarize toparla tasarruf pahalı hafif' },
  { id: 'native-embedding-model', category: 'model', soughtOn: ['tools', 'memory'], agent: 'native', kind: 'row', component: NativeEmbeddingModelRow,
    advanced: true, group: 'groups.advanced', label: 'native.embeddingModel', description: 'native.embeddingModelDescription',
    keywords: 'native embedding vektör vector semantic anlamsal search_code code index dizin embeddingModel codebase indexing indeks kod taban bul bulamıyor kelime tut tarif yer tam ad isim ara search proje repo rag benzer' },
  { id: 'native-transcription-model', category: 'model', soughtOn: ['voice'], agent: 'native', kind: 'row', component: NativeTranscriptionModelRow,
    group: 'native.helperModelsTitle', label: 'native.transcriptionModel', description: 'native.transcriptionModelDescription',
    keywords: 'native speech to text konuşma ses sesle yazma dikte dictation voice microphone mikrofon whisper transcription transkripsiyon konuşulan dil spoken language transcriptionModel transcriptionLanguage composer prompt mesaj konuşarak konuş yazdır whatsapp stt asr söyle dinle kayıt tanıma recognition mic sesli çevir anlat klavyesiz düğme' },
  { id: 'native-context-window', category: 'model', soughtOn: ['memory'], agent: 'native', kind: 'row', component: NativeContextWindowRow,
    group: 'native.capabilitiesTitle', groupTitle: CapabilitiesTitle, label: 'native.contextWindow', description: 'native.contextWindowDescription',
    keywords: 'native context bağlam window pencere token kapasite capacity limit boyut boyutu büyüklük size 200k 1m 128k 256k yanlış destekliyor hemen doldu doluyor length uzunluk max maksimum milyon sığmıyor yetmiyor aşıldı exceeded genişlet arttır' },
  { id: 'native-compact-at', category: 'model', soughtOn: ['chat'], agent: 'native', kind: 'row', component: NativeCompactAtRow,
    advanced: true, group: 'groups.advanced', label: 'native.compactAt', description: 'native.compactAtDescription',
    keywords: 'native working budget çalışma bütçesi compaction özet summary sıkıştırma token compactAt context bağlam auto compact autocompact erken geç konuşma uzun uzayınca hemen kısalt toparla özetliyor zaman otomatik eşik threshold sınır limit yüzde' },
  { id: 'native-image-input', category: 'model', agent: 'native', kind: 'row', component: NativeImageInputRow,
    group: 'native.capabilitiesTitle', label: 'native.imageInput', description: 'native.imageInputDescription',
    keywords: 'native image görsel vision multimodal input girdi yetenek capability resim resmi fotoğraf foto atınca attığım atamıyorum hata veriyor destek desteklemiyor gör görmüyor göremiyor görüntü screenshot yapıştır gönder okuyamıyor anlamıyor' },
  { id: 'native-reasoning-effort', category: 'model', agent: 'native', kind: 'row', component: NativeReasoningEffortRow,
    group: 'native.capabilitiesTitle', label: 'native.reasoningEffort', description: 'native.reasoningEffortDescription',
    keywords: 'native reasoning effort reasoningEffort reasoning_effort düşünme düzeyi thinking low high max uzun düşün hızlı yavaş cevap zor soru kafa çalıştır level seviye extended ultrathink derin akıl akıllı efor medium muhakeme bekletiyor' },
  { id: 'native-command-env', category: 'model', soughtOn: ['tools', 'system'], agent: 'native', kind: 'row', component: NativeCommandEnvRow,
    advanced: true, group: 'groups.advanced', label: 'native.commandEnv', description: 'native.commandEnvDescription',
    keywords: 'native command komut env environment ortam CARGO_HOME JAVA_HOME build toolchain global java jdk maven gradle python node path terminal bulamıyor bulunamadı görmüyor gör tanım tanınmıyor variable sdk android_home found export derlenmiyor' },
  { id: 'native-system-prompt', category: 'model', soughtOn: ['memory'], agent: 'native', kind: 'row', component: NativeSystemPromptRow,
    label: 'native.systemPrompt', description: 'native.systemPromptDescription',
    keywords: 'system prompt sistem promptu istem talimat instructions identity kimlik ~/.ai-bridge/native-system-prompt.md rules ai custom kural temel huy suyunu davranış davran kişilik karakter persona personality behavior üslup tarz rol role yönerge özel sıfırla varsayılana dön' },
  { id: 'native-child-concurrency', category: 'model', agent: 'native', kind: 'row', component: NativeChildConcurrencyRow, settingKey: SettingKey.NATIVE_CHILD_CONCURRENCY,
    advanced: true, group: 'groups.advanced', label: 'native.childConcurrency', description: 'native.childConcurrencyDescription',
    keywords: 'alt ajan child agent subagent paralel parallel eşzamanlı concurrent concurrency aynı anda kuyruk queue delegate_task görev panosu task board 429 nativeChildConcurrency sayı arttır artır azalt yardımcı bot tek hepsi birden max maksimum limit sınır kaç çoklu bekliyor rate worker swarm sırayla' },
  { id: 'native-headers', category: 'model', agent: 'native', kind: 'row', component: NativeHeadersRow,
    advanced: true, group: 'groups.advanced', label: 'native.headers', description: 'native.headersDescription',
    keywords: 'native headers başlık başlıklar http request istek gateway ağ geçidi gelişmiş advanced json custom özel ekstra extra fazladan proxy şirket kurum departman birim kod ad git giderken yolla tenant organization üstbilgi' },
  { id: 'native-extra-body', category: 'model', agent: 'native', kind: 'row', component: NativeExtraBodyRow,
    advanced: true, group: 'groups.advanced', label: 'native.extraBody', description: 'native.extraBodyDescription',
    keywords: 'native extraBody extra body gövde istek request tool_stream clear_thinking thinking gelişmiş advanced json temperature sıcaklık top_p top_k seed penalty parametre parameter sampling fazladan ekstra yolla gönder özel custom payload yaratıcı enable_thinking service_tier chat_template_kwargs' },
  { id: 'native-prompt-cache-key', category: 'model', agent: 'native', kind: 'row', component: NativePromptCacheKeyRow,
    advanced: true, group: 'groups.advanced', label: 'native.promptCacheKey', description: 'native.promptCacheKeyDescription',
    keywords: 'native prompt_cache_key promptCacheKey önbellek cache anahtar key session x-session-affinity gelişmiş advanced prompt caching tutmuyor mesaj baştan para harcıyor yakıyor hit miss düşük pahalı tasarruf ucuz fatura sticky token tekrar' },
  { id: 'claude-status', category: 'model', agent: 'claude', kind: 'panel', component: ClaudeStatusPanel,
    label: 'harnesses.title', description: 'harnesses.description',
    keywords: 'agent ajan harness claude code kurulu installed durum status yüklü yükle yüklenir indir kur setup download yok var found detect algıla bulamıyor bulunamadı görmüyor eksik missing çıkmıyor çalışmıyor npm' },
  { id: 'default-model', category: 'model', agent: 'claude', kind: 'row', component: DefaultModelRow, settingKey: 'model', scoped: true,
    label: 'cli.model.label', description: 'cli.model.description',
    keywords: 'model varsayılan opus sonnet haiku fable /model claude cli hep sefer seferinde açıl gel geliyor seç seçili bıktım ucuz başla baştan sürekli sabit otomatik ilk hangi tercih preferred' },
  { id: 'sync-model', category: 'model', agent: 'claude', kind: 'row', component: SyncModelRow, settingKey: SettingKey.SYNC_MODEL_TO_DEFAULT, scoped: true,
    label: 'cli.model.syncToDefault.label', description: 'cli.model.syncToDefault.description',
    keywords: 'model eşitle senkron /model syncModelToDefault claude cli remember last kalıcı reset resetleniyor sıfırlanıyor son seç seçtiğim seçim kalsın kere eski dönüyor unut hatırla kaydet persist sakla koru' },
  { id: 'text-only-models', category: 'model', agent: 'claude', kind: 'row', component: TextOnlyModelsRow, settingKey: SettingKey.TEXT_ONLY_MODELS, scoped: true,
    advanced: true, group: 'groups.advanced', label: 'general.textOnlyModels.label', description: 'general.textOnlyModels.description',
    keywords: 'görsel resim image vision metin textOnlyModels claude cli resmi foto fotoğraf attığım attım anlamıyor desteklemiyor destek bilmiyor görmüyor göremiyor okuyamıyor ocr non text çevir screenshot picture photo' },
  { id: 'chat-completions-image-models', category: 'model', agent: 'claude', kind: 'row', component: ChatCompletionsImageModelsRow, settingKey: SettingKey.CHAT_COMPLETIONS_IMAGE_MODELS, scoped: true,
    advanced: true, group: 'groups.advanced', label: 'general.chatCompletionsImageModels.label', description: 'general.chatCompletionsImageModels.description',
    keywords: 'görsel resim image vision openai gateway ağ geçidi chat completions chatCompletionsImageModels claude cli foto fotoğraf at atınca 400 hata veriyor reddediyor format api gönder yolla git gitmiyor başka öbür yol adres sunucu endpoint' },
  { id: 'cli-version', category: 'model', soughtOn: ['about'], agent: 'claude', kind: 'row', component: CliVersionRow,
    label: 'about.versionInfo.cliVersion',
    keywords: 'sürüm version güncelle update claude update cli upgrade yükselt eski güncel kaçıncı kalmış geride outdated code bak' },
  { id: 'cli-path', category: 'model', agent: 'claude', kind: 'row', component: CliPathRow, settingKey: SettingKey.CLI_PATH,
    label: 'cli.path.label', description: 'cli.path.description',
    keywords: 'claude yol path çalıştırılabilir executable cli cliPath exe claude.exe elle manuel göster yüklü kurulu bulamıyor görmüyor başka disk yer konum location seç custom özel binary which where' },
  { id: 'terminal-app', category: 'model', soughtOn: ['system'], agent: 'claude', kind: 'row', component: TerminalAppRow, settingKey: SettingKey.TERMINAL_APP,
    label: 'cli.terminal.app.label', description: 'cli.terminal.app.description',
    keywords: 'terminal uçbirim iterm kitty terminalApp cmd yerine powershell açılsın git bash external wezterm kullan konsol console shell windows alacritty warp ghostty wsl' },
  { id: 'claude-config-dir', category: 'model', agent: 'claude', kind: 'row', component: ClaudeConfigDirRow, scoped: true,
    advanced: true, group: 'groups.advanced', literalLabel: 'CLAUDE_CONFIG_DIR', description: 'general.configDir.description',
    keywords: 'config yapılandırma klasör dizin directory .claude hesap account claude settings settings.json multi çoklu iki ikinci öbür farklı geç taşı yer konum location duruyor dosya folder profil home' },
  { id: 'file-checkpointing', category: 'model', soughtOn: ['chat'], advanced: true, agent: 'claude', kind: 'row', component: FileCheckpointingRow, settingKey: 'fileCheckpointingEnabled', scoped: true,
    group: 'groups.advanced', label: 'general.fileCheckpointing.label', description: 'general.fileCheckpointing.description',
    keywords: 'checkpoint rewind geri al alma almak kontrol noktası fileCheckpointingEnabled kod boz bozdu bozarsa eski hal dön döndür getir kurtar önceki yaptığı restore undo revert rollback snapshot yedek backup çıkmıyor' },
  { id: 'respect-gitignore', category: 'model', advanced: true, agent: 'claude', kind: 'row', component: RespectGitignoreRow, settingKey: 'respectGitignore', scoped: true,
    group: 'groups.advanced', label: 'general.respectGitignore.label', description: 'general.respectGitignore.description',
    keywords: 'gitignore git yoksay ignore dosya file respectGitignore node_modules gereksiz lüzumsuz çıkıyor çıkmasın yazınca seç görün görünmesin hariç exclude dist filtre çöp mention autocomplete öneri kalabalık' },
  { id: 'api-connection', category: 'model', agent: 'claude', kind: 'panel', component: UserEnvironment,
    label: 'connection.title', description: 'connection.description',
    keywords: 'api anahtar key token bağlantı connection ANTHROPIC_BASE_URL ANTHROPIC_AUTH_TOKEN ANTHROPIC_MODEL ortam değişkeni environment url base sunucu şirket bağlan geç şifre gir kendi ver z.ai glm abonelik yerine gateway proxy endpoint adres env yazılır' },
  { id: 'opencode-status', category: 'model', agent: 'opencode', kind: 'panel', component: OpenCodeStatusPanel,
    label: 'harnesses.title', description: 'harnesses.description',
    keywords: 'agent ajan harness opencode acp kur install güncelle update sürüm version konum path executable setup detect found bende var yok liste çıkmıyor yükle yüklü yüklenir indir download bulamıyor bulunamadı görmüyor algıla eksik kurulu çalışmıyor' },
  { id: 'deepseek-status', category: 'model', agent: 'deepseek', kind: 'panel', component: DeepSeekStatusPanel,
    label: 'harnesses.title', description: 'harnesses.description',
    keywords: 'agent ajan harness deepseek dsh acp kur install güncelle update sürüm version konum path executable bulamadı bulunamadı bulamıyor yükle yüklü yüklenir indir indirilir çalışmıyor cli yok var setup download detect found kurulu görmüyor eksik çıkmıyor' },
  { id: 'codex-status', category: 'model', agent: 'codex', kind: 'panel', component: CodexStatusPanel,
    label: 'harnesses.title', description: 'harnesses.description',
    keywords: 'agent ajan harness codex codex-acp openai chatgpt gpt acp kur install güncelle update sürüm version konum path executable bende var yok görmüyor yükle yükleniyor yüklü indir çalışmıyor bulamıyor bulunamadı setup download detect found kurulu eksik cli çıkmıyor algıla' },

  // Permissions: what any agent may do without asking, and what a question shows.
  { id: 'command-sandbox', category: 'permissions', kind: 'row', component: CommandSandboxRow, settingKey: SettingKey.COMMAND_SANDBOX,
    label: 'general.commandSandbox.label', description: 'general.commandSandbox.description',
    keywords: 'sandbox kum havuzu appcontainer izole isolation ağ network erişim access denied windows komut command commandSandbox çalıştırdığı bilgisayar bozmasın dış dışında klasör dosya yazamıyor elini uzatmasın geri kalan dokunmasın korumalı alan güvenli zarar engellendi internet izolasyon' },
  { id: 'full-access-network', category: 'permissions', shownWhile: SettingKey.COMMAND_SANDBOX, kind: 'row', component: FullAccessNetworkRow, settingKey: SettingKey.FULL_ACCESS_NETWORK,
    label: 'permissions.fullAccessNetwork.label', description: 'permissions.fullAccessNetwork.description',
    keywords: 'tam erişim full access bypass ağ network internet indirme download sandbox windows komut command fullAccessNetwork auto-run npm install yok serbest bırakınca çıkmasın yetkili yetkiliyken kesik pip paket nuget indiremiyor bağlanamıyor çıkamıyor offline' },
  { id: 'read-deny', category: 'permissions', kind: 'row', component: ReadDenyRow, settingKey: SettingKey.NATIVE_READ_DENY,
    label: 'permissions.readDeny.label', description: 'permissions.readDeny.description',
    keywords: 'deny read never okumadığı yasak okuma gizli secret env pem ssh anahtar key dosya file pattern desen gitignore nativeReadDeny bakmasın şifre görmesin .cursorignore okumasın parola password ignore exclude hariç .aiignore hassas sensitive sakla gizle erişmesin sertifika credentials açmasın engelle' },
  { id: 'default-mode', category: 'permissions', soughtOn: ['chat'], kind: 'row', component: DefaultModeRow, settingKey: 'permissions.defaultMode', scoped: true,
    label: 'permissions.defaultMode.label', description: 'permissions.defaultMode.description',
    keywords: 'varsayılan giriş modu default input mode izin onay plan auto accept edits bypass atla tam erişim full access defaultMode onaysız otomatik sormadan sorma approve without asking hep açılsın seferinde kabul alıyorum yolo başlasın hatırlasın kalıcı elle permission dangerously skip yetki' },
  { id: 'diff-auto-open', category: 'permissions', soughtOn: ['appearance'], kind: 'row', component: DiffAutoOpenRow, settingKey: SettingKey.AUTO_OPEN_DIFF_ON_PERMISSION, scoped: true,
    label: 'diffView.autoOpen.label', description: 'diffView.autoOpen.description',
    keywords: 'diff fark otomatik aç review inceleme autoOpenDiffOnPermission sorarken kocaman kod pencere çıkıyor evet demeden neyi değiştirdiğini değiştireceğini göreyim hemen göstersin açılmasın popup preview önizleme karşılaştır kaplıyor fırlıyor view değişiklik görünümü' },
  { id: 'tool-approvals', category: 'permissions', kind: 'panel', component: ToolApprovalsPanel,
    label: 'toolApprovals.title', description: 'toolApprovals.description',
    keywords: 'araç onay onaylar tool approval approvals ask every time her seferinde sor once per chat sohbette bir kez always her zaman bir kez sor sonra hep izin grant grants saved kayıtlı mcp web fetch search düzenleme edits komut commands git native-permission-rules otomatik onaysız sormadan sorma auto approve automatically without asking durmadan istiyo istiyor dosya allow basmaktan bıktım sürekli devamlı soruyor sormasın evet permission yetki confirm kabul auto-run' },
  { id: 'app-checks', category: 'permissions', kind: 'panel', component: AppChecksPanel,
    label: 'appChecks.title', description: 'appChecks.description',
    keywords: 'force push zorla git reset hard clean silme silmeden önce sor delete geri alınamayan irreversible drop table disk sır gizli secret parola password kilit dosyası lock file cargo.lock package-lock hook denetim kontrol check native-app-hooks dönüşü olmayan bişey yapmasın sormadan dedim yine soruyor tehlikeli iş mutlaka sorsun yanlışlıkla silmesin riskli rm koruma dangerous destructive veritabanı' },
  { id: 'permission-rules', category: 'permissions', kind: 'panel', component: PermissionRulesPanel,
    label: 'permissionRules.title', description: 'permissionRules.description',
    keywords: 'komut kuralı komut kuralları command rule rules prefix önek her zaman izin ver always allow approvals onaylar deny block never engelle yasak yasakla reddet native-permission-rules npm test bi daha sormasın git push verdiğim izni geri alayım hiç çalıştırmasın allowlist whitelist blacklist denylist permissions istisna' },

  // Chat & notifications: how a conversation behaves, what it looks like, and how it tells you it is done.
  { id: 'response-language', category: 'chat', soughtOn: ['appearance'], kind: 'row', component: ResponseLanguageRow, settingKey: 'language', scoped: true, externalPerProject: true,
    label: 'general.language.label', description: 'general.language.description',
    keywords: 'dil yanıt cevap response language türkçe ingilizce turkish english konuş ver veriyor anlat lisan almanca fransızca arapça german reply answer speak çevir cevapla yabancı' },
  { id: 'send-key', category: 'chat', kind: 'row', component: SendKeyRow, settingKey: SettingKey.USE_CTRL_ENTER_TO_SEND, scoped: true,
    label: 'general.useCtrlEnterToSend.label', description: 'general.useCtrlEnterToSend.description',
    keywords: 'enter gönder send ctrl cmd klavye keyboard kısayol shortcut useCtrlEnterToSend submit newline line bas basınca mesaj gidiyor alt satır geç yanlışlıkla kazara yarım shift tuş multiline paragraf return' },
  { id: 'enter-while-running', category: 'chat', kind: 'row', component: EnterWhileRunningRow, settingKey: SettingKey.ENTER_WHILE_RUNNING, scoped: true,
    label: 'general.enterWhileRunning.label', description: 'general.enterWhileRunning.description',
    keywords: 'enter kuyruk queue sıra steer şimdi gönder send now interrupt kes durdur stop alt+enter çalışırken while running yanıt reply enterWhileRunning yazarken attığım mesaj message bekliyor bekle cevap bitmeden araya gir böl hemen müdahale yönlendir söz meşgul busy followup' },
  { id: 'notification-sound', category: 'chat', kind: 'row', component: NotificationSoundRow,
    label: 'browser.notifications.sound.label', description: 'browser.notifications.sound.description',
    keywords: 'ses bildirim sustur zil bitince haber ver sound notification alarm mute bell done completion audio cue iş çıkarsın uyarı melodi bip beep ding chime çalsın ötsün sessiz silent duymuyorum cevap gelince gelmiyor rahatsız' },
  { id: 'concurrent-chats', category: 'chat', kind: 'row', component: ConcurrentChatsRow,
    label: 'aibridge:runtime.limit', description: 'aibridge:runtime.limitDescription',
    keywords: 'eşzamanlı görev paralel sohbet aynı anda kaç sohbet sırada bekliyor kuyruk sınır limit yuva concurrent tasks parallel queue slot queued kalıyor birkaç birden yürüsün öbür bitmesini bekliyorum diğer ikinci başlamıyor multiple simultaneous çoklu iki maksimum max' },
  { id: 'generate-chat-titles', category: 'chat', kind: 'row', component: GenerateChatTitlesRow, settingKey: SettingKey.GENERATE_CHAT_TITLES,
    label: 'general.generateChatTitles.label', description: 'general.generateChatTitles.description',
    keywords: 'başlık sohbet adı title name chat otomatik automatic generateChatTitles isim isimlendir adlandır auto rename naming kendi kendiliğinden koysun versin konuşma anlamsız saçma isimsiz untitled' },
  { id: 'prompt-suggestions', category: 'chat', kind: 'row', component: PromptSuggestionsRow, settingKey: SettingKey.PROMPT_SUGGESTION_ENABLED,
    label: 'general.promptSuggestions.label', description: 'general.promptSuggestions.description',
    keywords: 'öneri önerilen mesaj sonraki istem prompt suggestion next message tab promptSuggestionEnabled yazı gri cümle çıkıyor yazacağım tahmin follow-up ghost text soluk silik tamamlama autocomplete kendiliğinden soru takip inline' },
  { id: 'idle-compaction', category: 'chat', kind: 'row', component: IdleCompactionRow, settingKey: SettingKey.IDLE_COMPACTION,
    label: 'general.idleCompaction.label', description: 'general.idleCompaction.description',
    keywords: 'boşta özet sıkıştırma bağlam önbellek yokken idle compaction compact summary cache away idleCompaction mola dönünce konuşma kısalt kısaltılmış kısaltsın yemek öğle gelince ilk mesaj token yakıyor ara verdiğim toparlasın bakmayınca beklemiş inactive' },
  { id: 'ledger-view', category: 'chat', soughtOn: ['appearance'], kind: 'row', component: LedgerViewRow, settingKey: SettingKey.LEDGER_VIEW,
    group: 'groups.chatView', label: 'appearance.ledgerView.label', description: 'appearance.ledgerView.description',
    keywords: 'defter görünüm yeni arayüz tasarım klasik eski kayıt ledger view new interface design classic old record redesign ledgerView kaçta attığım görünmüyor yazı yanındaki numara rakam gitsin timestamp göster saat zaman time sade minimal stil style yerleşim' },
  { id: 'message-navigator', category: 'chat', soughtOn: ['appearance'], kind: 'row', component: MessageNavigatorRow, settingKey: SettingKey.MESSAGE_NAVIGATOR, scoped: true,
    group: 'groups.chatView', label: 'appearance.messageNavigator.label', description: 'appearance.messageNavigator.description',
    keywords: 'gezgin navigator mesaj message atla jump minimap yandaki nokta kaldır eski soru hemen atlayayım önceki zıpla outline marker gezinme navigation daire içindekiler' },
  { id: 'auto-scroll', category: 'chat', kind: 'row', component: AutoScrollRow, settingKey: SettingKey.AUTO_SCROLL_THRESHOLD, scoped: true,
    group: 'groups.advanced', advanced: true, label: 'appearance.scrolling.autoScrollThreshold.label', description: 'appearance.scrolling.autoScrollThreshold.description',
    keywords: 'kaydırma otomatik scroll aşağı bottom autoScrollThreshold okurken kendi kendine kayıyor yeni yazı geldikçe inmiyor kaçıyor yazdıkça sayfa zıplıyor atlıyor oynuyor sabit takip follow' },
  { id: 'file-suggestion', category: 'chat', kind: 'row', component: FileSuggestionRow, settingKey: 'fileSuggestion', scoped: true,
    advanced: true, group: 'groups.advanced', literalLabel: 'fileSuggestion', description: 'general.fileSuggestion.description',
    keywords: '@ dosya önerisi file suggestion picker seçici komut command liste script doldur yazınca başka klasör çık çıkmıyor autocomplete tamamla fzf fuzzy rg bağla mention özel custom kendi bulamıyor' },
  { id: 'chat-pagination', category: 'chat', kind: 'row', component: ChatPaginationRow, settingKey: SettingKey.CHAT_PAGINATION, scoped: true,
    advanced: true, group: 'groups.advanced', label: 'general.chatPagination.label', description: 'general.chatPagination.description',
    keywords: 'sayfalama pagination eski mesajlar older messages geçmiş history yukarı çıkınca yazışma uzun konuşma hepsi birden bütün gelmiyor gelsin geç açılıyor tamamı önceki kayboldu yavaş lazy load' },

  // Tools & MCP servers: what the agent may use beside the project's files.
  { id: 'mcp-servers', category: 'tools', soughtOn: ['integrations'], kind: 'panel', component: McpServersPanel,
    label: 'common:mcpModal.title',
    keywords: 'mcp server sunucu araç tool ekle add claude mcp list code mode kod modu mcpCodeMode figma bağlansın bağla mcp.json context7 connector connect entegrasyon integration servis github slack notion veritabanı database postgres stdio sse' },
  { id: 'web-search', category: 'tools', kind: 'panel', component: WebSearchPanel,
    label: 'webSearch.title', description: 'webSearch.description',
    keywords: 'web search arama internet automatic otomatik free ücretsiz keyless anahtarsız serper google exa parallel tinyfish tavily searxng firecrawl jina cohere provider sağlayıcı fallback yedek scrape sayfa okuma page reading rerank ranking sıralama citation alıntı kaynak key anahtar api ~/.ai-bridge/native-web-search.json web_search @web araştır research bak cevapla güncel haber bilgi net online çevrimiçi browse gez websearch fetch webfetch crawl site' },
  { id: 'browser-bridge', category: 'tools', soughtOn: ['plugins'], kind: 'row', component: BrowserBridgeSetupRow, available: onThisComputer,
    label: 'browserBridge.label', description: 'browserBridge.description',
    keywords: 'chrome edge extension browser bridge sekme tarayıcı uzantı kurulum açık tab bağla bağlansın görebilsin görsün eklenti google site kullansın erişsin connect addon' },
  { id: 'native-formatter', category: 'tools', soughtOn: ['plugins'], kind: 'panel', component: FormatterPanel,
    label: 'formatter.title', description: 'formatter.description',
    keywords: 'formatter biçimlendirici format biçimlendir prettier rustfmt gofmt black edit_file write_file düzenleme ~/.ai-bridge/native-formatter.json otomatik çalış kod girinti girint indent bozuk save kaydet eslint lint biome ruff clang-format boşluk hizala dağınık stil style beautify' },
  { id: 'defer-tools', category: 'tools', group: 'groups.advanced', advanced: true, soughtOn: ['usage'], kind: 'row', component: DeferToolsRow, settingKey: SettingKey.DEFER_TOOLS,
    label: 'general.deferTools.label', description: 'general.deferTools.description',
    keywords: 'deferTools load_tools araç tool yükle load gerektiğinde when needed token kredi credit istek request mcp merhaba bin gidiyor boşuna gereksiz yer kaplıyor alet bütün taşı lazım baştan tasarruf lazy defer şişiyor harcıyor kullanmadığı context para' },
  { id: 'web-tools', category: 'tools', advanced: true, kind: 'row', component: WebToolsRow, settingKey: SettingKey.WEB_TOOLS, scoped: true, externalPerProject: true,
    group: 'groups.advanced', label: 'general.webTools.label', description: 'general.webTools.description',
    keywords: 'web internet playwright headless yaptığı site baksın kendi denesin puppeteer selenium tarayıcı browser localhost test görsün webgl glsl html' },

  // Commands & skills: what you add to every agent from your own data folder.
  { id: 'commands', category: 'commands', kind: 'panel', component: CommandsPanel,
    label: 'commands.title', description: 'commands.description',
    keywords: 'komut komutlar slash command commands $ARGUMENTS açık komutlar your commands ~/.ai-bridge/commands yeni new prompt files aynı tekrar yazmayayım hazır kalıp olsun şablon template snippet makro macro özel custom kayıtlı saved' },
  // Skills, agents and teams are made and edited on pages of their own; one box holds the three ways there.
  { id: 'agents', category: 'commands', soughtOn: ['model'], kind: 'row', component: AgentsRow,
    group: 'groups.library', label: 'agents.title', description: 'agents.description',
    keywords: 'alt ajan alt ajanlar ajan ajanlar yardımcı alt görev subagent subagents agent agents helper delegate_task ~/.ai-bridge/agents native-agents sadece test yazan ayrı bot yapmak kendi tanımlayayım göre uzman rol role persona asistan özel custom devret' },
  { id: 'skills', category: 'commands', kind: 'row', component: SkillsRow,
    group: 'groups.library', label: 'skills.title', description: 'skills.description',
    keywords: 'beceri beceriler yetenek skill skills SKILL.md ~/.ai-bridge/skills read_skill allowed-tools disable-model-invocation user-invocable argument-hint references scripts frontmatter ön bilgi argüman ipucu başvuru betik indirdim koyucam yapay zeka yeni kur yükle install import aktar öğret uzmanlık kabiliyet hazır klasör özel' },
  { id: 'teams', category: 'commands', soughtOn: ['model'], kind: 'row', component: TeamsRow,
    group: 'groups.library', label: 'teams.title', description: 'teams.description',
    keywords: 'ekip ekipler takım şablon şablonlar ekip şablonu team teams template templates plan iskelet skeleton propose_task_plan native-team-templates multi-agent workflow agent orchestration orkestrasyon yapay zeka kurayım kim yapsın görev dağıt dağılım paylaştır bölüşsün birlikte swarm crew koordinasyon pipeline' },

  // Plugins & hooks: bundles you install, and your own commands at moments of the work.
  { id: 'plugins', category: 'plugins', kind: 'panel', component: PluginsPanel,
    label: 'plugins.title', description: 'plugins.description',
    keywords: 'eklenti eklentiler plugin plugins plugin.json native-plugins.json kur install command komut skill agent ajan hook kanca mcp ~/.ai-bridge/plugins ponytail ponytailMode context-mode context7 serena ast-grep playwright superpowers frontend-design hazır ready node anahtar key vs extension yükle indirdiğim ek özellik kurayım başkasının yaptığı paket package marketplace mağaza addon modül uzantı github' },
  { id: 'hooks', category: 'plugins', kind: 'panel', component: HooksPanel,
    label: 'hooks.title', description: 'hooks.description',
    keywords: 'kanca kancalar hook hooks native-hooks.json PreToolUse PostToolUse SessionStart UserPromptSubmit Stop SubagentStop alt ajan subagent matcher komut command zaman aşımı timeout ~/.ai-bridge/native-hooks.json bitince script betik çalıştır çalıştırsın araya adım koyayım tetikle tetikleyici trigger event olay otomatik otomasyon automation callback' },

  // Memory: what the built-in agent keeps for every chat and for each project folder.
  { id: 'memory', category: 'memory', kind: 'panel', component: MemoryPanel,
    label: 'memory.title', description: 'memory.description',
    keywords: 'hafıza bellek hatırla hatırlat anı memory remember remembered preference tercih set_memory delete_memory native-memory ~/.ai-bridge/native-memory.json proje project kural rule not note ders lesson arşiv archive otomatik automatic promptBytes capture refine curate düzeltme correction ~/.ai-bridge/memory seferinde aynı baştan anlatıyorum hakkımda kaydettiklerini memories hep unutuyor unutma unutmasın tekrar aklında tutsun öğrensin tanısın bilsin forget learned' },

  // Usage: what the built-in agent spent and is doing now, read from this computer's journals.
  { id: 'native-usage', category: 'usage', kind: 'panel', component: NativeUsagePanel,
    label: 'usage.title', description: 'usage.description',
    keywords: 'kullanım jeton belirteç token tokens usage önbellek cache maliyet cost tüketim günlük daily harcama harcadım ne kadar spent spend ücret para istatistik statistics ay aylık haftalık bugün kaç yaktım gitti yemiş kullanmışım tükettim masraf fatura billing toplam total sayaç counter rapor dashboard ccusage' },
  { id: 'native-monitor', category: 'usage', soughtOn: ['model', 'chat'], kind: 'panel', component: NativeMonitorPanel,
    label: 'monitor.title', description: 'monitor.description',
    keywords: 'izleme monitor durum status canlı live çalışan running tekrar retry bekleme wait önbellek cache mcp işlem process günlük journal son hatalar başarısız neden çalışmadı last errors failed why explorer agent takıldı stuck hang çalışıyor arka dönüyor background görev yönetici task manager activity aktivite takip ilerleme progress teşhis diagnostics' },

  // Appearance: how the whole app looks.
  { id: 'ui-language', category: 'appearance', kind: 'row', component: UiLanguageRow, settingKey: SettingKey.UI_LANGUAGE, scoped: true,
    label: 'general.uiLanguage.label', description: 'general.uiLanguage.description',
    keywords: 'dil arayüz language interface türkçe english uiLanguage ingilizce turkish display program olsun ekran yazı çeviri çevir translate translation locale lang tercüme yabancı anlamıyorum' },
  { id: 'auto-text-language', category: 'appearance', soughtOn: ['memory'], kind: 'row', component: AutoTextLanguageRow, settingKey: SettingKey.AUTO_TEXT_LANGUAGE,
    label: 'general.autoTextLanguage.label', description: 'general.autoTextLanguage.description',
    keywords: 'mail özeti özetleri özet dili eposta e-posta mail summary summaries language not notlar notların öğrenilen öğrendiği hafıza notları learned notes memory otomatik kendiliğinden automatic türkçe ingilizce turkish english yazsın autoTextLanguage' },
  { id: 'theme', category: 'appearance', kind: 'row', component: ThemeRow, settingKey: SettingKey.THEME, scoped: true,
    label: 'appearance.theme.colorTheme.label', description: 'appearance.theme.colorTheme.description',
    keywords: 'manzara canlı hareketli arka plan duvar kağıdı scene live wallpaper background animated yağmur orman piksel tema renk koyu açık önizleme özel custom preview accent palette dark light color theme karanlık gece aydınlık mod modu mode night siyah beyaz ekran göz gözümü yoruyor olsun parlak görünüm appearance kişiselleştirme skin arkaplan background zemin alıyor ağrıyor black white' },
  { id: 'font-size', category: 'appearance', kind: 'row', component: FontSizeRow, settingKey: SettingKey.FONT_SIZE, scoped: true,
    label: 'appearance.theme.fontSize.label', description: 'appearance.theme.fontSize.description',
    keywords: 'yazı boyutu font size küçük orta büyük small medium large büyüt küçült zoom fontSize ufacık okuyamıyorum harf level punto minik ufak text metin ölçek scale yakınlaştır göremiyorum seçemiyorum kocaman ekran bigger okunmuyor karakter iri tipi uzaklaştır' },
  { id: 'density', category: 'appearance', kind: 'row', component: DensityRow, settingKey: SettingKey.UI_DENSITY, scoped: true,
    label: 'density.label', description: 'density.description',
    keywords: 'yoğunluk kompakt rahat compact comfortable boşluk spacing ui padding artır şey sıkışık düğme küçük zor basıyorum buton button ferah geniş dar seyrek margin dokunmatik tıklayamıyorum sığmıyor' },
  { id: 'low-resource', category: 'appearance', soughtOn: ['system'], kind: 'row', component: LowResourceRow, settingKey: SettingKey.LOW_RESOURCE_MODE, scoped: true,
    label: 'aibridge:performance.title', description: 'aibridge:performance.description',
    keywords: 'ram cpu bellek memory performans performance düşük kaynak low resource lowResourceMode gizli hidden kasıyo kasıyor donuyor takılıyor yavaş ağır slow lag program bilgisayar eski bitiyor yiyor power save ısınıyor fan pil battery tasarruf yavaşlıyor hızlandır' },
  { id: 'soft-wrap', category: 'appearance', kind: 'row', component: SoftWrapRow, settingKey: SettingKey.SOFT_WRAP, scoped: true,
    label: 'appearance.softWrap.label', description: 'appearance.softWrap.description',
    keywords: 'kaydır sar sarma soft wrap kod code satır line softWrap word yatay scroll yana sağa kaydırmadan okuyayım yazı ekran taşıyor sığmıyor kesiliyor horizontal overflow alta insin' },
  { id: 'line-spacing', category: 'appearance', kind: 'row', component: LineSpacingRow, settingKey: SettingKey.LINE_HEIGHT, scoped: true,
    advanced: true, group: 'groups.advanced', label: 'appearance.theme.lineSpacing.label', description: 'appearance.theme.lineSpacing.description',
    keywords: 'satır aralığı line height spacing lineHeight cevap yazı dip dibe birbirine yapışık iç içe girmiş cümle arası açılsın sıkışık boşluk paragraf seyrek ferah üst üste aralık' },
  { id: 'user-message-color', category: 'appearance', kind: 'row', component: UserMessageColorRow, settingKey: SettingKey.USER_MESSAGE_COLOR, scoped: true,
    advanced: true, group: 'groups.advanced', label: 'appearance.messageColors.userMessage.label', description: 'appearance.messageColors.userMessage.description',
    keywords: 'renk mesaj color message balon bubble userMessageColor yazdıklarım ayırt edilmiyor benim baloncuk baloncuğum mavi olsun belli yazı yeşil kırmızı farklı karışıyor vurgu highlight soru' },
  { id: 'navigator-color', category: 'appearance', kind: 'row', component: NavigatorColorRow, settingKey: SettingKey.MESSAGE_NAVIGATOR_COLOR, scoped: true,
    advanced: true, group: 'groups.advanced', label: 'appearance.messageColors.navigator.label', description: 'appearance.messageColors.navigator.description',
    keywords: 'renk gezgin navigator color messageNavigatorColor yandaki nokta kırmızı olsun soluk belli olmuyor minimap scroll marker mavi yeşil silik görünmüyor daire işaret seçilmiyor' },

  // Keyboard shortcuts
  { id: 'shortcuts', category: 'shortcuts', kind: 'panel', component: ShortcutsPanel,
    label: 'shortcuts.title', description: 'shortcuts.description',
    keywords: 'klavye kısayol kısayollar tuş tuşlar keyboard shortcut shortcuts keybinding keybindings hotkey rebind shortcuts ctrl başka çakışıyor çakışma yapıyor kendime göre ayarlayayım kombinasyon keymap remap atama shift cmd combo conflict basınca yakınlaştır uzaklaştır sıfırla varsayılan' },

  // Voice control: the bar over every program that listens and uses the computer. What most people
  // set stands in sight; what tunes it is folded.
  { id: 'voice-control', category: 'voice', kind: 'row', component: VoiceOpenRow,
    label: 'voice:title', description: 'voice:settings.about',
    keywords: 'voice control ses sesli kontrol bilgisayar computer use konuş talk speak hands free eller serbest asistan assistant skydive jarvis siri alexa cortana program açtır yaptır mod mode command kumanda yönet söyle emir handsfree klavyesiz dokunmadan accessibility erişilebilirlik' },
  { id: 'voice-shortcut', category: 'voice', kind: 'row', component: VoiceShortcutRow,
    label: 'voice:settings.shortcut', description: 'voice:settings.shortcutHint',
    keywords: 'voice control sesle kontrol ses kısayol shortcut hotkey tuş key bas konuş push to talk ctrl+alt+j global telsiz ptt walkie talkie başla listen tetikle trigger activation hold toggle düğme çakışıyor asistan' },
  { id: 'voice-mode', category: 'voice', kind: 'row', component: VoiceModeRow,
    label: 'voice:mode.label',
    keywords: 'voice control sesle kontrol mod mode onay sor ask confirm göster show yap act anlat dry sesli asistan tıkla tıklamasın bas kendi sadece önce run danış tarif prova deneme simülasyon otonom autonomous dokunmasın kafasına' },
  { id: 'voice-speak', category: 'voice', kind: 'row', component: VoiceSpeakRow,
    label: 'voice:settings.speak', description: 'voice:settings.speakHint',
    keywords: 'voice control sesle kontrol sesli yanıt cevap oku read aloud speak answer hoparlör speaker sustur sessiz mute asistan konuş konuşmuyor sadece yaz ver tts seslendir narrator okuyucu reader sus kes dinle duy response output' },
  { id: 'voice-model', category: 'voice', kind: 'row', component: VoiceModelRow,
    label: 'voice:settings.modelTitle', description: 'voice:settings.modelAbout',
    keywords: 'voice control model hız speed görüntü llm asistan gpt akıllı smart zeki yapay zeka beyin brain konuş bak karmaşık ucuz' },
  { id: 'voice-microphone', category: 'voice', kind: 'row', component: VoiceMicrophoneRow,
    group: 'voice:settings.speechTitle', groupDescription: 'voice:settings.speechAbout', label: 'voice:settings.microphone', description: 'voice:settings.microphoneHint',
    keywords: 'mikrofon microphone mic kulaklık headset ses girişi input device aygıt duymuyor duymuyorum not hearing audio hiç usb bluetooth airpods headphones earphone kablosuz yaka cihaz kayıt recording algılamıyor almıyor gitmiyor asistan' },
  { id: 'voice-language', category: 'voice', kind: 'row', component: VoiceLanguageRow,
    group: 'voice:settings.speechTitle', label: 'voice:settings.language', description: 'voice:settings.languageHint',
    keywords: 'voice control sesle kontrol konuşma dili konuşulan dil speech spoken language türkçe english ingilizce sesli komut command asistan söylüyorum ver sanıyor anlamıyor algılıyor detect turkish almanca german arapça aksan accent şive karışık' },
  { id: 'voice-speech', category: 'voice', kind: 'row', component: VoiceSpeechRow,
    group: 'voice:settings.speechTitle', label: 'voice:settings.speech',
    keywords: 'whisper speech to text konuşma tanıma dikte dictation offline çevrimdışı yerel local indir download internetsiz söylediğim dediğim dedik kelime yanlış yazıyor anlamıyor anlıyor uyduruyor ses voice asistan internet gitmesin bulut cloud stt recognition motor engine' },
  { id: 'voice-memory', category: 'voice', soughtOn: ['plugins'], kind: 'panel', component: VoiceMemoryPanel,
    label: 'voice:settings.keptTitle', description: 'voice:settings.keptHint',
    keywords: 'voice control sesle kontrol routine routines rutin rutinler memory hafıza hatırla remember geçmiş history unut forget öğren öğret learn teach makro macro günaydın deyince kere hep yap asistan komut recorder record kaydet ezberle tekrarla otomasyon automation alışkanlık senaryo workflow' },
  { id: 'voice-wake-word', category: 'voice', kind: 'row', component: VoiceWakeWordRow,
    advanced: true, group: 'groups.advanced', label: 'voice:settings.wakeWord', description: 'voice:settings.wakeWordHint',
    keywords: 'uyandırma kelimesi wake word hey seslen çağır name isim siri alexa cortana uyan konuş yanımdaki üstüne alınıyor laf karışmasın ad hotword keyword phrase trigger tetikleniyor yanlışlıkla televizyon voice asistan' },
  { id: 'voice-confirm', category: 'voice', kind: 'row', component: VoiceConfirmRow,
    advanced: true, group: 'groups.advanced', label: 'voice:settings.confirmByVoice', description: 'voice:settings.confirmByVoiceHint',
    keywords: 'voice control onay evet confirm yes approve deyince demem yetsin yap onayla tıkla tıklatmasın bas buton tamam okey kabul teyit sözlü verbal konuş asistan' },
  { id: 'voice-resume', category: 'voice', kind: 'row', component: VoiceResumeRow,
    advanced: true, group: 'groups.advanced', label: 'voice:settings.resume', description: 'voice:settings.resumeHint',
    keywords: 'voice control fare klavye mouse keyboard devam continue resume durdur stop dokun başla başlamadı araya girince müdahale kaldığı yerden sürdür auto otomatik yarıda yarım bırakıyor duraklat pause tekrar bekle asistan' },
  { id: 'voice-mouse', category: 'voice', kind: 'row', component: VoiceMouseRow,
    advanced: true, group: 'groups.advanced', label: 'voice:settings.mouse', description: 'voice:settings.mouseHint',
    keywords: 'voice control fare mouse hassasiyet sensitivity durdur stop azıcık oynayınca hemen iptal duruyor elim değince dokun kesiliyor titreyince kıpırda hassas hafif kazara yanlışlıkla eşik threshold touchpad trackpad asistan' },
  { id: 'voice-clap', category: 'voice', kind: 'row', component: VoiceClapRow,
    advanced: true, group: 'groups.advanced', label: 'voice:settings.clapStop', description: 'voice:settings.clapStopHint',
    keywords: 'voice control alkış clap durdur stop el çırp çırpınca detection algıla kes iptal cancel abort uzaktan dokunmadan acil emergency panik applause asistan' },
  { id: 'voice-pace', category: 'voice', kind: 'row', component: VoicePaceRow,
    advanced: true, group: 'groups.advanced', label: 'voice:settings.calm', description: 'voice:settings.calmHint',
    keywords: 'voice control yavaş hızlı slow fast speed pace tıklıyor göremiyorum yetişemiyorum izleyemiyorum kaçırıyorum ağırdan biraz acele sakin yavaşlat hız tempo slowmo delay step asistan' },
  { id: 'voice-display', category: 'voice', kind: 'row', component: VoiceDisplayRow,
    advanced: true, group: 'groups.advanced', label: 'voice:settings.display', description: 'voice:settings.displayHint',
    keywords: 'voice control ekran screen display monitör monitor ikinci second iki çift yanlış diğer öbür birinci ana harici görsün çalış asistan dual multi external primary main laptop projektör' },
  { id: 'voice-skin', category: 'voice', kind: 'row', component: VoiceSkinRow,
    advanced: true, group: 'groups.advanced', label: 'voice:settings.skin', description: 'voice:settings.skinHint',
    keywords: 'voice control bar çubuk pencere görünüm look skin koyu açık dark light widget overlay theme style stil tasarım design çirkin şık sade minimal kutu kutucuk popup panel asistan' },
  { id: 'voice-place', category: 'voice', kind: 'row', component: VoicePlaceRow,
    advanced: true, group: 'groups.advanced', label: 'voice:settings.place', description: 'voice:settings.placeHint',
    keywords: 'voice control bar çubuk pencere konum köşe corner position place sesli asistan kutu widget overlay ortada önümü engelliyor çıksın sağ sol alt üst kenar right left top bottom location move' },
  { id: 'voice-mark-size', category: 'voice', kind: 'row', component: VoiceMarkSizeRow,
    advanced: true, group: 'groups.advanced', label: 'voice:settings.markSize', description: 'voice:settings.markSizeHint',
    keywords: 'voice control çizim halka ok numara marks drawings size boyut gösterdiği küçük minicik büyük kocaman kaplıyor göremiyorum işaret işaretle daire çember circle arrow annotation small big large asistan' },
  { id: 'voice-mark-colour', category: 'voice', kind: 'row', component: VoiceMarkColourRow,
    advanced: true, group: 'groups.advanced', label: 'voice:settings.markColour',
    keywords: 'voice control çizim halka ok numara marks drawings colour color renk annotation highlight gösterdiği çizdiği kırmızı mavi yeşil sarı red arka karışıyor görünmüyor seçilmiyor işaret daire çember circle arrow asistan' },
  { id: 'voice-instructions', category: 'voice', kind: 'row', component: VoiceInstructionsRow,
    advanced: true, group: 'groups.advanced', label: 'voice:settings.instructions', description: 'voice:settings.instructionsHint',
    keywords: 'voice control sesle kontrol talimat instructions sesli asistan system prompt kural yönerge hep kısa uzatmasın konuş isim ismim hitap seslen davran persona kişilik üslup tarz' },
  { id: 'voice-profile', category: 'voice', kind: 'row', component: VoiceProfileRow,
    advanced: true, group: 'groups.advanced', label: 'voice:settings.profile', description: 'voice:settings.profileHint',
    keywords: 'voice control sesle kontrol profil profile provider sağlayıcı sesli asistan komut command konuş api key hesap account başka ayrı öbür düşüyor' },
  { id: 'voice-live-model', category: 'voice', kind: 'row', component: VoiceLiveModelRow,
    advanced: true, group: 'groups.advanced', label: 'voice:settings.liveModel', description: 'voice:settings.liveModelHint',
    keywords: 'voice control live canlı realtime gerçek zamanlı gemini omni sesli cevap liveModel api openai qwen streaming telefon karşılıklı muhabbet laf bitmeden anlasın beklemeden anında anlık akıcı doğal gecikme latency asistan' },
  { id: 'voice-token-limit', category: 'voice', kind: 'row', component: VoiceTokenLimitRow,
    advanced: true, group: 'groups.advanced', label: 'voice:settings.tokenLimit', description: 'voice:settings.tokenLimitHint',
    keywords: 'voice control token jeton belirteç sınır limit harcama sesli asistan kredi credit bitirmesin yiyor kota quota usage max maximum maksimum azami tavan cap aşmasın kısıtla' },
  { id: 'voice-cost', category: 'voice', kind: 'row', component: VoiceCostRow,
    advanced: true, group: 'groups.advanced', label: 'voice:settings.price', description: 'voice:settings.priceHint',
    keywords: 'voice control maliyet cost para money fiyat price ücret costLimit sınır limit harcama sesli asistan komut konuş kaç lira tl dolar usd euro 1m geliyor yazıyor tutuyor pahalı masraf tarife birim pricing' },

  // Jira, Bitbucket & Office: the servers of a team that the app talks to.
  { id: 'jira-connection', category: 'integrations', kind: 'panel', component: JiraConnectionPanel,
    literalLabel: 'Jira', description: 'integrations.jiraDescription',
    keywords: 'jira atlassian data center server sunucu issue iş board pano personal access token kişisel erişim belirteç pat anahtar adres address url bağlantı connection atlassian.json tracker göreyim hesap hesabımı bağlayayım bağla kanban sprint ticket backlog login giriş jql entegrasyon integration scrum worklog connect görev' },
  { id: 'bitbucket-connection', category: 'integrations', kind: 'panel', component: BitbucketConnectionPanel,
    literalLabel: 'Bitbucket', description: 'integrations.bitbucketDescription',
    keywords: 'bitbucket atlassian data center server sunucu pull request pr çekme isteği review inceleme http access token erişim belirteç pat anahtar adres address url bağlantı connection kendiliğinden otomatik automatic auto review depo repo repository klasör folder proje project remote origin klon clone git login hesap hesabı girilir açamıyorum merge bağla bağlayayım giriş connect entegrasyon integration stash kod göreyim birleştir' },
  { id: 'confluence-connection', category: 'integrations', kind: 'panel', component: ConfluenceConnectionPanel,
    literalLabel: 'Confluence', description: 'integrations.confluenceDescription',
    keywords: 'confluence atlassian data center server sunucu wiki sayfa page space alan changelog değişiklik günlüğü sürüm notları release notes doküman belge personal access token kişisel erişim pat adres address bağlantı connection bağla connect' },
  // The office: the shared room of everyone on the office server, and the server's address.
  { id: 'office', category: 'integrations', soughtOn: ['system'], group: 'groups.office', kind: 'row', component: OfficeRow,
    label: 'officeRoom.label', description: 'officeRoom.description',
    keywords: 'office room desk colleagues presence leaderboard tokens ofis oda masa arkadaşlar çevrimiçi sıralama token 3d karakter character avatar virtual sanal iş coworker yaktığım görmesin gizle hide paylaş share lider skor ayrıl leave gather' },
  { id: 'office-status', category: 'integrations', group: 'groups.office', kind: 'row', component: OfficeStatusRow,
    label: 'officeRoom.statusLabel', description: 'officeRoom.statusDescription',
    keywords: 'office active computer away idle lock meeting calendar outlook busy out of office status ofis bilgisayar başında uzakta boşta kilit toplantı takvim durum online offline çevrimiçi çevrimdışı görmesin görün görünmez invisible hayalet gizle hide belli mola çıktığım yemek tatil meşgul aktif paylaş' },
  { id: 'office-server', category: 'integrations', group: 'groups.office', kind: 'row', component: OfficeServerRow,
    label: 'officeRoom.serverLabel', description: 'officeRoom.serverDescription',
    keywords: 'office server address url host port ofis sunucu adres self-hosted leaderboard başka farklı kendi bağlan bağlanmıyor connect açılmıyor erişilemiyor yanlış ip domain link şirket company' },

  // Computer & remote access: this computer while the app runs, what opens a file, the agent at its screen,
  // other devices, and the console command.
  { id: 'start-with-system', category: 'system', kind: 'row', component: StartWithSystemRow, available: onThisComputer,
    label: 'voice:settings.startWithSystem', description: 'voice:settings.startWithSystemHint',
    keywords: 'startup autostart sign in login boot windows ile başlat açılış başlangıç oturum otomatik bilgisayar pc laptop makine açılınca kendiliğinden kendi çalışmasın sabah elle manuel autorun launch reboot minimized görev çubuğu simge durumu' },
  { id: 'keep-awake', category: 'system', kind: 'row', component: KeepAwakeRow, settingKey: SettingKey.KEEP_AWAKE,
    label: 'general.keepAwake.label', description: 'general.keepAwake.description',
    keywords: 'uyku uyut uyuma uyumasın uyanık sleep awake bekleme standby güç power enerji energy keepAwake modu mode caffeine kafein powertoys nosleep kendi yokken gece çalışırken kapanmasın dalıyor sürekli hazırda askıya hibernate suspend laptop pc' },
  { id: 'keep-screen-awake', category: 'system', kind: 'row', component: KeepScreenAwakeRow, settingKey: SettingKey.KEEP_SCREEN_AWAKE,
    label: 'general.keepScreenAwake.label', description: 'general.keepScreenAwake.description',
    keywords: 'ekran kilit kilitlenme kilitsiz lock screen display monitör monitor ekran koruyucu screensaver uyanık awake idle boşta keepScreenAwake kendi kararıyor karartma sönüyor kapanıyor masa kalkınca şifre parola password soruyor unlock dim blank timeout' },
  { id: 'open-files-with', category: 'system', kind: 'row', component: OpenFilesWithRow, settingKey: SettingKey.OPEN_FILES_WITH,
    label: 'cli.openFilesWith.label', description: 'cli.openFilesWith.description',
    keywords: 'dosya aç open file editor editör düzenleyici vscode external tıklayınca word açılsın açılıyor yanlış vs code visual studio cursor intellij notepad ide link varsayılan başka' },
  { id: 'computer-use', category: 'system', soughtOn: ['permissions', 'plugins', 'tools'], kind: 'row', component: ComputerUseRow, settingKey: SettingKey.COMPUTER_USE, scoped: true, externalPerProject: true,
    group: 'groups.computerUse', label: 'general.computerUse.label', description: 'general.computerUse.description',
    keywords: 'computer use bilgisayar ekran screen mouse kendisi oynatıp tıklasın yaptığı program denesin bakıp eline alsın masaüstü desktop otomasyon automation kontrol click görsün screenshot yönetsin' },
  { id: 'computer-use-full-control', category: 'system', shownWhile: SettingKey.COMPUTER_USE, kind: 'row', component: ComputerUseFullControlRow, settingKey: SettingKey.COMPUTER_USE_FULL_CONTROL,
    group: 'groups.computerUse', label: 'general.computerUseFullControl.label', description: 'general.computerUseFullControl.description',
    keywords: 'computer use bilgisayar onay approve approval izin permission tam kontrol full control computerUseFullControl tıklama tıklarken soruyor mouse kullanırken evet dedirtiyor auto click fare ekran kendi başına devralsın' },
  { id: 'computer-use-low-effort', category: 'system', shownWhile: SettingKey.COMPUTER_USE, kind: 'row', component: ComputerUseLowEffortRow, settingKey: SettingKey.COMPUTER_USE_LOW_EFFORT,
    group: 'groups.computerUse', label: 'general.computerUseLowEffort.label', description: 'general.computerUseLowEffort.description',
    keywords: 'computer use bilgisayar ekran screen hız hızlı fast speed düşünme effort reasoning thinking computerUseLowEffort mouse iş yaparken bekletiyor yere tıklama yarım dakika sürüyor yavaş tıklıyor tıklarken oyalanmasın fare click slow hızlansın' },
  { id: 'remote-access', category: 'system', kind: 'row', component: RemoteAccessRow,
    label: 'remote.title', description: 'remote.description',
    keywords: 'remote access uzaktan erişim telefon phone device cihaz bağlan bağlantı connect pairing eşleştirme tailscale network ağ port server sunucu cep tablet ipad iphone android mobil mobile control pair takip ev dışarıdan wifi lan vpn ssh uzak masaüstü' },
  { id: 'aib-command', category: 'system', soughtOn: ['commands'], kind: 'row', component: AibCommandRow,
    label: 'aibCommand.label', description: 'aibCommand.description',
    keywords: 'aib cli komut satırı command line terminal konsol console headless claude -p print path yol kur install shell kabuk betik script launcher siyah ekran yaz çalıştır sor cmd batch ci pipeline otomasyon automation noninteractive arayüzsüz penceresiz' },
  { id: 'retained-tasks', category: 'system', kind: 'row', component: RetainedTasksRow,
    label: 'retention.title', description: 'retention.description',
    keywords: 'retention saklama worktree retained disk temizlik cleanup sil delete görev task dosya files blobs depolama storage doldu doluyor full artık kalıntı leftover eski gereksiz çöp junk temizle clean boşalt prune yer kaplıyor alan space şişti gb' },

  // Updates & about: the app's own version, and what is rarely needed.
  { id: 'check-for-updates', category: 'about', kind: 'row', component: CheckForUpdatesRow,
    label: 'aibridge:updates.version',
    keywords: 'sürüm version kurulu installed güncel up to date güncelle güncelleme update yeni sürüm new version yükle install yeniden başlat restart denetle kontrol check çıkmış hemen şimdi now upgrade yükselt versiyon latest son eski yenile patch yama indir download numara build' },
  { id: 'check-updates-on-start', category: 'about', kind: 'row', component: CheckForUpdatesOnStartRow, settingKey: SettingKey.CHECK_FOR_UPDATES_ON_START,
    advanced: true, group: 'groups.advanced', label: 'aibridge:updates.checkOnStartLabel', description: 'aibridge:updates.checkOnStartDescription',
    keywords: 'güncelleme update otomatik açılış başlangıç start startup denetle kontrol checkForUpdatesOnStart açtığımda açılınca başlarken launch yeni yenilik versiyon version güncelle aramasın bak uyarı çıkıyor soruyor popup hatırlat' },
  { id: 'auto-install-updates', category: 'about', kind: 'row', component: AutoInstallUpdatesRow, settingKey: SettingKey.AUTO_INSTALL_UPDATES,
    label: 'aibridge:updates.autoInstallLabel', description: 'aibridge:updates.autoInstallDescription',
    keywords: 'güncelleme update otomatik automatic yükle install boşta idle kendiliğinden yeniden başlat restart arka plan background autoInstallUpdates auto kendi güncellensin yenilensin uğraşmadan sormadan habersiz sessiz silent unattended elle manuel upgrade versiyon version' },
  { id: 'update-channel', category: 'about', kind: 'row', component: UpdateChannelRow, settingKey: SettingKey.UPDATE_CHANNEL,
    advanced: true, group: 'groups.advanced', label: 'aibridge:updates.channelLabel', description: 'aibridge:updates.channelDescription',
    keywords: 'kanal channel beta kararlı stable erken early sürüm release güncelleme update updateChannel insiders eap preview önizleme nightly canary alpha alfa prerelease access erişim özellik herkesten önce dene tester çık stabil versiyon' },
  { id: 'dev-tools', category: 'about', soughtOn: ['shortcuts'], kind: 'row', component: DevToolsRow, available: onThisComputer,
    advanced: true, group: 'groups.advanced', label: 'ide.devTools.label', description: 'ide.devTools.description',
    keywords: 'devtools geliştirici araçları developer tools console konsol f12 inspect hata ayıklama debug debugging log loglar logs kayıt günlük element öğe incele inspector ekran yazılımcı bak dedi javascript dom css html toggle ctrl+shift+i tanılama diagnostics' },
  { id: 'environment', category: 'about', kind: 'row', component: EnvironmentRow,
    advanced: true, group: 'groups.advanced', label: 'about.versionInfo.environment',
    keywords: 'webview web view sürüm version işletim sistemi os platform environment ortam sistem system bilgi info bilgisayar teknik detay lazım hata bildir bug report destek support windows webview2' },
  { id: 'about-app', category: 'about', kind: 'panel', component: AboutAppSection,
    label: 'aibridge:independence.title',
    keywords: 'hakkında about ai bridge lisans license sahip owner yardım help rehber guide kılavuz nasıl how agpl kaynak kod source program kim yapmış yapımcı geliştiren author bilgi info copyright telif opensource doküman documentation docs manual destek support' },
  { id: 'privacy', category: 'about', soughtOn: ['permissions'], kind: 'panel', component: PrivacySection,
    label: 'aibridge:independence.privacyTitle',
    keywords: 'gizlilik privacy veri data telemetri telemetry ağ network nereye gider gönderilir sent internet kod yer gönderiliyor topluyor collect paylaşıyor sızıyor leak gizli kişisel kvkk gdpr mode mod tracking analytics eğitim training' },
];

/** The entries shown here, in order; one category's when `category` is given. */
export function availableEntries(category?: CategoryId): SettingEntry[] {
  const shown = new Set(availableCategories().map((c) => c.id));
  return SETTINGS_ENTRIES.filter((entry) =>
    shown.has(entry.category)
    && (category === undefined || entry.category === category)
    && (entry.available?.() ?? true));
}

/** Values for the placeholders some labels carry, so search sees the text the row shows. */
const TEXT_PARAMS = { modifier: isMac() ? 'Cmd' : 'Ctrl', appName: 'Claude Code', harness: '', value: '', version: '' };

/** The label as the row shows it. */
export function labelOf(entry: SettingEntry, t: TFunction, lng?: string): string {
  if (entry.literalLabel) return entry.literalLabel;
  return entry.label ? t(entry.label, { ...TEXT_PARAMS, lng }) : '';
}

/** What a setting is found by, in the language on screen and in every other the app has. */
export function searchTextOf(entry: SettingEntry, t: TFunction): Omit<SearchText, 'label'> & { label: string[] } {
  const page = categoryById(entry.category);
  const every = (key: string | undefined) => (key ? SUPPORTED_LOCALES.map((lng) => t(key, { ...TEXT_PARAMS, lng })).join(' ') : '');
  return {
    label: [labelOf(entry, t), ...SUPPORTED_LOCALES.map((lng) => labelOf(entry, t, lng))],
    keywords: `${entry.keywords} ${entry.id}`,
    rest: [
      every(entry.description),
      every(page.label),
      page.formerNames ?? '',
      every(entry.group),
      entry.agent ? HARNESS_LABELS[entry.agent] : '',
    ].join(' '),
  };
}

/**
 * The settings `query` finds, best first; the nearest ones (`close`) when none has all its words.
 *
 * Matches the label, the description, the page and box names, the keywords and
 * the id, in every language of the app (`useEveryLanguage` loads them): a user following an English
 * guide finds the setting while the UI is in Turkish, and the other way round.
 * Ties keep the catalog's order, which is the order of the pages.
 */
export function searchSettings(query: string, t: TFunction, entries = availableEntries()): SearchResult<SettingEntry> {
  return searchItems(entries, query, (entry) => searchTextOf(entry, t));
}
