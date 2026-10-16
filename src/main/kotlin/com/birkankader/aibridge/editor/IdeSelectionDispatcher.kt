package com.birkankader.aibridge.editor

import com.birkankader.aibridge.actions.EditorContextPayload
import com.birkankader.aibridge.hosting.ToolWindowHost
import com.birkankader.aibridge.services.NodeBackendService
import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.diagnostic.Logger
import com.intellij.openapi.editor.Editor
import com.intellij.openapi.fileEditor.FileEditorManager
import com.intellij.openapi.project.Project
import com.intellij.openapi.vcs.changes.ChangeListManager
import com.intellij.openapi.vfs.VirtualFile
import com.intellij.openapi.wm.ToolWindowManager
import com.intellij.util.Alarm
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlin.coroutines.resume
import java.net.HttpURLConnection
import java.net.URI

/**
 * Passive auto-selection channel that pushes the current editor file path and
 * selection to the backend's `/internal/ide-selection` endpoint whenever the
 * active editor or selection changes.
 *
 * This is **separate** from [com.birkankader.aibridge.actions.SendSelectionToClaudeAction]
 * (the manual Alt+K action that posts to `/internal/editor-context`).
 *
 * ### Gating
 * Events are dispatched only when there is a consumer able to show the selection:
 * either a [ClaudeCodeVirtualFile] editor tab is open, OR the Claude Code tool
 * window is currently visible. If neither is present the HTTP call is suppressed
 * entirely. (See [hasSelectionConsumer].)
 *
 * The active file must not itself be a [ClaudeCodeVirtualFile] (the Claude panel
 * is not a real source file).
 *
 * ### Debounce
 * Selection events fire continuously during a drag. A 200 ms [Alarm]-based debounce
 * collapses bursts into a single dispatch after the burst ends.
 *
 * ### Deduplication
 * Each project remembers its last successfully delivered payload, including
 * selected text. Identical consecutive payloads skip the POST.
 */
object IdeSelectionDispatcher {

    private val logger = Logger.getInstance(IdeSelectionDispatcher::class.java)

    /**
     * Clear the dedup cache so the next dispatch is never suppressed as a
     * duplicate of the previously sent key.
     *
     * When the webview (the selection-chip consumer) reloads, its on-screen chips
     * are wiped back to the empty initial state, but this dispatcher still
     * remembers the last key it sent. Without this reset, focusing the same file
     * with no selection again yields the identical key `(path, null, null)`, which
     * the dedup check in [doDispatch] would skip — so the chip would never
     * reappear after a reload. Call this on the reload boundary to force the next
     * dispatch through.
     */
    fun clearDedupCache(project: Project) {
        if (!project.isDisposed) deliveryService(project).delivery.clearDedupCache()
    }

    /**
     * Whether [dispatchActiveEditor] should push the given active file. Returns
     * false when there is no active file (`null`) or when the active file is the
     * Claude panel's own JCEF virtual file (a [ClaudeCodeVirtualFile], which is
     * not a real source file).
     *
     * Extracted as a pure predicate so the no-op contract is unit-testable
     * without a platform harness.
     */
    fun shouldDispatchActiveEditor(vFile: VirtualFile?): Boolean =
        vFile != null && vFile !is ClaudeCodeVirtualFile

    /**
     * Re-query the IDE's current active editor/file and dispatch it immediately,
     * synchronizing the backend's `lastIdeSelection` to whatever the user is
     * viewing **now**.
     *
     * ### Why this exists
     * While the tool window is closed, Gate 2 in [scheduleDispatch] suppresses
     * focus changes (there is no visible consumer). So if the user focuses file A,
     * closes the tool window, then focuses file B, the backend still holds A. When
     * the window re-opens the backend would replay the stale A to the freshly
     * connected webview. Calling this on the open/reload boundary re-reads the
     * *current* active file (B) and pushes it, so the backend replays the correct
     * file. This turns "restore the pre-close state" into "sync to the current
     * IDE state".
     *
     * ### Behavior
     * - No active file, or the active file is a [ClaudeCodeVirtualFile] → no-op
     *   (see [shouldDispatchActiveEditor]).
     * - Otherwise: [clearDedupCache] first (the current file's key may equal the
     *   last key sent before the window closed; without the reset the dedup check
     *   in [doDispatch] would drop it), then [scheduleDispatch].
     *
     * ### Threading
     * Safe to call off the EDT. The body runs inside
     * [ApplicationManager]'s `invokeLater` because the FileEditorManager reads and
     * the [Alarm] used by [scheduleDispatch] must run on the EDT, and this is
     * invoked from a CEF load callback thread (not the EDT).
     */
    fun dispatchActiveEditor(project: Project) {
        ApplicationManager.getApplication().invokeLater {
            if (project.isDisposed) return@invokeLater
            val fem = FileEditorManager.getInstance(project)
            val editor = fem.selectedTextEditor
            val vFile = fem.selectedEditor?.file
            if (!shouldDispatchActiveEditor(vFile)) return@invokeLater
            // Force the current file through even if its key matches the last one
            // dispatched before the tool window closed.
            clearDedupCache(project)
            scheduleDispatch(project, editor, vFile!!)
        }
    }

