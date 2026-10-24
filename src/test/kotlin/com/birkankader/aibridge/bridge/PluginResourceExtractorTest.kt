package com.birkankader.aibridge.bridge

import org.junit.jupiter.api.Assertions.*
import org.junit.jupiter.api.Assumptions.assumeFalse
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import java.io.File
import java.util.concurrent.atomic.AtomicInteger
import java.util.jar.JarEntry
import java.util.jar.JarOutputStream

class PluginResourceExtractorTest {

    private val revision = "a".repeat(64)
    private val cacheKey = "1.2.3-$revision"

    /** Writes a complete, verifiable bundle into the extractor's temp targets. */
    private fun completeUnpack(webviewTarget: File, backendDirTarget: File) {
        File(webviewTarget, "assets").mkdirs()
        File(webviewTarget, "assets/index-abc123.js").writeText("// bundle")
        File(webviewTarget, "index.html").writeText("<html></html>")
        File(backendDirTarget, "backend.mjs").writeText("// backend")
    }

    private fun extractor(
        baseDir: File,
        version: String = "1.2.3",
        bundleRevision: String = revision,
        clearTarget: (File) -> Boolean = { it.deleteRecursively() },
        unpack: (File, File) -> Unit,
    ) = PluginResourceExtractor(
        baseDir = baseDir,
        version = version,
        bundleRevision = bundleRevision,
        unpack = unpack,
        clearTarget = clearTarget,
    )

    /** Seeds a partial (backend-only, no hashed bundle) version dir so extraction runs. */
    private fun seedPartialVersionDir(base: File, version: String = "1.2.3") {
        File(base, "$version-$revision/webview/assets").mkdirs()
        File(base, "$version-$revision/backend").mkdirs()
        File(base, "$version-$revision/backend/backend.mjs").writeText("// locked backend")
    }

    @Test
    fun `extracts into a version-scoped dir on first resolve`(@TempDir base: File) {
        val calls = AtomicInteger(0)
        val result = extractor(base) { wv, bd -> calls.incrementAndGet(); completeUnpack(wv, bd) }.resolve()

        assertEquals(1, calls.get(), "unpack should run exactly once")
        assertEquals(File(base, "$cacheKey/webview"), result.webviewDir)
        assertEquals(File(base, "$cacheKey/backend/backend.mjs"), result.backendFile)
        assertTrue(File(result.webviewDir, "assets/index-abc123.js").isFile)
        assertTrue(result.backendFile.isFile)
    }

    @Test
    fun `skips extraction when the version dir is already complete`(@TempDir base: File) {
        // Pre-seed a complete version dir.
        extractor(base) { wv, bd -> completeUnpack(wv, bd) }.resolve()

        val calls = AtomicInteger(0)
        val result = extractor(base) { _, _ -> calls.incrementAndGet() }.resolve()

        assertEquals(0, calls.get(), "a complete version dir must not be re-extracted")
        assertTrue(File(result.webviewDir, "assets/index-abc123.js").isFile)
    }

    @Test
    fun `preserves other version dirs that another IDE may still serve`(@TempDir base: File) {
        // A stale previous version left on disk.
        val stale = File(base, "1.0.0/webview/assets").apply { mkdirs() }
        File(stale, "index-old.js").writeText("// old")
        File(base, "1.0.0/backend").mkdirs()

        extractor(base, version = "1.2.3") { wv, bd -> completeUnpack(wv, bd) }.resolve()

        assertTrue(File(base, "1.0.0").exists(), "other IDE resources must remain untouched")
        assertTrue(File(base, "$cacheKey/webview/assets/index-abc123.js").isFile, "current version kept")
    }

    @Test
    fun `leaves no temp dir after a successful extraction`(@TempDir base: File) {
        extractor(base) { wv, bd -> completeUnpack(wv, bd) }.resolve()

        val leftovers = base.listFiles()?.filter { it.name.startsWith(".tmp-") } ?: emptyList()
        assertTrue(leftovers.isEmpty(), "no .tmp-* dir should remain: $leftovers")
    }

