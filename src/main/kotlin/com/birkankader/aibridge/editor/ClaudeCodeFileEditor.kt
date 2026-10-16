package com.birkankader.aibridge.editor

import com.birkankader.aibridge.services.EditorTabStateService
import com.birkankader.aibridge.toolwindow.ClaudeCodePanel
import com.intellij.openapi.fileEditor.FileEditor
import com.intellij.openapi.fileEditor.FileEditorLocation
import com.intellij.openapi.fileEditor.FileEditorManager
import com.intellij.openapi.fileEditor.FileEditorState
import com.intellij.openapi.fileEditor.FileEditorStateLevel
import com.intellij.openapi.fileEditor.ex.FileEditorManagerEx
import com.intellij.openapi.project.Project
import com.intellij.openapi.util.Disposer
import com.intellij.openapi.util.UserDataHolderBase
import com.intellij.openapi.vfs.VirtualFile
import java.beans.PropertyChangeListener
import javax.swing.JComponent

class ClaudeCodeFileEditor(
    private val project: Project,
    private val virtualFile: ClaudeCodeVirtualFile
) : UserDataHolderBase(), FileEditor {

    /**
     * The address THIS pane is showing, kept per editor rather than on the shared
     * [ClaudeCodeVirtualFile] (see [ClaudeCodeEditorState]).
     *
     * Seeded from the file so a newly split pane starts on the same conversation
     * as the pane it was split from, then diverges as this pane navigates.
     */
    @Volatile
    private var panePath: String? = virtualFile.currentPath ?: virtualFile.initialPath

    /**
     * Built on first access rather than in the constructor, because the platform
     * calls [setState] with this pane's restored address AFTER creating the
     * editor. Constructing the panel eagerly would load the seed address and then
     * ignore the restored one, so a restored split would put both panes on the
     * same conversation — the very thing this is fixing.
     */
    private val panel: ClaudeCodePanel by lazy {
        ClaudeCodePanel(project, virtualFile.tabId, panePath).also { created ->
            Disposer.register(this, created)
            attachPanelCallbacks(created)
        }
    }

    @Volatile
    private var wasStreaming: Boolean = false

    private fun attachPanelCallbacks(panel: ClaudeCodePanel) {

        // Forward WebView title changes to the VirtualFile + also cache them in persistent storage,
        // so the last seen title can be shown immediately during lazy mount after an IDE restart.
        //
        // Boot placeholder removal: index.html's <title> is an empty string, so
        // ClaudeCodePanel's isNotBlank guard blocks it automatically. No separate filtering here.
        panel.onTitleChanged = { title ->
            val state = EditorTabStateService.getInstance(project)
            // Record the conversation title either way: it is what the tab falls
            // back to if the user later clears their own name.
            state.updateTitle(virtualFile.tabId, title)
            // ...but a manually named tab keeps its label. Skipping only the
            // relabel (not the store above) is what makes "rename" outlast every
            // later title the conversation reports.
            if (!state.hasCustomTitle(virtualFile.tabId)) {
                ChatTabPresentation.updateTitle(project, virtualFile, title)
            }
        }

        // Navigation belongs to THIS pane: record it here so a split whose panes
        // have moved apart keeps two addresses instead of overwriting one shared
        // slot (which also dragged the other pane's tab title along with it).
        //
        // The file and the persisted state are still updated, because they are what
        // seeds a pane that has no state of its own yet — a brand-new tab, or the
        // tool-window host, which is not split and has no per-editor state.
        panel.onPathChanged = { path ->
            panePath = path
            virtualFile.currentPath = path
            val state = EditorTabStateService.getInstance(project)
            state.updatePath(virtualFile.tabId, path)
            // Moving to another conversation moves to that conversation's name,
            // so the label is re-resolved rather than left on the last one's.
            // Nothing to do when the tab is unnamed: the conversation's own title
            // arrives via onTitleChanged a moment later and labels it then.
            state.getCustomTitle(virtualFile.tabId)?.let { ChatTabPresentation.updateTitle(project, virtualFile, it) }
        }

        // Streaming state change: show unread badge when streaming ends on inactive tab
        panel.onStreamingStateChanged = { isStreaming ->
            if (!isStreaming && wasStreaming) {
                if (!isTabActive()) {
                    if (virtualFile.setBadge(TabBadge.UNREAD)) {
                        FileEditorManagerEx.getInstanceEx(project).refreshIcons()
                    }
                }
            }
            wasStreaming = isStreaming
        }
    }

    private fun isTabActive(): Boolean {
        val fem = FileEditorManager.getInstance(project)
        return fem.selectedEditors.any { it === this }
    }

    override fun getComponent(): JComponent = panel

    override fun getPreferredFocusedComponent(): JComponent = panel

    override fun getName(): String = virtualFile.presentableName

    override fun getFile(): VirtualFile = virtualFile

    override fun isValid(): Boolean = true

    override fun isModified(): Boolean = false

    /**
     * This pane's address, so the platform persists it per editor and hands it
     * back to [setState] on restore. Two panes of one split therefore keep two
     * addresses — like two browser tabs on the same page that have since been
     * navigated apart.
     */
    override fun getState(level: FileEditorStateLevel): FileEditorState =
        ClaudeCodeEditorState(panePath)

    override fun setState(state: FileEditorState) {
        val path = (state as? ClaudeCodeEditorState)?.path ?: return
        panePath = path
        // Once the panel exists it owns the address — its WebView has its own
        // history and re-pointing it here would yank the user out of wherever they
        // navigated. This only seeds the address for the panel yet to be built.
    }

    override fun addPropertyChangeListener(listener: PropertyChangeListener) {}

    override fun removePropertyChangeListener(listener: PropertyChangeListener) {}

    override fun getCurrentLocation(): FileEditorLocation? = null

    override fun dispose() {
        // NOTE: removeSession/removeTab are not called here.
        // dispose() is also called when a tab is moved/split,
        // so actual tab closing is handled in ClaudeCodeEditorManagerListener.fileClosed().
        // The panel is disposed automatically by the Disposer.
    }
}
