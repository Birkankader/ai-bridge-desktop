import org.gradle.language.jvm.tasks.ProcessResources
import java.security.MessageDigest

buildscript {
    repositories {
        mavenCentral()
    }
    dependencies {
        classpath("org.commonmark:commonmark:0.24.0")
    }
}

plugins {
    id("org.jetbrains.kotlin.jvm") version "2.0.21"
    id("org.jetbrains.intellij.platform") version "2.10.4"
    id("org.jetbrains.kotlin.plugin.serialization") version "2.0.21"
    id("org.jetbrains.kotlinx.kover") version "0.9.1"
}

group = "com.birkankader"
version = providers.gradleProperty("pluginVersion").get()

// ─── Build-time .env injection (mirrors scripts/build.sh) ────────────────────
// The backend bundle (esbuild) bakes secrets from the root .env in at build
// time. scripts/build.sh loads the .env and exports the keys when IT is the
// entry point, but gradle's buildNodeBackend invokes esbuild directly and would
// otherwise bypass that loading — shipping a backend.mjs with empty secrets
// (e.g. the Rybbit telemetry key). So we replicate the same .env resolution
// here and inject the keys (plus the BUILD_INJECT_KEYS list esbuild reads).
fun loadBuildEnv(baseDir: File): Map<String, String> {
    // build.sh exports BUILD_ENV (dist→production, run-ide→staging, else
    // development) and it is inherited here. Plugin artifacts default to
    // production when gradle runs standalone (the plain .env is the fallback).
    val buildEnv = System.getenv("BUILD_ENV")?.takeIf { it.isNotBlank() } ?: "production"
    val result = LinkedHashMap<String, String>()
    // Environment-specific file first, then plain .env fallback (first wins).
    listOf(File(baseDir, ".env.$buildEnv"), File(baseDir, ".env")).forEach { file ->
        if (!file.isFile) return@forEach
        file.readLines().forEach line@{ raw ->
            var line = raw.trimStart()
            if (line.startsWith("export ")) line = line.removePrefix("export ")
            if (line.isBlank() || line.startsWith("#")) return@line
            val eq = line.indexOf('=')
            if (eq < 0) return@line
            val key = line.substring(0, eq).trimEnd()
            // Build-time injection is opt-in via a leading underscore (mirrors
            // scripts/build.sh). Only `_FOO` keys are baked into the bundle;
            // plain keys stay runtime-only.
            if (!key.startsWith("_")) return@line
            var value = line.substring(eq + 1)
            // Strip one layer of surrounding single or double quotes.
            if (value.length >= 2 &&
                ((value.startsWith("\"") && value.endsWith("\"")) ||
                    (value.startsWith("'") && value.endsWith("'")))) {
                value = value.substring(1, value.length - 1)
            }
            result.putIfAbsent(key, value)
        }
    }
    return result
}

repositories {
    mavenCentral()
    intellijPlatform {
        defaultRepositories()
        // EAP / nightly builds (262.* and beyond) live in the snapshots repo, not
        // the release repo defaultRepositories() configures. Without this the
        // verifyPlugin task can't resolve EAP IDE artifacts. Needed for #50.
        snapshots()
    }
}

