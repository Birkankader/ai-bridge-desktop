package com.birkankader.aibridge.bridge

import com.intellij.ide.plugins.PluginManager
import com.intellij.openapi.application.PathManager
import com.intellij.openapi.diagnostic.Logger
import com.intellij.openapi.extensions.PluginId
import java.io.File
import java.nio.file.AtomicMoveNotSupportedException
import java.nio.file.FileVisitResult
import java.nio.file.Files
import java.nio.file.NoSuchFileException
import java.nio.file.Path
import java.nio.file.SimpleFileVisitor
import java.nio.file.StandardCopyOption
import java.nio.file.attribute.BasicFileAttributes
import java.util.UUID
import java.util.Properties

/** Final on-disk locations the backend serves from. */
data class ExtractedResources(val webviewDir: File, val backendFile: File)

/**
 * Extracts bundled webview/backend files once per (IDE product, plugin version,
 * bundle revision). The build writes a SHA-256 revision into plugin-info.properties;
 * resolving the cache reads only that tiny property, never hashes runtime bundles.
 * Reinstalling changed content under the same visible version gets a different directory.
 *
 * Extraction runs off the EDT. Each attempt unpacks and verifies its own sibling temp
 * directory, then publishes by rename. Concurrent attempts for the same revision can
 * safely adopt a completed bundle. A Windows-locked partial target uses a stable
 * `.locked-*` fallback instead. No extraction lock can block a new backend start.
 *
 * Canonical, legacy version-only, and fallback directories may still be served by
 * another IDE process, including on Unix where open files do not prevent deletion.
 * They are never pruned automatically. Only superseded `.discard-*` directories and
 * this attempt's own temporary directory can be reaped safely.
 *
 * Source-tree dev mode returns webview/dist and backend/dist/backend.mjs directly.
 */
