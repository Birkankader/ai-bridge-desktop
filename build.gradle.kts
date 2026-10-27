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

// Exec starts a program without a shell, so on Windows it finds only pnpm.exe.
// npm, corepack and the pnpm installer put pnpm.cmd there instead.
val pnpm = if (System.getProperty("os.name").startsWith("Windows")) "pnpm.cmd" else "pnpm"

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
        id = "com.birkankader.ai-bridge"
        // Keep the plugin listing and application display name consistent.
        name = "AI Bridge"
        version = project.version.toString()
        description = providers.provider {
            // Convert the marketplace-only introduction (the English original) to HTML as-is.
            // The Turkish translation (docs/marketplaces/jetbrains/tr.md) is linked from the README, not from this body.
            val markdown = file("docs/marketplaces/jetbrains/en.md").readText()

            // Markdown -> HTML conversion
            val parser = org.commonmark.parser.Parser.builder().build()
            val renderer = org.commonmark.renderer.html.HtmlRenderer.builder().build()
            val document = parser.parse(markdown)
            renderer.render(document)
        }.get()
        vendor {
            name = "Birkan Kader"
            url = "https://birkankader.com"
        }
        ideaVersion {
            sinceBuild = "231"
            // Open-ended until-build: forward-compatible with all future IntelliJ
            // Platform releases. Verified internal-API-clean against IDEA 2026.2 EAP
            // and Rider 2026.2 EAP via the verifyPlugin matrix below (#50, #53).
            untilBuild = provider { null }
        }
        changeNotes = """
            <h3>0.13 (2026-10-27)</h3>
            <ul>
                <li>Images through /v1/chat/completions: a new setting on the Model page for gateways whose /v1/messages cannot read images. For the models you list (* matches anything; GLM-5.3-Flash and GLM-5.3-Flash-Low are listed by default), a message with an image goes to the gateway's /v1/chat/completions instead, through a local proxy on 127.0.0.1 that translates the request and the answer, tool calls included. Text-only requests and other models reach the gateway as before.</li>
                <li>Settings: ten pages named after what they change (Model, Chat, Permissions, Editor, Appearance, MCP servers, Notifications, Claude Code, Advanced, About), with nothing folded away. Search finds every setting by its label, description, page or setting key, in your language and in English. Rows are more compact, and a narrow panel shows the categories as a strip above the page.</li>
                <li>Header: the more (⋮) menu lets you dock its items beside it again. Settings, Background tasks, Scheduled messages, Resources &amp; tasks and MCP Servers can each be docked, undocked and reordered.</li>
                <li>Removed: account pools and the automatic switch to another account, the remote tunnel, the voice setting, and the Debug Mode and Log Level switches, which nothing read. Values they stored stay in settings.js. Saved accounts still work through the ai-bridge account command, and signing in stays claude auth login in a terminal.</li>
                <li>Settings: saving no longer drops settings.js keys this version does not know; they are written back as they were.</li>
                <li>Faster start: a new chat makes fewer requests, and the GUI no longer runs claude auth status at startup and on every window focus. A login, logout or account switch in the CLI is noticed from its config file and refreshes the model and command lists.</li>
                <li>Windows: the backend no longer starts WSL at launch when ~/.nvm/nvm.sh exists.</li>
                <li>Fixes: dropdowns in Settings open again; since 0.11 their list was drawn behind the Settings window. The right-click menu in Settings shows in front of it too, and Escape closes only that menu.</li>
            </ul>
            <h3>0.12 (2026-10-25)</h3>
            <ul>
                <li>MCP: sign in to a server and sign out of it from the MCP panel. AI Bridge runs the same claude mcp login and claude mcp logout commands you would run in a terminal, shows the authorization link and takes the redirect URL you paste back. Without a terminal session it shows the command to run instead. After Clear authentication the server shows as signed out and offers sign-in again.</li>
                <li>MCP: a server that needs an OAuth sign-in no longer reports "Couldn't load tools". Its tools come from a connected chat in the same project; without one, the panel explains that the sign-in belongs to the Claude CLI. Server names that contain ": " are no longer cut short.</li>
                <li>Windows: MCP server names and JSON that contain &amp;, |, ^, quotes or spaces now reach Claude Code unchanged. cmd.exe used to read them as part of the command line, which could run them as commands, and names with spaces, such as claude.ai connectors, failed.</li>
                <li>Settings: a global settings file that cannot be read is no longer replaced with defaults. A banner shows its path and the reason until it reads again, and saving waits so the file stays as you wrote it.</li>
                <li>Connection: after a dropped connection the chat retries with growing pauses of up to 15 seconds, counts down to the next attempt and offers Retry now. It tries at once when the network comes back or the tab becomes visible. A request the backend cannot handle now fails at once instead of waiting for a timeout.</li>
                <li>Errors from your own actions now say what failed, in your language: remote access, pairing, a session that did not load, a model switch, and an answer to a question that could not be sent (the question comes back). After a failed page update the panel reloads itself at most once every five minutes instead of in a loop.</li>
                <li>Translations: Russian, Persian and Arabic use the right plural forms for counts, activity and scheduled-message times have real plural forms in every language, and texts that showed as raw keys or in English are translated.</li>
                <li>Fixes: a tool card could keep an earlier part of the tool's input while the reply streamed. A form with several questions could be sent from its last tab while earlier questions were unanswered. An image attachment error used the language the panel started in. A diff review the CLI did not receive stays open. On Linux the folder picker uses kdialog when zenity is missing. The WSL hint names the ai-bridge command.</li>
            </ul>
            <h3>0.11 (2026-10-24)</h3>
            <ul>
                <li>Long conversations stream and scroll with far less work: a streamed reply no longer re-processes the whole history, unchanged messages are not redrawn, and the panel repaints less often. Following a streaming reply now jumps to the bottom instead of smooth-scrolling.</li>
                <li>Faster start: the chat page connects to the backend over 127.0.0.1, the first download is about a quarter smaller, and Settings, the session panel, the diff review and translations load when they are first needed. When the IDE restores several chat tabs, only the active one starts a browser.</li>
                <li>The loading and startup-error screens now use your interface language. A startup error shows one cause and the action that fits it; the raw output is under Details, with a Copy button.</li>
                <li>Lower memory over time: Claude Code processes left idle are stopped after a while (two stay warm) and pick up the same conversation on your next message. The history cache has a size budget, a slow view no longer makes the backend buffer without limit, and background task output sends only the new text.</li>
                <li>Windows: the resources panel now shows CPU and memory for the Claude Code processes.</li>
                <li>A status line under the chat says what is happening (sending, in progress, queued, waiting for your approval, retrying, background work still running) and offers Stop this response or Stop background tasks. A provider retry that lasts more than a few seconds shows the attempt and the time to the next try, and the connection banner shows how long the connection has been down.</li>
                <li>Settings: changes show Saving, Saved or Couldn't save with a Retry, and typing is no longer lost to a slow save. New: a settings search (try "RAM", "Enter" or "diff") and a Comfortable density with larger click targets.</li>
                <li>The empty chat offers three drafts to start from: explain the project, review selected code, plan a change. They go into the message box for you to edit; nothing is sent.</li>
                <li>Fixes: Enter on a focused button in the approval panel no longer picks the highlighted option. A tool card that fails to display now shows the tool, its status and its raw result instead of disappearing. Dialogs close one at a time with Escape and return focus to where you were.</li>
            </ul>
            <h3>0.10 (2026-10-20)</h3>
            <ul>
                <li>Claude Code: a reply that runs past the output token limit ("Claude's response exceeded the 8192 output token maximum") no longer stops the chat. AI Bridge compacts the conversation once and asks Claude to continue in smaller steps, up to three times per message. If the reply still does not fit, the chat says so and keeps the conversation.</li>
                <li>With a custom ANTHROPIC_BASE_URL gateway, a CLAUDE_CODE_MAX_OUTPUT_TOKENS value you set yourself is now used as it is. AI Bridge used to lower it to 8192 (or to a tenth of the context window), which caused the error above. Without a value of your own, gateways still start at 8192.</li>
            </ul>
            <h3>0.9 (2026-10-19)</h3>
            <ul>
                <li>DeepSeek Harness and OpenCode: a rate limit, a dropped connection or a server error at the model provider no longer stops the chat. AI Bridge now recovers from it as it does for Claude Code: it waits, asks the agent to continue where it stopped, and shows one "retrying" line instead of the error. A missing balance, a used-up quota or a refused API key still stops the chat with the provider's message.</li>
                <li>DeepSeek Harness: once a conversation filled three quarters of the context window, AI Bridge sent /compact, which DeepSeek Harness does not offer to other apps. The model got it as an ordinary message and the chat ended with "Automatic compaction did not complete". DeepSeek Harness compacts its context by itself, so AI Bridge now leaves that to it. OpenCode still compacts on /compact, and the next message now waits until it has finished.</li>
            </ul>
            <h3>0.8 (2026-10-19)</h3>
            <ul>
                <li>DeepSeek Harness: read, grep, glob, edit, write, bash, PowerShell and web fetch calls show their usual cards (the file that was read, the matches, the diff, the command) instead of a bare "unknown" header. dsh reports every tool with the same generic kind, so AI Bridge now goes by the tool's name. The tools worked before too; only the card was missing. Chats recorded before 0.8 keep the old cards.</li>
            </ul>
            <h3>0.7 (2026-10-17)</h3>
            <ul>
                <li>New setting: Web page and shader tools (Settings → General, experimental, off by default). The agent can open a web page, a local file or your dev server in the Chrome or Edge already on your computer, headless, and gets its layout as text: the elements with their positions and styles, neighbours that are almost but not quite aligned with the styles that differ, text that is cut off, boxes that stick out of their parent, and the console's errors and warnings. It can also click, type, run a script on the page and take screenshots.</li>
                <li>A shader tool draws a GLSL fragment shader (a Shadertoy mainImage, GLSL ES 3.00 or 1.00) on the CPU, so no GPU is needed, and reports compile errors with their lines, the output's value ranges, NaN and values outside 0–1, and the colors at chosen points. A shader that never finishes is stopped after 20 seconds.</li>
                <li>For models that can't see images, screenshots and shader output come as the same text description as attached images.</li>
                <li>Nothing is downloaded: the browser runs with a throwaway profile, which is removed afterwards.</li>
                <li>Computer use on Windows: a window layout tool reads a desktop app's window as text, without a screenshot: each control with its type, name, state and position, neighbours that are almost but not quite aligned, controls that are cut off by their container, and controls that overlap. It reads WPF, WinForms, Win32 and other apps through UI Automation, and Swing apps through the Java Access Bridge (if it is off, run jabswitch -enable once). macOS and Linux are not supported yet.</li>
            </ul>
            <h3>0.6 (2026-10-17)</h3>
            <ul>
                <li>New setting: Models that can't see images (Settings → General). For a model listed there, such as glm-* or *, an attached image goes as a text description instead: the text on it, the layout of its shapes with their positions, shapes that are almost but not quite aligned, and its colors. A model without image support used to fail on the image, and every message after it failed too because the image stayed in the conversation.</li>
                <li>The text is read with the OCR built into the operating system (Windows OCR, Vision on macOS, tesseract on Linux). Nothing is sent anywhere and no GPU is needed. On Windows, install the OCR language pack of your language for its letters to be read right.</li>
                <li>The chat shows each description under the message, so you can see what the model got.</li>
                <li>Computer use: for these models the screenshot tool answers with the same description of the screen, read from the screen's full resolution.</li>
            </ul>
            <h3>0.5 (2026-10-16)</h3>
            <ul>
                <li>Send now on a queued message no longer waits for a long thinking block. While the model is thinking or writing, its reply is interrupted and your message runs at once. A running tool finishes first, and the message goes in as it returns.</li>
                <li>DeepSeek Harness and OpenCode: Send now during a tool call delivers the message when that tool returns, instead of after the whole answer.</li>
            </ul>
            <h3>0.4 (2026-10-16)</h3>
            <ul>
                <li>DeepSeek Harness uses the model providers you set up in dsh (a custom model API with its own URL and models, a DeepSeek endpoint, the default model). dsh saves them in the profile you ran, such as web, and AI Bridge runs the acp profile, so chats used to start on deepseek-official and failed with "no API key for provider route deepseek-official". AI Bridge now passes those settings to dsh with --patch and starts chats on your default model. Your dsh files are not changed.</li>
            </ul>
            <h3>0.3 (2026-10-16)</h3>
            <ul>
                <li>DeepSeek Harness from a source checkout (Location set to the deepseek-harness folder) now starts in your project the same way pnpm dsh does in the checkout, without building it first. Before, it stopped with exit code 1 because its packages were looked up as built files.</li>
                <li>When a harness stops, the chat shows the error it printed instead of only the last lines of its stack trace.</li>
            </ul>
            <h3>0.2 (2026-10-16)</h3>
            <ul>
                <li>Commits the agent makes no longer get a Co-Authored-By trailer. If your own Claude settings set attribution or includeCoAuthoredBy, that choice still applies.</li>
                <li>Settings, Connection lists every agent harness (Claude Code, OpenCode, DeepSeek Harness) with its status, version and location. A missing harness installs with one click, and each one takes a Location: an executable, an npm install folder or a deepseek-harness source checkout.</li>
                <li>A harness that is not on PATH is still found: AI Bridge checks its Location, then its own install, then PATH.</li>
                <li>When a harness cannot start, the chat says why (command not found, or the exit code and error output) instead of "The agent closed its output".</li>
                <li>The chat header, message author and input placeholder show the harness the chat runs on instead of always "Claude".</li>
            </ul>
            <h3>0.1 - AI Bridge (2026-10-16)</h3>
            <ul>
                <li>AI Bridge is now its own plugin (ID com.birkankader.ai-bridge) and its versions start again at 0.1. Builds up to 0.39 used a different ID and do not update to it: install AI Bridge from https://birkankader.com/plugins/ai-bridge/updatePlugins.xml, then uninstall the previous build so the two do not run side by side.</li>
                <li>On first start, settings, saved accounts, harness conversations, project settings and custom chat titles are copied from the previous build. Its own files are left untouched.</li>
                <li>New: choose OpenCode or DeepSeek Harness as the agent for new chats (Settings, Model, Agent harness). Both run through their official ACP command and are installed separately.</li>
                <li>Experimental: computer use (Settings, General), off by default. The agent gets screenshot, mouse and keyboard tools from a local MCP server; in the default mode every action asks for permission.</li>
                <li>The panel no longer looks blurry or pixelated after switching tabs, restoring a minimized window or moving it to a display with a different scale.</li>
                <li>Windows: Bash tool output uses UTF-8 in IDE installs as well, so non-ASCII characters are no longer garbled.</li>
                <li>Interface languages: Korean, Chinese and Japanese were removed; nine languages remain.</li>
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
            // The newest release line (#50: forward-compat must hold with no untilBuild).
            // This was the 2026.2 EAP build; JetBrains removes EAP snapshots once the
            // release ships, so it now checks the released 2026.2.3.
            ide("IU", "2026.2.3")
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
        // PageCoverTest checks the page's boot placeholder against the paint report,
        // so a change to the page alone has to rerun it.
        inputs.file("webview/index.html")
        // MessageTypeParityTest compares the Kotlin MessageType object with both
        // copies of the TS enum, so an edit to either has to rerun it.
        inputs.files("webview/src/shared/message-type.ts", "backend/src/shared/message-type.ts")
    }

    // Enable dev mode for runIde (uses Vite dev server if available)
    // Can be disabled via: AI_BRIDGE_DEV_MODE=false ./gradlew runIde
    // Simulate JCEF-unavailable runtime via: AI_BRIDGE_SIMULATE_NO_JCEF=true ./gradlew runIde
    named<org.jetbrains.intellij.platform.gradle.tasks.RunIdeTask>("runIde") {
        jvmArgumentProviders += CommandLineArgumentProvider {
            listOf(
                "-Daibridge.dev.mode=${System.getenv("AI_BRIDGE_DEV_MODE") ?: "true"}",
                "-Daibridge.simulate.no.jcef=${System.getenv("AI_BRIDGE_SIMULATE_NO_JCEF") ?: "false"}",
                // Pin the project root so NodeProcessManager.findPluginProjectRoot() can
                // resolve webview/dist directly instead of falling back to the JAR-extracted
                // temp directory (which serves stale assets after a wv-build).
                "-Daibridge.project.root=${projectDir.absolutePath}",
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
        commandLine(pnpm, "install", "--frozen-lockfile")
        inputs.files(file("webview/package.json"), file("webview/pnpm-lock.yaml"))
        outputs.dir(file("webview/node_modules"))
    }

    register<Exec>("pnpmInstallBackend") {
        description = "Install backend npm dependencies via pnpm"
        dependsOn("syncVersions")
        workingDir = file("backend")
        environment("CI", "true")
        commandLine(pnpm, "install")
        inputs.files(fileTree("backend").include("package.json"))
        outputs.dir(file("backend/node_modules"))
    }

    register<Exec>("buildWebviewFrontend") {
        description = "Build the WebView frontend (Vite)"
        dependsOn("pnpmInstallWebview")
        workingDir = file("webview")
        commandLine(pnpm, "run", "build")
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
        commandLine(pnpm, "run", "build")
        inputs.dir(file("backend/src"))
        inputs.files(file("backend/esbuild.mjs"), file("backend/package.json"))
        // esbuild.mjs also builds the native win32 helper (backend/native/win-job).
        inputs.dir(file("backend/native/win-job/src"))
        inputs.files(
            file("backend/native/win-job/Cargo.toml"),
            file("backend/native/win-job/Cargo.lock"),
            file("backend/native/win-job/.cargo/config.toml"),
        )
        // A .env change must invalidate the bundle, otherwise a key change is
        // silently skipped as up-to-date. BUILD_ENV selects which file is read.
        inputs.property("buildEnv", System.getenv("BUILD_ENV") ?: "production")
        inputs.files(
            files(".env", ".env.production", ".env.staging", ".env.development")
                .filter { it.isFile }
        )
        outputs.file(file("backend/dist/backend.mjs"))
        // esbuild.mjs also copies the node-pty runtime here; a wiped dist/ must rebuild it.
        outputs.dir(file("backend/dist/node_modules"))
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
        // Optional: a backend built without a Rust toolchain has no native job helper.
        inputs.files(file("backend/dist/ai-bridge-job.exe"))
        // The node-pty runtime esbuild.mjs puts beside the bundle (native addon + worker files).
        inputs.files(fileTree("backend/dist/node_modules"))
        outputs.dir(file("src/main/resources/webview"))
        outputs.file(file("src/main/resources/backend/backend.mjs"))
        outputs.file(file("src/main/resources/backend/win-job-wrapper.ps1"))
        outputs.file(file("src/main/resources/backend/win-bash-env.sh"))
        outputs.file(file("src/main/resources/backend/agent-tools.mjs"))
        outputs.files(file("src/main/resources/backend/ai-bridge-job.exe"))
        outputs.dir(file("src/main/resources/backend/node_modules"))
        doLast {
            // Sync WebView static files (delete the existing directory before copying, so no stale files remain)
            file("src/main/resources/webview").deleteRecursively()
            copy {
                from(file("webview/dist"))
                into(file("src/main/resources/webview"))
            }
            // Copy the Node.js backend bundles (+ agent tools, win32 Job Object wrapper / BASH_ENV assets,
            // and node_modules, the node-pty runtime the bundle loads lazily for MCP sign-in)
            file("src/main/resources/backend").mkdirs()
            // The job helper is copied only when this backend build produced one, so an
            // earlier build's copy must not linger beside a bundle it was not built with.
            file("src/main/resources/backend/ai-bridge-job.exe").delete()
            copy {
                from(file("backend/dist/backend.mjs"))
                from(file("backend/dist/win-job-wrapper.ps1"))
                from(file("backend/dist/win-bash-env.sh"))
                from(file("backend/dist/agent-tools.mjs"))
                from(file("backend/dist/ai-bridge-job.exe"))
                into(file("src/main/resources/backend"))
            }
            // Same delete-then-copy as the webview, so a platform package dropped from the
            // runtime does not linger in the plugin jar.
            file("src/main/resources/backend/node_modules").deleteRecursively()
            copy {
                from(file("backend/dist/node_modules"))
                into(file("src/main/resources/backend/node_modules"))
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
