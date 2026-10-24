package com.birkankader.aibridge.toolwindow

import com.birkankader.aibridge.actions.OpenClaudeCodeAction
import com.birkankader.aibridge.bridge.NodeProcessManager
import com.birkankader.aibridge.editor.ChatTabPresentation
import com.birkankader.aibridge.editor.ClaudeCodeVirtualFile
import com.birkankader.aibridge.editor.IdeSelectionDispatcher
import com.birkankader.aibridge.hosting.ToolWindowHost
import com.birkankader.aibridge.notifications.JcefRuntimeNotifier
import com.birkankader.aibridge.services.ClaudeCodeBrowserService
import com.birkankader.aibridge.services.AcceptedRange
import com.birkankader.aibridge.services.DiffService
import com.birkankader.aibridge.services.ReviewBaseReason
import com.birkankader.aibridge.services.DiffTabService
import com.birkankader.aibridge.services.EditorTabStateService
import com.birkankader.aibridge.services.NodeBackendService
import com.birkankader.aibridge.services.PortWait
import com.birkankader.aibridge.toolwindow.realization.CallbackStaging
import com.birkankader.aibridge.toolwindow.realization.LoadingPhase
import com.birkankader.aibridge.toolwindow.realization.PageCover
import com.birkankader.aibridge.toolwindow.realization.firstPaintReportScript
import com.birkankader.aibridge.toolwindow.realization.PresentationRefreshListener
import com.birkankader.aibridge.toolwindow.realization.RealizationGate
import com.birkankader.aibridge.toolwindow.realization.RepaintNudgeScheduler
import com.birkankader.aibridge.toolwindow.realization.SettledRequest
import com.birkankader.aibridge.toolwindow.realization.StartupText
import com.birkankader.aibridge.toolwindow.realization.repaintNudgeBridgeScript
import com.intellij.ide.BrowserUtil
import com.intellij.ide.dnd.DnDEvent
import com.intellij.ide.dnd.DnDManager
import com.intellij.ide.dnd.DnDTarget
import com.intellij.ide.dnd.FileCopyPasteUtil
import com.intellij.ide.dnd.TransferableWrapper
import com.intellij.openapi.Disposable
import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.fileChooser.FileChooser
import com.intellij.openapi.fileChooser.FileChooserDescriptor
import com.intellij.openapi.options.ShowSettingsUtil
import com.intellij.openapi.diagnostic.Logger
import com.intellij.openapi.editor.colors.EditorColorsManager
import com.intellij.openapi.fileEditor.FileEditorManager
import com.intellij.openapi.fileEditor.OpenFileDescriptor
import com.intellij.openapi.ide.CopyPasteManager
import com.intellij.openapi.project.DumbService
import com.intellij.openapi.project.Project
import com.intellij.openapi.project.ProjectManager
import com.intellij.openapi.util.Disposer
import com.intellij.openapi.vfs.LocalFileSystem
import com.intellij.openapi.vfs.VirtualFile
import com.intellij.psi.PsiElement
import com.intellij.ui.ColorUtil
import com.intellij.util.ui.UIUtil
import javax.swing.UIManager
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlin.coroutines.resume
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.add
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray
import org.cef.browser.CefBrowser
import org.cef.browser.CefFrame
import org.cef.handler.CefDisplayHandlerAdapter
import org.cef.handler.CefLifeSpanHandlerAdapter
import org.cef.handler.CefLoadHandler
import org.cef.handler.CefLoadHandlerAdapter
import org.cef.handler.CefRequestHandlerAdapter
import org.cef.network.CefRequest
import java.awt.BorderLayout
import java.awt.Component
import java.awt.Image
import java.awt.Point
import java.awt.datatransfer.DataFlavor
import java.awt.datatransfer.StringSelection
import java.awt.datatransfer.Transferable
import java.awt.dnd.DnDConstants
import java.awt.dnd.DropTarget
import java.awt.dnd.DropTargetAdapter
import java.awt.dnd.DropTargetDragEvent
import java.awt.dnd.DropTargetDropEvent
import java.io.File
import java.util.UUID
import javax.swing.JComponent
import javax.swing.JPanel

/**
 * JCEF browser panel that hosts the WebView UI.
 *
 * In the v4 single-backend architecture, all business logic (Claude CLI, sessions,
 * settings, file I/O) lives in the Node.js backend. This panel only:
 * - Manages the JCEF browser component (via [ClaudeCodeBrowserService] pooling)
 * - Starts [NodeProcessManager] to spawn the Node.js backend
 * - Loads `http://127.0.0.1:{port}` once the backend is ready
 * - Implements [NodeProcessManager.RpcHandler] for IDE-native operations
 *   (open file, diff viewer, new tab, settings) requested by the Node.js backend
 * - Handles cursor CSS -> Java cursor mapping
 * - Handles title changes, console logging, keyboard shortcuts, DevTools
 *
 * Browser instances are pooled by [ClaudeCodeBrowserService] so that tab
 * move/split operations preserve all WebView state (input, scroll, dialogs).
 */