    @Test
    fun `throws and does not publish a version dir on incomplete extraction`(@TempDir base: File) {
        // Unpack writes backend but no hashed JS bundle → verification must fail.
        val ex = assertThrows(IllegalStateException::class.java) {
            extractor(base) { _, bd -> File(bd, "backend.mjs").writeText("// backend") }.resolve()
        }
        assertTrue(ex.message!!.contains("Incomplete"), "message: ${ex.message}")
        assertFalse(File(base, cacheKey).exists(), "no partial version dir should be published")
        val leftovers = base.listFiles()?.filter { it.name.startsWith(".tmp-") } ?: emptyList()
        assertTrue(leftovers.isEmpty(), "temp dir should be cleaned up on failure: $leftovers")
    }

    @Test
    fun `re-extracts when the version dir exists but is partial`(@TempDir base: File) {
        // A partial version dir (backend present, hashed bundle missing).
        File(base, "$cacheKey/webview/assets").mkdirs()
        File(base, "$cacheKey/backend").mkdirs()
        File(base, "$cacheKey/backend/backend.mjs").writeText("// stale backend")

        val calls = AtomicInteger(0)
        extractor(base) { wv, bd -> calls.incrementAndGet(); completeUnpack(wv, bd) }.resolve()

        assertEquals(1, calls.get(), "a partial version dir must be re-extracted")
        assertTrue(File(base, "$cacheKey/webview/assets/index-abc123.js").isFile)
    }

    @Test
    fun `changed bundle revision under version 0_1 extracts fresh content and keeps the old bundle`(@TempDir base: File) {
        val first = extractor(base, version = "0.1") { wv, bd ->
            completeUnpack(wv, bd)
            File(bd, "backend.mjs").writeText("// original backend")
        }.resolve()
        val calls = AtomicInteger(0)
        val second = extractor(base, version = "0.1", bundleRevision = "b".repeat(64)) { wv, bd ->
            calls.incrementAndGet()
            completeUnpack(wv, bd)
            File(bd, "backend.mjs").writeText("// updated backend")
            File(wv, "assets/index-abc123.js").writeText("// updated webview")
        }.resolve()

        assertEquals(1, calls.get())
        assertNotEquals(first.backendFile, second.backendFile)
        assertEquals("// original backend", first.backendFile.readText(), "another IDE can still serve the old bundle")
        assertEquals("// updated backend", second.backendFile.readText())
        assertEquals("// updated webview", File(second.webviewDir, "assets/index-abc123.js").readText())
    }

    @Test
    fun `unchanged version and revision reuse the same extracted bundle across instances`(@TempDir base: File) {
        val first = extractor(base, version = "0.1") { wv, bd -> completeUnpack(wv, bd) }.resolve()
        val second = extractor(base, version = "0.1") { _, _ -> fail("unchanged content must not unpack again") }.resolve()
        assertEquals(first, second)
        assertTrue(first.backendFile.isFile)
    }

    @Test
    fun `legacy 0_1 cache is neither adopted nor removed`(@TempDir base: File) {
        val legacyBackend = File(base, "0.1/backend").apply { mkdirs() }
        completeUnpack(File(base, "0.1/webview"), legacyBackend)
        File(legacyBackend, "backend.mjs").writeText("// legacy backend still in use")

        val result = extractor(base, version = "0.1") { wv, bd ->
            completeUnpack(wv, bd)
            File(bd, "backend.mjs").writeText("// new revision")
        }.resolve()

        assertEquals(File(base, "0.1-$revision/backend/backend.mjs"), result.backendFile)
        assertEquals("// new revision", result.backendFile.readText())
        assertEquals("// legacy backend still in use", File(legacyBackend, "backend.mjs").readText())
    }