dependencies {
    intellijPlatform {
        val platformVersion = providers.gradleProperty("platformVersion").getOrElse("2023.1")
        // PLATFORM_TYPE switches the sandbox IDE for runIde. Defaults to IntelliJ
        // IDEA Community; set PLATFORM_TYPE=RD to launch a Rider sandbox instead
        // (used to manually reproduce Marketplace review #140014 / #50).
        val platformType = providers.environmentVariable("PLATFORM_TYPE").getOrElse("IC")

        when (platformType) {
            "RD" -> create("RD", platformVersion, useInstaller = false)
            // IU with useInstaller=false resolves EAP/snapshot coordinates
            // (e.g. 262.6653.22-EAP-SNAPSHOT) from the snapshots repo, reusing
            // the artifact the Plugin Verifier already cached — no re-download.
            // RUN_IDE_INSTALLER=true fetches the real distribution instead of the
            // Maven snapshot. The snapshot the Verifier caches ships `app-backend.jar`
            // without `app-client.jar`, so it has no JCEF/UI classes and cannot
            // compile or launch a sandbox — fine for binary checks, useless for runIde.
            "IU" -> create(
                "IU",
                platformVersion,
                useInstaller = providers.environmentVariable("RUN_IDE_INSTALLER")
                    .map { it == "true" }.getOrElse(false),
            )
            else -> intellijIdeaCommunity(platformVersion)
        }
        // `useInstaller = false` resolves the archive the Plugin Verifier caches,
        // and that archive ships without a bundled JBR. JCEF (`org.cef.*`) lives
        // inside the JBR, so without this the Kotlin compile of
        // WebViewKeyboardHandler fails on an unresolved `CefBrowser` and runIde
        // never starts on an EAP build. Pulling the runtime separately restores
        // both. Harmless for installer-based IDEs, which already bundle one.
        jetbrainsRuntime()
        bundledPlugin("org.jetbrains.plugins.terminal")
        // 2026.2 moved JCEF out of the platform core into a bundled plugin:
        // `com.intellij.ui.jcef.*` and `org.cef.*` now live under
        // plugins/jcef-plugin/lib/modules/ instead of lib/app-client.jar. Without
        // this the whole webview layer (ClaudeCodeBrowserService, ClaudeCodePanel,
        // WebViewKeyboardHandler) fails to compile against 262.* with 132
        // unresolved references.
        //
        // Declared only for 262+: on older platforms no such plugin exists and
        // asking for it fails resolution outright ("Could not find bundled plugin
        // with ID"), which would break the default 2023.1 build.
        // platformVersion comes in two shapes: a marketing version ("2024.2",
        // "2026.2") or a build number ("262.9437.22"). Normalise both to the
        // branch number the IDE actually uses — 2026.2 → 262 — so the comparison
        // means the same thing either way.
        val platformBranch = platformVersion.substringBefore('.').toIntOrNull()?.let { head ->
            if (head >= 2000) {
                val minor = platformVersion.substringAfter('.', "").substringBefore('.')
                minor.toIntOrNull()?.let { (head % 100) * 10 + it }
            } else {
                head
            }
        }
        if (platformBranch != null && platformBranch >= 262) {
            bundledPlugin("com.intellij.modules.jcef")
        }
    }

    implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.5.0")
    // Use the IDE coroutine runtime, matching the oldest supported platform.
    compileOnly("org.jetbrains.kotlinx:kotlinx-coroutines-core:1.6.4")
    testImplementation("org.jetbrains.kotlinx:kotlinx-coroutines-core:1.6.4")

    testImplementation("org.junit.jupiter:junit-jupiter:5.10.2")
    testRuntimeOnly("org.junit.platform:junit-platform-launcher")
}

kotlin {
    jvmToolchain(17)
    // Kotlin 2.2+ changed default-method ABI: implementing classes get bridge methods
    // that Plugin Verifier flags as "overrides of deprecated/internal API" even when
    // the source has no override. Compile interface default methods as standard JVM
    // default methods instead, so implementing classes do not carry the bridge bytecode.
    // (v0.16.0 with Kotlin 2.1.0 had zero warnings on every IDE; this restores that.)
    compilerOptions {
        apiVersion = org.jetbrains.kotlin.gradle.dsl.KotlinVersion.KOTLIN_1_8
        languageVersion = org.jetbrains.kotlin.gradle.dsl.KotlinVersion.KOTLIN_1_8
        freeCompilerArgs.add("-Xjvm-default=all")
    }
}

kover {
    reports {
        total {
            xml { onCheck = false }
            html { onCheck = false }
        }
    }
}