class ClaudeCodePanel(
    private val project: Project,
    private val tabId: String = "default",
    private val initialPath: String? = null
) : JPanel(BorderLayout()), Disposable {

    private val logger = Logger.getInstance(ClaudeCodePanel::class.java)

    // Browser is owned by ClaudeCodeBrowserService, NOT by this panel.
    // This allows the browser to survive dispose-recreate cycles during tab move/split.
    // Returns null when JCEF is not supported (e.g. Android Studio without JCEF JBR).
    private val browserService = ClaudeCodeBrowserService.getInstance(project)
    private var holder: ClaudeCodeBrowserService.BrowserHolder? = null

    // No `browser` / `cursorQuery` / `streamingQuery` accessors here, on purpose.
    //
    // A JCEF type in the SIGNATURE of any member — even a private one — makes this
    // class impossible to instantiate on a runtime without JCEF. Constructing a
    // Component runs Component.isCoalesceEventsOverriden(), which reflects over
    // getDeclaredMethods() and resolves every signature; an absent JCEF class then
    // throws NoClassDefFoundError from inside the JPanel constructor, before the
    // isJcefAvailable() guard in init can run. Android Studio 2026.2 Canary ships
    // without the jcef module, so its class loader has no JBCefJSQuery at all and
    // opening the tool window threw (issue #321).
    //
    // Reflection ignores visibility, so `private` does not help, and writing the
    // type fully-qualified does not either — the bytecode signature is the same.
    // The JCEF objects are reached through `holder` inside method bodies instead,
    // which keeps the class loadable so the guard can run and the fallback panel
    // can be shown. `holder`'s own type is safe: a field type is resolved lazily,
    // only when the field is actually read.

    // Set by installOsrRepaintNudge while an OSR browser is alive; null otherwise
    // (windowed rendering has no ghosts to clear, and there is nothing to nudge
    // before the browser exists). Invoked from the page-driven bridge.
    @Volatile
    private var requestRepaintNudge: (() -> Unit)? = null

    // One-shot guard so re-attach (tab move/split) does NOT re-schedule realization.
    private val realizationGate = RealizationGate()

    // Acquiring a pooled holder transfers delivery to this panel. Releasing it
    // invalidates even already queued events, before the browser's grace period.
    private val titleStaging = createCallbackStaging<String>()
    private val pathStaging = createCallbackStaging<String>()
    private val streamingStaging = createCallbackStaging<Boolean>()

    @Volatile
    private var isPanelDisposed: Boolean = false

    private fun <T> createCallbackStaging() = CallbackStaging<T>(
        dispatch = { action ->
            val application = ApplicationManager.getApplication()
            if (application.isDispatchThread) action() else application.invokeLater(action)
        },
        isActive = { !isPanelDisposed && !project.isDisposed },
    )

    // Native handlers remain on the pooled holder and reach its current owner.
    var onTitleChanged: ((String) -> Unit)?
        get() = titleStaging.current()
        set(value) {
            titleStaging.stage(value)
        }

    var onPathChanged: ((String) -> Unit)?
        get() = pathStaging.current()
        set(value) {
            pathStaging.stage(value)
        }

    var onStreamingStateChanged: ((Boolean) -> Unit)?
        get() = streamingStaging.current()
        set(value) {
            streamingStaging.stage(value)
        }

    // panelId IS the tabId — one identity across Kotlin (tabId) and the backend
    // (panelId), so backend-side lastFocused routing maps straight back to a Kotlin
    // panel with no separate mapping layer. JCEF only; a browser tab mints its own
    // panelId in resolvePanelId.
    private val panelId = tabId
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val retryController = BackendRetryController(scope)

    private val backendService = NodeBackendService.getInstance()
    private val diffService: DiffService = DiffService.getInstance(project)

    // The project root keys this panel's backend (NodeBackendService is per root).
    private val backendKey: String
        get() = project.basePath ?: ""

    // One handler per panel, registered by the early start, by realization and by recovery.
    private val rpcHandler: NodeProcessManager.RpcHandler by lazy { createRpcHandler() }

    // The panel's own port wait (first load, reboot). Retry and recovery are tracked by
    // [retryController]. Read on the EDT to tell a waiting panel from a stranded one.
    @Volatile
    private var startupJob: Job? = null

    // Lets an error panel recover by itself once the backend is running again.
    private val backendStateListener: (String) -> Unit = { basePath -> onBackendStateChanged(basePath) }

    // Loading label
    private val loadingLabel = javax.swing.JLabel(loadingText(LoadingPhase.BACKEND_START)).apply {
        horizontalAlignment = javax.swing.SwingConstants.CENTER
        font = font.deriveFont(14f)
    }

    // Error panel
    private var errorPanel: JPanel? = null

    // Keeps the loading label over the browser from the first page load until the page draws.
    private val pageCover = PageCover()

    init {
        val jcef = browserService.jcefAvailability()
        if (!jcef.isUsable) {
            // JCEF unavailable (e.g. Android Studio without JCEF JBR). Fallback panel
            // shown immediately; no background realization will be scheduled.
            // The reason is passed along: an absent-classes IDE and an unsupported
            // runtime need opposite instructions (issue #321).
            add(JcefUnavailablePanel(jcef), BorderLayout.CENTER)
            logger.warn("JCEF is not usable in this runtime ($jcef) — showing fallback panel")
            JcefRuntimeNotifier.notify(project, jcef)
        } else {
            // The browser is realized in addNotify(). Until its page is on screen the
            // placeholder shows how far the start has got.
            add(loadingLabel, BorderLayout.CENTER)
            // Re-show recovery. Hiding and showing the tool window, or leaving and coming
            // back to the tab, is how users try to unstick a panel; every host (editor tab,
            // tool-window content, Sessions tool window) shows it by putting this component
            // back on screen, so one listener here covers them all.
            addHierarchyListener { event ->
                val showingChanged = event.changeFlags and java.awt.event.HierarchyEvent.SHOWING_CHANGED.toLong() != 0L
                if (showingChanged && isShowing) {
                    realizeWhenShowing()
                    onShownAgain()
                }
            }
            backendService.addBackendStateListener(backendStateListener)
        }
    }

    override fun addNotify() {
        super.addNotify()
        realizeWhenShowing()
    }

    private fun realizeWhenShowing() {
        // addNotify also runs for hidden cards during tool-window restoration.
        if (!isShowing || isPanelDisposed || project.isDisposed) return
        // JCEF unavailable: nothing to realize, fallback panel already shown.
        if (!browserService.isJcefAvailable()) return
        // One-shot guard. Tab move/split triggers removeNotify→addNotify on a fresh
        // panel instance, where the gate is fresh too. The holder pool inside
        // realizeBrowser() handles reuse via getOrCreate(); the gate only protects
        // against re-entry on THIS panel instance.
        if (!realizationGate.tryAcquire()) return
        startBackendEarly()
        // Not behind indexing: nothing the chat does reads the IDE's indexes, and the
        // browser's cold start (Chromium, then the page) is the longest part of opening
        // a chat. Started now, it overlaps indexing instead of following it.
        realizeBrowser()
    }

    /**
     * Start the Node backend before the browser, so node discovery, resource checks and
     * the backend's own boot overlap the browser's start and the port is usually ready
     * when the page is. A no-op when the backend is already starting or running; a dead
     * one is respawned.
     */
    private fun startBackendEarly() {
        if (isPanelDisposed || project.isDisposed) return
        backendService.ensureStarted(backendKey, panelId, rpcHandler)
    }

    private fun realizeBrowser() {
        val browserStartedNanos = System.nanoTime()
        // Acquire (or reuse) the pooled browser holder. Null means the browser could
        // not be built: either JCEF went away between init and now, or the runtime's
        // JCEF disagrees with the platform's and construction threw (issue #295).
        // Swapping the placeholder for an explanation matters more than the
        // distinction — leaving the label up is what users saw as a blank window.
        val acquired = browserService.getOrCreate(tabId) ?: run {
            logger.warn("Could not create a JCEF browser for tab: $tabId — showing runtime mismatch panel")
            remove(loadingLabel)
            add(JcefRuntimeMismatchPanel(), BorderLayout.CENTER)
            revalidate()
            repaint()
            return
        }
        val browserReadyMs = (System.nanoTime() - browserStartedNanos) / 1_000_000
        val indexing = DumbService.isDumb(project)
        logger.info("Chat startup: phase=browser-acquire elapsedMs=$browserReadyMs indexing=$indexing")
        holder = acquired

        // The previous panel may be disposed while this browser survives a move.
        titleStaging.flush({ acquired.onTitleChanged }) { acquired.onTitleChanged = it }
        pathStaging.flush({ acquired.onPathChanged }) { acquired.onPathChanged = it }
        streamingStaging.flush({ acquired.onStreamingStateChanged }) { acquired.onStreamingStateChanged = it }

        val b = acquired.browser

        if (acquired.isLoaded) {
            // Browser already loaded (tab move/split): detach from previous parent if any,
            // remove the placeholder label, and re-attach.
            val parent = b.component.parent
            if (parent != null && parent !== this) {
                parent.remove(b.component)
            }
            remove(loadingLabel)
            add(b.component, BorderLayout.CENTER)
            revalidate()
            repaint()
            logger.info("Reattached existing JCEF browser for tab: $tabId")
        } else {
            // First load — switch the placeholder to the next phase.
            loadingLabel.text = loadingText(LoadingPhase.BACKEND_START)
            revalidate()
            repaint()
        }

        // Install JCEF handlers only once per browser instance.
        if (!acquired.handlersInstalled) {
            setupBrowserHandlers()
            acquired.handlersInstalled = true
        }

        // Install native (Swing/IDE) drag-and-drop bridge once per holder.
        if (!acquired.nativeDropBridgeInstalled) {
            setupNativeDropBridge()
            acquired.nativeDropBridgeInstalled = true
        }

        // OSR-only: install the stale-paint repaint nudge once per holder. Windowed
        // (non-OSR) browsers don't leave leftover edge pixels, so we skip it there.
        if (acquired.isOsr && !acquired.repaintNudgeInstalled) {
            installOsrRepaintNudge()
            acquired.repaintNudgeInstalled = true
        }

        // Mirror the backend's start sub-phases in the placeholder label so a slow
        // start (heavy .zshrc shell-PATH capture, first-run extraction) reads as
        // progress, not a frozen screen. Registered BEFORE ensureStarted so the first
        // emitted phase is not missed. See issue #97.
        backendService.addProgressListener(backendKey, panelId) { phase ->
            ApplicationManager.getApplication().invokeLater {
                if (!isPanelDisposed && holder?.isLoaded != true) {
                    loadingLabel.text = loadingText(phase)
                }
            }
        }

        // Register RPC handler for this panel. Already started by startBackendEarly();
        // this respawns a backend that died since.
        backendService.ensureStarted(backendKey, panelId, rpcHandler)

        // Load URL only if not already loaded.
        if (!acquired.isLoaded) {
            startupJob = scope.launch { awaitPortAndLoad(refreshOnNewGeneration = false) }
        }
    }

    // ─── Startup recovery ───────────────────────────────────────────

    /**
     * The panel is on screen again. Recover it if its startup is stuck — see
     * [BackendRecoveryPolicy.shouldRecoverOnReshow]. A healthy panel is left alone.
     */
    private fun onShownAgain() {
        if (isPanelDisposed || project.isDisposed) return
        val state = startupState()
        if (!BackendRecoveryPolicy.shouldRecoverOnReshow(state)) return
        logger.info("Chat panel shown again with a stuck startup ($state); recovering backend for tab $tabId")
        recoverBackend(BackendRecoveryPolicy.refreshOnNewGeneration(state.lifecycle))
    }

    /**
     * The project's backend changed state (any thread). Once it is RUNNING again, an error
     * panel or stranded placeholder loads the page without waiting for the user.
     */
    private fun onBackendStateChanged(basePath: String) {
        if (isPanelDisposed || project.isDisposed) {
            backendService.removeBackendStateListener(backendStateListener)
            return
        }
        if (basePath != backendKey) return
        ApplicationManager.getApplication().invokeLater {
            if (isPanelDisposed || project.isDisposed) return@invokeLater
            val state = startupState()
            if (!BackendRecoveryPolicy.shouldRecoverOnBackendRunning(state)) return@invokeLater
            logger.info("Backend is running again ($state); recovering chat panel for tab $tabId")
            recoverBackend(refreshOnNewGeneration = false)
        }
    }

    /** EDT only: errorPanel and the holder's page state are EDT-confined. */
    private fun startupState(): ChatPanelStartupState {
        val acquired = holder
        val pageLoaded = acquired?.isLoaded == true
        val runningPort = backendService.portOf(backendKey)
        return ChatPanelStartupState(
            realized = acquired != null,
            pageLoaded = pageLoaded,
            showingError = errorPanel != null,
            startupInProgress = startupJob?.isActive == true || retryController.isRunning,
            lifecycle = backendService.lifecycleOf(backendKey),
            pageOnStalePort = pageLoaded && runningPort != null && runningPort != acquired?.loadedPort,
        )
    }

    /**
     * Automatic recovery, through the same controller as the Retry button so the two never
     * overlap. Unlike Retry it does not restart: ensureStarted respawns only a backend that is
     * dead or missing, so a backend that is starting or serving other panels is left alone.
     */
    private fun recoverBackend(refreshOnNewGeneration: Boolean) {
        retryController.start(
            isDisposed = { isPanelDisposed || project.isDisposed },
            onAccepted = { replaceErrorWithLoadingLabel() },
            restart = { backendService.ensureStarted(backendKey, panelId, rpcHandler) },
            awaitReady = { awaitPortAndLoad(refreshOnNewGeneration) },
            onFailure = { ex -> runOnEdt { showBackendError(ex.message ?: "Backend restart failed") } },
        )
    }

    /** Swap the error panel (if shown) for the loading label. A loaded page stays as it is. */
    private fun replaceErrorWithLoadingLabel() {
        val shown = errorPanel ?: return
        remove(shown)
        errorPanel = null
        loadingLabel.text = loadingText(LoadingPhase.BACKEND_START)
        add(loadingLabel, BorderLayout.CENTER)
        revalidate()
        repaint()
    }

    /**
     * Wait for the backend's port and load (or reload) the page, or show the error panel.
     *
     * The wait follows backend restarts (Retry in another panel, an exit-75 respawn) instead
     * of stopping silently on the superseded spawn, and each spawn gets the full
     * [BACKEND_START_TIMEOUT_MS]. On timeout the stalled spawn is stopped, so the next attempt
     * starts a fresh backend instead of waiting on the same one again. The job stays active
     * until the result is on screen, so it can never look stranded in between.
     */
    private suspend fun awaitPortAndLoad(refreshOnNewGeneration: Boolean) {
        if (isPanelDisposed || project.isDisposed) return
        val basePath = backendKey
        try {
            when (val wait = backendService.awaitPortAcrossRestarts(basePath, BACKEND_START_TIMEOUT_MS)) {
                is PortWait.Ready -> runOnEdt { loadWebView(wait, refreshOnNewGeneration) }
                is PortWait.TimedOut -> {
                    logger.warn(
                        "Node.js backend did not become ready within ${BACKEND_START_TIMEOUT_MS}ms " +
                            "(generation ${wait.generation})",
                    )
                    val diag = backendService.recentBackendDiagnostics(basePath)
                    withContext(Dispatchers.IO) { backendService.abandonStalledStart(basePath, wait.generation) }
                    runOnEdt {
                        showBackendError("Backend did not become ready within ${BACKEND_START_TIMEOUT_MS / 1000} seconds.", diag)
                    }
                }
            }
        } catch (e: CancellationException) {
            // Panel/tab closed before the backend port was ready — a normal
            // shutdown, not a failure. Re-throw so it isn't logged as an error.
            throw e
        } catch (e: Exception) {
            // The service already reported the start failure itself; this is the panel's view.
            logger.warn("Node.js backend failed to start", e)
            val diag = backendService.recentBackendDiagnostics(basePath)
            runOnEdt { showBackendError(e.message ?: "Unknown error", diag) }
        }
    }

    /** Run [action] on the EDT and suspend until it has run (skipped if the caller was cancelled). */
    private suspend fun runOnEdt(action: () -> Unit) {
        suspendCancellableCoroutine<Unit> { continuation ->
            javax.swing.SwingUtilities.invokeLater {
                try {
                    if (continuation.isActive) action()
                } finally {
                    continuation.resume(Unit)
                }
            }
        }
    }

    // ─── Browser handlers (JCEF) ────────────────────────────────────

    // Called only from realizeBrowser() — the holder is guaranteed non-null here.
    private fun setupBrowserHandlers() {
        val h = holder!!
        val b = h.browser
        val cq = h.cursorQuery
        val sq = h.streamingQuery
        // The lambdas below must not capture `b` or mention JBCefJSQuery.Response,
        // or Kotlin lowers them into static methods ON THIS CLASS whose signatures
        // name a JCEF type — which AWT resolves in the JPanel constructor, bringing
        // back issue #321. Capturing the plain AWT component keeps them clean, and
        // the Response values are built by JcefHandlers, outside this class.
        val browserComponent: java.awt.Component = b.component

        // Handle CSS cursor changes from WebView
        JcefHandlers.onQuery(cq) { cursorName: String ->
            val javaCursorType = when (cursorName) {
                "text" -> java.awt.Cursor.TEXT_CURSOR
                "pointer" -> java.awt.Cursor.HAND_CURSOR
                "move" -> java.awt.Cursor.MOVE_CURSOR
                "crosshair" -> java.awt.Cursor.CROSSHAIR_CURSOR
                "wait" -> java.awt.Cursor.WAIT_CURSOR
                "grab", "grabbing" -> java.awt.Cursor.MOVE_CURSOR
                "col-resize", "e-resize", "w-resize", "ew-resize" -> java.awt.Cursor.E_RESIZE_CURSOR
                "row-resize", "n-resize", "s-resize", "ns-resize" -> java.awt.Cursor.N_RESIZE_CURSOR
                "nw-resize", "se-resize", "nwse-resize" -> java.awt.Cursor.NW_RESIZE_CURSOR
                "ne-resize", "sw-resize", "nesw-resize" -> java.awt.Cursor.NE_RESIZE_CURSOR
                "not-allowed", "no-drop" -> java.awt.Cursor.DEFAULT_CURSOR
                else -> java.awt.Cursor.DEFAULT_CURSOR
            }
            javax.swing.SwingUtilities.invokeLater {
                browserComponent.cursor = java.awt.Cursor.getPredefinedCursor(javaCursorType)
            }
        }

        // Handle streaming state changes from WebView.
        //
        // "repaint" rides this same channel rather than getting a JBCefJSQuery of its
        // own: a second query would mean another field on the pooled BrowserHolder and
        // another object to keep alive across tab move/split, for a message that is
        // just "the page changed, push a frame".
        //
        // "paste" rides it for the same reason. The page's own context menu offers
        // Paste, but the page cannot read the clipboard inside the IDE — JCEF
        // answers no permission prompt but the microphone's — so it asks for the
        // browser's native paste instead, the same one ⌘V/Ctrl+V performs.
        JcefHandlers.onQuery(sq) { state: String ->
            when (state) {
                "repaint" -> requestRepaintNudge?.invoke()
                "paste" -> holder?.let { JcefHandlers.paste(it.browser) }
                "painted" -> onPagePainted()
                else -> holder!!.onStreamingStateChanged?.invoke(state == "streaming")
            }
        }

        // Inject scripts on page load
        b.jbCefClient.addLoadHandler(object : CefLoadHandlerAdapter() {
            override fun onLoadEnd(browser: CefBrowser, frame: CefFrame, httpStatusCode: Int) {
                if (frame.isMain) {
                    // Mark JCEF environment so detectRuntime() in environment.ts can detect
                    // the JetBrains environment and select JetBrainsAdapter over BrowserAdapter.
                    frame.executeJavaScript("window.__JCEF__ = true;", frame.url, 0)
                    // Inject the current IDE LAF theme so SettingsContext can resolve
                    // SYSTEM mode against the IDE rather than the OS prefers-color-scheme.
                    val ideTheme = if (com.intellij.ui.JBColor.isBright()) "light" else "dark"
                    frame.executeJavaScript("window.__IDE_THEME__ = '$ideTheme';", frame.url, 0)
                    // Mirror the IDE's current theme colors as CSS variables so the
                    // WebView can render flush against the IDE surface (issue #267).
                    // The variables are always injected; index.css only consumes them
                    // when the user enables "sync with IDE theme".
                    val colorsJs = ideColorsScript()
                    if (colorsJs.isNotEmpty()) {
                        frame.executeJavaScript(
                            colorsJs + markIdeColorsAvailableJs() + logIdeColorsJs(),
                            frame.url,
                            0,
                        )
                    }
                    // These build the script text rather than injecting it themselves,
                    // so that no member of ClaudeCodePanel takes a CefFrame — see the
                    // note next to `holder` (issue #321). Injection happens here, inside
                    // this anonymous handler, which is a class of its own.
                    frame.executeJavaScript(cursorTrackingScript(), frame.url, 0)
                    frame.executeJavaScript(streamingStateBridgeScript(), frame.url, 0)
                    // After the streaming bridge too: the paint report calls through it.
                    frame.executeJavaScript(firstPaintReportScript(), frame.url, 0)
                    // After the streaming bridge: the repaint reporter calls through it.
                    if (holder!!.isOsr) {
                        frame.executeJavaScript(repaintNudgeBridgeScript(), frame.url, 0)
                    }
                    installImeWorkaround()
                    logger.info("WebView loaded successfully")
                    onPageLoadEnded()
                    // The webview (IDE-selection chip consumer) just reloaded, so
                    // any previously shown context chips are gone. Re-query the IDE's
                    // CURRENT active editor file and push it to the backend so its
                    // lastIdeSelection is synchronized to whatever the user is viewing
                    // now — not the stale file that was focused just before the tool
                    // window closed (while closed, Gate 2 in scheduleDispatch
                    // suppressed focus changes, so the backend can hold an old value).
                    // dispatchActiveEditor clears the dedup cache first, so the current
                    // file is sent even if its key matches the last pre-close dispatch.
                    // The webview subscribes to IDE_SELECTION after onLoadEnd, but the
                    // backend's addConnection replays lastIdeSelection to the freshly
                    // connected webview once the subscription is established, so this
                    // backend-update-on-open is what restores the correct chip.
                    IdeSelectionDispatcher.dispatchActiveEditor(project)
                    // Grab OS focus ONLY for the active, on-screen tab. The grab itself is
                    // needed — it's what lets the WebView focus its input textarea. The
                    // earlier UNCONDITIONAL grab was the bug: when several tabs realize at
                    // once (session restore) and the left tool window also held focus, they
                    // all fought and the CEF native component could not settle, toggling
                    // focusOwner null <-> CefBrowserWr$3 ~10x/s (visible flicker). Gating on
                    // isShowing limits the grab to the single visible tab — input focus works,
                    // background-restored tabs don't pile on. The left session panel never grabs.
                    if (tabId != ClaudeSessionsToolWindowFactory.SESSION_PANEL_TAB_ID) {
                        javax.swing.SwingUtilities.invokeLater {
                            if (b.component.isShowing) {
                                b.component.requestFocusInWindow()
                            }
                        }
                    }
                }
            }

            override fun onLoadError(
                browser: CefBrowser,
                frame: CefFrame,
                errorCode: CefLoadHandler.ErrorCode,
                errorText: String,
                failedUrl: String,
            ) {
                // The browser's error page is something to read, not to cover.
                if (frame.isMain) javax.swing.SwingUtilities.invokeLater { hidePageCover() }
            }
        }, b.cefBrowser)

        // Install LAF (IDE theme) change listener — once per browser holder.
        // The listener lifetime is tied to the holder (not the panel) so it
        // survives tab move/split. Removed in ClaudeCodeBrowserService.release().
        installLafListener()

        // Title change detection, address change tracking, and console log capture
        b.jbCefClient.addDisplayHandler(object : CefDisplayHandlerAdapter() {
            override fun onAddressChange(browser: CefBrowser?, frame: CefFrame?, url: String?) {
                if (url != null && frame?.isMain == true) {
                    try {
                        val uri = java.net.URI(url)
                        holder!!.onPathChanged?.invoke(uri.path)
                    } catch (_: Exception) { /* ignore malformed URLs */ }
                }
            }

            override fun onTitleChange(browser: CefBrowser?, title: String?) {
                if (title != null && title.isNotBlank()) {
                    holder!!.onTitleChanged?.invoke(title)
                }
            }

            override fun onConsoleMessage(
                browser: CefBrowser?,
                level: org.cef.CefSettings.LogSeverity?,
                message: String?,
                source: String?,
                line: Int
            ): Boolean {
                val logPrefix = "[WebView]"
                // WebView console messages reflect WebView runtime state (e.g. not
                // logged in, claude CLI not found, request timeouts) — these are
                // recoverable conditions, not plugin defects. Never route them to
                // logger.error(), which the IDE surfaces as a fatal "Internal Error"
                // dialog. Cap WebView errors at WARNING so they stay in the log
                // without alarming the user. See issue #76.
                when (level) {
                    org.cef.CefSettings.LogSeverity.LOGSEVERITY_ERROR ->
                        logger.warn("$logPrefix $message (source: $source:$line)")
                    org.cef.CefSettings.LogSeverity.LOGSEVERITY_WARNING ->
                        logger.warn("$logPrefix $message")
                    else ->
                        logger.info("$logPrefix $message")
                }
                return false
            }
        }, b.cefBrowser)

        // Keyboard handler: prevent IDE from intercepting WebView shortcuts
        b.jbCefClient.addKeyboardHandler(
            WebViewKeyboardHandler(),
            b.cefBrowser
        )

        // Primary native-DnD hook for the JCEF surface. CEF asks every drag whether the
        // embedder wants to handle it before it does anything else (download / navigate /
        // open-in-new-tab). We swallow file drops here, extract the paths off CefDragData,
        // and route them to the composer; returning true cancels CEF's own handling so the
        // tab can't jump to about:blank#blocked.
        // CefDragHandler only has onDragEnter (no onDrop hook), and the page-level
        // dataTransfer can't carry absolute file paths for security reasons. So:
        //   1. On drag-enter, stash the OS paths on the backend (NATIVE_DROP),
        //   2. Return false so CEF forwards the drag as HTML5 events,
        //   3. The webview's drop handler issues NATIVE_DROP_FLUSH, which makes
        //      the backend replay the stashed paths back as NATIVE_DROP_ENTRIES.
        // Net effect: attach happens on drop (not on hover) AND uses the real
        // OS paths Kotlin received from CEF.
        JcefHandlers.onFileDrag(b) { paths ->
            logger.debug("[NativeDrop] CefDragHandler.onDragEnter stashing ${paths.size} file(s)")
            val files = paths.map { path ->
                val file = File(path)
                DroppedFile(file.absolutePath, file.isDirectory)
            }
            dispatchNativeDrop(files)
        }

        // Safety net: if a file:// navigation still slips through (e.g. via the JS layer),
        // cancel it before CEF's popup blocker jumps the tab to about:blank#blocked.
        b.jbCefClient.addRequestHandler(object : CefRequestHandlerAdapter() {
            override fun onBeforeBrowse(
                browser: CefBrowser?,
                frame: CefFrame?,
                request: CefRequest?,
                userGesture: Boolean,
                isRedirect: Boolean,
            ): Boolean {
                val url = request?.url ?: return false
                if (!url.startsWith("file://")) return false
                val droppedPath = runCatching { java.net.URI(url).path }.getOrNull()
                if (droppedPath.isNullOrBlank()) return true
                val file = File(droppedPath)
                logger.debug("Intercepted JCEF file:// navigation as native drop: $droppedPath (isDir=${file.isDirectory})")
                dispatchNativeDrop(listOf(DroppedFile(file.absolutePath, file.isDirectory)))
                return true
            }
        }, b.cefBrowser)

        // Life span handler: intercept window.open() popups and route them correctly
        b.jbCefClient.addLifeSpanHandler(object : CefLifeSpanHandlerAdapter() {
            override fun onBeforePopup(
                browser: CefBrowser?,
                frame: CefFrame?,
                targetUrl: String?,
                targetFrameName: String?
            ): Boolean {
                if (targetUrl.isNullOrBlank()) return true

                ApplicationManager.getApplication().invokeLater {
                    try {
                        val uri = java.net.URI(targetUrl)
                        val host = uri.host ?: ""
                        val isLocalhost = host == "localhost" || host == "127.0.0.1"

                        if (!isLocalhost) {
                            // External URL — open in OS browser
                            logger.info("[ClaudeCodePanel] Popup blocked (external): $targetUrl -> BrowserUtil.browse")
                            BrowserUtil.browse(targetUrl)
                            return@invokeLater
                        }

                        val path = uri.path ?: "/"
                        when {
                            path == "/sessions/new" || path.startsWith("/sessions/new?") -> {
                                logger.info("[ClaudeCodePanel] Popup blocked: $targetUrl -> new session tab")
                                OpenClaudeCodeAction.openTab(project, UUID.randomUUID().toString())
                            }
                            path.startsWith("/settings/") -> {
                                logger.info("[ClaudeCodePanel] Popup blocked: $targetUrl -> settings tab")
                                OpenClaudeCodeAction.openTab(project, UUID.randomUUID().toString(), "/settings/general")
                            }
                            else -> {
                                logger.info("[ClaudeCodePanel] Popup blocked: $targetUrl -> new tab with path $path")
                                OpenClaudeCodeAction.openTab(project, UUID.randomUUID().toString(), path)
                            }
                        }
                    } catch (e: Exception) {
                        logger.warn("[ClaudeCodePanel] Failed to handle popup URL: $targetUrl", e)
                    }
                }
                return true // Always block JCEF from opening the popup natively
            }
        }, b.cefBrowser)
    }

    /**
     * Script for the streaming state bridge, so the WebView can notify Kotlin of
     * streaming changes via JBCefJSQuery instead of encoding state into document.title.
     */
    // Returns the script instead of taking a CefFrame and injecting it, so this
    // member's signature stays free of JCEF types — see the note next to `holder`
    // (issue #321). Called only from the load handler, i.e. only once JCEF is
    // present, which is what makes reading `holder!!` safe here.
    private fun streamingStateBridgeScript(): String =
        """
            (function() {
                window.__notifyStreamingState = function(state) {
                    ${holder!!.streamingQuery.inject("state")}
                };
            })();
        """.trimIndent()

    /**
     * Script that tracks the page's CSS cursor and reports changes to Kotlin.
     */
    // Returns the script rather than injecting it — see streamingStateBridgeScript.
    private fun cursorTrackingScript(): String =
        """
            (function() {
                var lastCursor = '';
                document.addEventListener('mouseover', function(e) {
                    var cursor = window.getComputedStyle(e.target).cursor;
                    if (cursor !== lastCursor) {
                        lastCursor = cursor;
                        ${holder!!.cursorQuery.inject("cursor")}
                    }
                }, true);
            })();
        """.trimIndent()

    /**
     * JCEF IME NPE workaround.
     * Wraps InputMethodListeners with try-catch to suppress NPE from
     * JBCefInputMethodAdapter when replacementRange is null (macOS + JCEF + CJK IME).
     */
    // Called only from setupBrowserHandlers() which is only called from realizeBrowser() — holder and browser are non-null.
    private fun installImeWorkaround() {
        val h = holder!!
        if (h.imeWorkaroundInstalled) return
        // Pull the plain AWT component out before the lambda below closes over it.
        // Capturing the JBCefBrowser instead would put a JCEF type in the captured
        // lambda's signature, and Kotlin compiles that lambda into a static method
        // ON THIS CLASS — which AWT then resolves while the JPanel constructor runs,
        // reintroducing issue #321. See the note next to `holder`.
        val browserComponent: java.awt.Component = h.browser.component

        fun wrapListeners(component: java.awt.Component) {
            val listeners = component.inputMethodListeners
            if (listeners.isNullOrEmpty()) return

            for (listener in listeners) {
                component.removeInputMethodListener(listener)
                component.addInputMethodListener(object : java.awt.event.InputMethodListener {
                    override fun inputMethodTextChanged(event: java.awt.event.InputMethodEvent?) {
                        try {
                            listener.inputMethodTextChanged(event)
                        } catch (e: NullPointerException) {
                            logger.warn("Suppressed JCEF IME NPE (replacementRange is null)", e)
                        }
                    }

                    override fun caretPositionChanged(event: java.awt.event.InputMethodEvent?) {
                        try {
                            listener.caretPositionChanged(event)
                        } catch (e: NullPointerException) {
                            logger.warn("Suppressed JCEF IME NPE in caretPositionChanged", e)
                        }
                    }
                })
            }
        }

        fun traverseAndWrap(component: java.awt.Component) {
            wrapListeners(component)
            if (component is java.awt.Container) {
                for (child in component.components) {
                    traverseAndWrap(child)
                }
            }
        }

        javax.swing.SwingUtilities.invokeLater {
            traverseAndWrap(browserComponent)
            h.imeWorkaroundInstalled = true
            logger.info("JCEF IME NPE workaround installed")
        }
    }

    /**
     * Reads the IDE's current theme colors and returns a JS snippet that mirrors
     * them as CSS variables on document.documentElement. Returns "" if the IDE
     * colors cannot be read.
     *
     * ## Why colors and not a theme name
     *
     * JetBrains lets users install marketplace themes and hand-write their own
     * `.theme.json`, so the set of themes is open-ended and cannot be enumerated.
     * Instead of mapping known theme names to palettes, we read whatever colors
     * the currently applied LAF resolves to at runtime — that covers bundled
     * presets, marketplace themes and custom themes identically, with no code
     * change per theme.
     *
     * Reading the theme's *name* would need [com.intellij.ide.ui.laf.UIThemeLookAndFeelInfo],
     * which is `@ApiStatus.Experimental` (verified against 2024.2 bytecode), and
     * every other accessor on LafManager is `@Internal` or `@Deprecated`. The
     * marketplace zero-warnings gate forbids those, so the WebView labels the
     * synced state generically instead of naming the theme.
     *
     * ## API stability
     *
     * Every API used here is stable — no `@ApiStatus.Internal` / `@Experimental`
     * / `@Deprecated` annotation on either the member or its declaring class
     * (verified against the 2024.2 SDK): [UIUtil], [com.intellij.ui.JBColor],
     * [EditorColorsManager], [EditorColorsScheme] and `javax.swing.UIManager`.
     *
     * ## Naming
     *
     * Variables are emitted under the `--ai-bridge-ide-*` prefix and consumed in
     * webview/src/index.css as the first choice of a `var(--ai-bridge-ide-x, <own default>)`
     * fallback chain. When nothing is injected (browser/standalone mode, or a
     * read failure here) the WebView's own palette applies unchanged.
     *
     * The two legacy `--ide-selection-*` variables keep their original names —
     * index.css still reads them — so existing behavior is preserved.
     */
    private fun ideColorsScript(): String {
        return try {
            val vars = LinkedHashMap<String, java.awt.Color>()

            // Selection (legacy names, already consumed by --surface-selected /
            // --text-on-selected in index.css).
            val selBg = UIUtil.getListSelectionBackground(true)
            val selFg = UIUtil.getListSelectionForeground(true)

            // Editor surface — the Claude Code GUI is hosted in an editor tab, so
            // the editor background is what it sits flush against. This is the
            // color issue #267 asks us to match.
            val scheme = EditorColorsManager.getInstance().globalScheme
            vars["editor-bg"] = scheme.defaultBackground
            vars["editor-fg"] = scheme.defaultForeground

            // Panel/tool-window surface — used for raised chrome (headers, bars).
            vars["panel-bg"] = UIUtil.getPanelBackground()
            vars["panel-fg"] = UIUtil.getLabelForeground()

            // Input controls.
            vars["input-bg"] = UIUtil.getTextFieldBackground()

            // Borders and accents come from the LAF's named keys when present;
            // UIManager.getColor returns null for keys a theme does not define,
            // and putIfPresent simply skips those (the CSS fallback then wins).
            putIfPresent(vars, "border", UIManager.getColor("Component.borderColor"))
            putIfPresent(vars, "border-focus", UIManager.getColor("Component.focusedBorderColor"))
            putIfPresent(vars, "accent", UIManager.getColor("Component.focusColor"))
            putIfPresent(vars, "link", UIManager.getColor("Link.activeForeground"))
            putIfPresent(vars, "separator", UIManager.getColor("Separator.separatorColor"))

            // Hover/pressed are DERIVED here rather than read from the LAF.
            //
            // `List.hoverBackground` is the obvious candidate but is unusable as a
            // flat fill: IntelliJ Dark defines it as #edf3ff (near-white) and
            // composites it, so painting it directly turned hovered rows white on
            // a dark theme. Keeping our own fixed value fails differently — our
            // dark hover (42 42 45) lands within ~3 per channel of the IDE panel
            // surface (43 45 48), making rows in the model overlay indistinguishable
            // while the same token still read fine against the darker editor surface.
            //
            // Shifting the IDE's own panel color by a fixed amount (away from its
            // brightness, so dark themes lighten and light themes darken) keeps the
            // step visible whatever theme is applied. These have to be real colors,
            // not translucent overlays: Tailwind compiles `bg-surface-hover` to
            // `rgb(var(--surface-hover-rgb) / <alpha>)`, so only the `-rgb` channel
            // form reaches the utility classes.
            val panelBg = UIUtil.getPanelBackground()
            vars["hover-bg"] = shiftAwayFromBrightness(panelBg, 0.09f)
            vars["pressed-bg"] = shiftAwayFromBrightness(panelBg, 0.17f)

            putIfPresent(vars, "tooltip-bg", UIManager.getColor("ToolTip.background"))
            putIfPresent(vars, "tooltip-fg", UIManager.getColor("ToolTip.foreground"))

            val sb = StringBuilder()
            sb.append(setPropertyJs("--ide-selection-bg", hex(selBg)))
            sb.append(setPropertyJs("--ide-selection-fg", hex(selFg)))
            for ((name, color) in vars) {
                // Emit both the hex form and an `R G B` channel triple. Tailwind
                // utilities in this project apply opacity modifiers (`/NN`) to the
                // `-rgb` channel variables, so IDE-driven tokens must offer the
                // same shape as the built-in ones.
                sb.append(setPropertyJs("--ai-bridge-ide-$name", hex(color)))
                sb.append(setPropertyJs("--ai-bridge-ide-$name-rgb", channels(color)))
            }
            sb.toString()
        } catch (e: Exception) {
            logger.warn("Failed to read IDE theme colors", e)
            ""
        }
    }

    /** Adds [color] under [name] only when the LAF actually defines it. */
    private fun putIfPresent(
        target: MutableMap<String, java.awt.Color>,
        name: String,
        color: java.awt.Color?,
    ) {
        if (color != null) target[name] = color
    }

    /**
     * Returns [base] moved [amount] (0..1) toward white on dark surfaces and
     * toward black on light ones — i.e. always *away* from its own brightness,
     * so the result stays visible against [base] on any theme.
     *
     * Used to derive hover/pressed fills from the IDE's panel color; see
     * [ideColorsScript] for why they are not read from the LAF directly.
     */
    private fun shiftAwayFromBrightness(base: java.awt.Color, amount: Float): java.awt.Color {
        // Perceived brightness (ITU-R BT.601) — matches how dark/light a surface
        // actually looks better than a plain channel average.
        val brightness = (base.red * 0.299f + base.green * 0.587f + base.blue * 0.114f) / 255f
        val target = if (brightness < 0.5f) 255 else 0
        fun blend(channel: Int) = (channel + (target - channel) * amount).toInt().coerceIn(0, 255)
        return java.awt.Color(blend(base.red), blend(base.green), blend(base.blue))
    }

    private fun hex(c: java.awt.Color): String = String.format("#%02x%02x%02x", c.red, c.green, c.blue)

    private fun channels(c: java.awt.Color): String = "${c.red} ${c.green} ${c.blue}"

    /**
     * Builds a `style.setProperty` call. Values are generated locally from color
     * channels ([hex]/[channels]), so they contain no quotes or newlines to escape.
     */
    private fun setPropertyJs(name: String, value: String): String =
        "document.documentElement.style.setProperty('$name', '$value');"

    /**
     * Marks the document as carrying IDE-injected colors, so the WebView can opt
     * into them with a CSS selector.
     *
     * Kotlin always injects the `--ai-bridge-ide-*` variables; whether they are actually
     * *used* is decided entirely in CSS by the WebView, gated on the user having
     * picked the "System (IDE)" theme (see `html.ide-theme-sync` in index.css).
     * Keeping the decision on the WebView side means Kotlin never has to observe
     * or mirror a WebView-owned setting — there is no state to keep in sync and
     * no extra IPC round-trip when the user changes theme.
     *
     * Reach: this only lands in a JCEF webview, since it travels over
     * `frame.executeJavaScript`. A plain browser attached to an IDE-started
     * backend gets nothing, so "System" stays OS-driven there and the WebView's
     * own palette applies (see Appearance/index.tsx). To support that
     * combination later, push the colors to the backend instead and let it
     * forward them over the WebSocket connection.
     */
    private fun markIdeColorsAvailableJs(): String =
        "document.documentElement.setAttribute('data-ide-colors', 'available');"

    /**
     * Dev-only: echo the injected `--ai-bridge-ide-*` values to the WebView console so
     * they land in idea.log via [CefDisplayHandlerAdapter.onConsoleMessage].
     *
     * JCEF's context menu has no "Inspect", and even with the remote debugging
     * port open the DevTools window does not accept clipboard paste, so there is
     * no practical way to read these values from inside the running IDE. Echoing
     * them to the log is the only way to verify the injection actually carried
     * real colors rather than silently writing nothing.
     *
     * Gated on `aibridge.dev.mode` so released builds stay quiet.
     */
    private fun logIdeColorsJs(): String {
        if (!System.getProperty("aibridge.dev.mode", "false").toBoolean()) return ""
        return "(function(){var s=document.documentElement.style;" +
            "var out=Array.prototype.slice.call(s).filter(function(p){" +
            "return p.indexOf('--ai-bridge-ide-')===0 && p.indexOf('-rgb')<0;})" +
            ".map(function(p){return p+'='+s.getPropertyValue(p);}).join(' ');" +
            "console.log('IDE_COLORS marker=' + " +
            "document.documentElement.getAttribute('data-ide-colors') + ' ' + out);})();"
    }

    /**
     * Subscribe to IDE Look-and-Feel changes and propagate them to the WebView
     * by updating window.__IDE_THEME__ and dispatching the 'ide-theme-changed'
     * event. Idempotent per browser holder.
     *
     * Lifetime: the LafManager listener is owned by a child Disposable stored on
     * the [ClaudeCodeBrowserService.BrowserHolder]. The holder (and thus the
     * listener) survives tab move/split. Disposal happens in
     * [ClaudeCodeBrowserService.release].
     */
    // Called only from setupBrowserHandlers() which is only called from realizeBrowser() — holder and browser are non-null.
    private fun installLafListener() {
        val h = holder!!
        if (h.lafListenerInstalled) return

        try {
            // Use the application message bus with a child Disposable so the
            // subscription lifetime matches the browser holder (tab move/split
            // safe). This avoids the deprecated LafManager.addLafManagerListener
            // overloads while still providing automatic unregistration via Disposer.
            val parent = Disposer.newDisposable("ClaudeCodePanel.lafListener.$tabId")
            val connection = ApplicationManager.getApplication().messageBus.connect(parent)
            connection.subscribe(
                com.intellij.ide.ui.LafManagerListener.TOPIC,
                com.intellij.ide.ui.LafManagerListener {
                    // Neither this lambda nor the nested invokeLater one may capture
                    // a JBCefBrowser: Kotlin turns both into static methods on this
                    // class, and a JCEF type in their signature is what issue #321
                    // was. The holder is re-read inside instead — which is also more
                    // correct, since the theme can change after a tab move swapped it.
                    if (holder == null) return@LafManagerListener
                    ApplicationManager.getApplication().invokeLater {
                        val current = holder ?: return@invokeLater
                        val newTheme = if (com.intellij.ui.JBColor.isBright()) "light" else "dark"
                        // Re-read the colors on every LAF change: this is what makes
                        // bundled presets, marketplace themes and hand-written custom
                        // themes all work without enumerating them (issue #267).
                        val colorsJs = ideColorsScript()
                        val js = "window.__IDE_THEME__ = '$newTheme'; " +
                            colorsJs +
                            (if (colorsJs.isNotEmpty()) markIdeColorsAvailableJs() + logIdeColorsJs() else "") +
                            "window.dispatchEvent(new Event('ide-theme-changed'));"
                        try {
                            JcefHandlers.executeJavaScript(current.browser, js)
                        } catch (e: Exception) {
                            logger.warn("Failed to propagate LAF change to WebView", e)
                        }
                    }
                },
            )
            h.lafListenerDisposable = parent
            h.lafListenerInstalled = true
            logger.info("LafManager listener installed for tab: $tabId")
        } catch (e: Exception) {
            logger.warn("Failed to install LafManager listener", e)
        }
    }

    /**
     * Correct OSR (off-screen / remote-mode) stale-paint artifacts.
     *
     * In OSR mode CEF occasionally drops part of a dirty rect (typically the right
     * and bottom edges), leaving stale pixels from the previous frame as a ghost
     * along the panel border. This is a known CEF behavior (CEF #3272) and shows up
     * as chopped text near the top and a leftover colored line near the input; it
     * clears the moment something forces a full re-composite (e.g. leaving and
     * returning to the panel). Reported as issue #171.
     *
     * The fix is not to disable OSR — windowed mode has its own HiDPI/blank-screen
     * problems (#23/#51/#79) — but to make CEF re-deliver the whole frame so the
     * ghost edge pixels are overwritten.
     *
     * CEF's `CefBrowser.invalidate()` (Invalidate(PET_VIEW)) would be the most direct
     * trigger, but it is absent from the JCEF `CefBrowser` interface in our compile
     * target. A bare `component.repaint()` is no good either — in OSR the component
     * only re-blits the bitmap CEF already handed it, which is exactly the *stale*
     * one. We poke CEF itself: `notifyScreenInfoChanged()` forces a full re-composite,
     * and `wasResized()` makes CEF re-query GetViewRect and repaint the whole view.
     * Crucially we call wasResized with a *different* size first (w-1, h) then restore
     * (w, h): CEF ignores a wasResized call whose dimensions match the current view,
     * so nudging with the same size alone would be a no-op. The one-pixel round trip
     * is invisible to the user (it never reaches Swing layout — only CEF's view rect).
     *
     * Page sends/scrolls, mouse motion and a low-frequency backup timer all
     * request a shared, coalesced EDT nudge, limited to four repaints per second.
     * Sends, scrolls and mouse motion ask only once they pause (at most once a second
     * while they keep going): each nudge is a full-frame copy into Swing, and a ghost
     * needs one frame after the change, not four a second for as long as it lasts.
     *
     * Lifetime: timer + listener are owned by a child Disposable stored on the
     * [ClaudeCodeBrowserService.BrowserHolder], so they survive tab move/split and
     * are torn down only when the holder is released — same as [installLafListener].
     */
    // Called only from realizeBrowser() — holder and browser are non-null.
    private fun installOsrRepaintNudge() {
        val parent = Disposer.newDisposable("ClaudeCodePanel.osrRepaintNudge.$tabId")
        holder!!.repaintNudgeDisposable = parent

        // Push a fresh full frame from CEF, but only while the component is on-screen
        // (no point nudging a hidden/background tab). The shared scheduler runs
        // this callback only on the EDT, including requests from JCEF queries.
        // Resolve CefBrowser.invalidate() once — the canonical OSR full-view repaint
        // (native Invalidate(PET_VIEW)): it marks the WHOLE view dirty so CEF re-delivers
        // a full frame, clearing stale-paint ghosts anywhere on screen. Present in JCEF
        // 137+ but absent on older builds, so we reflect on it (direct calls would fail
        // to compile against older SDKs) and fall back to the resize toggle when missing.
        val invalidateMethod: java.lang.reflect.Method? = try {
            Class.forName("org.cef.browser.CefBrowser").getMethod("invalidate")
        } catch (_: Throwable) {
            null
        }
        val screenInfoChangedMethod = try {
            org.cef.browser.CefBrowser::class.java.getMethod("notifyScreenInfoChanged")
        } catch (_: NoSuchMethodException) {
            null
        }
        var loggedNudgePath = false
        // EDT-only. Until this deadline every nudge also re-sends the screen info
        // and the view size (see PresentationRefreshListener for the triggers).
        var fullRefreshUntilNanos = 0L

        fun nudge() {
            val b = holder?.browser ?: return
            if (!b.component.isShowing) return
            val w = b.component.width
            val h = b.component.height
            if (w < 2 || h < 2) return
            val cef = b.cefBrowser
            if (System.nanoTime() < fullRefreshUntilNanos) {
                // After a tab switch, restore from the taskbar or a move to another
                // screen, CEF's last frame may have the old size or scale factor and
                // is stretched to fit: that is the pixelated text users saw. Make CEF
                // re-read the screen (scale) and the view rect before repainting.
                try { screenInfoChangedMethod?.invoke(cef) } catch (_: Throwable) {}
                try { cef.wasResized(w, h) } catch (_: Throwable) {}
            }
            // Prefer invalidate(): the resize toggle below did NOT clear ghosts in
            // practice because remote (out-of-process) JCEF ignores a same-size
            // wasResized round trip. invalidate() forces the whole view to repaint.
            val usedInvalidate = invalidateMethod?.let { m ->
                try {
                    m.invoke(cef)
                    true
                } catch (_: Throwable) {
                    false
                }
            } ?: false
            if (!usedInvalidate) {
                try { screenInfoChangedMethod?.invoke(cef) } catch (_: Throwable) {}
                try {
                    cef.wasResized(w - 1, h)
                    cef.wasResized(w, h)
                } catch (_: Throwable) {}
            }
            if (!loggedNudgePath) {
                loggedNudgePath = true
                logger.info(
                    "OSR repaint nudge path: " +
                        (if (usedInvalidate) "invalidate()" else "resize-toggle fallback") +
                        " (tab: $tabId)",
                )
            }
        }

        // All three sources share one pending task and a 250ms rate limit.
        // Page queries run on a JCEF callback thread: always enqueue, even when
        // the caller is already on the EDT, so a query never re-enters CEF inline.
        val nudges = RepaintNudgeScheduler(
            dispatch = { action -> javax.swing.SwingUtilities.invokeLater(action) },
            scheduleDelay = { delayMs, action ->
                val trailing = javax.swing.Timer(delayMs.toInt()) { action() }
                trailing.isRepeats = false
                trailing.start()
                val cancel: () -> Unit = { trailing.stop() }
                cancel
            },
            repaint = { nudge() },
        )
        requestRepaintNudge = { nudges.request() }
        Disposer.register(parent, Disposable {
            requestRepaintNudge = null
            nudges.dispose()
        })

        // Keep the low-frequency ghost recovery when no interaction occurs.
        val timer = javax.swing.Timer(REPAINT_NUDGE_INTERVAL_MS) { nudges.request() }
        timer.isRepeats = true

        // Plain AWT capture preserves the optional-JCEF classloading guard.
        val browserComponent: java.awt.Component = holder!!.browser.component
        fun updateBackupTimer() {
            if (browserComponent.isShowing) timer.start() else timer.stop()
        }
        val backupVisibility = java.awt.event.HierarchyListener { event ->
            if (event.changeFlags and java.awt.event.HierarchyEvent.SHOWING_CHANGED.toLong() != 0L) updateBackupTimer()
        }
        browserComponent.addHierarchyListener(backupVisibility)
        updateBackupTimer()
        Disposer.register(parent, Disposable {
            timer.stop()
            browserComponent.removeHierarchyListener(backupVisibility)
        })
        val settledMotion = SettledRequest(
            scheduleDelay = { delayMs, action ->
                val trailing = javax.swing.Timer(delayMs.toInt()) { action() }
                trailing.isRepeats = false
                trailing.start()
                val cancel: () -> Unit = { trailing.stop() }
                cancel
            },
            request = { nudges.request() },
        )
        val motionListener = object : java.awt.event.MouseMotionAdapter() {
            override fun mouseMoved(e: java.awt.event.MouseEvent?) {
                settledMotion.activity()
            }
        }
        browserComponent.addMouseMotionListener(motionListener)
        Disposer.register(parent, Disposable {
            browserComponent.removeMouseMotionListener(motionListener)
            settledMotion.dispose()
        })

        // Coming back into view: repaint at once, then again while CEF and the page
        // settle (the first frame after unhiding can still carry the old size, and
        // the page re-renders its paused presentation right after). The scheduler
        // coalesces these with the other sources under the same rate limit.
        val pendingBurst = mutableListOf<javax.swing.Timer>()
        fun burst() {
            fullRefreshUntilNanos = System.nanoTime() + FULL_REFRESH_WINDOW_MS * 1_000_000
            pendingBurst.forEach { it.stop() }
            pendingBurst.clear()
            nudges.request()
            for (delay in FULL_REFRESH_DELAYS_MS) {
                val t = javax.swing.Timer(delay) { nudges.request() }
                t.isRepeats = false
                t.start()
                pendingBurst.add(t)
            }
        }
        val refreshListener = PresentationRefreshListener(browserComponent) { burst() }
        Disposer.register(parent, Disposable {
            refreshListener.dispose()
            pendingBurst.forEach { it.stop() }
            pendingBurst.clear()
        })

        logger.info("OSR repaint nudge installed for tab: $tabId")
    }

    /**
     * Opens the JCEF DevTools window for this panel's webview.
     *
     * Named apart from the [NodeProcessManager.RpcHandler.openDevTools] override that
     * calls it: inside that anonymous object an unqualified `openDevTools()` would
     * resolve to the override itself and recurse.
     *
     * Unlike the old F12 path, the caller here is the settings screen, which can be
     * reached before the browser is realized — hence the null-safe read of [holder]
     * rather than an assertion.
     */
    private fun openJcefDevTools() {
        val browser = holder?.browser
        if (browser == null) {
            logger.warn("Failed to open DevTools: browser is not realized yet")
            return
        }
        try {
            (browser as? com.intellij.ui.jcef.JBCefBrowserBase)?.openDevtools()
                ?: logger.warn("Failed to open DevTools: browser is not JBCefBrowserBase")
        } catch (e: Exception) {
            logger.error("Failed to open DevTools", e)
        }
    }

    // ─── Native (Swing / IDE) drag-and-drop bridge ──────────────────

    private fun setupNativeDropBridge() {
        // JComponent, not JBCefBrowser — see the note next to `holder` (issue #321).
        val browserComponent: JComponent = holder?.browser?.component ?: return
        val dropTarget = object : DropTargetAdapter() {
            override fun dragEnter(event: DropTargetDragEvent) {
                event.acceptDrag(DnDConstants.ACTION_COPY)
            }

            override fun drop(event: DropTargetDropEvent) {
                logger.debug("[NativeDrop] Swing DropTarget fired")
                try {
                    event.acceptDrop(DnDConstants.ACTION_COPY)
                    val droppedFiles = extractDroppedFiles(event.transferable)
                    if (droppedFiles.isEmpty()) {
                        event.dropComplete(false)
                        return
                    }
                    dispatchNativeDrop(droppedFiles)
                    event.dropComplete(true)
                } catch (e: Exception) {
                    logger.warn("Native Swing drop failed", e)
                    event.dropComplete(false)
                }
            }
        }
        installDropTarget(this, dropTarget)
        installDropTarget(browserComponent, dropTarget)
        installIdeaDnDTarget(this)
        installIdeaDnDTarget(browserComponent)
    }

    private fun installDropTarget(component: Component, dropTarget: DropTargetAdapter) {
        try {
            DropTarget(component, DnDConstants.ACTION_COPY, dropTarget, true)
            if (component is JComponent) {
                component.components.forEach { child -> installDropTarget(child, dropTarget) }
            }
        } catch (_: Exception) {}
    }

    private fun installIdeaDnDTarget(component: JComponent) {
        val target = object : DnDTarget {
            override fun update(event: DnDEvent): Boolean {
                val droppedFiles = extractDroppedFiles(event.attachedObject)
                val canDrop = droppedFiles.isNotEmpty()
                event.setDropPossible(canDrop, if (canDrop) "" else "Drop files or folders")
                return false
            }

            override fun drop(event: DnDEvent) {
                logger.debug("[NativeDrop] IDE DnDTarget fired (attached=${event.attachedObject?.javaClass?.name})")
                val droppedFiles = extractDroppedFiles(event.attachedObject)
                dispatchNativeDrop(droppedFiles)
            }

            override fun cleanUpOnLeave() {}

            override fun updateDraggedImage(image: Image?, dropPoint: Point?, imageOffset: Point?) {}
        }

        try {
            DnDManager.getInstance().registerTarget(target, component)
            Disposer.register(this, Disposable {
                runCatching { DnDManager.getInstance().unregisterTarget(target, component) }
            })
        } catch (_: Exception) {}
    }

    private data class DroppedFile(val path: String, val isDirectory: Boolean)

    private fun addDroppedPath(
        result: MutableMap<String, DroppedFile>,
        path: String?,
        isDirectory: Boolean?,
    ) {
        if (path.isNullOrBlank()) return
        val file = File(path)
        val normalizedPath = file.absolutePath
        result[normalizedPath] = DroppedFile(
            normalizedPath,
            isDirectory ?: file.isDirectory,
        )
    }

    /**
     * Invoke FileFlavorProvider.asFileList() reflectively. The interface is
     * @ApiStatus.Internal (Plugin Verifier flags a direct call on 2026.2+), but its
     * runtime contract is stable, so we call it by name to keep extracting files from
     * IDE DnD payloads (project tree, "Find Usages", ...) without a static internal ref.
     */
    private fun asFileListReflectively(wrapper: TransferableWrapper): List<*>? =
        runCatching { wrapper.javaClass.getMethod("asFileList").invoke(wrapper) as? List<*> }
            .getOrNull()

    /**
     * Walk a DnD payload and append every file/folder path we can recognize into
     * [result]. Handles both raw clipboard values (File, VirtualFile, PsiElement,
     * String paths) and IDE-internal containers (TransferableWrapper for project-
     * tree drags, nested Transferable / arrays / iterables). Unknown payloads log
     * at debug rather than silently disappear.
     */
    private fun addDroppedValue(result: MutableMap<String, DroppedFile>, value: Any?) {
        when (value) {
            null -> return
            is File -> addDroppedPath(result, value.absolutePath, value.isDirectory)
            is VirtualFile -> addDroppedPath(result, value.path, value.isDirectory)
            is PsiElement -> value.containingFile?.virtualFile
                ?.let { addDroppedPath(result, it.path, it.isDirectory) }
            is Transferable -> extractDroppedFiles(value)
                .forEach { addDroppedPath(result, it.path, it.isDirectory) }
            // IDE DnD payloads (project tree, "Find Usages", etc.) implement TransferableWrapper.
            is TransferableWrapper -> {
                asFileListReflectively(value)?.forEach { addDroppedValue(result, it) }
                value.psiElements?.forEach { addDroppedValue(result, it) }
            }
            is Array<*> -> value.forEach { addDroppedValue(result, it) }
            is Iterable<*> -> value.forEach { addDroppedValue(result, it) }
            is String -> parseDroppedText(value).forEach { addDroppedPath(result, it, null) }
            else -> logger.debug(
                "extractDroppedFiles: ignoring unknown payload of type ${value.javaClass.name}"
            )
        }
    }

    private fun extractDroppedFiles(transferable: Transferable): List<DroppedFile> {
        val result = linkedMapOf<String, DroppedFile>()

        if (transferable.isDataFlavorSupported(DataFlavor.javaFileListFlavor)) {
            runCatching { addDroppedValue(result, transferable.getTransferData(DataFlavor.javaFileListFlavor)) }
                .onFailure { logger.debug("getTransferData(javaFileListFlavor) failed", it) }
        }

        // FileCopyPasteUtil normalizes the various OS-specific clipboard/DnD encodings
        // (Finder's text/uri-list, Explorer's CF_HDROP, etc.) into java.io.File entries.
        runCatching { FileCopyPasteUtil.getFileList(transferable) }
            .onSuccess { addDroppedValue(result, it) }
            .onFailure { logger.debug("FileCopyPasteUtil.getFileList failed", it) }

        for (flavor in transferable.transferDataFlavors) {
            runCatching { addDroppedValue(result, transferable.getTransferData(flavor)) }
                .onFailure { logger.debug("getTransferData($flavor) failed", it) }
        }

        return result.values.toList()
    }

    private fun extractDroppedFiles(attachedObject: Any?): List<DroppedFile> {
        val result = linkedMapOf<String, DroppedFile>()
        addDroppedValue(result, attachedObject)
        return result.values.toList()
    }

    private fun parseDroppedText(text: String): List<String> {
        return text
            .lineSequence()
            .map { it.trim() }
            .filter { it.isNotBlank() && !it.startsWith("#") }
            .mapNotNull { raw ->
                if (raw.startsWith("file://")) {
                    resolveFileUriPath(raw)
                } else if (
                    raw.startsWith("/") ||
                    raw.startsWith("\\\\") ||
                    raw.matches(Regex("^[A-Za-z]:[\\\\/].*"))
                ) {
                    raw
                } else {
                    null
                }
            }
            .toList()
    }

    private fun dispatchNativeDrop(files: List<DroppedFile>) {
        logger.debug("[NativeDrop] dispatchNativeDrop panelId=$panelId, ${files.size} files: ${files.map { it.path }}")
        if (files.isEmpty()) return
        val params = buildJsonObject {
            put("panelId", JsonPrimitive(panelId))
            putJsonArray("entries") {
                files.forEach { file ->
                    add(buildJsonObject {
                        put("path", JsonPrimitive(file.path))
                        put("type", JsonPrimitive(if (file.isDirectory) "folder" else "file"))
                    })
                }
            }
        }
        backendService.sendNotification(project.basePath ?: "", "NATIVE_DROP", params)
    }

    // ─── Page cover ─────────────────────────────────────────────────

    /** The page finished loading (CEF thread). Logs the load and arms the cover's fallback. */
    private fun onPageLoadEnded() {
        javax.swing.SwingUtilities.invokeLater {
            if (isPanelDisposed) return@invokeLater
            val elapsedMs = pageCover.loadEnded() ?: return@invokeLater
            logger.info("Chat startup: phase=page-load elapsedMs=$elapsedMs")
            if (!pageCover.isShown) return@invokeLater
            val load = pageCover.load
            javax.swing.Timer(PageCover.FALLBACK_AFTER_LOAD_MS.toInt()) {
                if (!isPanelDisposed && pageCover.isShown && pageCover.load == load) {
                    logger.info(
                        "Chat startup: no paint report within ${PageCover.FALLBACK_AFTER_LOAD_MS}ms " +
                            "of the page load; uncovering it",
                    )
                    hidePageCover(load)
                }
            }.apply { isRepeats = false }.start()
        }
    }

    /** The page reported its first frame (CEF thread). */
    private fun onPagePainted() {
        javax.swing.SwingUtilities.invokeLater {
            if (isPanelDisposed) return@invokeLater
            val wasShown = pageCover.isShown
            val elapsedMs = pageCover.painted() ?: return@invokeLater
            logger.info("Chat startup: phase=first-paint elapsedMs=$elapsedMs")
            if (wasShown) repaint()
        }
    }

    /** Uncover the browser. With [ofLoad], only if no other load started since. EDT only. */
    private fun hidePageCover(ofLoad: Int? = null) {
        if (!pageCover.isShown) return
        pageCover.hide(ofLoad)
        repaint()
    }

    override fun paintChildren(g: java.awt.Graphics) {
        super.paintChildren(g)
        if (pageCover.isShown) pageCover.paint(g, this, loadingLabel)
    }

    // While covered, a frame the browser paints has to repaint this panel as well, or it
    // would land on top of the cover. JLayer does the same for the same reason.
    override fun isPaintingOrigin(): Boolean = pageCover.isShown

    // ─── WebView loading ────────────────────────────────────────────

    /**
     * Load the WebView URL from the Node.js backend once [ready] reported its port, or reload
     * a page that needs it (see [BackendRecoveryPolicy.shouldLoadPage]). EDT only.
     */
    private fun loadWebView(ready: PortWait.Ready, refreshOnNewGeneration: Boolean) {
        if (isPanelDisposed || project.isDisposed) return
        val h = holder ?: return
        val attached = h.browser.component.parent === this
        val load = BackendRecoveryPolicy.shouldLoadPage(
            pageLoaded = h.isLoaded,
            browserAttached = attached,
            loadedPort = h.loadedPort,
            loadedGeneration = h.loadedGeneration,
            port = ready.port,
            generation = ready.generation,
            refreshOnNewGeneration = refreshOnNewGeneration,
        )
        if (!load) return
        System.err.println("[ClaudeCodePanel] loadWebView called for project: ${project.name}")
        System.err.println("[ClaudeCodePanel] project.basePath: ${project.basePath}")

        // A reload keeps the conversation the page was showing rather than going back to
        // the address the panel was created with.
        val fallbackPath = initialPath ?: "/sessions/new"
        val pathSegment = if (h.isLoaded) reloadPathSegment(h.browser.cefBrowser.url, fallbackPath) else fallbackPath

        // theme=<light|dark> lets webview/index.html paint the correct surface
        // color before the CSS bundle / React mount, preventing a white flash on
        // a new JCEF tab. JBColor.isBright() reflects the current IDE LAF.
        val url = buildWebViewUrl(
            port = ready.port,
            pathSegment = pathSegment,
            workingDir = project.basePath,
            panelId = panelId,
            isBright = com.intellij.ui.JBColor.isBright(),
            // Deliver the single-use pairing code to the webview out-of-band via the load
            // URL. The webview reads it once, strips it from the address bar, and redeems
            // it at POST /pair for the stable auth token (which it then attaches as the
            // `ai-bridge-auth` subprotocol) — the token itself is NEVER placed in the URL.
            // It is the code of the spawn that reported this port, so a restart between
            // the wait and this load cannot pair the page against the wrong backend.
            // NEVER logged — buildWebViewUrl is not passed to any logger below.
            pairCode = ready.pairCode,
            performanceDiagnostics = java.lang.Boolean.getBoolean("aibridge.performance.diagnostics"),
        )
        // Redact the pairing code (and any token) from any log — they are secrets.
        val loggedUrl = redactUrlSecrets(url)
        System.err.println("[ClaudeCodePanel] Loading URL: $loggedUrl")
        logger.info("${if (h.isLoaded) "Reloading" else "Loading"} WebView from Node.js backend: $loggedUrl")

        val b = h.browser
        errorPanel?.let { remove(it) }
        errorPanel = null
        remove(loadingLabel)
        // A first load: the label leaves the layout for the browser, but stays painted
        // over it until the page draws. A reload replaces a page already on screen.
        if (!h.isLoaded) {
            loadingLabel.text = loadingText(LoadingPhase.LOADING_PAGE)
            pageCover.start(canCover = h.isOsr)
        }
        // Paint the Swing component with the IDE surface color so the JCEF
        // native first paint is not white. Heavyweight (non-OSR) mode limits
        // this, but it reduces the white flash on a fresh tab (issue #47).
        b.component.background = if (com.intellij.ui.JBColor.isBright()) {
            java.awt.Color(0xFFFFFF)
        } else {
            java.awt.Color(0x1A1A1A)
        }
        b.loadURL(url)
        if (!attached) add(b.component, BorderLayout.CENTER)
        h.isLoaded = true
        h.loadedPort = ready.port
        h.loadedGeneration = ready.generation
        revalidate()
        repaint()
    }

    /**
     * Show error when the Node.js backend fails to start. When [diagnostics] (the
     * backend's recent stderr) is available it is appended so the user/maintainer sees
     * the concrete cause instead of an opaque message — the watchdog half of #97.
     *
     * Shown at once without the reboot offer. Detecting a leftover backend runs
     * netstat/lsof, which can take seconds, so it runs off the EDT and adds the
     * "Reboot plugin backend" button afterwards if this same error is still on screen.
     */
    private fun showBackendError(errorMessage: String, diagnostics: String? = null) {
        if (isPanelDisposed || project.isDisposed) return
        renderBackendError(errorMessage, diagnostics, staleBackendDetected = false)
        val shown = errorPanel
        val basePath = backendKey
        scope.launch(Dispatchers.IO) {
            val stale = try {
                backendService.hasStaleBackend(basePath)
            } catch (e: Exception) {
                logger.warn("Leftover backend check failed", e)
                false
            }
            if (!stale) return@launch
            javax.swing.SwingUtilities.invokeLater {
                if (!isPanelDisposed && shown != null && errorPanel === shown) {
                    renderBackendError(errorMessage, diagnostics, staleBackendDetected = true)
                }
            }
        }
    }

    private fun renderBackendError(errorMessage: String, diagnostics: String?, staleBackendDetected: Boolean) {
        pageCover.hide()
        remove(loadingLabel)
        errorPanel?.let { remove(it) }
        // A failed recovery can replace a page that was on screen.
        holder?.let { remove(it.browser.component) }

        errorPanel = JPanel(BorderLayout(0, 12)).apply {
            border = javax.swing.BorderFactory.createEmptyBorder(40, 40, 40, 40)
            val locale = StartupText.locale()
            fun msg(key: String) = StartupText.get(key, locale)

            // Show ONE cause, not two. A detected leftover backend IS the cause, so the generic
            // "is Node.js installed?" advice is dropped in that case — the two point at
            // unrelated problems, and printing both leaves the reader unable to tell which one
            // they have. Without a leftover, the generic advice is all we have to offer.
            // The raw error and stderr are for a bug report, not the headline: they go under
            // Details, in English, where they can be copied whole.
            val cause = msg(if (staleBackendDetected) "error.cause.stale" else "error.cause.generic")
            val messageLabel = javax.swing.JLabel(
                "<html><div style='text-align:center;'>" +
                "<b>${StartupText.escapeHtml(msg("error.title"))}</b><br><br>" +
                StartupText.escapeHtml(cause) +
                "</div></html>"
            ).apply {
                horizontalAlignment = javax.swing.SwingConstants.CENTER
                alignmentX = java.awt.Component.CENTER_ALIGNMENT
            }

            val retryButton = javax.swing.JButton(msg("error.retry")).apply {
                addActionListener { retryBackendStart() }
            }
            val buttonPanel = JPanel(java.awt.FlowLayout(java.awt.FlowLayout.CENTER)).apply {
                isOpaque = false
                alignmentX = java.awt.Component.CENTER_ALIGNMENT
            }
            // A leftover backend from a previous run holds the port (and, on Windows, the plugin
            // files) — Retry alone cannot get past it, so the reclaim-then-restart path comes
            // first there (issue #308). Only shown when one is actually detected.
            if (staleBackendDetected) {
                buttonPanel.add(javax.swing.JButton(msg("error.reboot")).apply {
                    toolTipText = msg("error.reboot.tooltip")
                    addActionListener { rebootBackend() }
                })
            }
            buttonPanel.add(retryButton)

            val details = buildString {
                append("Error: ").append(errorMessage)
                if (!diagnostics.isNullOrBlank()) append("\n\nRecent backend output:\n").append(diagnostics)
                if (System.getenv("AI_BRIDGE_DEV_MODE") == "true") {
                    append("\n\nDevelopment build: backend.mjs must be built before running.")
                }
            }
            val detailsArea = javax.swing.JTextArea(details, 8, 60).apply {
                isEditable = false
                lineWrap = true
                wrapStyleWord = true
                font = java.awt.Font(java.awt.Font.MONOSPACED, java.awt.Font.PLAIN, font.size)
                caretPosition = 0
            }
            val detailsScroll = javax.swing.JScrollPane(detailsArea).apply {
                isVisible = false
                alignmentX = java.awt.Component.CENTER_ALIGNMENT
            }
            val copyButton = javax.swing.JButton(msg("error.details.copy")).apply {
                isVisible = false
                addActionListener {
                    CopyPasteManager.getInstance().setContents(StringSelection(details))
                    text = msg("error.details.copied")
                }
            }
            val detailsToggle = javax.swing.JButton(msg("error.details.show")).apply {
                addActionListener {
                    val show = !detailsScroll.isVisible
                    detailsScroll.isVisible = show
                    copyButton.isVisible = show
                    text = msg(if (show) "error.details.hide" else "error.details.show")
                    detailsScroll.parent?.let { it.revalidate(); it.repaint() }
                }
            }
            val detailsButtons = JPanel(java.awt.FlowLayout(java.awt.FlowLayout.CENTER)).apply {
                isOpaque = false
                alignmentX = java.awt.Component.CENTER_ALIGNMENT
                add(detailsToggle)
                add(copyButton)
            }

            // Message and buttons travel together in one vertically-centred block. Putting the
            // buttons in BorderLayout.SOUTH pinned them to the bottom of a tall panel, leaving
            // the text floating in the middle and the action the user has to take far away from
            // the reason they are taking it.
            val content = JPanel().apply {
                isOpaque = false
                layout = javax.swing.BoxLayout(this, javax.swing.BoxLayout.Y_AXIS)
                add(messageLabel)
                add(javax.swing.Box.createVerticalStrut(20))
                add(buttonPanel)
                add(javax.swing.Box.createVerticalStrut(8))
                add(detailsButtons)
                add(detailsScroll)
            }
            val centeringWrapper = JPanel(java.awt.GridBagLayout()).apply {
                isOpaque = false
                add(content)
            }
            add(centeringWrapper, BorderLayout.CENTER)
        }
        add(errorPanel!!, BorderLayout.CENTER)
        revalidate()
        repaint()
    }

    /**
     * Clear a leftover backend process and start a fresh one (issue #308).
     *
     * The reclaim/restart itself lives in [com.birkankader.aibridge.bridge.BackendRebooter]
     * so it can be reused; this method is only the IDE-side trigger and its user feedback. Runs off
     * the EDT because reclaiming waits for the old process to actually exit.
     */
    private fun rebootBackend() {
        replaceErrorWithLoadingLabel()

        val basePath = backendKey
        startupJob = scope.launch {
            val outcome = withContext(Dispatchers.IO) { backendService.rebootBackend(basePath) }
            when (outcome) {
                is com.birkankader.aibridge.bridge.BackendRebooter.Outcome.Restarted -> {
                    logger.info("Backend rebooted (reclaimed pids=${outcome.reclaimedPids}); awaiting port")
                    awaitPortAndLoad(refreshOnNewGeneration = true)
                }
                is com.birkankader.aibridge.bridge.BackendRebooter.Outcome.CouldNotReclaim -> {
                    val pids = outcome.survivingPids
                    logger.warn("Backend reboot could not reclaim the port; surviving pids=$pids")
                    runOnEdt {
                        showBackendError(
                            if (pids.isEmpty()) {
                                "No leftover backend port is known for this project, so there is nothing to reclaim."
                            } else {
                                "A leftover backend process (pid ${pids.joinToString()}) could not be stopped. " +
                                    "It may be running as another user or be protected by security software."
                            }
                        )
                    }
                }
                is com.birkankader.aibridge.bridge.BackendRebooter.Outcome.RestartFailed -> {
                    logger.warn("Backend reboot cleared the port but the restart failed", outcome.cause)
                    runOnEdt {
                        showBackendError(outcome.cause.message ?: "Restart failed after reclaiming the port")
                    }
                }
            }
        }
    }

    /**
     * Retry starting the Node.js backend after a failure (the error panel's button). An
     * explicit restart, so the page is loaded against the new backend generation.
     */
    private fun retryBackendStart() {
        retryController.start(
            isDisposed = { isPanelDisposed || project.isDisposed },
            onAccepted = { replaceErrorWithLoadingLabel() },
            restart = { backendService.restart(backendKey) },
            awaitReady = { awaitPortAndLoad(refreshOnNewGeneration = true) },
            onFailure = { ex -> runOnEdt { showBackendError(ex.message ?: "Backend restart failed") } },
        )
    }

    // ─── RPC Handler (IDE-native operations) ────────────────────────

    /**
     * Create an RPC handler that implements IDE-native operations
     * requested by the Node.js backend via JSON-RPC over stdout.
     */
    private fun createRpcHandler(): NodeProcessManager.RpcHandler {
        return object : NodeProcessManager.RpcHandler {

            override suspend fun openFile(path: String, line: Int?, column: Int?) {
                ApplicationManager.getApplication().invokeLater {
                    try {
                        val virtualFile = LocalFileSystem.getInstance().findFileByPath(path)
                        if (virtualFile != null) {
                            if (line != null && line > 0) {
                                // line/column from tools are 1-based; OpenFileDescriptor is 0-based.
                                // coerce so an out-of-contract column 0 can't become a negative offset.
                                val col = ((column ?: 1) - 1).coerceAtLeast(0)
                                OpenFileDescriptor(project, virtualFile, line - 1, col)
                                    .navigate(true)
                            } else {
                                FileEditorManager.getInstance(project).openFile(virtualFile, true)
                            }
                            logger.info("Opened file: $path${if (line != null && line > 0) ":$line" else ""}")
                        } else {
                            logger.warn("File not found: $path")
                        }
                    } catch (e: Exception) {
                        logger.error("Failed to open file: $path", e)
                    }
                }
            }

            override suspend fun openDiff(
                filePath: String,
                oldContent: String,
                newContent: String,
                toolUseId: String?,
                sessionId: String?,
                controlRequestId: String?
            ) {
                // Answering happens in the diff window itself, so the review and
                // the decision sit together. The kept hunk numbers go back and
                // the backend holds the change and rewrites the tool call
                // (#109) -- unless the reviewer edited the proposed side, in
                // which case their text goes with them and wins (#305).
                val onResolve: ((List<AcceptedRange>, String?, Boolean) -> Unit)? =
                    if (sessionId != null && controlRequestId != null && toolUseId != null) {
                        { accepted, editedContent, allowAllEditsThisSession ->
                            val params = buildJsonObject {
                                put("toolUseId", toolUseId)
                                put("controlRequestId", controlRequestId)
                                put("sessionId", sessionId)
                                putJsonArray("acceptedRanges") {
                                    accepted.forEach { range ->
                                        add(buildJsonObject {
                                            put("oldStart", range.oldStart)
                                            put("oldEnd", range.oldEnd)
                                            put("newStart", range.newStart)
                                            put("newEnd", range.newEnd)
                                        })
                                    }
                                }
                                // Only present when the reviewer edited the
                                // proposed side; the backend then writes this
                                // instead of rebuilding from the ranges (#305).
                                editedContent?.let { put("editedContent", it) }
                                // "Allow all edits" was pressed: answer this
                                // request AND install the session rule, so the
                                // edits after it are not asked about (#393).
                                if (allowAllEditsThisSession) {
                                    put("allowAllEditsThisSession", true)
                                }
                            }
                            backendService.sendNotification(project.basePath ?: "", "RESOLVE_DIFF", params)
                        }
                    } else null

                diffService.openDiffViewer(filePath, oldContent, newContent, toolUseId, onResolve)
                logger.info("Opened diff viewer: $filePath (toolUseId=$toolUseId)")
            }

            override suspend fun applyDiff(
                filePath: String,
                newContent: String,
                toolUseId: String?
            ): Boolean {
                val result = diffService.applyDiff(filePath, newContent)
                // The question this diff previewed has been answered, so the
                // preview goes with it.
                toolUseId?.let { diffService.closeDiffViewer(it) }
                logger.info("Applied diff: $filePath, success=${result.isSuccess} (toolUseId=$toolUseId)")
                return result.isSuccess
            }

            override suspend fun rejectDiff(toolUseId: String?) {
                toolUseId?.let { diffService.closeDiffViewer(it) }
                logger.info("Diff rejected (toolUseId=$toolUseId)")
            }

            // Our own diff page, in a tab of its own. Unlike openDiff above, the
            // change does not come through here at all: the page fetches it and
            // answers over the backend's own messages, the same way it does in a
            // browser. This side only owns the window.
            override suspend fun openDiffTab(toolUseId: String) {
                DiffTabService.getInstance(project).open(toolUseId)
            }

            override suspend fun closeDiffTab(toolUseId: String) {
                DiffTabService.getInstance(project).close(toolUseId)
            }

            override suspend fun closeDiff(toolUseId: String) {
                diffService.closeDiffViewer(toolUseId)
            }

            override suspend fun refreshFiles(paths: List<String>) {
                diffService.refreshFiles(paths)
                logger.info("Requested IDE refresh for ${paths.size} file(s)")
            }

            /**
             * The file behind a review the IDE is drawing has moved (#359).
             *
             * A no-op for a review this IDE never opened — the backend tells
             * both surfaces without knowing which one is showing it.
             */
            override suspend fun reviewBaseChanged(
                toolUseId: String,
                filePath: String,
                reason: String,
                overlapsAccepted: Boolean,
                blockedApproval: Boolean,
            ) {
                diffService.showReviewBaseChanged(
                    toolUseId = toolUseId,
                    reason = when (reason) {
                        "unreadable" -> ReviewBaseReason.UNREADABLE
                        "no-longer-applies" -> ReviewBaseReason.NO_LONGER_APPLIES
                        else -> ReviewBaseReason.CHANGED
                    },
                    overlapsAccepted = overlapsAccepted,
                    blockedApproval = blockedApproval,
                ) {
                    // Kotlin can only notify, so the rebuilt change comes back
                    // the other way as REDRAW_REVIEW rather than as a reply.
                    //
                    // The proposed side goes with it. A refresh restates the
                    // ORIGINAL side, but the reviewer may have typed into the
                    // PROPOSED one, and that text exists nowhere but this diff
                    // -- so unless it travels, the rebuild silently replaces it
                    // (#359). The merge itself is the backend's, the same one
                    // the built-in surface uses.
                    backendService.sendNotification(
                        project.basePath ?: "",
                        "REFRESH_DIFF_PREVIEW",
                        buildJsonObject {
                            put("toolUseId", toolUseId)
                            diffService.proposedOnScreen(toolUseId)?.let { put("editedProposal", it) }
                        },
                    )
                }
                logger.info("Review base changed for $toolUseId ($reason)")
            }

            override suspend fun redrawReview(
                toolUseId: String,
                filePath: String,
                oldContent: String,
                newContent: String,
            ) {
                diffService.redrawReview(toolUseId, filePath, oldContent, newContent)
                logger.info("Redrew review $toolUseId against the current file")
            }

            override suspend fun createSession(workingDir: String) {
                logger.info("Session cleared (workingDir=$workingDir)")
            }

            override suspend fun openNewTab(workingDir: String) {
                ApplicationManager.getApplication().invokeLater {
                    val targetProject = findProjectByBasePath(workingDir) ?: project
                    OpenClaudeCodeAction.openTab(targetProject, UUID.randomUUID().toString())
                    logger.info("Opened new Claude Code session tab (workingDir=$workingDir)")
                }
            }

            override suspend fun openSession(sessionId: String, workingDir: String?) {
                ApplicationManager.getApplication().invokeLater {
                    val targetProject = findProjectByBasePath(workingDir ?: "") ?: project
                    // Always open the session in a fresh editor tab (new tabId).
                    OpenClaudeCodeAction.openTab(targetProject, UUID.randomUUID().toString(), "/sessions/$sessionId")
                    logger.info("Opened session tab (sessionId=$sessionId, workingDir=$workingDir)")
                }
            }

            override suspend fun setTabName(panelId: String, name: String) {
                ApplicationManager.getApplication().invokeLater {
                    val state = EditorTabStateService.getInstance(project)
                    state.setCustomTitle(panelId, name)
                    // Blank clears the name, so what the tab shows next is
                    // whatever getEffectiveTitle now resolves to — the stored
                    // conversation title, or the generic label for a tab that
                    // never reported one.
                    val resolved = state.getEffectiveTitle(panelId)
                        ?: ClaudeCodeVirtualFile.DEFAULT_DISPLAY_NAME
                    ClaudeCodeVirtualFile.findExisting(panelId)?.let { ChatTabPresentation.updateTitle(project, it, resolved) }
                    ToolWindowHost.relabelTab(project, panelId, resolved)
                    logger.info("Tab named (panelId=$panelId, name='$name')")
                }
            }

            override suspend fun openSettings(workingDir: String, path: String?) {
                ApplicationManager.getApplication().invokeLater {
                    val targetProject = findProjectByBasePath(workingDir) ?: project
                    // The caller picks the destination (e.g. "/settings/sponsor" for a
                    // sponsor invite); fall back to General when it says nothing.
                    val target = path?.takeIf { it.isNotBlank() } ?: "/settings/general"
                    OpenClaudeCodeAction.openTab(targetProject, UUID.randomUUID().toString(), target)
                    logger.info("Opened Claude Code settings in editor tab (workingDir=$workingDir, path=$target)")
                }
            }

            override suspend fun openDevTools() {
                // Opening the DevTools window touches Swing, so hop to the EDT like
                // the other UI actions here.
                ApplicationManager.getApplication().invokeLater {
                    openJcefDevTools()
                }
            }

            override suspend fun openTerminal(workingDir: String) {
                ApplicationManager.getApplication().invokeLater {
                    try {
                        val widget = createTerminalTab(project, workingDir)
                        if (widget != null) {
                            sendCommandToTerminal(widget, "claude")
                        }
                        logger.info("Opened terminal with claude in: $workingDir")
                    } catch (e: Exception) {
                        logger.error("Failed to open terminal: $workingDir", e)
                    }
                }
            }

            override suspend fun openUrl(url: String) {
                BrowserUtil.browse(url)
                logger.info("Opened URL in browser: $url")
            }

            override suspend fun pickFiles(mode: String, multiple: Boolean): List<String> {
                val result = CompletableDeferred<List<String>>()
                ApplicationManager.getApplication().invokeLater {
                    try {
                        val descriptor = createFileChooserDescriptor(mode, multiple)
                        val files = FileChooser.chooseFiles(descriptor, project, null)
                        result.complete(files.map { it.path })
                    } catch (e: Exception) {
                        logger.warn("Failed to pick files (mode=$mode, multiple=$multiple)", e)
                        result.complete(emptyList())
                    }
                }
                return result.await()
            }

            override suspend fun updatePlugin() {
                ApplicationManager.getApplication().invokeLater {
                    try {
                        val clazz = Class.forName("com.intellij.ide.plugins.PluginManagerConfigurable")
                        @Suppress("UNCHECKED_CAST")
                        val configurableClass = clazz as Class<out com.intellij.openapi.options.Configurable>
                        ShowSettingsUtil.getInstance().showSettingsDialog(
                            project,
                            configurableClass
                        ) { configurable ->
                            try {
                                val method = configurable.javaClass.getMethod("enableSearch", String::class.java)
                                method.invoke(configurable, com.birkankader.aibridge.PLUGIN_DESCRIPTOR_NAME)
                            } catch (_: Exception) {}
                        }
                        logger.info("Opened Plugins settings dialog for plugin update")
                    } catch (e: Exception) {
                        logger.error("Failed to open Plugins settings dialog", e)
                    }
                }
            }

            override suspend fun requiresRestart(): Boolean {
                return true
            }

            override suspend fun getIdeRoot(workingDir: String?): String? {
                // CompositeRpcHandler in NodeBackendService already routes by
                // longest-prefix workingDir match, so a per-panel handler just
                // returns its own project root. The composite picks the right
                // panel before this is ever reached.
                return project.basePath
            }
        }
    }

    // ─── Project Helpers ─────────────────────────────────────────────

    private fun createFileChooserDescriptor(mode: String, multiple: Boolean): FileChooserDescriptor {
        val chooseFiles = mode != "folders"
        val chooseFolders = mode == "folders" || mode == "both"
        return FileChooserDescriptor(
            chooseFiles,
            chooseFolders,
            false,
            false,
            false,
            multiple,
        ).apply {
            title = when (mode) {
                "folders" -> "Select Folder"
                "both" -> "Select File or Folder"
                else -> "Select File"
            }
        }
    }

    private fun findProjectByBasePath(basePath: String): Project? {
        if (basePath.isBlank()) return null
        return ProjectManager.getInstance().openProjects
            .firstOrNull { it.basePath == basePath }
    }

    // ─── Terminal Helpers ────────────────────────────────────────────

    private fun createTerminalTab(project: Project, workingDir: String): Any? {
        // Try new API first (253+): TerminalToolWindowTabsManager
        try {
            val tabsManagerClass = Class.forName("org.jetbrains.plugins.terminal.TerminalToolWindowTabsManager")
            val getInstance = tabsManagerClass.getMethod("getInstance", Project::class.java)
            val tabsManager = getInstance.invoke(null, project)
            val createTabBuilder = tabsManagerClass.getMethod("createTabBuilder")
            val builder = createTabBuilder.invoke(tabsManager)

            try {
                val setDir = builder.javaClass.getMethod("workingDirectory", String::class.java)
                setDir.invoke(builder, workingDir)
            } catch (_: Exception) {}

            val build = builder.javaClass.getMethod("build")
            val tab = build.invoke(builder)
            val getTerminalView = tab.javaClass.getMethod("getTerminalView")
            val terminalView = getTerminalView.invoke(tab)
            logger.info("Created terminal tab via TerminalToolWindowTabsManager (253+ API)")
            return terminalView
        } catch (_: Exception) {}

        // Fall back to the classic terminal API (231 through 252).
        try {
            val managerClass = Class.forName("org.jetbrains.plugins.terminal.TerminalToolWindowManager")
            val getInstance = managerClass.getMethod("getInstance", Project::class.java)
            val manager = getInstance.invoke(null, project)
            val parameterTypes = arrayOf(
                String::class.java, String::class.java,
                Boolean::class.javaPrimitiveType!!, Boolean::class.javaPrimitiveType!!
            )
            val createShellWidget = try {
                managerClass.getMethod("createShellWidget", *parameterTypes)
            } catch (_: NoSuchMethodException) {
                managerClass.getMethod("createLocalShellWidget", *parameterTypes)
            }
            val widget = createShellWidget.invoke(manager, workingDir, com.birkankader.aibridge.PLUGIN_DISPLAY_NAME, true, false)
            logger.info("Created terminal tab via TerminalToolWindowManager.${createShellWidget.name} (classic API)")
            return widget
        } catch (e: Exception) {
            logger.error("Failed to create terminal tab via any API", e)
            return null
        }
    }

    private fun sendCommandToTerminal(widget: Any, command: String) {
        try {
            val method = widget.javaClass.getMethod("sendCommandToExecute", String::class.java)
            method.invoke(widget, command)
            return
        } catch (_: Exception) {}

        try {
            val builderMethod = widget.javaClass.getMethod("createSendTextBuilder", String::class.java)
            val builder = builderMethod.invoke(widget, command)
            val shouldExecute = builder.javaClass.getMethod("shouldExecute")
            shouldExecute.invoke(builder)
            val send = builder.javaClass.getMethod("send")
            send.invoke(builder)
            return
        } catch (_: Exception) {}

        // IDEA 2023 returns ShellTerminalWidget directly.
        try {
            widget.javaClass.getMethod("executeCommand", String::class.java).invoke(widget, command)
            return
        } catch (_: NoSuchMethodException) {}

        try {
            val shellWidgetClass = Class.forName("org.jetbrains.plugins.terminal.ShellTerminalWidget")
            val toShellMethod = shellWidgetClass.getMethod(
                "toShellJediTermWidgetOrThrow",
                Class.forName("com.intellij.terminal.ui.TerminalWidget")
            )
            val shellWidget = toShellMethod.invoke(null, widget)
            val executeCommand = shellWidget.javaClass.getMethod("executeCommand", String::class.java)
            executeCommand.invoke(shellWidget, command)
        } catch (e: Exception) {
            logger.warn("All terminal command execution methods failed", e)
        }
    }

    // ─── Lifecycle ──────────────────────────────────────────────────

    companion object {
        /**
         * Upper bound on how long the panel waits for the backend to report its port
         * before surfacing a retryable error. Generous enough to absorb a slow shell-PATH
         * capture (up to a 10s timeout), first-run resource extraction, and a cold WSL
         * `wsl.exe` start, while still bounding the formerly-unbounded wait. See issue #97.
         */
        private const val BACKEND_START_TIMEOUT_MS = 30_000L

        /** Backup interval (ms) for the OSR stale-paint repaint nudge. Low frequency
         * on purpose — it only has to catch artifacts the mouse-motion nudge missed. */
        private const val REPAINT_NUDGE_INTERVAL_MS = 2500

        /** How long after a show/restore/resize/screen event nudges also re-send the
         * screen info and view size, and when the follow-up nudges fire. */
        private const val FULL_REFRESH_WINDOW_MS = 1200L
        private val FULL_REFRESH_DELAYS_MS = intArrayOf(80, 300, 800)

        /** Escape the minimal set of HTML metacharacters so backend stderr can be safely
         * embedded in the Swing HTML error label without breaking its markup. */
        /** The loading label's text for [phase], in the cached interface language. */
        private fun loadingText(phase: LoadingPhase): String =
            StartupText.loading(phase, ColorUtil.toHex(UIUtil.getContextHelpForeground()))
    }

    override fun dispose() {
        if (isPanelDisposed) return
        isPanelDisposed = true
        pageCover.hide()
        // Detach only this owner's callbacks, preserving any replacement panel.
        titleStaging.release()
        pathStaging.release()
        streamingStaging.release()
        // Detach browser component from this panel WITHOUT disposing the browser.
        // The browser is owned by ClaudeCodeBrowserService and survives tab move/split.
        // It will be reattached when a new ClaudeCodePanel is created for the same session.
        // When holder is null (JCEF unavailable), browser was never added, so nothing to detach.
        holder?.let { remove(it.browser.component) }

        scope.coroutineContext[kotlinx.coroutines.Job]?.cancel()
        backendService.removeBackendStateListener(backendStateListener)
        // Released even without a browser: startBackendEarly() registers the handler before
        // the browser is built, and a runtime that cannot build one leaves holder null.
        backendService.releasePanel(backendKey, panelId)
        val acquiredHolder = holder
        if (acquiredHolder != null) {
            // Drop this panel's reference to its pooled browser holder. The
            // service disposes that holder only if no new panel re-acquires it
            // within the grace period (a real close, not a tab move). The tab
            // cleanup below runs only when the tab's LAST holder is disposed —
            // so closing one split pane keeps the other alive. (issues #29, #48)
            browserService.releaseRef(tabId, acquiredHolder) {
                ClaudeCodeVirtualFile.removeTab(project, tabId)
                EditorTabStateService.getInstance(project).removeTab(tabId)
            }
        }
        // NOTE: Do NOT call Disposer.dispose(cursorQuery) or Disposer.dispose(browser).
        // They are managed by ClaudeCodeBrowserService and released via releaseRef().
        logger.info("ClaudeCodePanel disposed (browser retained in pool)")
    }
}