    @Test
    fun `packaged revision is read from metadata and shared by fresh extractor instances`(@TempDir base: File) {
        val metadata = java.util.Properties().apply {
            PluginResourceExtractorTest::class.java.getResourceAsStream("/plugin-info.properties")!!.use { load(it) }
        }
        val packagedRevision = metadata.getProperty("bundleRevision")
        assertTrue(packagedRevision.matches(Regex("[a-f0-9]{64}")), "build must generate a content fingerprint")
        val first = PluginResourceExtractor(baseDir = base, version = "0.1", unpack = ::completeUnpack).resolve()
        val second = PluginResourceExtractor(baseDir = base, version = "0.1", unpack = { _, _ ->
            fail("metadata fingerprint should reuse the completed bundle")
        }).resolve()
        assertEquals(first, second)
        assertEquals(File(base, "0.1-$packagedRevision/backend/backend.mjs"), first.backendFile)
    }

    @Test
    fun `invalid revision fails before writing outside the immutable cache scope`(@TempDir base: File) {
        val candidate = extractor(base, bundleRevision = "../../legacy") { _, _ -> fail("must validate before unpack") }
        assertThrows(IllegalStateException::class.java) { candidate.resolve() }
        assertTrue(base.listFiles().isNullOrEmpty())
    }

    // ── M4: Windows file-lock resilience ────────────────────────────────────

    @Test
    fun `serves from a fallback dir when the locked partial version dir cannot be cleared`(@TempDir base: File) {
        // A partial version dir a running backend holds locked: the delete "fails" (returns
        // false and leaves the dir), mirroring Windows holding backend.mjs open.
        seedPartialVersionDir(base)

        val result = extractor(base, clearTarget = { false }) { wv, bd -> completeUnpack(wv, bd) }.resolve()

        // Does NOT throw, and serves a complete bundle from a `.locked-*` fallback dir.
        assertTrue(result.backendFile.isFile, "fallback backend.mjs must exist")
        assertTrue(File(result.webviewDir, "assets/index-abc123.js").isFile, "fallback hashed bundle must exist")
        assertTrue(
            result.backendFile.absolutePath.contains(".locked-"),
            "served backend should come from a .locked-* fallback dir: ${result.backendFile}",
        )
    }

    @Test
    fun `keeps the locked partial version dir intact (does not corrupt the running backend)`(@TempDir base: File) {
        seedPartialVersionDir(base)

        extractor(base, clearTarget = { false }) { wv, bd -> completeUnpack(wv, bd) }.resolve()

        // The locked dir the running backend serves from must survive untouched.
        assertTrue(File(base, "$cacheKey/backend/backend.mjs").isFile, "locked version dir left intact")
    }

    @Test
    fun `the fallback dir survives the same-run prune`(@TempDir base: File) {
        seedPartialVersionDir(base)

        val result = extractor(base, clearTarget = { false }) { wv, bd -> completeUnpack(wv, bd) }.resolve()

        // resolve() prunes right after extraction; a fallback we are serving must not be reaped.
        assertTrue(result.backendFile.isFile, "the served fallback dir must survive the post-extraction prune")
        val fallbacks = base.listFiles()?.filter { it.name.startsWith(".locked-") } ?: emptyList()
        assertEquals(1, fallbacks.size, "exactly one .locked-* fallback dir should remain: $fallbacks")
    }

    @Test
    fun `leaves no temp dir after a fallback recovery`(@TempDir base: File) {
        seedPartialVersionDir(base)

        extractor(base, clearTarget = { false }) { wv, bd -> completeUnpack(wv, bd) }.resolve()

        val leftovers = base.listFiles()?.filter { it.name.startsWith(".tmp-") } ?: emptyList()
        assertTrue(leftovers.isEmpty(), "no .tmp-* dir should remain after fallback recovery: $leftovers")
    }

