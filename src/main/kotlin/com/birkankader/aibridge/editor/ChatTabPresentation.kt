package com.birkankader.aibridge.editor

import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.fileEditor.FileEditorManager
import com.intellij.openapi.project.Project

/** Update chat labels on the EDT without publishing filesystem changes. */
internal object ChatTabPresentation {
    fun updateTitle(project: Project, file: ClaudeCodeVirtualFile, title: String) {
        if (project.isDisposed) return
        val update = Runnable {
            if (!project.isDisposed) {
                updateTitle(file, title) {
                    // This API refreshes names/icons only, and ignores files that
                    // have closed. Tool-window-only chats need no editor refresh.
                    FileEditorManager.getInstance(project).updateFilePresentation(file)
                }
            }
        }
        val app = ApplicationManager.getApplication()
        if (app.isDispatchThread) update.run() else app.invokeLater(update)
    }

    internal fun updateTitle(file: ClaudeCodeVirtualFile, title: String, refreshPresentation: () -> Unit) {
        if (file.setDisplayName(title)) refreshPresentation()
    }
}