intellijPlatform {
    pluginConfiguration {
        id = "com.birkankader.claude-code-for-acme"
        // Keep the plugin listing and application display name consistent.
        name = "AI Bridge"
        version = project.version.toString()
        description = providers.provider {
            // Convert the marketplace-only introduction (the English original) to HTML as-is.
            // Translations sit in the same folder (docs/marketplaces/jetbrains/<lang>.md) and are
            // reached from the language links at the top of the body through absolute GitHub URLs.
            val markdown = file("docs/marketplaces/jetbrains/en.md").readText()

            // Markdown -> HTML conversion
            val parser = org.commonmark.parser.Parser.builder().build()
            val renderer = org.commonmark.renderer.html.HtmlRenderer.builder().build()
            val document = parser.parse(markdown)
            renderer.render(document)
        }.get()
        vendor {
            name = "Birkan Kader"
        }
        ideaVersion {
            sinceBuild = "231"
            // Open-ended until-build: forward-compatible with all future IntelliJ
            // Platform releases. Verified internal-API-clean against IDEA 2026.2 EAP
            // and Rider 2026.2 EAP via the verifyPlugin matrix below (#50, #53).
            untilBuild = provider { null }
        }
        changeNotes = """
            <h3>0.39 - AI Bridge (2026-10-09)</h3>
            <ul>
                <li>Text in past messages can be selected again: a press in the conversation no longer moves focus to the message box, and right-clicking or copying a selection no longer makes the view jump.</li>
                <li>Right-click opens the plugin's own menu instead of the browser's (Back, Reload, View Source): copy or quote a selection into your reply, copy a code block or a whole message, and cut, copy, paste or select all in the message box. Shift+right-click still opens the browser menu.</li>
                <li>Simpler message box toolbar: one Commands button opens commands and settings (typing / still works) and keeps your draft; the quick requests moved into it; the mode button shows it opens a list; minimize sits on the box's edge; context usage is always shown and no longer compacts on click (use /compact).</li>
                <li>The command panel follows the UI language.</li>
            </ul>
            <h3>0.38 - AI Bridge (2026-10-08)</h3>
            <ul>
                <li>Auto-resume on limit is on again for installs that started on version 0.3 or earlier, where the old default had stored it as off. If you turn it off afterwards, it stays off.</li>
            </ul>
            <h3>0.37 - AI Bridge (2026-10-08)</h3>
            <ul>
                <li>Your messages stand apart from the replies: they take a tint of your color (the theme accent by default), the "You" label matches it, and each new turn starts with a thin line.</li>
                <li>Message dots: a column of dots at the edge of the chat, one per message you sent. Click a dot to jump to that message; the dot of the message you are reading is highlighted.</li>
                <li>Settings → Appearance: choose the color of your messages and of the dots, or turn the dots off.</li>
            </ul>
            <h3>0.36 - AI Bridge (2026-10-05)</h3>
            <ul>
                <li>The plugin is now called AI Bridge and has a new logo. Its ID, settings and conversations are unchanged, so it updates in place.</li>
                <li>Windows: new chats start faster because the process guard is compiled once and reused instead of being rebuilt for every chat.</li>
            </ul>
            <h3>0.35 - Claude Code Workspace (2026-10-05)</h3>
            <ul>
                <li>The plugin is now called Claude Code Workspace. Its ID, settings and conversations are unchanged, so it updates in place.</li>
                <li>Dropped connections ("The socket connection was closed unexpectedly", reset or stalled streams) and temporary server errors are retried automatically with growing delays, and the reply continues where it stopped.</li>
                <li>A retry shows as one compact line with a countdown instead of an error message; the provider's full text is one click away.</li>
                <li>When retries run out, a small banner confirms the conversation is kept and continues it on request.</li>
                <li>A blinking "Thinking" indicator with the elapsed time replaces the random status words.</li>
                <li>Claude starts in the background while you type, so the first message of a chat no longer waits for the CLI to launch.</li>
                <li>The message box stays usable after errors; error banners have clear titles and can be dismissed.</li>
                <li>Code review fixes: Escape closes menus without stopping the task, a rejected message keeps its text and attachments, permission and plan questions stay with their chat until answered, older chats open directly, delete and rename use the right project, failed settings saves are reported, the Stop button stays visible while typing and the mode menu fits narrow panels.</li>
            </ul>
            <h3>0.34 - Claude Code for Acme (2026-09-24)</h3>
            <ul><li>Support IntelliJ IDEA 2023.1 and newer with Java 17 compatible plugin classes.</li></ul>
            <h3>0.33 - Claude Code for Acme (2026-09-17)</h3>
            <ul>
                <li>Queue multiple messages while a task is running and keep the active task uninterrupted.</li>
                <li>Reorder queued messages or merge selected messages with their attachments.</li>
                <li>Review the compact queue above the composer and restore it when reopening a chat.</li>
            </ul>
            <h3>0.31 - Claude Code for Acme (2026-09-15)</h3>
            <ul>
                <li>Auto-resume on usage limit is enabled by default for new or unset preferences.</li>
                <li>Saved global, project and session choices remain unchanged, including explicit opt-outs.</li>
                <li>Automatic resume waits for the initial settings load before acting on its default.</li>
            </ul>
            <h3>0.3 - Claude Code for Acme (2026-09-14)</h3>
            <ul>
                <li>Plugin updates are available through the custom repository at https://birkankader.com/plugins/acme/updatePlugins.xml.</li>
                <li>Add the repository once in IDE plugin settings to receive future updates without manually installing ZIP files.</li>
                <li>Each release includes a matching source archive and SHA-256 checksums.</li>
            </ul>
            <h3>0.2 - Claude Code for Acme (2026-09-11)</h3>
            <ul>
                <li>Automatic recovery from API errors and model-aware context budgets with compact and continue.</li>
                <li>New messages preserve the active task; only the latest pending message is sent after it finishes.</li>
                <li>Session settings use a JSON file to preserve valid settings through Windows CLI launchers.</li>
            </ul>
            <h3>0.1 - Claude Code for Acme (2026-09-09)</h3>
            <p>Developer and publisher: Birkan Kader.</p>
            <ul>
                <li>Chat tabs with a permanent new-tab button and Turkish interface.</li>
                <li>Low resource mode, task controls and local resource metrics.</li>
                <li>Conversation search, bookmarks, decision notes and task templates.</li>
                <li>Context preview, scheduled messages and automatic resume.</li>
                <li>Model-specific reasoning effort, applied reliably on the next message.</li>
                <li>Correct context usage percentages and draft estimates that distinguish file references from later file reads.</li>
                <li>Rapid prompts share one new conversation; failed sends preserve editor context on retry and report CLI write failures.</li>
                <li>Closed tabs retain process ownership until exit; Windows cleanup uses at most two asynchronous commands.</li>
                <li>IDE exit requests backend cleanup over RPC; disposed processes and WebView connections cannot restart.</li>
                <li>Helper CLI commands participate in shutdown; cancelled MCP probes retain their slots until bounded process cleanup finishes.</li>
                <li>Session switching and reconnects restore history; disconnected sends show errors without simulated responses.</li>
                <li>Project-owned selection delivery and background retry avoid duplicate work and blocking cleanup on the UI thread.</li>
                <li>Incremental CLI output decoding preserves split UTF-8 characters and avoids repeatedly scanning long incomplete lines.</li>
                <li>Chat titles refresh tab presentation without VFS rename events, preserving Java inspection settings.</li>
                <li>Moved tabs transfer native callbacks to their current panel; closed panels discard queued notifications on the UI thread.</li>
                <li>MCP discovery runs only when its panel opens, with two concurrent detail probes at most.</li>
                <li>Bounded IntelliJ repaint scheduling and stream diagnostics; duplicate session starts and Bash hook recursion guarded.</li>
                <li>Fewer duplicate CLI initialization processes, non-blocking Windows metadata cleanup and startup timings.</li>
                <li>Auto-resume toggle works before the first message; pending resumes survive failed sends and reconnects.</li>
            </ul>
        """.trimIndent()
    }
    publishing {
        token = providers.environmentVariable("PUBLISH_TOKEN")
    }
    pluginVerification {
        ides {
            // Verify the exact minimum and each 2023 release line.
            ide("IC", "2023.1")
            ide("IC", "2023.2")
            ide("IC", "2023.3")
            ide("IC", "2024.2.6")
            ide("IU", "2026.1")
            // 2026.2 EAP coverage — driving #50 (Allow IDE EAP versions). Forward-compat
            // needs to hold before we drop untilBuild. IU EAP is published with the
            // build-number-based "<build>-EAP-SNAPSHOT" suffix.
            ide("IU", "262.8117.19-EAP-SNAPSHOT", false)
        }
    }
}