    @Test
    fun `a clean run preserves fallback dirs another IDE may still serve`(@TempDir base: File) {
        // Simulate a prior Windows-lock recovery leaving a stale `.locked-*` dir behind.
        val stale = File(base, ".locked-old/backend").apply { mkdirs() }
        File(stale, "backend.mjs").writeText("// old fallback")
        // And a complete current version dir, so this run serves canonically (not from a fallback).
        completeUnpack(File(base, "$cacheKey/webview"), File(base, "$cacheKey/backend").apply { mkdirs() })

        val calls = AtomicInteger(0)
        val result = extractor(base) { _, _ -> calls.incrementAndGet() }.resolve()

        assertEquals(0, calls.get(), "a complete version dir must not be re-extracted")
        assertTrue(File(base, ".locked-old").exists(),
            "a fallback may still be served by another IDE even when this run is canonical")
        assertTrue(result.backendFile.isFile, "still serves the canonical version dir")
    }

    // ── Discarded dirs must not accumulate (issue #308 follow-up) ───────────

    @Test
    fun `reaps a discarded dir a previous run could not delete`(@TempDir base: File) {
        // clearByRenamingAside moves the old version dir aside and deletes the copy. If that
        // delete fails — a Windows lock — the dir stays behind, so a later run has to reap it.
        // It must NOT be named `.tmp-*`: pruneDiscardedDirectories skips that prefix on purpose,
        // because a concurrent extraction may be unpacking into one.
        val stranded = File(base, ".discard-abc/backend").apply { mkdirs() }
        File(stranded, "backend.mjs").writeText("// superseded")

        extractor(base) { wv, bd -> completeUnpack(wv, bd) }.resolve()

        assertFalse(File(base, ".discard-abc").exists(), "a discarded dir should be reaped on a later run")
    }

    @Test
    fun `still leaves a concurrent extraction's temp dir alone`(@TempDir base: File) {
        // The reason `.tmp-*` is skipped: another process may be mid-unpack in one right now.
        val inFlight = File(base, ".tmp-someone-else/webview").apply { mkdirs() }
        File(inFlight, "index.html").writeText("<html></html>")

        extractor(base) { wv, bd -> completeUnpack(wv, bd) }.resolve()

        assertTrue(
            File(base, ".tmp-someone-else").exists(),
            "another process's in-flight temp dir must survive",
        )
    }

    // ── node-pty runtime (backend/node_modules) ─────────────────────────────

    private val packageJson = """{"name":"@lydell/node-pty"}""".toByteArray()
    private val spawnHelperBytes = ByteArray(64) { it.toByte() }
    private val openConsoleBytes = ByteArray(32) { (it * 7).toByte() }

    private val spawnHelperEntry =
        "backend/node_modules/@lydell/node-pty-darwin-arm64/prebuilds/darwin-arm64/spawn-helper"
    private val openConsoleEntry =
        "backend/node_modules/@lydell/node-pty-win32-x64/prebuilds/win32-x64/conpty/OpenConsole.exe"

    /** A plugin-jar stand-in: the node-pty runtime, a webview file, and a path that tries to leave its folder. */
    private fun writeRuntimeJar(jar: File) {
        val entries = listOf(
            "backend/node_modules/@lydell/node-pty/package.json" to packageJson,
            spawnHelperEntry to spawnHelperBytes,
            openConsoleEntry to openConsoleBytes,
            "webview/index.html" to "<html></html>".toByteArray(),
            "backend/node_modules/../../evil.txt" to "evil".toByteArray(),
        )
        JarOutputStream(jar.outputStream()).use { out ->
            for ((name, bytes) in entries) {
                out.putNextEntry(JarEntry(name))
                out.write(bytes)
                out.closeEntry()
            }
        }
    }