/**
 * Converts a `file://` URI string to an OS-native file path.
 *
 * `java.net.URI.path` returns the raw path component, which on Windows gives
 * `/C:/Users/...` (leading slash before the drive letter). This function strips
 * that spurious leading slash so the result is a valid Windows path (`C:/Users/...`).
 * On macOS and Linux the path already starts with `/` and is returned as-is.
 *
 * The detection is purely string-based (`^/[A-Za-z]:`) so it works correctly in
 * unit tests regardless of the host OS.
 */
/**
 * Build the WebView URL loaded by the JCEF browser.
 *
 * Pure string assembly extracted from [ClaudeCodePanel.loadWebView] so the query
 * construction (param encoding, ordering, the `theme` flag) is unit-testable.
 *
 * Query params, in order:
 *   - `workingDir` — IDE project base path (omitted when null)
 *   - `panelId`    — forwarded to /ws so the backend can route panel-scoped
 *                    notifications (NATIVE_DROP, etc.) back to this exact webview
 *   - `theme`      — `light` | `dark`, derived from the IDE LAF ([isBright]).
 *                    Consumed by the FOUC guard in webview/index.html to paint
 *                    the right surface color before CSS/React load.
 *   - `pair`       — single-use initial pairing code (omitted when null/blank).
 *                    Out-of-band delivery of the code the webview redeems once (POST
 *                    /pair) for the auth token, which it then attaches to its ws
 *                    connections as the `ai-bridge-auth` subprotocol. The auth token itself
 *                    is NEVER placed in a URL. MUST still be redacted (see
 *                    [redactUrlSecrets]) before the URL is ever logged.
 */