    private fun deliveryService(project: Project): IdeSelectionDeliveryService =
        project.getService(IdeSelectionDeliveryService::class.java)

    /** Must run on the EDT, both before debouncing and after backend readiness. */
    private fun hasSelectionConsumer(project: Project): Boolean {
        if (project.isDisposed) return false
        val hasClaudeEditorTab = FileEditorManager.getInstance(project).openFiles.any { it is ClaudeCodeVirtualFile }
        val isToolWindowVisible = ToolWindowManager.getInstance(project)
            .getToolWindow(ToolWindowHost.TOOL_WINDOW_ID)?.isVisible == true
        return hasSelectionConsumer(hasClaudeEditorTab, isToolWindowVisible)
    }

    internal fun createDeliveryQueue(project: Project, scope: CoroutineScope): SelectionDeliveryQueue =
        SelectionDeliveryQueue(
            parentScope = scope,
            awaitPort = { NodeBackendService.getInstance().awaitPort(project.basePath ?: "") },
            canDeliver = {
                suspendCancellableCoroutine { continuation ->
                    ApplicationManager.getApplication().invokeLater {
                        if (continuation.isActive) continuation.resume(hasSelectionConsumer(project))
                    }
                }
            },
            deliver = { port, payload ->
                if (project.isDisposed) false else {
                    val token = NodeBackendService.getInstance().authToken(project.basePath ?: "")
                    postIdeSelection(port, payload, token)
                }
            },
            onFailure = { ex -> logger.debug("ide-selection dispatch failed: ${ex.javaClass.simpleName}") },
        )

    /**
     * Whether an ide-selection push has a consumer able to display it: either a
     * Claude Code editor tab is open, or the Claude Code tool window is visible.
     *
     * Extracted as a pure predicate so the OR gate is unit-testable without a
     * platform harness (the two booleans are computed from platform APIs at the
     * call site). Users who run Claude only in the tool window would otherwise
     * never receive the context chip.
     */
    fun hasSelectionConsumer(hasClaudeEditorTab: Boolean, isToolWindowVisible: Boolean): Boolean =
        hasClaudeEditorTab || isToolWindowVisible

    /**
     * Schedule a debounced dispatch for the given [editor] / [vFile] within [project].
     *
     * Cancels any pending alarm for the project and schedules a new one to fire
     * after [DEBOUNCE_MS] milliseconds. Must be called on the EDT.
     *
     * @param project   The IDE project that owns this editor.
     * @param editor    The active [Editor] whose selection to read (may be null if
     *                  the file switch came from a tab-only focus event where no
     *                  editor reference is available — e.g. a future extension point).
     * @param vFile     The virtual file now active in the editor, or null when
     *                  nothing is open — the state after the last tab closes,
     *                  which is dispatched as an empty path so the webview's
     *                  context chip can empty out rather than keep naming a
     *                  file that is gone.
     */
    fun scheduleDispatch(project: Project, editor: Editor?, vFile: VirtualFile?) {
        if (project.isDisposed || editor?.isDisposed == true) return
        if (editor != null && !belongsToSelectionProject(project, editor.project)) return
        // Gate 1: ignore Claude Code panel files.
        if (vFile is ClaudeCodeVirtualFile) return

        // Gate 2: suppress when there is no consumer for the push — neither a
        // Claude Code editor tab open nor a visible Claude Code tool window.
        if (!hasSelectionConsumer(project)) return

        val alarm = deliveryService(project).alarm
        alarm.cancelAllRequests()
        alarm.addRequest(
            { doDispatch(project, editor, vFile) },
            DEBOUNCE_MS
        )
    }