tasks {
    wrapper {
        gradleVersion = "8.13"
    }

    test {
        useJUnitPlatform()
        // The 2023 JCEF keyboard event constructor is package-private.
        jvmArgs("--add-opens=jcef/org.cef.handler=ALL-UNNAMED")
    }

    // Enable dev mode for runIde (uses Vite dev server if available)
    // Can be disabled via: ACME_DEV_MODE=false ./gradlew runIde
    // Simulate JCEF-unavailable runtime via: ACME_SIMULATE_NO_JCEF=true ./gradlew runIde
    named<org.jetbrains.intellij.platform.gradle.tasks.RunIdeTask>("runIde") {
        jvmArgumentProviders += CommandLineArgumentProvider {
            listOf(
                "-Dacme.dev.mode=${System.getenv("ACME_DEV_MODE") ?: "true"}",
                "-Dacme.simulate.no.jcef=${System.getenv("ACME_SIMULATE_NO_JCEF") ?: "false"}",
                // Pin the project root so NodeProcessManager.findPluginProjectRoot() can
                // resolve webview/dist directly instead of falling back to the JAR-extracted
                // temp directory (which serves stale assets after a wv-build).
                "-Dacme.project.root=${projectDir.absolutePath}",
                // Disable IDE's dynamic plugin reload in the sandbox. Every runIde
                // re-runs prepareSandbox which bumps plugin jar mtimes; the IDE then
                // tries to unload+reload the plugin mid-session and silently fails
                // ("Failed to unload modified plugins" notification → plugin disappears
                // from the sidebar). The plugin already loaded fresh at boot, so the
                // mid-session reload is pure cost.
                "-Didea.auto.reload.plugins=false"
            )
        }
    }

    // Node.js build integration task

    // Sync the package.json version to pluginVersion
    register("syncVersions") {
        description = "Sync package.json versions with pluginVersion from gradle.properties"
        val pluginVer = providers.gradleProperty("pluginVersion").get()
        doLast {
            val versionPattern = Regex(""""version"\s*:\s*"[^"]+"""")
            val replacement = """"version": "$pluginVer""""
            listOf(file("webview/package.json"), file("backend/package.json")).forEach { pkgFile ->
                val original = pkgFile.readText()
                val updated = versionPattern.replaceFirst(original, replacement)
                if (original != updated) {
                    pkgFile.writeText(updated)
                    println("[syncVersions] Updated ${pkgFile.path} version → $pluginVer")
                } else {
                    println("[syncVersions] ${pkgFile.path} already at $pluginVer")
                }
            }
        }
    }

    register<Exec>("pnpmInstallWebview") {
        description = "Install webview npm dependencies via pnpm"
        dependsOn("syncVersions")
        workingDir = file("webview")
        // CI=true lets pnpm recreate node_modules non-interactively when the
        // resolved pnpm version differs from how the modules were last installed
        // (the pinned packageManager field forces a specific version). Without
        // it, the install aborts under Gradle with ERR_PNPM_ABORTED_REMOVE_MODULES_DIR_NO_TTY.
        environment("CI", "true")
        commandLine("pnpm", "install", "--frozen-lockfile")
        inputs.files(file("webview/package.json"), file("webview/pnpm-lock.yaml"))
        outputs.dir(file("webview/node_modules"))
    }

    register<Exec>("pnpmInstallBackend") {
        description = "Install backend npm dependencies via pnpm"
        dependsOn("syncVersions")
        workingDir = file("backend")
        environment("CI", "true")
        commandLine("pnpm", "install")
        inputs.files(fileTree("backend").include("package.json"))
        outputs.dir(file("backend/node_modules"))
    }

    register<Exec>("buildWebviewFrontend") {
        description = "Build the WebView frontend (Vite)"
        dependsOn("pnpmInstallWebview")
        workingDir = file("webview")
        commandLine("pnpm", "run", "build")
        inputs.dir(file("webview/src"))
        inputs.files(file("webview/package.json"), file("webview/vite.config.ts"))
        outputs.dir(file("webview/dist"))
    }

    named("buildWebviewFrontend") {
        val pluginVer = providers.gradleProperty("pluginVersion").get()
        doLast {
            val buildVersionFile = file("webview/dist/.build-version")
            buildVersionFile.parentFile.mkdirs()
            buildVersionFile.writeText(pluginVer)
            println("[buildWebviewFrontend] Wrote webview/dist/.build-version → $pluginVer")
        }
    }

    register<Exec>("buildNodeBackend") {
        description = "Build the Node.js backend bundle (esbuild)"
        dependsOn("pnpmInstallBackend")
        workingDir = file("backend")
        // Inject root-.env secrets so esbuild bakes them into the bundle even when
        // gradle (not scripts/build.sh) is the entry point. Without this the
        // marketplace plugin zip's backend.mjs ships empty secrets. See loadBuildEnv.
        val injectedEnv = loadBuildEnv(rootDir)
        injectedEnv.forEach { (k, v) -> environment(k, v) }
        environment("BUILD_INJECT_KEYS", injectedEnv.keys.joinToString(" "))
        commandLine("pnpm", "run", "build")
        inputs.dir(file("backend/src"))
        inputs.files(file("backend/esbuild.mjs"), file("backend/package.json"))
        // A .env change must invalidate the bundle, otherwise a key change is
        // silently skipped as up-to-date. BUILD_ENV selects which file is read.
        inputs.property("buildEnv", System.getenv("BUILD_ENV") ?: "production")
        inputs.files(
            files(".env", ".env.production", ".env.staging", ".env.development")
                .filter { it.isFile }
        )
        outputs.file(file("backend/dist/backend.mjs"))
    }

    named("buildNodeBackend") {
        val pluginVer = providers.gradleProperty("pluginVersion").get()
        doLast {
            val buildVersionFile = file("backend/dist/.build-version")
            buildVersionFile.parentFile.mkdirs()
            buildVersionFile.writeText(pluginVer)
            println("[buildNodeBackend] Wrote backend/dist/.build-version → $pluginVer")
        }
    }

    register("verifyBuildVersions") {
        description = "Verify that webview and backend dist artifacts match pluginVersion"
        dependsOn("syncWebviewResources")
        val pluginVer = providers.gradleProperty("pluginVersion").get()
        doLast {
            val artifacts = mapOf(
                "webview/dist/.build-version" to file("webview/dist/.build-version"),
                "backend/dist/.build-version" to file("backend/dist/.build-version")
            )
            val mismatches = mutableListOf<String>()
            artifacts.forEach { (label, versionFile) ->
                if (!versionFile.exists()) {
                    mismatches += "$label: file missing (the build may not have run)"
                } else {
                    val actual = versionFile.readText().trim()
                    if (actual != pluginVer) {
                        mismatches += "$label: expected=$pluginVer, actual=$actual"
                    }
                }
            }
            if (mismatches.isNotEmpty()) {
                throw GradleException(
                    """
                    [verifyBuildVersions] Version mismatch detected:
                    ${mismatches.joinToString("\n    ")}

                    Rebuild after clear-cache:
                      ./gradlew clean && ./gradlew build
                    """.trimIndent()
                )
            }
            println("[verifyBuildVersions] All artifact versions match: $pluginVer")
        }
    }

    register("syncWebviewResources") {
        description = "Sync built webview/backend artifacts into src/main/resources"
        dependsOn("buildWebviewFrontend", "buildNodeBackend")
        inputs.dir(file("webview/dist"))
        inputs.file(file("backend/dist/backend.mjs"))
        inputs.file(file("backend/dist/win-job-wrapper.ps1"))
        inputs.file(file("backend/dist/win-bash-env.sh"))
        inputs.file(file("backend/dist/agent-tools.mjs"))
        outputs.dir(file("src/main/resources/webview"))
        outputs.file(file("src/main/resources/backend/backend.mjs"))
        outputs.file(file("src/main/resources/backend/win-job-wrapper.ps1"))
        outputs.file(file("src/main/resources/backend/win-bash-env.sh"))
        outputs.file(file("src/main/resources/backend/agent-tools.mjs"))
        doLast {
            // Sync WebView static files (delete the existing directory before copying, so no stale files remain)
            file("src/main/resources/webview").deleteRecursively()
            copy {
                from(file("webview/dist"))
                into(file("src/main/resources/webview"))
            }
            // Copy the Node.js backend bundles (+ agent tools, win32 Job Object wrapper / BASH_ENV assets)
            file("src/main/resources/backend").mkdirs()
            copy {
                from(file("backend/dist/backend.mjs"))
                from(file("backend/dist/win-job-wrapper.ps1"))
                from(file("backend/dist/win-bash-env.sh"))
                from(file("backend/dist/agent-tools.mjs"))
                into(file("src/main/resources/backend"))
            }
        }
    }

    named<ProcessResources>("processResources") {
        dependsOn("verifyBuildVersions")
        from(rootProject.files("LICENSE", "COMMUNITY_NOTICE.md")) {
            into("META-INF")
        }
        // Inject pluginVersion into plugin-info.properties so the runtime can read it
        // without touching internal PluginManager APIs (which were marked
        // @ApiStatus.Internal in IntelliJ 2026.2). See NodeBackendService.getPluginVersion().
        val pluginVer = providers.gradleProperty("pluginVersion").get()
        inputs.property("pluginVersion", pluginVer)
        // Local builds may keep their public version. Key extracted runtime
        // resources by their contents so reinstalling 0.1 cannot serve an older
        // backend/WebView. Hash at build time, never on the IDE's UI thread.
        val bundleRevision = providers.provider {
            val digest = MessageDigest.getInstance("SHA-256")
            val resources = listOf("webview", "backend").flatMap { prefix ->
                val directory = file("src/main/resources/$prefix")
                fileTree(directory).files.map { resource ->
                    "$prefix/${resource.relativeTo(directory).invariantSeparatorsPath}" to resource
                }
            }.sortedBy { it.first }
            check(resources.any { it.first == "backend/backend.mjs" }) { "Backend bundle missing" }
            check(resources.any { it.first == "webview/index.html" }) { "WebView bundle missing" }
            resources.forEach { (name, resource) ->
                digest.update("$name\u0000${resource.length()}\u0000".toByteArray(Charsets.UTF_8))
                resource.inputStream().use { input ->
                    val buffer = ByteArray(8192)
                    var count = input.read(buffer)
                    while (count != -1) {
                        digest.update(buffer, 0, count)
                        count = input.read(buffer)
                    }
                }
            }
            digest.digest().joinToString("") { "%02x".format(it) }
        }
        inputs.property("bundleRevision", bundleRevision)
        filesMatching("plugin-info.properties") {
            expand("version" to pluginVer, "bundleRevision" to bundleRevision.get())
        }
    }
}