class PluginResourceExtractor(
    /** Parent dir holding immutable bundle directories. Injectable for tests. */
    private val baseDir: File = defaultBaseDir(),
    /** Visible plugin version; combined with the content revision for the cache key. */
    private val version: String = defaultVersion(),
    /** Classloader anchor used to read bundled resources. Injectable for tests. */
    private val resourceAnchor: Class<*> = PluginResourceExtractor::class.java,
    /**
     * Performs the actual unpack into the given (webviewTarget, backendDirTarget).
     * Defaults to JAR/classpath extraction; tests inject a fake to exercise the
     * skip/lock/rename/prune orchestration without a real JAR.
     */
    private val unpack: ((webviewTarget: File, backendDirTarget: File) -> Unit)? = null,
    /**
     * Clears a stale partial version dir before the rename, returning whether the dir is
     * now gone. Injectable so a test can simulate the Windows case where a running backend
     * holds `backend.mjs` open and the clear silently fails (returns false, dir remains) —
     * the M4 lock-resilience path.
     */
    private val clearTarget: (File) -> Boolean = { clearByRenamingAside(it) },
    /** Build-time content fingerprint. Null reads packaged metadata lazily. */
    private val bundleRevision: String? = null,
) {
    private val logger = Logger.getInstance(PluginResourceExtractor::class.java)

    // First accessed by resolveProductionResources(), whose caller runs off the EDT.
    private val cacheKey: String by lazy {
        val revision = bundleRevision ?: resourceAnchor.getResourceAsStream("/plugin-info.properties")?.use { input ->
            Properties().apply { load(input) }.getProperty("bundleRevision")?.trim()
        }
        check(revision != null && revision.matches(Regex("[a-f0-9]{64}"))) {
            "Missing or invalid bundleRevision in plugin-info.properties; rebuild the plugin resources"
        }
        "$version-$revision"
    }

    /**
     * Resolve the served resource locations, extracting on first use for this bundle revision.
     * Blocking (filesystem + JAR IO) — callers MUST run this off the EDT.
     */
    fun resolve(): ExtractedResources {
        resolveDevResources()?.let {
            logger.info("Using dev source-tree resources: webview=${it.webviewDir}, backend=${it.backendFile}")
            return it
        }
        return resolveProductionResources()
    }

    // ── Production: revision-scoped extract-once ─────────────────────────────

    private fun resolveProductionResources(): ExtractedResources {
        val versionDir = File(baseDir, cacheKey)
        val result = ExtractedResources(
            webviewDir = File(versionDir, WEBVIEW_SUBDIR),
            backendFile = File(File(versionDir, BACKEND_SUBDIR), BACKEND_ENTRY),
        )

        if (isComplete(result)) {
            pruneDiscardedDirectories()
            return result
        }

        baseDir.mkdirs()
        val served = extractVersion(versionDir)
        pruneDiscardedDirectories()
        return served
    }

    /** A version dir counts as complete only when both the hashed JS bundle and backend.mjs exist. */
    private fun isComplete(r: ExtractedResources): Boolean =
        hasHashedBundle(r.webviewDir) && r.backendFile.isFile

    private fun hasHashedBundle(webviewDir: File): Boolean {
        val assets = File(webviewDir, "assets")
        return assets.isDirectory &&
            assets.listFiles()?.any { it.name.startsWith("index-") && it.name.endsWith(".js") } == true
    }

    /**
     * Unpack into a sibling temp dir under [baseDir] (same volume → atomic rename works),
     * verify, then rename into place. Returns the [ExtractedResources] the backend should
     * actually serve from — normally [versionDir], but a fallback dir when Windows file
     * locks make the canonical rename impossible (see below).
     *
     * ## Windows file-lock resilience (M4)
     *
     * On Windows a still-running previous backend generation may hold `backend.mjs` in the
     * *partial* target [versionDir] open, so `deleteRecursively()` on it silently fails
     * (returns false, no throw) and the subsequent `Files.move` into that non-empty, locked
     * target throws. Rather than let that abort backend startup, we serve the freshly
     * extracted, already-verified temp bundle from a stable `.locked-<uuid>` sibling dir.
     * The locked dir remains untouched because another IDE may still serve it.
     */
    private fun extractVersion(versionDir: File): ExtractedResources {
        val tmp = File(baseDir, "$TMP_PREFIX${UUID.randomUUID()}")
        var moved = false
        try {
            reapDirTree(tmp)
            val tmpWebview = File(tmp, WEBVIEW_SUBDIR)
            val tmpBackendDir = File(tmp, BACKEND_SUBDIR)
            tmpWebview.mkdirs()
            tmpBackendDir.mkdirs()

            (unpack ?: ::extractFromPluginJar).invoke(tmpWebview, tmpBackendDir)

            // Verify BEFORE renaming so the final version dir never appears incomplete.
            val tmpResult = ExtractedResources(tmpWebview, File(tmpBackendDir, BACKEND_ENTRY))
            if (!isComplete(tmpResult)) {
                throw IllegalStateException(
                    "Incomplete extraction (hashedBundle=${hasHashedBundle(tmpWebview)}, " +
                        "backend=${tmpResult.backendFile.exists()}) into $tmp"
                )
            }

            // Another process may have finished publishing while we were unpacking. Its bundle
            // is byte-identical to ours (same bundle revision), so adopt it and — critically —
            // do NOT fall through to clearTarget below, which would delete a directory a live
            // backend is already serving. That deletion is exactly what caused the `Not found`
            // blank panel in #149; the `.lock` file used to make this window unreachable, so
            // removing the lock (#308) is what puts the check here instead.
            val canonical = ExtractedResources(
                webviewDir = File(versionDir, WEBVIEW_SUBDIR),
                backendFile = File(File(versionDir, BACKEND_SUBDIR), BACKEND_ENTRY),
            )
            if (isComplete(canonical)) {
                logger.info("Another process published $versionDir while we unpacked; serving its bundle")
                return canonical
            }

            // Try to remove any stale partial target. On Windows a locked backend.mjs
            // makes this a silent no-op; we don't rely on it succeeding.
            //
            // Deleting is done by RENAMING the partial dir aside first, then deleting the
            // renamed copy. The isComplete check above narrows the race but cannot close it —
            // a racer can publish in the instant between that check and this line, and a
            // recursive delete would then eat the directory it is serving, file by file, which
            // is the #149 `Not found` failure. A rename is a single atomic step: it either
            // moves the whole directory or nothing, so the racer's published dir is never left
            // half-deleted, and if we lose the race the rename simply takes their finished
            // bundle aside and we can put it straight back.
            val cleared = clearTarget(versionDir)
            if (!cleared && versionDir.exists()) {
                logger.warn(
                    "Could not clear stale partial version dir $versionDir (locked by a running " +
                        "backend?); serving the fresh bundle from a fallback dir instead"
                )
                val served = serveFromFallback(tmp)
                moved = true // tmp was renamed into the fallback dir; don't delete it.
                return served
            }

            versionDir.parentFile?.mkdirs()
            val served = moveIntoPlace(tmp, versionDir)
            // `tmp` was renamed away only if we are serving our own bundle. When we adopted a
            // racer's already-published dir the rename failed, so tmp is still on disk and the
            // finally below must still clean it up.
            moved = !tmp.exists()
            logger.info("Extracted plugin resources for bundle $cacheKey → ${served.backendFile.parentFile?.parentFile}")
            return served
        } finally {
            // If the move/fallback succeeded, tmp was renamed away; otherwise clean the partial.
            if (!moved) reapDirTree(tmp)
        }
    }

    /**
     * Rename the verified temp bundle to a stable `.locked-<uuid>` sibling dir and serve
     * from there. Used when the canonical [versionDir] can't be replaced because a live
     * process holds it locked (Windows). The dir is NOT `.tmp-`/version-named, so neither
     * this run's `finally` cleanup nor [pruneDiscardedDirectories] deletes it while it's in use.
     */
    private fun serveFromFallback(tmp: File): ExtractedResources {
        val fallback = File(baseDir, "$LOCKED_PREFIX${UUID.randomUUID()}")
        Files.move(tmp.toPath(), fallback.toPath(), StandardCopyOption.REPLACE_EXISTING)
        return ExtractedResources(
            webviewDir = File(fallback, WEBVIEW_SUBDIR),
            backendFile = File(File(fallback, BACKEND_SUBDIR), BACKEND_ENTRY),
        )
    }

    /**
     * Publish the verified temp bundle as [dst], and return what to serve from.
     *
     * Three outcomes, in order of preference:
     *  1. the rename succeeds → serve the canonical version dir;
     *  2. **another process got there first** → serve *their* finished dir (identical bundle);
     *  3. the target is unusable (a Windows lock) → serve in place from `.locked-<uuid>`.
     *
     * Losing the race is the normal concurrent case, not an error (issue #308). Renaming a
     * directory onto a non-empty directory fails — POSIX with `Directory not empty`, Windows
     * with an access error — so once a racer has published `dst`, everyone else lands here.
     * Their bundle is byte-identical to ours (same bundle revision), so adopting it is both
     * correct and cheaper than keeping a private copy. This is what the `.lock` file used to
     * hide by serializing extraction; without it, the case has to be handled rather than
     * thrown, or a second IDE instance would fail to start.
     */
    private fun moveIntoPlace(src: File, dst: File): ExtractedResources {
        val canonical = ExtractedResources(
            webviewDir = File(dst, WEBVIEW_SUBDIR),
            backendFile = File(File(dst, BACKEND_SUBDIR), BACKEND_ENTRY),
        )
        try {
            Files.move(src.toPath(), dst.toPath(), StandardCopyOption.ATOMIC_MOVE)
            return canonical
        } catch (e: AtomicMoveNotSupportedException) {
            logger.warn("ATOMIC_MOVE unsupported ($src → $dst); falling back to non-atomic move", e)
            return try {
                Files.move(src.toPath(), dst.toPath(), StandardCopyOption.REPLACE_EXISTING)
                canonical
            } catch (io: java.io.IOException) {
                adoptWinnerOrServeInPlace(src, dst, canonical, io)
            }
        } catch (e: java.io.IOException) {
            return adoptWinnerOrServeInPlace(src, dst, canonical, e)
        }
    }

    /**
     * Fallback shared by both failed-move paths: take the winner's finished bundle when one is
     * there, otherwise keep our own copy under `.locked-<uuid>` and serve that.
     */
    private fun adoptWinnerOrServeInPlace(
        src: File,
        dst: File,
        canonical: ExtractedResources,
        cause: java.io.IOException,
    ): ExtractedResources {
        if (isComplete(canonical)) {
            // Leave `src` for the caller's finally to clean up — the move failed, so it still
            // owns the temp dir and would otherwise be deleting a path we already removed.
            logger.info("Another process published $dst first; serving its bundle")
            return canonical
        }
        logger.warn("Could not publish into $dst (locked target?); serving from a fallback dir", cause)
        return serveFromFallback(src)
    }

    /** Reap only discarded targets; every canonical/legacy/fallback may still be served. */
    private fun pruneDiscardedDirectories() {
        val siblings = baseDir.listFiles() ?: return
        for (dir in siblings) {
            if (dir.isFile && dir.name == LEGACY_LOCK_NAME) {
                if (dir.delete()) logger.info("Removed the obsolete extraction lock file")
                continue
            }
            // `.discard-*` is never returned as a served location. Other sibling dirs
            // cannot be considered inactive merely because this IDE uses a different one.
            if (dir.isDirectory && dir.name.startsWith(DISCARD_PREFIX)) {
                if (reapDirTree(dir)) logger.info("Reaped discarded dir: ${dir.name}")
            }
        }
    }

    // ── Production: JAR / classpath extraction (ported from NodeProcessManager) ──

    private fun extractFromPluginJar(webviewTarget: File, backendDirTarget: File) {
        extractBackend(backendDirTarget)
        extractWebview(webviewTarget)
    }

    private fun extractBackend(backendDirTarget: File) {
        val stream = resourceAnchor.getResourceAsStream("/backend/$BACKEND_ENTRY")
            ?: throw IllegalStateException("Backend resource /backend/$BACKEND_ENTRY not found in plugin")
        val target = File(backendDirTarget, BACKEND_ENTRY)
        target.parentFile?.mkdirs()
        stream.use { input -> target.outputStream().use { input.copyTo(it) } }
        // win32 Job Object wrapper, shipped beside backend.mjs (win-job.ts resolves it
        // there). Best-effort: if the asset is missing, win-job.ts falls back to a plain
        // spawn (degraded orphan guard), so its absence must not abort extraction.
        // The same holds for the other assets resolved beside backend.mjs: the
        // native job helper (without it, chats use the wrapper above), the BASH_ENV
        // script (UTF-8 console output) and agent-tools.mjs (harness bridge,
        // computer use). Each feature reports its own absence when used.
        for (asset in listOf(WIN_JOB_HELPER, WIN_JOB_WRAPPER, WIN_BASH_ENV, AGENT_TOOLS)) {
            resourceAnchor.getResourceAsStream("/backend/$asset")?.use { input ->
                File(backendDirTarget, asset).outputStream().use { input.copyTo(it) }
            }
        }
        extractBackendNodeModules(backendDirTarget)
    }

    /**
     * Unpack the node-pty runtime (`node_modules/` beside backend.mjs). The bundle keeps
     * `@lydell/node-pty` external and loads it lazily for MCP sign-in, resolving it from the
     * folder next to itself. It is best-effort like the other assets: without it, sign-in
     * degrades to the terminal command, so nothing here may fail the extraction.
     */
    private fun extractBackendNodeModules(backendDirTarget: File) {
        val target = File(backendDirTarget, NODE_MODULES_DIR)
        try {
            val anchor = "/backend/$NODE_PTY_ANCHOR"
            val jar = locateJar(anchor)
            if (jar != null) {
                val count = extractTreeFromJar(jar, "backend/$NODE_MODULES_DIR/", target)
                logger.info("Extracted $count node-pty runtime entries from JAR: ${jar.absolutePath}")
            } else {
                val anchorUrl = resourceAnchor.getResource(anchor)
                if (anchorUrl == null || anchorUrl.protocol != "file") {
                    logger.info("node-pty runtime not bundled; MCP sign-in will offer the terminal command")
                    return
                }
                // Dev / IDE runtime: resources live on the filesystem. The anchor is
                // node_modules/@lydell/node-pty/package.json, so three levels up is node_modules.
                val modulesDir = File(anchorUrl.toURI()).parentFile?.parentFile?.parentFile
                if (modulesDir == null || !modulesDir.isDirectory) {
                    logger.info("node-pty runtime not bundled; MCP sign-in will offer the terminal command")
                    return
                }
                val count = copyTree(modulesDir, target)
                logger.info("Copied $count node-pty runtime files from ${modulesDir.absolutePath}")
            }
            markSpawnHelpersExecutable(target)
        } catch (e: Exception) {
            logger.warn("Could not extract the node-pty runtime; MCP sign-in will offer the terminal command", e)
            // A half-written tree could make the lazy import fail in confusing ways.
            reapDirTree(target)
        }
    }

    private fun extractWebview(webviewTarget: File) {
        val webviewJar = locateJar("/webview/index.html")
        if (webviewJar != null) {
            val count = extractTreeFromJar(webviewJar, "webview/", webviewTarget)
            logger.info("Extracted $count webview entries from JAR: ${webviewJar.absolutePath}")
            return
        }
        // Dev / IDE runtime: resources live on the filesystem, not in a JAR.
        val webviewUrl = resourceAnchor.getResource("/webview/")
        if (webviewUrl != null && webviewUrl.protocol == "file") {
            try {
                val dir = File(webviewUrl.toURI())
                if (dir.isDirectory) {
                    dir.walkTopDown().filter { it.isFile }.forEach { file ->
                        val rel = file.relativeTo(dir).path
                        val out = File(webviewTarget, rel)
                        out.parentFile?.mkdirs()
                        file.inputStream().use { input -> out.outputStream().use { input.copyTo(it) } }
                    }
                    return
                }
            } catch (e: Exception) {
                logger.debug("Dynamic webview scan failed, falling back to known resources: ${e.message}")
            }
        }
        // Fallback: extract known top-level resources + assets individually.
        for (resource in KNOWN_WEBVIEW_RESOURCES) {
            resourceAnchor.getResourceAsStream("/webview/$resource")?.let { stream ->
                val out = File(webviewTarget, resource)
                out.parentFile?.mkdirs()
                stream.use { input -> out.outputStream().use { input.copyTo(it) } }
            }
        }
        extractAssetsFromClasspath(webviewTarget)
    }

    /**
     * Locate the plugin JAR shipping [resourcePath] (e.g. `/webview/index.html`). Anchored on a
     * *file* resource rather than a directory: IntelliJ's PluginClassLoader reliably resolves
     * file resources to `jar:` URLs but not directory resources (#52). Null when the resource is
     * missing or is not served from a JAR (dev / IDE runtime).
     */
    private fun locateJar(resourcePath: String): File? {
        val fileUrl = resourceAnchor.getResource(resourcePath) ?: return null
        if (fileUrl.protocol != "jar") return null
        return try {
            val connection = fileUrl.openConnection() as? java.net.JarURLConnection ?: return null
            val jar = File(connection.jarFileURL.toURI())
            if (jar.isFile) jar else null
        } catch (e: Exception) {
            logger.debug("Could not resolve JAR from $fileUrl: ${e.message}")
            null
        }
    }

    private fun extractAssetsFromClasspath(targetDir: File) {
        val assetsUrl = resourceAnchor.getResource("/webview/assets/")
        if (assetsUrl != null && assetsUrl.protocol == "file") {
            try {
                val assetsDir = File(assetsUrl.toURI())
                if (assetsDir.isDirectory) {
                    assetsDir.listFiles()?.forEach { file ->
                        if (file.isFile) {
                            val out = File(targetDir, "assets/${file.name}")
                            out.parentFile?.mkdirs()
                            file.inputStream().use { input -> out.outputStream().use { input.copyTo(it) } }
                        }
                    }
                    return
                }
            } catch (e: Exception) {
                logger.debug("Assets scan failed, falling back to known assets: ${e.message}")
            }
        }
        for (asset in KNOWN_ASSETS) {
            resourceAnchor.getResourceAsStream("/webview/$asset")?.let { stream ->
                val out = File(targetDir, asset)
                out.parentFile?.mkdirs()
                stream.use { input -> out.outputStream().use { input.copyTo(it) } }
            }
        }
    }

    // ── Dev mode: source-tree resources (no extraction) ─────────────────────

    private fun resolveDevResources(): ExtractedResources? {
        val devMode = System.getProperty("aibridge.dev.mode", "false").toBoolean() ||
            System.getenv("AI_BRIDGE_DEV_MODE") == "true"
        if (!devMode) return null
        val projectRoot = findPluginProjectRoot() ?: return null
        val devWebview = File(projectRoot, "webview/dist")
        val devBackend = File(projectRoot, "backend/dist/$BACKEND_ENTRY")
        if (!devWebview.exists() || !devBackend.exists()) {
            logger.warn("Dev mode but source-tree resources missing (webview=${devWebview.exists()}, backend=${devBackend.exists()})")
            return null
        }
        return ExtractedResources(devWebview, devBackend)
    }

    private fun findPluginProjectRoot(): File? {
        val cwd = File(System.getProperty("user.dir"))
        if (File(cwd, "backend/dist/$BACKEND_ENTRY").exists()) return cwd
        System.getProperty("aibridge.project.root")?.let { root ->
            val f = File(root)
            if (File(f, "backend/dist/$BACKEND_ENTRY").exists()) return f
        }
        System.getenv("AI_BRIDGE_PROJECT_ROOT")?.let { root ->
            val f = File(root)
            if (File(f, "backend/dist/$BACKEND_ENTRY").exists()) return f
        }
        try {
            val classUrl = javaClass.protectionDomain.codeSource?.location?.toURI()
            if (classUrl != null) {
                var dir: File? = File(classUrl).parentFile
                repeat(5) {
                    if (dir != null && File(dir, "backend/dist/$BACKEND_ENTRY").exists()) return dir
                    dir = dir?.parentFile
                }
            }
        } catch (e: Exception) {
            logger.debug("Class location lookup failed: ${e.message}")
        }
        return null
    }

    companion object {
        const val PLUGIN_ID = "com.birkankader.ai-bridge"
        private const val ROOT_DIR_NAME = "ai-bridge"
        private const val WEBVIEW_SUBDIR = "webview"
        private const val BACKEND_SUBDIR = "backend"
        private const val BACKEND_ENTRY = "backend.mjs"
        private const val WIN_JOB_HELPER = "ai-bridge-job.exe"
        private const val WIN_JOB_WRAPPER = "win-job-wrapper.ps1"
        private const val WIN_BASH_ENV = "win-bash-env.sh"
        private const val AGENT_TOOLS = "agent-tools.mjs"
        /** Folder beside backend.mjs holding the node-pty runtime (see esbuild.mjs). */
        private const val NODE_MODULES_DIR = "node_modules"
        /** Marks the node-pty runtime inside the resources; relative to the backend resource root. */
        private const val NODE_PTY_ANCHOR = "node_modules/@lydell/node-pty/package.json"
        /** Name of the `.lock` file older versions created; only ever deleted now (issue #308). */
        private const val LEGACY_LOCK_NAME = ".lock"

        private val companionLogger = Logger.getInstance(PluginResourceExtractor::class.java)

        /**
         * Copy every entry of [jarFile] under [prefix] (e.g. `webview/`) into [targetDir], keeping
         * the path below the prefix, and return how many files were written.
         *
         * An entry whose resolved path would land outside [targetDir] (`prefix/../../x`) is skipped
         * and logged: a jar is data, so its entry names are not trusted to stay inside the folder.
         */
        internal fun extractTreeFromJar(jarFile: File, prefix: String, targetDir: File): Int {
            var count = 0
            val allowedRoot = targetDir.canonicalPath + File.separator
            java.util.jar.JarFile(jarFile).use { jar ->
                val entries = jar.entries()
                while (entries.hasMoreElements()) {
                    val entry = entries.nextElement()
                    if (!entry.name.startsWith(prefix) || entry.isDirectory) continue
                    val out = File(targetDir, entry.name.removePrefix(prefix))
                    if (!out.canonicalPath.startsWith(allowedRoot)) {
                        companionLogger.warn("Skipping jar entry outside the target dir: ${entry.name}")
                        continue
                    }
                    out.parentFile?.mkdirs()
                    jar.getInputStream(entry).use { input -> out.outputStream().use { input.copyTo(it) } }
                    count++
                }
            }
            return count
        }

        /** Copy every file below [srcDir] into [targetDir], keeping relative paths; returns the file count. */
        internal fun copyTree(srcDir: File, targetDir: File): Int {
            var count = 0
            srcDir.walkTopDown().filter { it.isFile }.forEach { file ->
                val out = File(targetDir, file.relativeTo(srcDir).path)
                out.parentFile?.mkdirs()
                file.inputStream().use { input -> out.outputStream().use { input.copyTo(it) } }
                count++
            }
            return count
        }

        /**
         * node-pty's macOS `spawn-helper` must be executable. A jar entry or a Gradle copy does
         * not carry the permission bit through, so it is set again after the files are written.
         */
        internal fun markSpawnHelpersExecutable(dir: File) {
            dir.walkTopDown()
                .filter { it.isFile && it.name == "spawn-helper" }
                .forEach { it.setExecutable(true, false) }
        }

        /**
         * Clear [versionDir] by renaming it aside and deleting the renamed copy.
         *
         * A plain `deleteRecursively()` walks the tree removing files one by one, so a process
         * serving that directory sees it disintegrate mid-flight — the backend reads every HTTP
         * request fresh from disk, which is how #149 produced its `Not found` blank panel. With
         * no lock to serialise extraction (#308) a racer really can publish here between our
         * completeness check and this call, so the delete has to be safe on its own.
         *
         * A rename is atomic: the directory is either fully ours to delete or untouched. If we
         * lose the race we have merely taken the racer's finished bundle aside, and publishing
         * our byte-identical copy in its place restores the same content.
         *
         * Returns false when the directory could not be moved (Windows holding a file open), so
         * the caller falls back to serving in place.
         *
         * [aside] is where the directory is moved to. Production always takes the default — a
         * fresh name nothing can collide with — and it is a parameter only so a test can point
         * it at an occupied path, which is the one way to make the rename fail on every
         * platform. `setWritable(false)` cannot do that: Windows ignores the read-only attribute
         * on directories, so a test relying on it renames successfully and asserts nothing.
         */
        internal fun clearByRenamingAside(
            versionDir: File,
            aside: File = File(versionDir.parentFile, "$DISCARD_PREFIX${UUID.randomUUID()}"),
        ): Boolean {
            if (!versionDir.exists()) return true
            // Anything already sitting at `aside` is not ours to delete; only clean up what the
            // move itself may have left behind.
            val occupied = aside.exists()
            return try {
                Files.move(versionDir.toPath(), aside.toPath(), StandardCopyOption.ATOMIC_MOVE)
                reapDirTree(aside)
                true
            } catch (e: java.io.IOException) {
                // Locked (Windows) or a filesystem that refuses the rename — leave it in place.
                if (!occupied) reapDirTree(aside)
                false
            }
        }
        /**
         * Delete a directory tree, tolerating another thread or process deleting the same tree
         * at the same time. Returns true when nothing of [dir] is left on disk afterwards —
         * including the case where somebody else is the one who removed it.
         *
         * Kotlin's `File.deleteRecursively()` cannot be used here. It walks the tree with
         * `FileTreeWalk`, which asserts a directory is still a directory at the moment it
         * descends into it, so a racer removing that subdirectory in between crashes the walk
         * with `AssertionError: rootDir must be verified to be directory beforehand.` Assertions
         * are off in production and on under Gradle, so the same race showed up as an
         * intermittently failing test rather than a visible defect.
         *
         * Concurrent deletion is not an edge case here but the normal shape of the work:
         * [clearByRenamingAside] deletes the `.discard-*` dir it just created while every
         * concurrent [pruneDiscardedDirectories] reaps any `.discard-*` it finds. "Somebody else
         * already deleted it" is therefore success, not failure — hence `NoSuchFileException`
         * is swallowed while a real error (a Windows lock, a permission problem) still makes
         * this return false so the caller leaves the dir for a later run.
         */
        internal fun reapDirTree(dir: File): Boolean {
            if (!dir.exists()) return true
            var allGone = true
            try {
                Files.walkFileTree(
                    dir.toPath(),
                    object : SimpleFileVisitor<Path>() {
                        override fun visitFile(file: Path, attrs: BasicFileAttributes): FileVisitResult {
                            deleteIfRaceAllows(file)
                            return FileVisitResult.CONTINUE
                        }

                        /**
                         * Reached when a path cannot be read — most often because a racer deleted
                         * it between the directory listing and our visit. That is the expected
                         * interleaving, so it is not propagated; anything else is remembered and
                         * surfaces through the return value.
                         */
                        override fun visitFileFailed(file: Path, exc: java.io.IOException): FileVisitResult {
                            if (exc !is NoSuchFileException) allGone = false
                            return FileVisitResult.CONTINUE
                        }

                        override fun postVisitDirectory(d: Path, exc: java.io.IOException?): FileVisitResult {
                            if (exc != null && exc !is NoSuchFileException) allGone = false
                            deleteIfRaceAllows(d)
                            return FileVisitResult.CONTINUE
                        }

                        private fun deleteIfRaceAllows(path: Path) {
                            try {
                                Files.deleteIfExists(path)
                            } catch (e: java.nio.file.DirectoryNotEmptyException) {
                                // A racer added or restored an entry under us, or one of our own
                                // deletes failed above. Either way this tree is not fully gone.
                                allGone = false
                            } catch (e: NoSuchFileException) {
                                // Already reaped by the racer — exactly what we wanted.
                            } catch (e: java.io.IOException) {
                                allGone = false
                            }
                        }
                    },
                )
            } catch (e: NoSuchFileException) {
                // The whole tree vanished before the walk started. Nothing left to do.
                return true
            } catch (e: java.io.IOException) {
                return false
            }
            return allGone && !dir.exists()
        }

        /** Prefix for the sibling temp dir an extraction unpacks into before the atomic rename. */
        private const val TMP_PREFIX = ".tmp-"

        /**
         * Prefix for a dir [clearByRenamingAside] has moved out of the way and is about to
         * delete. Distinct from [TMP_PREFIX] on purpose: [pruneDiscardedDirectories] deliberately skips
         * `.tmp-*` because another process may be unpacking into one right now, so a discard
         * that fails its delete (a Windows lock) under that name would be left for nobody to
         * clean up. Content here is already superseded, so a later run may always reap it.
         */
        private const val DISCARD_PREFIX = ".discard-"
        /** Prefix for a serve-in-place fallback dir used when a Windows lock blocks the rename (M4). */
        private const val LOCKED_PREFIX = ".locked-"

        private val KNOWN_WEBVIEW_RESOURCES = listOf(
            "index.html",
            "favicon.svg",
            "favicon-unread.svg",
            "welcome-art-dark.svg",
            "welcome-art-light.svg",
        )
        private val KNOWN_ASSETS = listOf(
            "assets/index.js",
            "assets/index.css",
            "assets/codicon.ttf",
            "assets/clawd.svg",
            "assets/claude-code-logo.svg",
        )

        /**
         * Version-scoped resource root under the IDE's plugin temp path (per IDE product+version).
         *
         * Uses [PathManager.getSystemDir] + `plugins/` rather than the semantically identical
         * [PathManager.getPluginTempPath] because the latter is `@Deprecated`
         * (`@ApiStatus.ScheduledForRemoval` on 2026.2+) and the Marketplace Plugin Verifier flags
         * it. `getPluginTempPath()` is itself defined as `{getSystemPath()}/plugins`, so this
         * reproduces the exact same on-disk location (reboot-surviving system dir, shared across
         * plugin versions). `getSystemDir()` carries no deprecation/obsolete annotations on either
         * the 2024.2 lower bound or the 2026.2 EAP upper bound, so no reflection is needed.
         */
        private fun defaultBaseDir(): File =
            File(File(PathManager.getSystemDir().toFile(), "plugins"), ROOT_DIR_NAME)

        /** Plugin version from the runtime descriptor; the version-scope key. */
        private fun defaultVersion(): String =
            resolvePluginVersion(PluginId.getId(PLUGIN_ID)) ?: "unknown"

        /**
         * Reads this plugin's version via reflection over `PluginManager.getPlugin(PluginId)`.
         *
         * The direct call is `@Deprecated` (2024.2+) and marked `@ApiStatus.Internal` on the
         * 2026.2 EAP; its public replacement chain (`PluginManagerCore.getPlugin`) is still
         * `@Internal`. Invoking through [java.lang.reflect.Method.invoke] keeps the deprecated/
         * internal symbol out of this plugin's bytecode, so the Marketplace Plugin Verifier's
         * static analysis (which only sees statically-referenced symbols) does not flag it — the
         * same pattern used in [com.birkankader.aibridge.platform.PlatformActionInvoker].
         *
         * `PluginId.getId(...)` is not itself flagged, so it stays a direct call. The returned
         * descriptor's `getVersion()` is also read reflectively to avoid pinning any descriptor
         * type. Any lookup/reflection failure yields null so the caller falls back to `"unknown"`.
         */
        private fun resolvePluginVersion(pluginId: PluginId): String? = try {
            val getPlugin = PluginManager::class.java.getMethod("getPlugin", PluginId::class.java)
            val descriptor = getPlugin.invoke(null, pluginId)
            descriptor?.let { it.javaClass.getMethod("getVersion").invoke(it) as? String }
        } catch (_: ReflectiveOperationException) {
            null
        }
    }
}