    /**
     * Perform the actual payload build and HTTP POST (called from alarm callback,
     * still on the EDT). The project's single delivery worker performs HTTP I/O.
     */
    private fun doDispatch(project: Project, editor: Editor?, vFile: VirtualFile?) {
        if (project.isDisposed || editor?.isDisposed == true || !hasSelectionConsumer(project)) return
        if (editor != null && !belongsToSelectionProject(project, editor.project)) return
        // No file: report empty paths, which the webview reads as "nothing is
        // open" and uses to clear its context chip.
        val absolutePath = vFile?.path ?: ""
        val workingDir = project.basePath ?: return
        val relativePath =
            if (vFile == null) "" else EditorContextPayload.computeRelativePath(absolutePath, workingDir)

        val selectionModel = editor?.selectionModel
        val startLine: Int?
        val endLine: Int?
        val selectedText: String?
        if (selectionModel != null && selectionModel.hasSelection() && selectionModel.selectedText != null) {
            // Editor positions are 0-based; the payload uses 1-based line numbers.
            startLine = selectionModel.selectionStartPosition?.line?.plus(1)
            selectedText = selectionModel.selectedText
            endLine = EditorContextPayload.selectionEndLine(startLine, selectedText)
        } else {
            startLine = null
            endLine = null
            selectedText = null
        }

        val gitignored = vFile != null && isVcsIgnored(project, vFile)

        val payload = EditorContextPayload.buildSelectionPayload(
            absolutePath = absolutePath,
            relativePath = relativePath,
            startLine = startLine,
            endLine = endLine,
            selectedText = selectedText,
            workingDir = workingDir,
            isGitignored = gitignored
        )

        deliveryService(project).delivery.submit(payload.toString())
    }

    /**
     * Fire-and-forget HTTP POST to `/internal/ide-selection`.
     *
     * Runs on the project's I/O worker (never the EDT). Short timeouts are intentional — this is
     * a passive channel and must not block the IDE if the backend is slow.
     *
     * [authToken] is the backend's stable control-channel token; sent in the
     * `x-ai-bridge-token` header the backend requires on the /internal routes (never logged).
     */
    private fun postIdeSelection(port: Int, jsonBody: String, authToken: String?): Boolean {
        val url = URI("http://127.0.0.1:$port/internal/ide-selection").toURL()
        val conn = url.openConnection() as HttpURLConnection
        try {
            conn.connectTimeout = 1000
            conn.readTimeout = 1000
            conn.requestMethod = "POST"
            conn.doOutput = true
            conn.setRequestProperty("Content-Type", "application/json")
            // Custom header (mirrors backend HTTP_AUTH_HEADER) — chosen over
            // Authorization to avoid clashing with Claude's own auth / proxy rewrites.
            if (!authToken.isNullOrEmpty()) conn.setRequestProperty("x-ai-bridge-token", authToken)
            conn.outputStream.use { it.write(jsonBody.toByteArray(Charsets.UTF_8)) }
            val code = conn.responseCode
            logger.debug("POST /internal/ide-selection returned HTTP $code")
            return code in 200..299
        } finally {
            conn.disconnect()
        }
    }

    /**
     * Returns true when [vFile] is ignored by the VCS configured for [project]
     * (i.e. would be excluded by .gitignore or equivalent).
     *
     * Uses [ChangeListManager.isIgnoredFile], a public, non-deprecated,
     * non-internal API available since IntelliJ Platform 2024.2.
     *
     * Called from the alarm callback on the EDT; ChangeListManager.isIgnoredFile
     * reads from an in-memory cache and is safe to call on the EDT without any
     * extra ReadAction wrapper.
     *
     * Returns false when VCS is not configured for the project or when any
     * unexpected error occurs.
     */
    private fun isVcsIgnored(project: Project, vFile: VirtualFile): Boolean {
        return try {
            ChangeListManager.getInstance(project).isIgnoredFile(vFile)
        } catch (_: Exception) {
            false
        }
    }

    /** Debounce window in milliseconds. */
    const val DEBOUNCE_MS: Int = 200
}
