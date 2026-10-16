package com.birkankader.acme.settings

import com.birkankader.acme.hosting.HostMode
import com.birkankader.acme.hosting.HostModeCache
import com.intellij.openapi.components.Service
import com.intellij.openapi.components.service
import com.intellij.openapi.diagnostic.Logger
import kotlinx.serialization.json.*
import java.io.File
import java.nio.file.Path

/**
 * File-based settings manager.
 * Reads, writes and caches `~/.claude-code-for-acme/settings.js`.
 *
 * Thread safety: every public method is synchronized on a dedicated lock object.
 * synchronized(lock) is used instead of ConcurrentHashMap because compound atomicity (read-parse-populate, modify-serialize-write) is required.
 */
@Service(Service.Level.APP)
class SettingsManager {

    private val logger = Logger.getInstance(SettingsManager::class.java)

    /** Dedicated lock object for thread safety */
    private val lock = Any()

    /** Settings file path */
    private val settingsDir: Path = Path.of(System.getProperty("user.home"), ".claude-code-for-acme")
    private val settingsFile: File = settingsDir.resolve("settings.js").toFile()

    /** In-memory cache */
    private var cachedSettings: MutableMap<String, JsonElement> = mutableMapOf()
    private var lastModified: Long = 0L
    private var isLoaded: Boolean = false

    /** Per-key comment map (used when generating the file) */
    private val commentMap: LinkedHashMap<String, String> = linkedMapOf(
        "cliPath" to "Claude CLI executable path (null = auto-detect)",
        "nodePath" to "Node.js executable path (null = auto-detect; restart required after changing)",
        "theme" to """Theme: "system" | "light" | "dark" | "modern-technical"""",
        "fontSize" to "Font size (8~32)",
        "lineHeight" to "Chat message line spacing (line-height multiplier, 0.5~10)",
        "debugMode" to "Enable debug mode",
        "logLevel" to """Log level: "debug" | "info" | "warn" | "error"""",
        "terminalApp" to """Terminal program (null = OS default terminal)""",
        "hostMode" to """Where the chat opens: "editor-tab" | "tool-window""""
    )

    /** Default value map (order preserved) */
    private val defaults: LinkedHashMap<String, JsonElement> get() = LinkedHashMap(DEFAULTS)

    /**
     * Creates the settings file with defaults if it does not exist, then loads the settings.
     * Called from the init block of [ClaudeCodePanel]. Runs synchronously.
     *
     * **Why synchronous execution on the EDT is acceptable:**
     * - The existing init already runs `isViteDevServerRunning()` (500ms socket timeout)
     * - The settings file is <1KB; reading it takes <1ms on APFS/ext4
     * - JetBrains `PersistentStateComponent.loadState()` also runs synchronously on the EDT
     *
     * @return whether loading succeeded
     */
    fun ensureAndLoad(): Boolean = synchronized(lock) {
        try {
            val dir = settingsDir.toFile()
            if (!dir.exists()) {
                dir.mkdirs()
            }
            if (!settingsFile.exists()) {
                val content = JsSettingsParser.generate(defaults, commentMap)
                settingsFile.writeText(content)
                logger.info("Created default settings file: ${settingsFile.absolutePath}")
            }
            return@synchronized loadInternal()
        } catch (e: Exception) {
            logger.error("Failed to ensure and load settings", e)
            return@synchronized false
        }
    }

    /**
     * Reads the settings file into the in-memory cache.
     * Only re-reads from disk when lastModified has changed.
     * @return whether loading succeeded
     */
    fun load(): Boolean = synchronized(lock) {
        loadInternal()
    }

    /**
     * Saves the current cache to the file.
     * @return whether saving succeeded
     */
    fun save(): Boolean = synchronized(lock) {
        saveInternal(emptyMap())
    }

    /**
     * Gets a single setting value. Reads from the cache, reloading if lastModified indicates a change.
     * @param key setting key
     * @return setting value (null if absent)
     */
    fun get(key: String): JsonElement? = synchronized(lock) {
        refreshIfNeededInternal()
        cachedSettings[key]
    }

    /**
     * Changes a single setting value. Updates the cache and saves to the file.
     * @param key setting key
     * @param value new value
     * @return whether saving succeeded
     */
    fun set(key: String, value: JsonElement): Boolean = synchronized(lock) {
        saveInternal(mapOf(key to value))
    }

    /**
     * Changes several setting values at once. Updates the cache for all of them, then writes the file only once.
     * Batch method that avoids repeated writes from [ClaudeCodeSettingsConfigurable.apply].
     * @param entries map of key-value pairs to change
     * @return whether saving succeeded
     */
    fun setAll(entries: Map<String, JsonElement>): Boolean = synchronized(lock) {
        saveInternal(entries)
    }

    /**
     * Returns all settings as a JsonObject. Used to handle the GET_SETTINGS bridge message.
     * @return JsonObject with all settings
     */
    fun getAll(): JsonObject = synchronized(lock) {
        refreshIfNeededInternal()
        buildJsonObject {
            cachedSettings.forEach { (k, v) -> put(k, v) }
        }
    }

    /**
     * Whether the settings have been loaded
     */
    fun isReady(): Boolean = synchronized(lock) {
        isLoaded
    }