    @Test
    fun `extractTreeFromJar copies only the entries under the prefix and refuses a path that escapes the target`(@TempDir root: File) {
        val jar = File(root, "plugin.jar").also(::writeRuntimeJar)
        // Deep enough that `target/../../evil.txt` would land inside the temp root.
        val target = File(root, "out/extracted/node_modules")

        val count = PluginResourceExtractor.extractTreeFromJar(jar, "backend/node_modules/", target)

        assertEquals(3, count, "package.json, spawn-helper and OpenConsole.exe")
        assertArrayEquals(packageJson, File(target, "@lydell/node-pty/package.json").readBytes())
        assertArrayEquals(
            spawnHelperBytes,
            File(target, "@lydell/node-pty-darwin-arm64/prebuilds/darwin-arm64/spawn-helper").readBytes(),
        )
        assertArrayEquals(
            openConsoleBytes,
            File(target, "@lydell/node-pty-win32-x64/prebuilds/win32-x64/conpty/OpenConsole.exe").readBytes(),
        )
        assertFalse(File(target, "index.html").exists(), "the webview entry is outside the prefix")
        assertFalse(File(root, "out/evil.txt").exists(), "the hostile entry must not be written above the target")
        val strays = root.walkTopDown().filter { it.name == "evil.txt" }.toList()
        assertTrue(strays.isEmpty(), "evil.txt must exist nowhere: $strays")
    }

    @Test
    fun `extractTreeFromJar serves the webview prefix the same way`(@TempDir root: File) {
        val jar = File(root, "plugin.jar").also(::writeRuntimeJar)
        val target = File(root, "out/webview")

        val count = PluginResourceExtractor.extractTreeFromJar(jar, "webview/", target)

        assertEquals(1, count)
        assertEquals("<html></html>", File(target, "index.html").readText())
        assertFalse(File(target, "@lydell").exists(), "node_modules entries are outside the prefix")
    }

    @Test
    fun `markSpawnHelpersExecutable sets the execute bit on spawn-helper only`(@TempDir root: File) {
        // Windows reports every file as executable, so the assertion would prove nothing there.
        assumeFalse(System.getProperty("os.name").startsWith("Windows", ignoreCase = true))
        val jar = File(root, "plugin.jar").also(::writeRuntimeJar)
        val target = File(root, "out/node_modules")
        PluginResourceExtractor.extractTreeFromJar(jar, "backend/node_modules/", target)
        val helper = File(target, spawnHelperEntry.removePrefix("backend/node_modules/"))
        val console = File(target, openConsoleEntry.removePrefix("backend/node_modules/"))
        // Extraction writes plain files; this is what a jar entry or a Gradle copy gives us.
        helper.setExecutable(false, false)
        assertFalse(helper.canExecute(), "precondition: a freshly extracted file is not executable")

        PluginResourceExtractor.markSpawnHelpersExecutable(target)

        assertTrue(helper.canExecute(), "spawn-helper must be executable")
        assertFalse(console.canExecute(), "other files keep their permissions")
    }

    @Test
    fun `copyTree mirrors the files of a directory`(@TempDir root: File) {
        val src = File(root, "src").apply { mkdirs() }
        File(src, "@lydell/node-pty").mkdirs()
        File(src, "@lydell/node-pty/package.json").writeBytes(packageJson)
        File(src, "@lydell/node-pty-darwin-arm64/prebuilds/darwin-arm64").mkdirs()
        File(src, "@lydell/node-pty-darwin-arm64/prebuilds/darwin-arm64/spawn-helper").writeBytes(spawnHelperBytes)
        val target = File(root, "out/node_modules")

        val count = PluginResourceExtractor.copyTree(src, target)

        assertEquals(2, count)
        assertArrayEquals(packageJson, File(target, "@lydell/node-pty/package.json").readBytes())
        assertArrayEquals(
            spawnHelperBytes,
            File(target, "@lydell/node-pty-darwin-arm64/prebuilds/darwin-arm64/spawn-helper").readBytes(),
        )
    }
}