internal fun buildWebViewUrl(
    port: Int,
    pathSegment: String,
    workingDir: String?,
    panelId: String,
    isBright: Boolean,
    pairCode: String? = null,
    performanceDiagnostics: Boolean = false,
): String {
    val workingDirParam = workingDir?.let {
        "workingDir=${java.net.URLEncoder.encode(it, "UTF-8")}"
    }
    val panelParam = "panelId=${java.net.URLEncoder.encode(panelId, "UTF-8")}"
    val themeParam = "theme=${if (isBright) "light" else "dark"}"
    val pairParam = pairCode?.takeIf { it.isNotBlank() }?.let {
        "pair=${java.net.URLEncoder.encode(it, "UTF-8")}"
    }
    val diagnosticsParam = if (performanceDiagnostics) "diagnostics=performance" else null
    val query = listOfNotNull(workingDirParam, panelParam, themeParam, pairParam, diagnosticsParam).joinToString("&")
    // Match the backend's IPv4 loopback bind. Resolving localhost to ::1 first
    // can delay both the document and WebSocket connection before IPv4 fallback.
    return "http://127.0.0.1:$port$pathSegment?$query"
}

/**
 * Replace the value of a `token=` or `pair=` query param with `<redacted>` so a
 * WebView URL can be logged without leaking the auth token or the single-use pairing
 * code. Matches `?token=`/`&token=` and `?pair=`/`&pair=` up to the next `&` (or end
 * of string). Pure string transform, unit-testable.
 */
internal fun redactUrlSecrets(url: String): String =
    url.replace(Regex("([?&](?:token|pair)=)[^&]*"), "$1<redacted>")

/**
 * The path to reload a page at: the app path the browser is currently showing, so a reload
 * keeps the open conversation, or [fallback] when the browser is not on one of our localhost
 * pages (blank, a Chromium error page, a malformed URL). The query is dropped — the reload
 * URL is rebuilt with fresh parameters by [buildWebViewUrl].
 */
internal fun reloadPathSegment(currentUrl: String?, fallback: String): String {
    val uri = runCatching { java.net.URI(currentUrl ?: return fallback) }.getOrNull() ?: return fallback
    val isLocalPage = uri.scheme == "http" && (uri.host == "localhost" || uri.host == "127.0.0.1")
    val path = uri.rawPath
    return if (isLocalPage && !path.isNullOrEmpty() && path != "/") path else fallback
}

internal fun resolveFileUriPath(raw: String): String? {
    return runCatching {
        val path = java.net.URI(raw).path ?: return null
        // Windows: URI.path returns "/C:/..." — strip the leading slash.
        if (path.matches(Regex("^/[A-Za-z]:.*"))) path.substring(1) else path
    }.getOrNull()
}