    /**
     * Current chat host mode. Read synchronously from [HostModeCache], not from the settings file.
     *
     * Because the backend is the single source of truth for settings (CLAUDE.md), Kotlin does not
     * read `hostMode` from the file directly. On WSL2 the backend runs inside the Linux distro and
     * writes the settings file to the Linux home (`/home/<user>/.claude-code-for-acme`), while the
     * IDE JVM's `user.home` is the Windows home (`C:\Users\<user>`), so the two paths diverge. If
     * Kotlin read the file directly it would never find the user's choice and would always fall
     * back to [HostMode.EDITOR_TAB] (issue #7).
     *
     * Instead, [HostModeCache] caches the value the backend pushes over RPC in
     * [com.intellij.ide.util.PropertiesComponent], and routing
     * ([com.birkankader.acme.hosting.ChatHostRouter.currentHost]) reads that cache synchronously.
     * If the cache is empty (nothing pushed yet), it falls back to [HostMode.EDITOR_TAB].
     */
    fun getHostMode(): HostMode = HostModeCache.read()

    // ---- Private helpers (only called while holding the lock) ----

    /**
     * Internal implementation that reads the settings file into the cache.
     * Only called while holding the lock, so it does no synchronization of its own.
     */
    private fun loadInternal(): Boolean {
        if (!settingsFile.exists()) return false

        val currentModified = settingsFile.lastModified()
        if (isLoaded && currentModified == lastModified) return true  // cache is valid

        return try {
            val content = settingsFile.readText()
            val parsed = JsSettingsParser.parse(content)
            cachedSettings = LinkedHashMap(defaults)  // initialize with defaults (order preserved)
            cachedSettings.putAll(parsed)  // overwrite with file values
            lastModified = currentModified
            isLoaded = true
            true
        } catch (e: Exception) {
            logger.error("Failed to load settings from ${settingsFile.absolutePath}", e)
            isLoaded = false
            false
        }
    }

    /**
     * Internal implementation that saves [edits] layered on top of the current on-disk content.
     * Only called while holding the lock, so it does no synchronization of its own.
     *
     * Because the backend is the single source of truth for settings (CLAUDE.md), **this does not
     * serialize the in-memory cache as-is; it reads the disk first and layers only the changes on
     * top.** Trusting the cache and rewriting the whole file would drop all 14 backend-only keys
     * this class does not declare (`hostMode`, `openSettingsAs`, `uiLanguage`, etc.). That is why
     * saving just the CLI Path from the IDE settings screen (Settings → Tools → Claude Code) used
     * to silently revert a "Sidebar" choice back to "editor-tab" (issue #7).
     *
     * If the file exists but fails to parse, **the save is refused.** Overwriting it with defaults
     * without knowing what it contains would permanently lose the user's settings. The failure is
     * surfaced to the caller as false.
     */
    private fun saveInternal(edits: Map<String, JsonElement>): Boolean {
        return try {
            settingsDir.toFile().mkdirs()  // safety net

            val onDisk: Map<String, JsonElement> = if (settingsFile.exists()) {
                try {
                    JsSettingsParser.parse(settingsFile.readText())
                } catch (e: Exception) {
                    logger.error(
                        "Refusing to overwrite unparseable settings file: ${settingsFile.absolutePath}",
                        e
                    )
                    return false
                }
            } else {
                emptyMap()
            }

            val merged = mergeForWrite(onDisk, edits)
            settingsFile.writeText(JsSettingsParser.generate(merged, commentMap))
            cachedSettings = LinkedHashMap(merged)
            lastModified = settingsFile.lastModified()
            isLoaded = true
            true
        } catch (e: Exception) {
            logger.error("Failed to save settings", e)
            false
        }
    }

    /**
     * Internal implementation that checks the file's lastModified and reloads it if it changed.
     * Only called while holding the lock, so it does no synchronization of its own.
     */
    private fun refreshIfNeededInternal() {
        if (!settingsFile.exists()) return
        val currentModified = settingsFile.lastModified()
        if (currentModified != lastModified) {
            loadInternal()
        }
    }

    companion object {
        fun getInstance(): SettingsManager = service()

        /**
         * Defaults for the setting keys the IDE side knows about. Unlike the backend's
         * `DEFAULT_SETTINGS` (23 keys), this holds only the keys this plugin's settings screen
         * edits. **The key point is that this list is not the full set of keys written to the
         * file** — the rest are read from disk and preserved. See [mergeForWrite].
         */
        private val DEFAULTS: LinkedHashMap<String, JsonElement> = linkedMapOf(
            "cliPath" to JsonNull,
            "nodePath" to JsonNull,
            "theme" to JsonPrimitive("system"),
            "fontSize" to JsonPrimitive(13),
            "lineHeight" to JsonPrimitive(1.6),
            "debugMode" to JsonPrimitive(false),
            "logLevel" to JsonPrimitive("info"),
            "terminalApp" to JsonNull,
            "hostMode" to JsonPrimitive("editor-tab")
        )

        /**
         * Builds the final map to write to the file: `IDE defaults < current on-disk values < these edits`.
         *
         * On-disk values win over defaults, so backend-only keys this class does not know about
         * survive intact; the edits come last, so the value the user just changed is applied. It is
         * a pure function, so it can be unit-tested without the IntelliJ service container
         * (SettingsFileMergeTest).
         */
        fun mergeForWrite(
            onDisk: Map<String, JsonElement>,
            edits: Map<String, JsonElement>,
        ): LinkedHashMap<String, JsonElement> {
            val merged = LinkedHashMap(DEFAULTS)
            merged.putAll(onDisk)
            merged.putAll(edits)
            return merged
        }
    }
}
